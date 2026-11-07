//! The file store: what it keeps, for whom, for how long, and what it refuses.

use super::*;
use crate::db::test_dir;
use ai_router_core::ai_service_client::mock::{png_bytes, wav_bytes};

struct Fixture {
    store: FileStore,
    dir: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fixture_with(config: FilesConfig) -> Fixture {
    let dir = test_dir();
    let store = FileStore::open(Db::open_in_memory(), dir.join("files"), config).unwrap();
    Fixture { store, dir }
}

fn fixture() -> Fixture {
    fixture_with(FilesConfig::default())
}

fn policy(bytes: u64, ttl: u64) -> Policy {
    Policy::parse(&format!(r#"{{"files_bytes": {bytes}, "files_ttl_seconds": {ttl}}}"#)).unwrap()
}

async fn spooled(store: &FileStore, policy: &Policy, bytes: &[u8]) -> std::result::Result<Spooled, FileError> {
    let mut spool = store.receive("t-test", policy).await?;
    // In two pieces: a file arrives in chunks.
    let (a, b) = bytes.split_at(bytes.len() / 2);
    spool.write(a).await?;
    spool.write(b).await?;
    spool.finish().await
}

async fn upload(f: &Fixture, owner: &str, policy: &Policy, name: &str, bytes: &[u8]) -> std::result::Result<FileRecord, FileError> {
    let spooled = spooled(&f.store, policy, bytes).await?;
    f.store.commit_upload(owner, policy, spooled, name).await
}

fn temp_files(f: &Fixture) -> usize {
    std::fs::read_dir(f.dir.join("files").join("tmp")).map(|entries| entries.count()).unwrap_or(0)
}

fn copies(f: &Fixture) -> usize {
    let mut count = 0;
    for shard in std::fs::read_dir(f.dir.join("files").join("blobs")).unwrap().flatten() {
        count += std::fs::read_dir(shard.path()).unwrap().count();
    }
    count
}

/// An upload is kept, found by its holder, and read back as it was sent; its
/// kind is what its bytes are, not what it was called.
#[tokio::test]
async fn an_upload_is_kept_for_its_holder_and_read_back() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    let sound = wav_bytes(4800);
    let record = upload(&f, "t1", &policy, "../../etc/talk.mp3", &sound).await.unwrap();
    assert_eq!((record.kind, record.mime.as_str(), record.name.as_str(), record.bytes), (Kind::Audio, "audio/wav", "talk.mp3", sound.len() as u64));
    assert!(record.id.starts_with("file_") && record.id.len() == 29);
    assert_eq!(record.sha256, hex::encode(Sha256::digest(&sound)));
    let found = f.store.get("t1", &record.id).await.unwrap();
    assert_eq!(found, record);
    assert_eq!(f.store.read(&found, 1 << 20).await.unwrap(), sound);
    assert!(matches!(f.store.read(&found, 10).await, Err(FileError::TooLarge)));
    assert_eq!(f.store.list("t1", 10).await.len(), 1);
    assert_eq!(temp_files(&f), 0, "the received file moved into the store");
    let shown = record.json();
    assert_eq!((shown["object"].as_str(), shown["purpose"].as_str(), shown["kind"].as_str()), (Some("file"), Some("input"), Some("audio")));
}

/// A file is read by the holder only: another token is told it is not there,
/// and cannot delete it, list it or find it by its content.
#[tokio::test]
async fn another_holder_cannot_read_list_or_delete_a_file() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    let png = png_bytes(8, 8);
    let mine = upload(&f, "t1", &policy, "a.png", &png).await.unwrap();
    assert!(f.store.get("t2", &mine.id).await.is_none());
    assert!(f.store.list("t2", 10).await.is_empty());
    assert!(!f.store.delete("t2", &mine.id).await);
    assert!(f.store.get("t1", &mine.id).await.is_some(), "still there after the other's attempt");
    // The same content from the other holder is its own file, with its own id.
    let theirs = upload(&f, "t2", &policy, "a.png", &png).await.unwrap();
    assert_ne!(theirs.id, mine.id);
    assert_eq!(copies(&f), 1, "one copy of the same content");
    assert!(f.store.delete("t1", &mine.id).await);
    assert_eq!(copies(&f), 1, "the other holder's file keeps the copy");
    assert_eq!(f.store.read(&theirs, 1 << 20).await.unwrap(), png);
    assert!(f.store.delete("t2", &theirs.id).await);
    assert_eq!(copies(&f), 0, "nobody holds it, so it is gone");
}

/// The same content from one holder is one file, whatever it is called; its
/// time is renewed.
#[tokio::test]
async fn the_same_content_from_one_holder_is_one_file() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    let png = png_bytes(16, 16);
    let first = upload(&f, "t1", &policy, "one.png", &png).await.unwrap();
    let again = upload(&f, "t1", &policy, "two.png", &png).await.unwrap();
    assert_eq!(again.id, first.id);
    assert_eq!(f.store.list("t1", 10).await.len(), 1);
    assert_eq!(f.store.room_left("t1", &policy).await.unwrap(), (1 << 20) - png.len() as u64, "counted once");
    assert_eq!(temp_files(&f), 0);
}

