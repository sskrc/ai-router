//! The client of TripoSR against the mock engine (`mock_triposr`): what it asks, what it
//! believes of the answer, and what it does not.

use super::super::mock::png_bytes;
use super::super::mock_triposr::{glb_bytes, obj_text, GLB_LEN, MockMesh, MockTriposr, TriposrBehavior};
use super::*;
use parking_lot::Mutex;
use std::sync::Arc;

const QUICK: Duration = Duration::from_secs(5);

/// A directory of the test's own, removed when it ends.
struct Dir(std::path::PathBuf);

impl Dir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("ai-router-triposr-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self, name: &str) -> std::path::PathBuf {
        self.0.join(name)
    }

    fn picture(&self) -> std::path::PathBuf {
        let path = self.path("picture.png");
        std::fs::write(&path, png_bytes(8, 8)).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn engine(mock: &MockTriposr, key: Option<&str>) -> Triposr {
    Triposr::new(mock.client(), &mock.url, key)
}

fn ask(image: &Path, format: MeshFormat) -> MeshRequest<'_> {
    MeshRequest { image, format, mc_resolution: 128, remove_background: false, foreground_ratio: 0.7 }
}

async fn generate(mock: &MockTriposr, dir: &Dir, format: MeshFormat, max_bytes: u64) -> (Result<u64, GenerateError>, std::path::PathBuf) {
    let dest = dir.path("mesh.out");
    let picture = dir.picture();
    let outcome = engine(mock, None).generate(&ask(&picture, format), &dest, max_bytes, QUICK, |_| {}).await;
    (outcome, dest)
}

/// The row's key goes as `X-API-Key` on every route; the answer of a wrong key is a failure, never a state.
#[tokio::test]
async fn the_key_goes_as_x_api_key_and_a_wrong_one_is_a_failure() {
    let mock = MockTriposr::start_with_key("secret").await;
    let dir = Dir::new();
    assert!(engine(&mock, Some("secret")).state(QUICK).await.is_ok());
    assert!(engine(&mock, Some("wrong")).state(QUICK).await.is_err());
    assert!(engine(&mock, None).state(QUICK).await.is_err());
    assert!(engine(&mock, None).unload(QUICK).await.is_err());
    let picture = dir.picture();
    let refused = engine(&mock, None).generate(&ask(&picture, MeshFormat::Glb), &dir.path("out"), 1 << 20, QUICK, |_| {}).await;
    assert!(matches!(refused, Err(GenerateError::Failed(text)) if text.contains("401")));
    assert_eq!(mock.started(), 0, "the engine did not start for a request it refused");
    let made = engine(&mock, Some("secret")).generate(&ask(&picture, MeshFormat::Glb), &dir.path("out2"), 1 << 20, QUICK, |_| {}).await;
    assert_eq!(made, Ok(GLB_LEN as u64));
    assert_eq!(mock.last_form().unwrap().key.as_deref(), Some("secret"));
}

/// The state is what `/status` says, the size only while the model is on the device and only if it is a size.
#[tokio::test]
async fn the_state_is_read_from_status_and_a_size_has_to_be_sane() {
    let mock = MockTriposr::start().await;
    let triposr = engine(&mock, None);
    assert_eq!(triposr.state(QUICK).await.unwrap(), EngineState { busy: None, loaded: Some(false), vram_bytes: None });
    let dir = Dir::new();
    let (made, _) = generate(&mock, &dir, MeshFormat::Glb, 1 << 20).await;
    assert!(made.is_ok());
    let loaded = triposr.state(QUICK).await.unwrap();
    assert_eq!((loaded.loaded, loaded.vram_bytes), (Some(true), Some(3050 * 1024 * 1024)));
    for absurd in [-5.0, 0.0, 1e12] {
        mock.set(TriposrBehavior { vram_reserved_mb: absurd, ..TriposrBehavior::default() });
        assert_eq!(triposr.state(QUICK).await.unwrap().vram_bytes, None, "{absurd} MiB is not believed");
    }
    // A server that is not TripoSR (or a proxy's page) is not a state.
    let other = Triposr::new(mock.client(), &format!("{}/nowhere", mock.url), None);
    assert!(other.state(QUICK).await.is_err());
}

