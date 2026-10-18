use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const BACKEND_PRIORITY: [&str; 5] = ["cuda", "hip", "openvino", "vulkan", "cpu"];

/// State files written within this window of the newest one are treated as
/// belonging to the same process run when picking the effective backend.
const STATE_RUN_WINDOW: Duration = Duration::from_secs(120);

pub const LAUNCHER_SELECTION_FILE: &str = "llama-server.selection.json";

/// Selection record written by llama-native-launcher so other processes can
/// report which bundle/backend the embedding server actually started with.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LauncherSelection {
    pub component: String,
    pub backend: String,
    pub bundle: String,
    pub executable_path: PathBuf,
    #[serde(default)]
    pub device: Option<String>,
    #[serde(default)]
    pub devices: Vec<String>,
    #[serde(default)]
    pub probe: Option<String>,
}

/// A state file is a backend name or a small JSON record; anything larger is
/// not one.
const STATE_FILE_LIMIT: u64 = 64 * 1024;

/// The text and mtime of `path` if it is, at the moment it is opened, a
/// regular file of at most [`STATE_FILE_LIMIT`] bytes. The state directories
/// belong to rag-ai, and the root backend reads them for its status page and
/// benchmarks: a symlink placed there showed a fragment of a file only root
/// can read on the page, and a FIFO held the reader. `O_NOFOLLOW` refuses the
/// one and `O_NONBLOCK` keeps the other from hanging the open; the type and
/// the size come from the open handle (security-review-2026-10-06.md SR-84).
fn read_state_file(path: &Path) -> Option<(String, SystemTime)> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > STATE_FILE_LIMIT {
        return None;
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(STATE_FILE_LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > STATE_FILE_LIMIT {
        return None;
    }
    let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    Some((String::from_utf8(bytes).ok()?, modified))
}

/// The state directory a runtime's `primary` variable names, else the one
/// every ggml build shares (`GGML_BACKEND_STATE_DIR`).
pub fn state_dir_from_env(primary: &str) -> Option<PathBuf> {
    use crate::env::env_optional_string;
    env_optional_string(primary)
        .or_else(|| env_optional_string("GGML_BACKEND_STATE_DIR"))
        .map(PathBuf::from)
}

pub fn selected_backend_label_from_env(primary: &str) -> Option<String> {
    let state_dir = state_dir_from_env(primary)?;
    selected_backend_label_from_state_dir(&state_dir)
}

/// A single ggml run loads every backend it can (CPU is always loaded next to
/// CUDA/Vulkan/...), so several `.selected` files usually share one run. The
/// effective compute backend is the highest-priority one among the files of
/// the most recent run, not the file with the newest mtime.
pub fn selected_backend_label_from_state_dir(state_dir: &Path) -> Option<String> {
    let mut entries: Vec<(SystemTime, usize, String)> = Vec::new();
    for (priority, backend) in BACKEND_PRIORITY.iter().enumerate() {
        let state_file = state_dir.join(format!("{backend}.selected"));
        let Some((raw, modified)) = read_state_file(&state_file) else {
            continue;
        };
        let raw = raw.trim();
        if raw.is_empty() {
            continue;
        }

        let label = backend_label_from_path(Path::new(raw)).unwrap_or_else(|| backend.to_string());
        entries.push((modified, priority, label));
    }

    let newest = entries.iter().map(|(modified, ..)| *modified).max()?;
    entries.retain(|(modified, ..)| {
        newest
            .duration_since(*modified)
            .map(|age| age <= STATE_RUN_WINDOW)
            .unwrap_or(true)
    });
    entries.sort_by_key(|(_, priority, _)| *priority);
    entries.into_iter().next().map(|(_, _, label)| label)
}

pub fn write_launcher_selection(
    state_dir: &Path,
    selection: &LauncherSelection,
) -> Result<(), String> {
    fs::create_dir_all(state_dir)
        .map_err(|error| format!("failed to create {}: {error}", state_dir.display()))?;
    let path = state_dir.join(LAUNCHER_SELECTION_FILE);
    let payload = serde_json::to_string_pretty(selection)
        .map_err(|error| format!("failed to serialize launcher selection: {error}"))?;
    fs::write(&path, payload)
        .map_err(|error| format!("failed to write {}: {error}", path.display()))
}

pub fn launcher_selection_from_state_dir(state_dir: &Path) -> Option<LauncherSelection> {
    let (raw, _) = read_state_file(&state_dir.join(LAUNCHER_SELECTION_FILE))?;
    serde_json::from_str(&raw).ok()
}

pub fn launcher_selection_from_env(primary: &str) -> Option<LauncherSelection> {
    let state_dir = state_dir_from_env(primary)?;
    launcher_selection_from_state_dir(&state_dir)
}

fn found_device_count(lowered: &str, backend_name: &str) -> Option<usize> {
    let needle = format!(" {backend_name} device");
    for (position, _) in lowered.match_indices(&needle) {
        let head = &lowered[..position];
        let Some(found_position) = head.rfind("found ") else {
            continue;
        };
        let count_text = head[found_position + "found ".len()..].trim();
        if let Ok(count) = count_text.parse::<usize>() {
            return Some(count);
        }
    }
    None
}

/// Detect which compute backend a ggml-based process actually initialized by
/// scanning its stdout/stderr. ggml prints lines like
/// `ggml_cuda_init: found 1 CUDA devices`, `ggml_vulkan: Found 1 Vulkan devices`,
/// and `--list-devices` prints `CUDA0: ...` / `Vulkan0: ...` / `OPENVINO0: ...`.
/// Returns None when no backend marker is present.
pub fn backend_label_from_process_output(output: &str) -> Option<String> {
    let lowered = output.to_ascii_lowercase();

    if found_device_count(&lowered, "rocm").is_some_and(|count| count > 0)
        || lowered.contains("rocm0:")
        || lowered.contains("hip0:")
    {
        return Some("hip".to_string());
    }
    if found_device_count(&lowered, "cuda").is_some_and(|count| count > 0)
        || lowered.contains("cuda0:")
    {
        return Some("cuda".to_string());
    }
    if lowered.contains("openvino0:") || lowered.contains("ggml_openvino") {
        return Some("openvino".to_string());
    }
    if found_device_count(&lowered, "vulkan").is_some_and(|count| count > 0)
        || lowered.contains("vulkan0:")
    {
        return Some("vulkan".to_string());
    }
    if lowered.contains("loaded cpu backend") || lowered.contains("libggml-cpu") {
        return Some("cpu".to_string());
    }

    None
}

pub fn backend_label_from_path(path: &Path) -> Option<String> {
    let filename = path.file_name()?.to_string_lossy().to_ascii_lowercase();

    if filename.contains("cuda-legacy") {
        return Some("cuda-legacy".to_string());
    }
    if filename.contains("cuda") {
        return Some("cuda-modern".to_string());
    }
    if filename.contains("hip") {
        return Some("hip".to_string());
    }
    if filename.contains("vulkan") {
        return Some("vulkan".to_string());
    }
    if filename.contains("cpu") {
        return Some("cpu".to_string());
    }

    let trimmed = filename
        .trim_start_matches("libggml-")
        .trim_start_matches("ggml-")
        .trim_end_matches(".so")
        .trim_end_matches(".dll")
        .to_string();

    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_state_dir() -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before unix epoch")
            .as_nanos();
        let temp_dir = std::env::temp_dir().join(format!("rag-backend-runtime-{unique}"));
        fs::create_dir_all(&temp_dir).expect("create temp dir");
        temp_dir
    }

    #[test]
    fn selected_backend_label_recognizes_openvino_backend() {
        let temp_dir = temp_state_dir();
        fs::write(
            temp_dir.join("openvino.selected"),
            "/opt/rag-system/native-stack/prebuilt-binaries/llama.cpp/b10087/openvino/libggml-openvino.so",
        )
            .expect("write openvino backend state");

        assert_eq!(
            selected_backend_label_from_state_dir(&temp_dir),
            Some("openvino".to_string())
        );

        let _ = fs::remove_dir_all(temp_dir);
    }

    #[test]
    fn selected_backend_label_prefers_priority_within_same_run() {
        let temp_dir = temp_state_dir();
        // ggml loads the CPU backend alongside Vulkan in the same run; the
        // effective compute backend is Vulkan even when cpu.selected is newer.
        fs::write(
            temp_dir.join("vulkan.selected"),
            "/opt/rag-system/native-stack/prebuilt-binaries/whisper.cpp-rocm/v1.8.4/vulkan/libggml-vulkan.so",
        )
        .expect("write vulkan backend state");
        fs::write(
            temp_dir.join("cpu.selected"),
            "/opt/rag-system/native-stack/prebuilt-binaries/whisper.cpp/v1.9.1/cpu/libggml-cpu.so",
        )
        .expect("write cpu backend state");

        assert_eq!(
            selected_backend_label_from_state_dir(&temp_dir),
            Some("vulkan".to_string())
        );

        let _ = fs::remove_dir_all(temp_dir);
    }

    /// SR-84: what rag-ai puts in its state directory is read only as a
    /// regular file of its own. A symlink to a file only root can read shows
    /// nothing of it, a FIFO does not hold the reader, and the launcher's
    /// record behind a symlink is not read either.
    #[test]
    fn a_state_file_is_read_only_as_a_regular_file() {
        let temp_dir = temp_state_dir();
        let secret = temp_dir.join("root-only");
        fs::write(&secret, "/root/secret-name-libggml-cuda.so").unwrap();
        std::os::unix::fs::symlink(&secret, temp_dir.join("cuda.selected")).unwrap();
        let fifo = temp_dir.join("vulkan.selected");
        let fifo_path = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
        // SAFETY: a valid C string and a mode.
        assert_eq!(unsafe { libc::mkfifo(fifo_path.as_ptr(), 0o600) }, 0);
        fs::write(temp_dir.join(LAUNCHER_SELECTION_FILE.to_string() + ".real"), "{}").unwrap();
        std::os::unix::fs::symlink(
            temp_dir.join(LAUNCHER_SELECTION_FILE.to_string() + ".real"),
            temp_dir.join(LAUNCHER_SELECTION_FILE),
        )
        .unwrap();

        let started = std::time::Instant::now();
        assert_eq!(selected_backend_label_from_state_dir(&temp_dir), None);
        assert!(started.elapsed() < Duration::from_secs(5), "the FIFO held the reader");
        assert!(launcher_selection_from_state_dir(&temp_dir).is_none());

        // A regular file next to them is read, and one past the limit is not.
        fs::write(temp_dir.join("cpu.selected"), "/opt/x/libggml-cpu.so").unwrap();
        assert_eq!(selected_backend_label_from_state_dir(&temp_dir), Some("cpu".to_string()));
        fs::write(temp_dir.join("cpu.selected"), vec![b'a'; STATE_FILE_LIMIT as usize + 1]).unwrap();
        assert_eq!(selected_backend_label_from_state_dir(&temp_dir), None);

        let _ = fs::remove_dir_all(temp_dir);
    }

    #[test]
    fn selected_backend_label_ignores_stale_runs() {
        let temp_dir = temp_state_dir();
        let vulkan_file = temp_dir.join("vulkan.selected");
        fs::write(
            &vulkan_file,
            "/opt/rag-system/native-stack/prebuilt-binaries/whisper.cpp-rocm/v1.8.4/vulkan/libggml-vulkan.so",
        )
        .expect("write vulkan backend state");
        // Age the vulkan state file beyond the same-run window.
        fs::File::options()
            .write(true)
            .open(&vulkan_file)
            .expect("open vulkan state file")
            .set_modified(SystemTime::now() - Duration::from_secs(3600))
            .expect("age vulkan state file");
        fs::write(
            temp_dir.join("cpu.selected"),
            "/opt/rag-system/native-stack/prebuilt-binaries/whisper.cpp/v1.9.1/cpu/libggml-cpu.so",
        )
        .expect("write cpu backend state");

        assert_eq!(
            selected_backend_label_from_state_dir(&temp_dir),
            Some("cpu".to_string())
        );

        let _ = fs::remove_dir_all(temp_dir);
    }

    #[test]
    fn backend_label_detected_from_cuda_process_output() {
        let output = "whisper_init_with_params_no_state: use gpu = 1\nggml_cuda_init: found 1 CUDA devices:\n  Device 0: NVIDIA GeForce RTX 2060, compute capability 7.5";
        assert_eq!(
            backend_label_from_process_output(output),
            Some("cuda".to_string())
        );
    }

    #[test]
    fn backend_label_detected_from_vulkan_process_output() {
        let output = "ggml_vulkan: Found 1 Vulkan devices:\nggml_vulkan: 0 = NVIDIA GeForce RTX 2060 (NVIDIA) | uma: 0";
        assert_eq!(
            backend_label_from_process_output(output),
            Some("vulkan".to_string())
        );
    }

    #[test]
    fn backend_label_ignores_zero_vulkan_devices() {
        let output = "ggml_vulkan: Found 0 Vulkan devices\nload_backend: loaded CPU backend from libggml-cpu-haswell.so";
        assert_eq!(
            backend_label_from_process_output(output),
            Some("cpu".to_string())
        );
    }

    #[test]
    fn backend_label_detected_from_list_devices_output() {
        let output =
            "Available devices:\n  OPENVINO0: OpenVINO Runtime (32012 MiB, 32012 MiB free)";
        assert_eq!(
            backend_label_from_process_output(output),
            Some("openvino".to_string())
        );
    }

    #[test]
    fn launcher_selection_round_trip() {
        let temp_dir = temp_state_dir();
        let selection = LauncherSelection {
            component: "llama.cpp".to_string(),
            backend: "cuda".to_string(),
            bundle: "llama.cpp/b10087/cuda13.2".to_string(),
            executable_path: PathBuf::from("/opt/llama-server"),
            device: Some("cuda".to_string()),
            devices: vec!["CUDA0: NVIDIA GeForce RTX 2060".to_string()],
            probe: Some("ok".to_string()),
        };
        write_launcher_selection(&temp_dir, &selection).expect("write launcher selection");
        let loaded = launcher_selection_from_state_dir(&temp_dir).expect("read launcher selection");
        assert_eq!(loaded.backend, "cuda");
        assert_eq!(loaded.device.as_deref(), Some("cuda"));

        let _ = fs::remove_dir_all(temp_dir);
    }
}