/// What is not a sound or a picture is refused (whatever it is called), and
/// leaves nothing behind.
#[tokio::test]
async fn bytes_that_are_not_media_are_refused() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    for bytes in [&b"#!/bin/sh\nrm -rf /\n"[..], b"MZ\x90\0\x03\0\0\0\0\0\0\0", b"<?xml version=\"1.0\"?><svg/>", b"\0\0\0\x20ftypheic\0\0\0\0\0\0\0\0"] {
        assert!(matches!(upload(&f, "t1", &policy, "photo.png", bytes).await, Err(FileError::Unsupported)));
    }
    assert!(f.store.list("t1", 10).await.is_empty());
    assert_eq!((temp_files(&f), copies(&f)), (0, 0));
}

/// A holder without room for files has none; one with some is held to it,
/// and a file is refused while it comes, not after.
#[tokio::test]
async fn the_holders_room_and_the_one_file_limit_are_kept() {
    let f = fixture_with(FilesConfig { total_mb: 10, max_file_mb: 1, memo_mb: 1, ..FilesConfig::default() });
    let png = png_bytes(16, 16);
    assert!(matches!(upload(&f, "t1", &policy(0, 3600), "a.png", &png).await, Err(FileError::NotAllowed)));

    let small = policy(png.len() as u64 + 100, 3600);
    upload(&f, "t1", &small, "a.png", &png).await.unwrap();
    let other = png_bytes(17, 16);
    assert!(matches!(upload(&f, "t1", &small, "b.png", &other).await, Err(FileError::Full)), "no room for a second");
    assert!(upload(&f, "t2", &small, "b.png", &other).await.is_ok(), "another holder has his own room");
    assert_eq!(temp_files(&f), 0, "what was refused is not kept");

    let mut spool = f.store.spool(u64::MAX).await.unwrap();
    spool.write(&vec![0u8; 1 << 20]).await.unwrap();
    assert!(matches!(spool.write(b"x").await, Err(FileError::TooLarge)), "a file past one file's limit");
    drop(spool);
    assert_eq!(temp_files(&f), 0, "a received file that is dropped is removed");
}

/// A file's time runs out: it is not found any more, and the sweep removes it
/// and its copy.
#[tokio::test]
async fn a_file_expires_and_is_swept() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    let kept = upload(&f, "t1", &policy, "keep.png", &png_bytes(8, 8)).await.unwrap();
    let old = upload(&f, "t1", &policy, "old.png", &png_bytes(9, 8)).await.unwrap();
    f.store.age(&old.id).await;
    assert!(f.store.get("t1", &old.id).await.is_none(), "an expired file is not found");
    assert_eq!(f.store.list("t1", 10).await.len(), 1);
    assert_eq!(f.store.room_left("t1", &policy).await.unwrap(), (1 << 20) - kept.bytes, "and takes no room");
    assert_eq!(copies(&f), 2);
    assert_eq!(f.store.sweep().await, 1);
    assert_eq!(copies(&f), 1);
    assert!(f.store.get("t1", &kept.id).await.is_some());
}

/// Past the whole store's limit, the holder's own oldest files go, and no one else's: a holder
/// that fills the store makes room in its own files and cannot put another holder's out before
/// they run out (RS-7); one that has none of its own to give up is told the store is full.
#[tokio::test]
async fn past_the_stores_limit_the_holders_own_oldest_go() {
    // The store holds about three of these.
    let config = FilesConfig { total_mb: 1, max_file_mb: 1, memo_mb: 1, ..FilesConfig::default() };
    let f = fixture_with(config);
    let policy = policy(10 << 20, 3600);
    let nap = || tokio::time::sleep(std::time::Duration::from_millis(5));
    let t1_old = upload(&f, "t1", &policy, "1.wav", &wav_bytes(150_000)).await.unwrap();
    nap().await;
    let t2_only = upload(&f, "t2", &policy, "2.wav", &wav_bytes(149_000)).await.unwrap();
    nap().await;
    let t1_new = upload(&f, "t1", &policy, "3.wav", &wav_bytes(150_500)).await.unwrap();
    nap().await;
    // t1 fills the store again: its own oldest goes, t2's older file stays.
    let t1_third = upload(&f, "t1", &policy, "4.wav", &wav_bytes(151_000)).await.unwrap();
    assert!(f.store.get("t1", &t1_old.id).await.is_none(), "the holder's own oldest was removed to make room");
    assert!(f.store.get("t2", &t2_only.id).await.is_some(), "another holder's file stays, though it is older than the holder's others");
    assert!(f.store.get("t1", &t1_new.id).await.is_some() && f.store.get("t1", &t1_third.id).await.is_some());
    assert!(f.store.held().await <= 1 << 20);
    // A holder with nothing of its own to give up has no room: the store says so, and removes nothing.
    nap().await;
    let refused = upload(&f, "t3", &policy, "5.wav", &wav_bytes(152_000)).await;
    assert!(matches!(refused, Err(FileError::Full)), "{refused:?}");
    assert!(f.store.get("t2", &t2_only.id).await.is_some() && f.store.get("t1", &t1_new.id).await.is_some());
}