/// `POST /unload` sends no `full`, waits for the inference in flight (the engine's lock) and says
/// the model has left the device; the engine that is out of reach is a failure.
#[tokio::test]
async fn an_unload_waits_for_the_inference_and_leaves_the_model_in_ram() {
    let mock = MockTriposr::start().await;
    mock.set(TriposrBehavior { hold: true, ..TriposrBehavior::default() });
    let dir = Dir::new();
    let picture = dir.picture();
    let held = {
        let (triposr, dest) = (engine(&mock, None), dir.path("held"));
        let picture = picture.clone();
        tokio::spawn(async move { triposr.generate(&ask(&picture, MeshFormat::Glb), &dest, 1 << 20, QUICK, |_| {}).await })
    };
    while mock.started() == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let triposr = engine(&mock, None);
    assert!(tokio::time::timeout(Duration::from_millis(150), triposr.unload(QUICK)).await.is_err(), "it comes when the inference is over");
    assert!(mock.on_gpu());
    mock.release();
    assert_eq!(held.await.unwrap(), Ok(GLB_LEN as u64));
    triposr.unload(QUICK).await.unwrap();
    assert!(!mock.on_gpu());
    assert_eq!(mock.requests("/unload"), 2);
    let gone = Triposr::new(mock.client(), "http://127.0.0.1:9", None);
    assert!(gone.unload(Duration::from_secs(1)).await.is_err());
}

/// A glb and an obj are asked for with the fields the engine documents, the picture goes with its own
/// type, the stages are told in order, and what comes is kept.
#[tokio::test]
async fn a_mesh_is_asked_for_in_the_engines_fields_and_kept() {
    let mock = MockTriposr::start().await;
    let dir = Dir::new();
    let stages = Arc::new(Mutex::new(Vec::new()));
    let picture = dir.picture();
    for (format, expected) in [(MeshFormat::Glb, glb_bytes()), (MeshFormat::Obj, obj_text().into_bytes())] {
        let dest = dir.path(&format!("mesh.{}", format.as_str()));
        let seen = stages.clone();
        let request = MeshRequest { image: &picture, format, mc_resolution: 64, remove_background: true, foreground_ratio: 0.9 };
        let made = engine(&mock, None).generate(&request, &dest, 1 << 20, QUICK, move |stage| seen.lock().push(stage)).await;
        assert_eq!(made, Ok(expected.len() as u64), "{format:?}");
        assert_eq!(std::fs::read(&dest).unwrap(), expected);
        let form = mock.last_form().unwrap();
        let field = |name: &str| form.fields.get(name).cloned().unwrap_or_default();
        assert_eq!((field("format"), field("mc_resolution"), field("remove_background"), field("foreground_ratio")), (format.as_str().to_string(), "64".to_string(), "true".to_string(), "0.9".to_string()));
        assert_eq!((form.image_type.as_str(), form.image.as_slice()), ("image/png", png_bytes(8, 8).as_slice()));
    }
    assert_eq!(*stages.lock(), ["uploading", "generating", "receiving", "uploading", "generating", "receiving"]);
    // A JPEG goes as a JPEG.
    let jpeg = dir.path("picture.jpg");
    std::fs::write(&jpeg, [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3]).unwrap();
    engine(&mock, None).generate(&ask(&jpeg, MeshFormat::Glb), &dir.path("again"), 1 << 20, QUICK, |_| {}).await.unwrap();
    assert_eq!(mock.last_form().unwrap().image_type, "image/jpeg");
}

