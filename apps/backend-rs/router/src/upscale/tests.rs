//! The upscaler against programs made in the tests: a picture child and a model
//! that are shell scripts, started the way the router starts the real ones (as
//! converters, in a workspace). The model's script enlarges with the host's
//! ffmpeg, which is what makes its output a picture. What the real picture child
//! does is tested in `tests/image_helper.rs` and, through the router, by
//! `real_child_*` here when it has been built next to the test.

use super::*;
use crate::config::UpscaleConfig;
use ai_router_core::ai_service_client::mock::png_bytes;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::AtomicUsize;

/// What the fake picture child says.
#[derive(Clone, Copy)]
pub(crate) enum Child {
    /// `size` answers (width, height); `prepare` answers the same sides, with an alpha or not.
    Picture { width: u32, height: u32, alpha: bool },
    /// Every command ends with this code on stderr.
    Says(&'static str),
}

/// What the fake model does.
#[derive(Clone, Copy)]
pub(crate) enum Model {
    /// Enlarges by the factor it is asked for.
    Enlarges,
    /// Fails for want of memory at a tile larger than 64, then enlarges.
    NeedsSmallTiles,
    /// Fails in a way a smaller tile does not mend.
    Breaks,
    /// Makes a file that is not a picture.
    MakesJunk,
    /// Makes a picture 5 times the size.
    MakesTooMuch,
    /// Starts, and does not finish: for a job that is deleted. Leaves `started` and its pid.
    Hangs,
}

pub(crate) struct Fakes {
    pub dir: PathBuf,
    pub upscaler: Upscaler,
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn script(path: &Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

impl Fakes {
    pub fn new(child: Child, model: Model) -> Self {
        let dir = std::env::temp_dir().join(format!("ai-router-upscale-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        let (helper, binary) = (dir.join("ai_router_image"), dir.join("realesrgan-ncnn-vulkan"));
        script(&helper, &Self::helper_script(&dir, child));
        script(&binary, &Self::model_script(&dir, model));
        let upscaler = Upscaler::from_config(&UpscaleConfig { binary: Some(binary), helper: Some(helper), model_dir: Some(dir.join("models")), ..Default::default() });
        Fakes { dir, upscaler }
    }

    /// A run of the real picture child (`ai_router_image`), when it has been built
    /// beside the test programs, and the fake model.
    pub fn with_real_child(model: Model) -> Option<Self> {
        let real = Upscaler::default().helper;
        if !real.is_file() {
            eprintln!("skipped: {} is not built (`cargo test -p ai-router` builds it)", real.display());
            return None;
        }
        let mut fakes = Self::new(Child::Says("failed"), model);
        fakes.upscaler.helper = real;
        Some(fakes)
    }

    fn helper_script(dir: &Path, child: Child) -> String {
        let log = dir.join("helper.log");
        let mut text = format!("echo \"$1\" >> {}\ncmd=$1; shift\n", log.display());
        match child {
            Child::Says(code) => text.push_str(&format!("echo {code} >&2\nexit 1\n")),
            Child::Picture { width, height, alpha } => text.push_str(&format!(
                "case \"$cmd\" in\n\
                 size) echo '{{\"width\":{width},\"height\":{height}}}';;\n\
                 prepare) cat /proc/self/fd/$2 > input.png; {alpha_file}echo '{{\"width\":{width},\"height\":{height},\"alpha\":{alpha}}}';;\n\
                 merge) cp output.png final.png; echo '{{}}';;\n\
                 *) echo failed >&2; exit 1;;\n\
                 esac\n",
                alpha_file = if alpha { "cp input.png alpha.png; " } else { "" },
            )),
        }
        text
    }

    fn model_script(dir: &Path, model: Model) -> String {
        let (log, started, pid) = (dir.join("model.log"), dir.join("started"), dir.join("pid"));
        let enlarge = "ffmpeg -loglevel error -y -i input.png -vf \"scale=iw*$s:ih*$s\" output.png";
        let behavior = match model {
            Model::Enlarges => format!("echo 10.00%\n{enlarge}\necho 50.00%\necho 100.00%\n"),
            Model::NeedsSmallTiles => format!("if [ \"$t\" -gt 64 ]; then echo 'vkAllocateMemory failed' >&2; exit 3; fi\n{enlarge}\n"),
            Model::Breaks => "echo 'invalid gpu device' >&2\nexit 1\n".to_string(),
            Model::MakesJunk => "echo 'not a picture' > output.png\n".to_string(),
            Model::MakesTooMuch => "s=5\nffmpeg -loglevel error -y -i input.png -vf \"scale=iw*5:ih*5\" output.png\n".to_string(),
            Model::Hangs => format!("echo $$ > {}\ntouch {}\nsleep 60\n", pid.display(), started.display()),
        };
        format!(
            "echo \"$@\" >> {}\nwhile [ $# -gt 0 ]; do case \"$1\" in -s) s=$2;; -t) t=$2;; esac; shift; done\n{behavior}",
            log.display()
        )
    }

    /// The lines of a log the programs wrote: what they were run with, in order.
    pub fn log(&self, name: &str) -> Vec<String> {
        std::fs::read_to_string(self.dir.join(name)).map(|text| text.lines().map(str::to_string).collect()).unwrap_or_default()
    }

    pub fn started(&self) -> bool {
        self.dir.join("started").exists()
    }

    /// Whether the model that hung is still a process.
    pub fn model_alive(&self) -> bool {
        std::fs::read_to_string(self.dir.join("pid")).ok().and_then(|pid| pid.trim().parse::<u32>().ok()).is_some_and(|pid| Path::new(&format!("/proc/{pid}")).exists())
    }
}

impl Drop for Fakes {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(crate) fn picture(width: u32, height: u32) -> Vec<u8> {
    png_bytes(width, height)
}

/// The sides of a PNG, from its header.
pub(crate) fn sides_of(png: &[u8]) -> (u32, u32) {
    (u32::from_be_bytes(png[16..20].try_into().unwrap()), u32::from_be_bytes(png[20..24].try_into().unwrap()))
}

fn source(fakes: &Fakes, width: u32, height: u32) -> PathBuf {
    let path = fakes.dir.join("source.png");
    std::fs::write(&path, picture(width, height)).unwrap();
    path
}

fn spec(scale: u32) -> &'static ImageUpscaleModelSpec {
    crate::upscale_models::IMAGE_UPSCALE_MODELS.iter().find(|spec| spec.scale == scale).unwrap()
}

/// What `make` reported, in order.
#[derive(Default)]
struct Reports(parking_lot::Mutex<Vec<(f64, String)>>);

impl Reports {
    fn report(&self) -> impl Fn(f64, &str) + Send + Sync + '_ {
        |fraction, stage| self.0.lock().push((fraction, stage.to_string()))
    }
}

async fn make(fakes: &Fakes, width: u32, height: u32, scale: u32, max_bytes: u64, reports: &Reports) -> (Result<(), Failure>, PathBuf) {
    let dest = fakes.dir.join("dest.png");
    let result = fakes.upscaler.make(&source(fakes, width, height), spec(scale), &dest, max_bytes, &reports.report(), &CancellationToken::new()).await;
    (result, dest)
}

#[test]
fn it_is_offered_where_the_program_and_the_child_are_installed() {
    assert!(!Upscaler::default().offered(), "this host has no realesrgan at the setup's place");
    let fakes = Fakes::new(Child::Says("failed"), Model::Enlarges);
    assert!(fakes.upscaler.offered());
    std::fs::remove_file(fakes.dir.join("ai_router_image")).unwrap();
    assert!(!fakes.upscaler.offered(), "the child is needed too");
}

#[test]
fn the_models_are_found_beside_the_program_or_where_the_file_says() {
    let beside = Upscaler::from_config(&UpscaleConfig { binary: Some("/opt/r/realesrgan".into()), ..Default::default() });
    assert_eq!(beside.model_dir, Path::new("/opt/r/models"));
    let named = Upscaler::from_config(&UpscaleConfig { binary: Some("/opt/r/realesrgan".into()), model_dir: Some("/srv/models".into()), tile_sizes: Some(vec![32, 64, 64, 128]), max_megapixels: Some(8), ..Default::default() });
    assert_eq!(named.model_dir, Path::new("/srv/models"));
    assert_eq!(named.tile_sizes, [128, 64, 32], "largest first, once each");
    assert_eq!(named.max_pixels, 8_000_000);
    assert_eq!(Upscaler::default().tile_sizes, [128, 96, 64]);
    assert_eq!(Upscaler::default().binary, Path::new(DEFAULT_BINARY));
}

#[test]
fn the_row_that_stands_for_it_is_the_model_upscaler_of_the_group() {
    let row = row("gpu1");
    assert_eq!(ai_router_core::gpu_group::endpoint_key(&row), ai_router_core::arbiter::models::ModelKey::new("gpu1", "upscaler", ""), "the key a calling app's own upscale takes");
    assert!(ai_router_core::gpu_group::takes_gpu(&row.url), "the arbiter keeps its model on the group");
}

#[test]
fn progress_and_memory_failures_are_read_as_realesrgan_prints_them() {
    assert_eq!(parse_progress_percent("12.50%"), Some(12.5));
    assert_eq!(parse_progress_percent("  100.00% "), Some(100.0));
    assert_eq!(parse_progress_percent("[0 NVIDIA] queueC=0"), None);
    assert!(retry_with_smaller_tile("vkAllocateMemory failed -2"));
    assert!(retry_with_smaller_tile("out of memory"));
    assert!(!retry_with_smaller_tile("invalid gpu device"));
}

#[test]
fn the_sides_of_a_png_are_read_from_its_header_and_nothing_else_is_one() {
    let workspace = Workspace::new().unwrap();
    for (name, bytes) in [("a.png", picture(5, 3)), ("junk.png", b"not a picture, but long enough to be read".to_vec()), ("short.png", b"\x89PNG".to_vec())] {
        std::fs::write(workspace.path().join(name), bytes).unwrap();
    }
    assert_eq!(png_sides(&workspace, "a.png"), Some((5, 3)));
    assert_eq!(png_sides(&workspace, "junk.png"), None);
    assert_eq!(png_sides(&workspace, "short.png"), None);
    assert_eq!(png_sides(&workspace, "missing.png"), None);
}

#[tokio::test]
async fn a_picture_is_checked_before_a_job_waits() {
    let fakes = Fakes::new(Child::Picture { width: 640, height: 480, alpha: false }, Model::Enlarges);
    assert_eq!(fakes.upscaler.check(&source(&fakes, 8, 8)).await, Ok((640, 480)));
    let small = Upscaler::from_config(&UpscaleConfig { helper: Some(fakes.dir.join("ai_router_image")), max_megapixels: Some(1), ..Default::default() });
    assert_eq!(small.check(&source(&fakes, 8, 8)).await, Ok((640, 480)), "307,200 pixels is within a million");
    let huge = Fakes::new(Child::Picture { width: 2000, height: 1000, alpha: false }, Model::Enlarges);
    let small = Upscaler::from_config(&UpscaleConfig { helper: Some(huge.dir.join("ai_router_image")), max_megapixels: Some(1), ..Default::default() });
    assert_eq!(small.check(&source(&huge, 8, 8)).await, Err(ImageError::TooLarge), "two million pixels is not");
    for (said, expected) in [("unreadable", ImageError::Unreadable), ("too_large", ImageError::TooLarge), ("failed", ImageError::Failed), ("something else", ImageError::Failed)] {
        let fakes = Fakes::new(Child::Says(said), Model::Enlarges);
        assert_eq!(fakes.upscaler.check(&source(&fakes, 8, 8)).await, Err(expected), "{said}");
    }
    let missing = Upscaler::from_config(&UpscaleConfig { helper: Some("/nonexistent/ai_router_image".into()), ..Default::default() });
    assert_eq!(missing.check(&source(&fakes, 8, 8)).await, Err(ImageError::Failed));
    assert_eq!(missing.check(Path::new("/nonexistent/picture.png")).await, Err(ImageError::Failed));
}

#[tokio::test]
async fn a_picture_is_enlarged_and_what_is_said_of_it_goes_up() {
    let fakes = Fakes::new(Child::Picture { width: 8, height: 6, alpha: false }, Model::Enlarges);
    let reports = Reports::default();
    let (result, dest) = make(&fakes, 8, 6, 2, 1 << 20, &reports).await;
    assert_eq!(result, Ok(()));
    assert_eq!(sides_of(&std::fs::read(&dest).unwrap()), (16, 12), "twice the sides");
    // The model was asked for what the spec says, on the machine's GPU with the models of the file.
    let asked = fakes.log("model.log");
    assert_eq!(asked.len(), 1);
    let models = fakes.dir.join("models");
    assert_eq!(asked[0], format!("-v -i input.png -o output.png -s 2 -m {} -n {} -t 128", models.display(), spec(2).native_model_name));
    assert_eq!(fakes.log("helper.log"), ["prepare"], "no alpha, so no merge");
    let reports = reports.0.lock();
    let stages: Vec<&str> = reports.iter().map(|(_, stage)| stage.as_str()).collect();
    assert_eq!((stages.first(), stages.last()), (Some(&"reading"), Some(&"saving")));
    assert!(stages.contains(&"upscaling"));
    assert!(reports.windows(2).all(|pair| pair[0].0 <= pair[1].0), "never backwards: {reports:?}");
    assert!(reports.iter().all(|(fraction, _)| (0.0..1.0).contains(fraction)));
    assert!(reports.iter().any(|(fraction, _)| *fraction > 0.4 && *fraction < 0.9), "the model's percent is in it: {reports:?}");
}

#[tokio::test]
async fn an_alpha_is_put_back_by_the_child_before_the_picture_is_kept() {
    let fakes = Fakes::new(Child::Picture { width: 8, height: 6, alpha: true }, Model::Enlarges);
    let (result, dest) = make(&fakes, 8, 6, 4, 1 << 20, &Reports::default()).await;
    assert_eq!(result, Ok(()));
    assert_eq!(fakes.log("helper.log"), ["prepare", "merge"]);
    assert_eq!(sides_of(&std::fs::read(&dest).unwrap()), (32, 24));
}

#[tokio::test]
async fn a_smaller_tile_is_tried_while_the_model_fails_for_memory() {
    let fakes = Fakes::new(Child::Picture { width: 8, height: 6, alpha: false }, Model::NeedsSmallTiles);
    let reports = Reports::default();
    let (result, dest) = make(&fakes, 8, 6, 2, 1 << 20, &reports).await;
    assert_eq!(result, Ok(()));
    let tiles: Vec<String> = fakes.log("model.log").iter().map(|line| line.rsplit(' ').next().unwrap().to_string()).collect();
    assert_eq!(tiles, ["128", "96", "64"]);
    assert!(reports.0.lock().iter().any(|(_, stage)| stage == "retrying with smaller tiles"));
    assert!(dest.is_file());
}

#[tokio::test]
async fn a_failure_that_a_smaller_tile_does_not_mend_ends_the_job_at_once() {
    let fakes = Fakes::new(Child::Picture { width: 8, height: 6, alpha: false }, Model::Breaks);
    let (result, dest) = make(&fakes, 8, 6, 2, 1 << 20, &Reports::default()).await;
    assert_eq!(result, Err(Failure::Code("engine_failed")));
    assert_eq!(fakes.log("model.log").len(), 1, "one attempt");
    assert!(!dest.exists());
    // Every tile fails for memory: the last words are the failure.
    let all = Fakes::new(Child::Picture { width: 8, height: 6, alpha: false }, Model::NeedsSmallTiles);
    let few = Upscaler { tile_sizes: vec![128, 96], ..all.upscaler.clone() };
    let result = few.make(&source(&all, 8, 6), spec(2), &all.dir.join("dest.png"), 1 << 20, &Reports::default().report(), &CancellationToken::new()).await;
    assert_eq!((result, all.log("model.log").len()), (Err(Failure::Code("engine_failed")), 2));
}

#[tokio::test]
async fn what_the_picture_child_says_of_the_picture_is_what_the_job_fails_with() {
    for (said, code) in [("unreadable", "unreadable_image"), ("too_large", "image_too_large"), ("failed", "conversion_failed")] {
        let fakes = Fakes::new(Child::Says(said), Model::Enlarges);
        let (result, dest) = make(&fakes, 8, 6, 2, 1 << 20, &Reports::default()).await;
        assert_eq!(result, Err(Failure::Code(code)), "{said}");
        assert!(fakes.log("model.log").is_empty(), "the model is not run on what was not read");
        assert!(!dest.exists());
    }
}

#[tokio::test]
async fn what_the_model_makes_is_looked_at_before_it_is_kept() {
    for model in [Model::MakesJunk, Model::MakesTooMuch] {
        let fakes = Fakes::new(Child::Picture { width: 8, height: 6, alpha: false }, model);
        let (result, dest) = make(&fakes, 8, 6, 2, 1 << 20, &Reports::default()).await;
        assert_eq!(result, Err(Failure::Code("engine_failed")));
        assert!(!dest.exists(), "nothing is copied out");
    }
}

#[tokio::test]
async fn a_picture_that_does_not_fit_the_files_is_too_large_and_leaves_nothing() {
    let fakes = Fakes::new(Child::Picture { width: 8, height: 6, alpha: false }, Model::Enlarges);
    let (result, dest) = make(&fakes, 8, 6, 2, 10, &Reports::default()).await;
    assert_eq!(result, Err(Failure::Code("file_too_large")));
    assert!(!dest.exists());
}

#[tokio::test]
async fn a_cancel_kills_the_model_and_leaves_nothing() {
    let fakes = Fakes::new(Child::Picture { width: 8, height: 6, alpha: false }, Model::Hangs);
    let cancel = CancellationToken::new();
    let dest = fakes.dir.join("dest.png");
    let (reports, path) = (Reports::default(), source(&fakes, 8, 6));
    let report = reports.report();
    let run = fakes.upscaler.make(&path, spec(2), &dest, 1 << 20, &report, &cancel);
    let stop = async {
        for _ in 0..400 {
            if fakes.started() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(fakes.started(), "the model ran");
        assert!(fakes.model_alive());
        cancel.cancel();
    };
    let (result, ()) = tokio::join!(run, stop);
    assert_eq!(result, Err(Failure::Cancelled));
    for _ in 0..100 {
        if !fakes.model_alive() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(!fakes.model_alive(), "the model was killed with its group");
    assert!(!dest.exists());
}

#[tokio::test]
async fn a_cancel_before_the_model_stops_the_child_of_the_picture_too() {
    let fakes = Fakes::new(Child::Picture { width: 8, height: 6, alpha: false }, Model::Enlarges);
    let cancel = CancellationToken::new();
    cancel.cancel();
    let dest = fakes.dir.join("dest.png");
    let result = fakes.upscaler.make(&source(&fakes, 8, 6), spec(2), &dest, 1 << 20, &Reports::default().report(), &cancel).await;
    assert_eq!(result, Err(Failure::Cancelled));
    assert!(fakes.log("model.log").is_empty());
}

/// A picture with a real alpha, made by ffmpeg (the router has no decoder of its own).
fn alpha_picture(fakes: &Fakes) -> PathBuf {
    let path = fakes.dir.join("alpha-source.png");
    let made = std::process::Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "color=c=0x3366ff@0.5:s=20x10,format=rgba", "-frames:v", "1"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(made.success());
    path
}

/// The color type of a PNG: 6 is RGBA, 2 is RGB.
pub(crate) fn color_type_of(png: &[u8]) -> u8 {
    png[25]
}

#[tokio::test]
async fn the_real_picture_child_prepares_and_merges_what_the_model_enlarged() {
    let Some(fakes) = Fakes::with_real_child(Model::Enlarges) else { return };
    let dest = fakes.dir.join("dest.png");
    let reports = Reports::default();
    let result = fakes.upscaler.make(&alpha_picture(&fakes), spec(2), &dest, 1 << 24, &reports.report(), &CancellationToken::new()).await;
    assert_eq!(result, Ok(()), "{:?}", reports.0.lock());
    let made = std::fs::read(&dest).unwrap();
    assert_eq!((sides_of(&made), color_type_of(&made)), ((40, 20), 6), "twice the sides, with its alpha back");
    // The model was given the picture without alpha: its input is RGB.
    assert_eq!(fakes.upscaler.check(&alpha_picture(&fakes)).await, Ok((20, 10)));
    // What is not a picture is not one to the real child either.
    let junk = fakes.dir.join("junk.png");
    std::fs::write(&junk, b"MZ a program, not a picture").unwrap();
    assert_eq!(fakes.upscaler.check(&junk).await, Err(ImageError::Unreadable));
}

#[tokio::test]
async fn the_real_picture_child_keeps_a_picture_without_alpha_as_the_model_made_it() {
    let Some(fakes) = Fakes::with_real_child(Model::Enlarges) else { return };
    let dest = fakes.dir.join("dest.png");
    let result = fakes.upscaler.make(&source(&fakes, 8, 6), spec(4), &dest, 1 << 24, &Reports::default().report(), &CancellationToken::new()).await;
    assert_eq!(result, Ok(()));
    let made = std::fs::read(&dest).unwrap();
    assert_eq!((sides_of(&made), color_type_of(&made)), ((32, 24), 2));
    // Past the pixels the file lets in, the child refuses before anything is made.
    let small = Upscaler { max_pixels: 10, ..fakes.upscaler.clone() };
    assert_eq!(small.check(&source(&fakes, 8, 6)).await, Err(ImageError::TooLarge));
    let result = small.make(&source(&fakes, 8, 6), spec(2), &fakes.dir.join("never.png"), 1 << 24, &Reports::default().report(), &CancellationToken::new()).await;
    assert_eq!(result, Err(Failure::Code("image_too_large")));
}