/// What is being received is counted by token and in all (RS-8): one token cannot have more than
/// `uploads_per_token` files coming at once, all the callers together cannot have more than `spool_mb`
/// in the temporary directory, and a place is given back when the file is kept or dropped.
#[tokio::test]
async fn files_being_received_are_limited_by_token_and_in_all() {
    let config = FilesConfig { total_mb: 10, max_file_mb: 1, memo_mb: 1, uploads_per_token: 2, spool_mb: Some(1) };
    let f = fixture_with(config);
    let a = f.store.spool_for("t1", u64::MAX).await.unwrap();
    let b = f.store.spool_for("t1", u64::MAX).await.unwrap();
    assert!(matches!(f.store.spool_for("t1", u64::MAX).await, Err(FileError::Busy)), "a third for the same token");
    let mut other = f.store.spool_for("t2", u64::MAX).await.expect("another token is not held back by the first");
    // A file dropped gives its place back.
    drop(a);
    let c = f.store.spool_for("t1", u64::MAX).await.expect("the place came back");
    drop((b, c));
    // The room in all: two tokens each writing most of a megabyte cannot both.
    other.write(&vec![1u8; 600_000]).await.unwrap();
    let mut second = f.store.spool_for("t3", u64::MAX).await.unwrap();
    let refused = second.write(&vec![2u8; 600_000]).await;
    assert!(matches!(refused, Err(FileError::Busy)), "{refused:?}");
    drop(second);
    // What was written is given back with the file: the room is there again.
    drop(other);
    let mut third = f.store.spool_for("t3", u64::MAX).await.unwrap();
    third.write(&vec![3u8; 600_000]).await.unwrap();
    // A file received whole still counts until it is kept (here: dropped).
    let whole = third.finish().await.unwrap();
    let mut fourth = f.store.spool_for("t4", u64::MAX).await.unwrap();
    assert!(matches!(fourth.write(&vec![4u8; 600_000]).await, Err(FileError::Busy)));
    drop(whole);
    assert_eq!(std::fs::read_dir(f.store.tmp_dir()).map(|dir| dir.count()).unwrap_or(0), 1, "only the fourth's file is left");
}

/// A job's output is kept like an upload (its kind is the job's), with the
/// job's id, and goes with the job.
#[tokio::test]
async fn a_jobs_output_is_kept_and_goes_with_the_job() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    let path = f.store.temp_path().unwrap();
    std::fs::write(&path, "X:1\nT:t\nK:C\nCDEF|\n").unwrap();
    let record = f.store.adopt_output("t1", &policy, path.clone(), "score.abc", Kind::Text, "text/vnd.abc", Some("job_1")).await.unwrap();
    assert!(!path.exists(), "the file moved into the store");
    assert_eq!((record.origin, record.kind, record.job_id.as_deref()), (Origin::Output, Kind::Text, Some("job_1")));
    assert_eq!(record.json()["purpose"], "output");
    // A second output with the same bytes is another file on the same copy.
    let path = f.store.temp_path().unwrap();
    std::fs::write(&path, "X:1\nT:t\nK:C\nCDEF|\n").unwrap();
    let second = f.store.adopt_output("t1", &policy, path, "again.abc", Kind::Text, "text/vnd.abc", Some("job_1")).await.unwrap();
    assert_ne!(second.id, record.id);
    assert_eq!(copies(&f), 1);
    // A holder without room for files has no outputs either.
    let path = f.store.temp_path().unwrap();
    std::fs::write(&path, "x").unwrap();
    assert!(matches!(f.store.adopt_output("t9", &super::Policy::default(), path.clone(), "x", Kind::Text, "text/plain", Some("job_2")).await, Err(FileError::NotAllowed)));
    f.store.delete_job_outputs("t2", "job_1").await;
    assert!(f.store.get("t1", &record.id).await.is_some(), "another holder's job id removes nothing");
    f.store.delete_job_outputs("t1", "job_1").await;
    assert!(f.store.get("t1", &record.id).await.is_none() && f.store.get("t1", &second.id).await.is_none());
    assert_eq!(copies(&f), 0);
}