/// What is not asked rightly is not sent: a request outside the engine's ranges, and a picture that is not one
/// the router's child writes.
#[tokio::test]
async fn nothing_is_sent_that_the_engine_does_not_take() {
    let mock = MockTriposr::start().await;
    let dir = Dir::new();
    let picture = dir.picture();
    let dest = dir.path("never");
    for request in [
        MeshRequest { mc_resolution: 31, ..ask(&picture, MeshFormat::Glb) },
        MeshRequest { mc_resolution: 321, ..ask(&picture, MeshFormat::Glb) },
        MeshRequest { foreground_ratio: 0.49, ..ask(&picture, MeshFormat::Glb) },
        MeshRequest { foreground_ratio: 1.01, ..ask(&picture, MeshFormat::Glb) },
        MeshRequest { foreground_ratio: f64::NAN, ..ask(&picture, MeshFormat::Glb) },
    ] {
        assert!(matches!(engine(&mock, None).generate(&request, &dest, 1 << 20, QUICK, |_| {}).await, Err(GenerateError::Failed(_))));
    }
    let text = dir.path("a.txt");
    std::fs::write(&text, "not a picture").unwrap();
    assert!(engine(&mock, None).generate(&ask(&text, MeshFormat::Glb), &dest, 1 << 20, QUICK, |_| {}).await.is_err());
    let big = dir.path("big.png");
    let mut bytes = png_bytes(8, 8);
    bytes.resize(IMAGE_MAX_BYTES as usize + 1, 0);
    std::fs::write(&big, bytes).unwrap();
    assert!(engine(&mock, None).generate(&ask(&big, MeshFormat::Glb), &dest, 1 << 20, QUICK, |_| {}).await.is_err());
    assert_eq!(mock.requests("/generate"), 0);
    assert!(!dest.exists());
}

/// A 507 is the engine's memory; nothing is retried, and the engine's own 400 is a failure of the job.
#[tokio::test]
async fn a_507_is_out_of_memory_and_is_not_retried() {
    let mock = MockTriposr::start().await;
    let dir = Dir::new();
    mock.set(TriposrBehavior { mesh: MockMesh::OutOfMemory, ..TriposrBehavior::default() });
    let (outcome, dest) = generate(&mock, &dir, MeshFormat::Glb, 1 << 20).await;
    assert_eq!(outcome, Err(GenerateError::OutOfMemory));
    assert!(!dest.exists());
    assert_eq!(mock.requests("/generate"), 1, "no second request at a lower resolution");
    mock.set(TriposrBehavior { mesh: MockMesh::BadRequest, ..TriposrBehavior::default() });
    let (outcome, _) = generate(&mock, &dir, MeshFormat::Glb, 1 << 20).await;
    assert!(matches!(outcome, Err(GenerateError::Failed(text)) if text.contains("400")));
}

/// The engine's mesh is not believed: a glb that is not one, a length that is not the file's, an obj with a NUL,
/// a content type the engine does not document, a body that dies halfway. Nothing is left behind.
#[tokio::test]
async fn a_mesh_that_is_not_one_is_not_kept() {
    let mock = MockTriposr::start().await;
    let dir = Dir::new();
    for (mesh, format) in [
        (MockMesh::Garbage, MeshFormat::Glb),
        (MockMesh::Garbage, MeshFormat::Obj),
        (MockMesh::WrongLength, MeshFormat::Glb),
        (MockMesh::WithNul, MeshFormat::Obj),
        (MockMesh::WrongContentType, MeshFormat::Glb),
        (MockMesh::WrongContentType, MeshFormat::Obj),
        (MockMesh::CutMidway, MeshFormat::Glb),
        (MockMesh::CutMidway, MeshFormat::Obj),
    ] {
        mock.set(TriposrBehavior { mesh: mesh.clone(), ..TriposrBehavior::default() });
        let (outcome, dest) = generate(&mock, &dir, format, 1 << 20).await;
        assert!(matches!(outcome, Err(GenerateError::Failed(_))), "{mesh:?} {format:?}: {outcome:?}");
        assert!(!dest.exists(), "{mesh:?} {format:?} left a file");
    }
}

/// A body that does not end is read up to the limit and no further.
#[tokio::test]
async fn a_body_without_end_is_read_to_the_limit_and_no_further() {
    let mock = MockTriposr::start().await;
    let dir = Dir::new();
    let limit = 1024 * 1024;
    for format in [MeshFormat::Glb, MeshFormat::Obj] {
        let before = mock.bytes_sent();
        mock.set(TriposrBehavior { mesh: MockMesh::Oversized(4 * 1024 * 1024 * 1024), ..TriposrBehavior::default() });
        let (outcome, dest) = generate(&mock, &dir, format, limit).await;
        assert!(matches!(&outcome, Err(GenerateError::Failed(text)) if text.contains("larger")), "{format:?}: {outcome:?}");
        assert!(!dest.exists());
        // The socket's buffers take some more than the limit before the client stops reading; not gigabytes.
        assert!(mock.bytes_sent() - before < 64 * 1024 * 1024, "{format:?}: the client went on reading");
    }
    // The same mesh under a larger limit is kept: it is the limit that stopped it.
    mock.set(TriposrBehavior::default());
    assert!(generate(&mock, &dir, MeshFormat::Glb, limit).await.0.is_ok());
    // And a mesh larger than the limit by what it says it is refuses before it is read.
    assert!(generate(&mock, &dir, MeshFormat::Glb, GLB_LEN as u64 - 1).await.0.is_err());
}