/// What was made from a file's content is remembered for the holder, for as
/// long as his files are, and not for a holder who keeps no files.
#[tokio::test]
async fn what_was_made_from_a_content_is_remembered_for_its_holder() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    let note = json!({"text": "こんにちは", "language": "ja"});
    assert!(f.store.memo_get("t1", "transcription", "abc:row").await.is_none());
    f.store.memo_put("t1", &policy, "transcription", "abc:row", &note).await;
    assert_eq!(f.store.memo_get("t1", "transcription", "abc:row").await, Some(note.clone()));
    assert!(f.store.memo_get("t2", "transcription", "abc:row").await.is_none(), "another holder's content is not one the first's note answers");
    assert!(f.store.memo_get("t1", "ocr", "abc:row").await.is_none(), "another kind of work");
    f.store.memo_put("t3", &super::Policy::default(), "transcription", "k", &note).await;
    assert!(f.store.memo_get("t3", "transcription", "k").await.is_none(), "no room for files, no notes");
    // A note too large to keep is not kept.
    f.store.memo_put("t1", &policy, "transcription", "huge", &json!({"text": "x".repeat(MEMO_MAX_BYTES)})).await;
    assert!(f.store.memo_get("t1", "transcription", "huge").await.is_none());
    // Its time runs out.
    let short = Policy::parse(r#"{"files_bytes": 1000, "files_ttl_seconds": 1}"#).unwrap();
    f.store.memo_put("t1", &short, "transcription", "short", &note).await;
    assert!(f.store.memo_get("t1", "transcription", "short").await.is_some());
    f.store.db.run(|db| db.with(|conn| Ok(conn.execute("UPDATE memos SET expires_at = 1", [])?))).await.unwrap();
    assert!(f.store.memo_get("t1", "transcription", "short").await.is_none());
    f.store.sweep().await;
    assert!(f.store.db.run(|db| db.with(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM memos", [], |row| row.get::<_, i64>(0))?))).await.unwrap() == 0);
}

/// Past the notes' limit the oldest are forgotten.
#[tokio::test]
async fn past_the_notes_limit_the_oldest_are_forgotten() {
    let f = fixture_with(FilesConfig { total_mb: 10, max_file_mb: 1, memo_mb: 1, ..FilesConfig::default() });
    let policy = policy(1 << 20, 3600);
    let big = |n: usize| json!({"text": "y".repeat(400 * 1024), "n": n});
    for n in 0..3 {
        f.store.memo_put("t1", &policy, "transcription", &format!("k{n}"), &big(n)).await;
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert!(f.store.memo_get("t1", "transcription", "k0").await.is_none(), "the oldest was forgotten");
    assert!(f.store.memo_get("t1", "transcription", "k1").await.is_some());
    assert!(f.store.memo_get("t1", "transcription", "k2").await.is_some());
}

/// A run that was killed leaves temporary files and copies no row holds: the
/// next start removes both, and keeps the copies that are held.
#[tokio::test]
async fn a_start_removes_what_a_killed_run_left() {
    let f = fixture();
    let policy = policy(1 << 20, 3600);
    let held = upload(&f, "t1", &policy, "a.png", &png_bytes(8, 8)).await.unwrap();
    std::fs::write(f.store.temp_path().unwrap(), "half a file").unwrap();
    let stray = f.dir.join("files").join("blobs").join("ab");
    std::fs::create_dir_all(&stray).unwrap();
    std::fs::write(stray.join("ab0000"), "nobody holds this").unwrap();
    assert_eq!((temp_files(&f), copies(&f)), (1, 2));
    let again = FileStore::open(f.store.db.clone(), f.dir.join("files"), FilesConfig::default()).unwrap();
    assert_eq!((temp_files(&f), copies(&f)), (0, 1));
    assert_eq!(again.read(&held, 1 << 20).await.unwrap(), png_bytes(8, 8));
}

#[test]
fn a_name_is_shown_without_its_path_or_control_characters() {
    assert_eq!(clean_name("../../etc/passwd"), "passwd");
    assert_eq!(clean_name("C:\\Users\\me\\talk.wav"), "talk.wav");
    assert_eq!(clean_name("a\nb\u{7}.png"), "ab.png");
    assert_eq!(clean_name(""), "file");
    assert_eq!(clean_name(".."), "file");
    assert_eq!(clean_name("/"), "file");
    assert_eq!(clean_name(&"あ".repeat(500)).chars().count(), NAME_MAX_CHARS);
}