/// The form of an obj: what is an obj's statement with its operands, and what is not.
#[test]
fn an_obj_is_checked_line_by_line() {
    let check = |text: &[u8]| check_obj(std::io::Cursor::new(text.to_vec()));
    assert!(check(obj_text().as_bytes()).is_ok());
    assert!(check(b"v 0 0 0 0.5 0.5 0.5\nv 1 0 0\nv 0 1 0\nvt 0.5 0.5\nvn 0 0 1\nusemtl m\nmtllib m.mtl\ng a\ns off\nf 1/1/1 2/1/1 -1//1\nl 1 2\np 3\n").is_ok());
    assert!(check(b"v 0 0 0\nv 1 0 0\nv 0 1 0\r\nf 1 2 3").is_ok(), "CRLF and no final newline");
    for (bad, why) in [
        (&b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2\n"[..], "a face of two"),
        (b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 x\n", "an index that is not one"),
        (b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 0 1 2\n", "an index of 0"),
        (b"v a b c\nf 1 2 3\n", "a vertex that is not numbers"),
        (b"v 0 0 NaN\nf 1 1 1\n", "a vertex of NaN"),
        (b"v 0 0\nf 1 1 1\n", "a vertex of two"),
        (b"v 0 0 0\nimport os\nf 1 1 1\n", "a statement an obj does not have"),
        (b"v 0 0 0\nv 1 0 0\nv 0 1 0\n", "no face"),
        (b"f 1 2 3\n", "no vertex"),
        (b"", "nothing"),
        (b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n\x00", "a NUL"),
        (b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n# \xff\xfe\n", "bytes that are not UTF-8"),
    ] {
        assert!(check(bad).is_err(), "{why}");
    }
    let mut long = b"# ".to_vec();
    long.extend(std::iter::repeat_n(b'a', OBJ_LINE_MAX_BYTES + 10));
    long.extend_from_slice(b"\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n");
    assert!(check(&long).is_err(), "a line longer than the limit");
    let mut exact = b"# ".to_vec();
    exact.extend(std::iter::repeat_n(b'a', OBJ_LINE_MAX_BYTES - 3));
    exact.extend_from_slice(b"\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n");
    assert!(check(&exact).is_ok(), "a line at the limit");
}

/// The form of a glb: the magic, the version, the length of the file, the JSON chunk that fits.
#[test]
fn a_glb_is_checked_by_its_header() {
    let dir = Dir::new();
    let check = |bytes: &[u8]| {
        let path = dir.path("m.glb");
        std::fs::write(&path, bytes).unwrap();
        check_mesh(&path, MeshFormat::Glb, bytes.len() as u64)
    };
    assert!(check(&glb_bytes()).is_ok());
    let with = |at: usize, value: u32| {
        let mut glb = glb_bytes();
        glb[at..at + 4].copy_from_slice(&value.to_le_bytes());
        glb
    };
    assert!(check(&with(4, 1)).is_err(), "version 1");
    assert!(check(&with(8, GLB_LEN as u32 + 1)).is_err(), "a length that is not the file's");
    assert!(check(&with(12, 4096)).is_err(), "a chunk longer than the file");
    assert!(check(&with(12, 27)).is_err(), "a chunk that is not a multiple of 4");
    assert!(check(&with(16, 0x004E_4942)).is_err(), "the first chunk is not JSON");
    assert!(check(b"glTF").is_err(), "a header cut short");
    assert!(check(&[]).is_err());
    let mut text = glb_bytes();
    text[..4].copy_from_slice(b"glTX");
    assert!(check(&text).is_err(), "the magic");
}

/// A glb of these chunks (type, bytes), its header true to the file.
fn glb_of(chunks: &[(u32, &[u8])]) -> Vec<u8> {
    let total = 12 + chunks.iter().map(|(_, bytes)| 8 + bytes.len()).sum::<usize>();
    let mut glb = b"glTF".to_vec();
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total as u32).to_le_bytes());
    for (kind, bytes) in chunks {
        glb.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        glb.extend_from_slice(&kind.to_le_bytes());
        glb.extend_from_slice(bytes);
    }
    glb
}

/// The chunks of a glb are walked to the end of the file, the JSON is JSON and not empty, and what is
/// left over or cut short is not a glb.
#[test]
fn a_glb_is_walked_chunk_by_chunk_to_the_end() {
    const JSON: u32 = 0x4E4F_534A;
    const BIN: u32 = 0x004E_4942;
    let dir = Dir::new();
    let check = |bytes: &[u8]| {
        let path = dir.path("walk.glb");
        std::fs::write(&path, bytes).unwrap();
        check_mesh(&path, MeshFormat::Glb, bytes.len() as u64)
    };
    let json = b"{\"asset\":{\"version\":\"2.0\"}} ";
    assert!(check(&glb_of(&[(JSON, json)])).is_ok());
    assert!(check(&glb_of(&[(JSON, json), (BIN, &[0; 16])])).is_ok(), "a binary chunk after it");
    assert!(check(&glb_of(&[(JSON, b"{}  ")])).is_ok());
    assert!(check(&glb_of(&[(JSON, b"")])).is_err(), "the empty glb: 20 bytes, no JSON");
    assert!(check(&glb_of(&[])).is_err(), "no chunk at all");
    assert!(check(&glb_of(&[(JSON, b"{\"asset\": ")])).is_err(), "JSON that stops");
    assert!(check(&glb_of(&[(JSON, b"not json at all!")])).is_err(), "text that is not JSON");
    assert!(check(&glb_of(&[(BIN, &[0; 16])])).is_err(), "the first chunk is not the JSON");
    assert!(check(&glb_of(&[(JSON, json), (BIN, &[0; 7])])).is_err(), "a chunk that is not a multiple of 4");
    // Bytes after the last chunk that the header counts: not a chunk.
    let mut leftover = glb_of(&[(JSON, json)]);
    leftover.extend_from_slice(&[1, 2, 3, 4]);
    let length = leftover.len() as u32;
    leftover[8..12].copy_from_slice(&length.to_le_bytes());
    assert!(check(&leftover).is_err(), "four bytes that are no chunk");
    // A chunk that says it goes past the end.
    let mut past = glb_of(&[(JSON, json), (BIN, &[0; 16])]);
    let at = 12 + 8 + json.len();
    past[at..at + 4].copy_from_slice(&64u32.to_le_bytes());
    assert!(check(&past).is_err(), "a chunk longer than the file");
    let many: Vec<(u32, &[u8])> = std::iter::once((JSON, &json[..])).chain(std::iter::repeat_n((BIN, &[0u8; 4][..]), GLB_CHUNKS_MAX)).collect();
    assert!(check(&glb_of(&many)).is_err(), "more chunks than a glb has");
}

/// A JSON chunk longer than its limit is not read.
#[test]
fn a_json_chunk_past_its_limit_is_refused_unread() {
    let dir = Dir::new();
    let path = dir.path("huge.glb");
    // A header that says the JSON chunk is 128 MiB, in a file that is only the header: the length does not fit.
    let mut glb = glb_bytes();
    glb[12..16].copy_from_slice(&(128u32 << 20).to_le_bytes());
    std::fs::write(&path, &glb).unwrap();
    assert!(check_mesh(&path, MeshFormat::Glb, glb.len() as u64).is_err());
}

/// What the engine says in an error goes to the log on one line.
#[test]
fn what_the_engine_says_is_one_line_of_no_controls() {
    assert_eq!(clip("a\nb\r\nc\x1b[31md\0e\tf", 100), "a b  c [31md e f");
    assert_eq!(clip("0123456789", 4), "0123");
    assert_eq!(clip("日本語のエラー", 3), "日本語");
}

/// A material and its library are names of files beside the obj: no path, nothing that climbs.
#[test]
fn an_obj_names_its_material_files_plainly() {
    let obj = |line: &str| check_obj(std::io::Cursor::new(format!("{line}\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").into_bytes()));
    for good in ["mtllib mesh.mtl", "usemtl material_0", "mtllib a.mtl b-2.mtl"] {
        assert!(obj(good).is_ok(), "{good}");
    }
    for bad in ["mtllib /etc/passwd", "mtllib ../x.mtl", "mtllib a/b.mtl", "mtllib ..", "mtllib", "usemtl", "usemtl a\\b", "mtllib http://x/a.mtl", "mtllib a;b", "usemtl $(id)"] {
        assert!(obj(bad).is_err(), "{bad}");
    }
}

/// A request that is not answered in time is `NoAnswer`, and the engine, which goes on inferring, is waited for:
/// `settle_after_timeout` is that call to `/unload`, which comes when the engine is free.
#[tokio::test]
async fn a_timeout_is_waited_out_until_the_engine_is_free() {
    let mock = MockTriposr::start().await;
    mock.set(TriposrBehavior { hold: true, ..TriposrBehavior::default() });
    let dir = Dir::new();
    let picture = dir.picture();
    let triposr = engine(&mock, None);
    let outcome = triposr.generate(&ask(&picture, MeshFormat::Glb), &dir.path("late"), 1 << 20, Duration::from_millis(300), |_| {}).await;
    assert!(matches!(&outcome, Err(GenerateError::NoAnswer(text)) if text.contains("in time")), "{outcome:?}");
    assert!(!dir.path("late").exists());
    assert_eq!((mock.in_flight(), mock.started()), (1, 1), "the engine goes on with it");
    assert!(tokio::time::timeout(Duration::from_millis(200), triposr.settle_after_timeout(QUICK)).await.is_err(), "the engine is not free yet");
    mock.release();
    triposr.settle_after_timeout(QUICK).await.unwrap();
    assert_eq!((mock.in_flight(), mock.finished()), (0, 1));
    // An engine that could not be waited for is told as a failure.
    assert!(Triposr::new(mock.client(), "http://127.0.0.1:9", None).settle_after_timeout(Duration::from_secs(1)).await.is_err());
}

/// A connection that dies before any response began is `NoAnswer` too (the engine may be inferring, and
/// is waited for); an engine that cannot be connected to at all reached nothing, so it is `Failed`.
#[tokio::test]
async fn a_connection_that_dies_before_the_response_is_no_answer() {
    use tokio::io::AsyncReadExt;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else { return };
            let mut buffer = [0u8; 4096];
            let _ = socket.read(&mut buffer).await;
            // Closed without a word.
            drop(socket);
        }
    });
    let dir = Dir::new();
    let picture = dir.picture();
    let client = reqwest::Client::new();
    let dead = Triposr::new(client.clone(), &url, None).generate(&ask(&picture, MeshFormat::Glb), &dir.path("none"), 1 << 20, QUICK, |_| {}).await;
    assert!(matches!(dead, Err(GenerateError::NoAnswer(_))), "{dead:?}");
    assert!(!dir.path("none").exists());
    let refused = Triposr::new(client, "http://127.0.0.1:9", None).generate(&ask(&picture, MeshFormat::Glb), &dir.path("none"), 1 << 20, QUICK, |_| {}).await;
    assert!(matches!(refused, Err(GenerateError::Failed(_))), "{refused:?}");
}

/// Once the engine's response has begun it is done with the inference: a body that stalls (out of time) or is cut,
/// an HTTP error, and a mesh that is not one are `Failed`, which the caller does not wait out (the engine's model is not
/// sent to RAM for a slow transfer).
#[tokio::test]
async fn a_failure_after_the_response_began_is_not_waited_out() {
    let mock = MockTriposr::start().await;
    let dir = Dir::new();
    let picture = dir.picture();
    for mesh in [MockMesh::StallMidway, MockMesh::CutMidway, MockMesh::BadRequest, MockMesh::Garbage] {
        mock.set(TriposrBehavior { mesh: mesh.clone(), ..TriposrBehavior::default() });
        let outcome = engine(&mock, None).generate(&ask(&picture, MeshFormat::Glb), &dir.path("late"), 1 << 20, Duration::from_millis(400), |_| {}).await;
        assert!(matches!(&outcome, Err(GenerateError::Failed(_))), "{mesh:?}: {outcome:?}");
        assert!(!dir.path("late").exists());
    }
    assert_eq!(mock.requests("/unload"), 0);
}
