use crate::backend_runtime;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

const PREBUILT_ROOT_ENV: &str = "AI_ROUTER_NATIVE_BINARY_ROOT";
const STACK_ROOT_ENV: &str = "AI_ROUTER_NATIVE_STACK_ROOT";
const SOURCE_ROOT_ENV: &str = "AI_ROUTER_NATIVE_SOURCE_ROOT";
const NATIVE_BACKEND_ENV: &str = "AI_ROUTER_NATIVE_BACKEND";
const WHISPER_BIN_ENV: &str = "WHISPER_CPP_BIN";
const WHISPER_BACKEND_ENV: &str = "WHISPER_CPP_BACKEND";
const LLAMA_BIN_ENV: &str = "LLAMA_CPP_BIN";
const LLAMA_BACKEND_ENV: &str = "LLAMA_CPP_BACKEND";

const WHISPER_CUDA_DIR: &str = "whisper.cpp/cuda13.2";
const WHISPER_ROCM_GFX110X_DIR: &str = "whisper.cpp-rocm/v1.8.4/rocm-gfx110X";
const WHISPER_ROCM_GFX1150_DIR: &str = "whisper.cpp-rocm/v1.8.4/rocm-gfx1150";
const WHISPER_ROCM_GFX1151_DIR: &str = "whisper.cpp-rocm/v1.8.4/rocm-gfx1151";
const WHISPER_ROCM_GFX120X_DIR: &str = "whisper.cpp-rocm/v1.8.4/rocm-gfx120X";
const WHISPER_VULKAN_DIR: &str = "whisper.cpp-rocm/v1.8.4/vulkan";

// aarch64 では CPU / Vulkan のみ arm64 バンドルを持つ。CUDA/ROCm/OpenVINO の
// ディレクトリは x86_64 バイナリのままだが、実行時プローブが spawn 失敗で
// 弾くため候補に残っていても安全に CPU へフォールバックする。
#[cfg(target_arch = "aarch64")]
const WHISPER_CPU_DIR: &str = "whisper.cpp/v1.9.1/cpu-arm64";
#[cfg(not(target_arch = "aarch64"))]
const WHISPER_CPU_DIR: &str = "whisper.cpp/v1.9.1/cpu";

const LLAMA_CUDA_DIR: &str = "llama.cpp/b10087/cuda13.2";
const LLAMA_OPENVINO_DIR: &str = "llama.cpp/b10087/openvino";
#[cfg(target_arch = "aarch64")]
const LLAMA_VULKAN_DIR: &str = "llama.cpp/b10087/vulkan-arm64";
#[cfg(not(target_arch = "aarch64"))]
const LLAMA_VULKAN_DIR: &str = "llama.cpp/b10087/vulkan";
#[cfg(target_arch = "aarch64")]
const LLAMA_CPU_DIR: &str = "llama.cpp/b10087/cpu-arm64";
#[cfg(not(target_arch = "aarch64"))]
const LLAMA_CPU_DIR: &str = "llama.cpp/b10087/cpu";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NativeBinaryKind {
    WhisperCli,
    LlamaServer,
}

#[derive(Debug, Clone, Serialize)]
pub struct NativeBinarySelection {
    pub component: String,
    pub backend: String,
    pub bundle: String,
    pub executable_path: PathBuf,
    pub source: String,
}

impl NativeBinarySelection {
    pub fn display_label(&self) -> String {
        let binary_name = self
            .executable_path
            .file_name()
            .map(|value| value.to_string_lossy().to_string())
            .unwrap_or_else(|| self.executable_path.display().to_string());
        if self.bundle.trim().is_empty() {
            binary_name
        } else {
            format!("{}/{}", self.bundle, binary_name)
        }
    }
}

use crate::env::{env_optional_string, env_path};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

pub fn native_stack_root() -> PathBuf {
    env_path(STACK_ROOT_ENV).unwrap_or_else(|| workspace_root().join("native-stack"))
}

pub fn native_source_root() -> PathBuf {
    env_path(SOURCE_ROOT_ENV).unwrap_or_else(|| native_stack_root().join("native"))
}

pub fn default_binary_root() -> PathBuf {
    env_path(PREBUILT_ROOT_ENV).unwrap_or_else(|| native_stack_root().join("prebuilt-binaries"))
}

pub fn whisper_model_path() -> PathBuf {
    native_source_root().join("whisper.cpp/models/ggml-large-v3-turbo.bin")
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// A command for a probe (`--help`, `--list-devices`, `vulkaninfo`,
/// `ldconfig`): started with an emptied environment, as every other child of
/// the backend and the workers is (`common::process::clear_environment`). The
/// probes read no input of anyone's, so nothing here crosses a boundary by
/// itself; but in the index worker and the Whisper service the environment
/// holds the internal token and the Qdrant key, and a probe
/// reaches the native bundle, the GPU driver and what it reads
/// (security-review-2026-10-10.md SD-44).
fn probe_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    crate::process::clear_environment(&mut command);
    command
}

fn command_succeeds(program: &str, args: &[&str]) -> bool {
    probe_command(program)
        .args(args)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

fn ldconfig_has_library(library_name: &str) -> bool {
    let Ok(output) = probe_command("ldconfig").arg("-p").output() else {
        return false;
    };
    if !output.status.success() {
        return false;
    }

    String::from_utf8_lossy(&output.stdout)
        .to_ascii_lowercase()
        .contains(&library_name.to_ascii_lowercase())
}

fn ldconfig_has_any_library(library_names: &[&str]) -> bool {
    library_names
        .iter()
        .any(|library_name| ldconfig_has_library(library_name))
}

// The GPUs come from the setup's inventory (common::gpu_inventory); what is
// probed here is the bundles themselves and the Vulkan loader.
fn gpus() -> &'static crate::gpu_inventory::GpuInventory {
    crate::gpu_inventory::get()
}

/// Minimum GPU compute capability a CUDA toolkit generation can still emit
/// kernels for. CUDA 13 dropped Maxwell/Pascal/Volta (< 7.5): those bundles
/// enumerate devices fine but abort with "no kernel image is available" on the
/// first kernel launch, so `--list-devices` alone cannot reject them.
fn cuda_bundle_min_compute_cap(path: &str) -> Option<(u32, u32)> {
    let lowered = path.to_ascii_lowercase();
    if lowered.contains("cuda13") {
        Some((7, 5))
    } else if lowered.contains("cuda12") {
        Some((5, 0))
    } else {
        None
    }
}

/// Rejects a CUDA bundle whose toolkit no longer supports any GPU on this
/// machine. Returns `None` (no rejection) when the requirement is met or when
/// the inventory lists no NVIDIA GPU (the probe then decides).
fn cuda_compute_cap_rejection(selection: &NativeBinarySelection) -> Option<String> {
    if selection.backend != "cuda" {
        return None;
    }
    let required = cuda_bundle_min_compute_cap(&selection.executable_path.to_string_lossy())?;
    let available = gpus().best_compute_capability()?;
    if available < required {
        Some(format!(
            "bundle needs GPU compute capability >= {}.{} but the best available is \
             {}.{}; device enumeration would succeed but kernels cannot run",
            required.0, required.1, available.0, available.1
        ))
    } else {
        None
    }
}

fn vulkan_available() -> bool {
    command_succeeds("vulkaninfo", &["--summary"])
        || (ldconfig_has_library("libvulkan.so.1")
            && ldconfig_has_any_library(&[
                "libvulkan_lvp.so",
                "libvulkan_intel.so",
                "libvulkan_intel_hasvk.so",
                "libvulkan_radeon.so",
                "libvulkan_nouveau.so",
                "libvulkan_virtio.so",
                "libvulkan_gfxstream.so",
                "libvulkan_asahi.so",
            ]))
}

/// The whisper ROCm bundle built for an AMD GPU's gfx target.
fn rocm_dir_for_gfx(gfx: &str) -> Option<&'static str> {
    let gfx = gfx.to_ascii_lowercase();
    if gfx.starts_with("gfx120") {
        Some(WHISPER_ROCM_GFX120X_DIR)
    } else if gfx == "gfx1151" {
        Some(WHISPER_ROCM_GFX1151_DIR)
    } else if gfx == "gfx1150" {
        Some(WHISPER_ROCM_GFX1150_DIR)
    } else if gfx.starts_with("gfx110") {
        Some(WHISPER_ROCM_GFX110X_DIR)
    } else {
        None
    }
}

/// The ROCm bundle for the first AMD GPU that has one.
fn rocm_arch_hint() -> Option<&'static str> {
    gpus().amd_gfx().find_map(rocm_dir_for_gfx)
}

fn normalize_backend(raw: &str) -> Option<String> {
    let value = raw.trim().to_ascii_lowercase();
    if value.is_empty() || value == "auto" {
        return None;
    }

    let normalized = match value.as_str() {
        "cuda" | "cuda12" | "cuda13" | "cuda13.2" => "cuda",
        "hip" | "rocm" => "hip",
        "vulkan" => "vulkan",
        "cpu" => "cpu",
        "openvino" => "openvino",
        other if other.starts_with("rocm-gfx") => "hip",
        _ => return Some(value),
    };
    Some(normalized.to_string())
}

fn backend_from_path(path: &Path) -> String {
    let lowered = path.to_string_lossy().to_ascii_lowercase();
    if lowered.contains("cuda") {
        "cuda".to_string()
    } else if lowered.contains("openvino") {
        "openvino".to_string()
    } else if lowered.contains("vulkan") {
        "vulkan".to_string()
    } else if lowered.contains("hip") || lowered.contains("rocm") {
        "hip".to_string()
    } else if lowered.contains("cpu") {
        "cpu".to_string()
    } else {
        "unknown".to_string()
    }
}

fn bundle_label(root: &Path, executable_path: &Path) -> String {
    if let Ok(relative) = executable_path.strip_prefix(root) {
        if let Some(parent) = relative.parent() {
            return parent.display().to_string();
        }
    }

    executable_path
        .parent()
        .map(|parent| parent.display().to_string())
        .unwrap_or_else(|| executable_path.display().to_string())
}

fn selection_from_executable(
    kind: NativeBinaryKind,
    root: &Path,
    executable_path: PathBuf,
    source: String,
) -> NativeBinarySelection {
    NativeBinarySelection {
        component: kind.component_name().to_string(),
        backend: backend_from_path(&executable_path),
        bundle: bundle_label(root, &executable_path),
        executable_path,
        source,
    }
}

fn candidate_exists(root: &Path, relative_dir: &str, binary_name: &str) -> Option<PathBuf> {
    let direct = root.join(relative_dir).join(binary_name);
    if is_executable_file(&direct) {
        return Some(direct);
    }

    let nested_bin = root.join(relative_dir).join("bin").join(binary_name);
    if is_executable_file(&nested_bin) {
        return Some(nested_bin);
    }

    None
}

impl NativeBinaryKind {
    fn component_name(self) -> &'static str {
        match self {
            NativeBinaryKind::WhisperCli => "whisper.cpp",
            NativeBinaryKind::LlamaServer => "llama.cpp",
        }
    }

    fn binary_name(self) -> &'static str {
        match self {
            NativeBinaryKind::WhisperCli => "whisper-cli",
            NativeBinaryKind::LlamaServer => "llama-server",
        }
    }

    fn default_search_roots(self) -> Vec<PathBuf> {
        let mut roots = Vec::new();

        if let Some(root) = env_path(match self {
            NativeBinaryKind::WhisperCli => WHISPER_BIN_ENV,
            NativeBinaryKind::LlamaServer => LLAMA_BIN_ENV,
        }) {
            roots.push(root);
        }

        let generic_root = default_binary_root();
        if !roots.iter().any(|existing| existing == &generic_root) {
            roots.push(generic_root);
        }

        roots
    }

    fn explicit_backend(self) -> Option<String> {
        let primary = match self {
            NativeBinaryKind::WhisperCli => WHISPER_BACKEND_ENV,
            NativeBinaryKind::LlamaServer => LLAMA_BACKEND_ENV,
        };
        env_optional_string(primary)
            .and_then(|value| normalize_backend(&value))
            .or_else(|| env_optional_string(NATIVE_BACKEND_ENV).and_then(|value| normalize_backend(&value)))
    }

    fn candidate_dirs(self, explicit_backend: Option<&str>, force_cpu: bool) -> Vec<&'static str> {
        let mut dirs: Vec<&'static str> = Vec::new();
        let mut push = |candidate: &'static str| {
            if !dirs.contains(&candidate) {
                dirs.push(candidate);
            }
        };

        if force_cpu {
            match self {
                NativeBinaryKind::WhisperCli => push(WHISPER_CPU_DIR),
                NativeBinaryKind::LlamaServer => push(LLAMA_CPU_DIR),
            }
        }

        if let Some(backend) = explicit_backend {
            self.push_backend_candidates(backend, &mut push);
        } else {
            self.push_auto_candidates(&mut push);
        }

        match self {
            NativeBinaryKind::WhisperCli => {
                push(WHISPER_VULKAN_DIR);
                push(WHISPER_CPU_DIR);
            }
            NativeBinaryKind::LlamaServer => {
                push(LLAMA_VULKAN_DIR);
                push(LLAMA_CPU_DIR);
            }
        }

        dirs
    }

    fn push_backend_candidates(self, backend: &str, push: &mut impl FnMut(&'static str)) {
        match self {
            NativeBinaryKind::WhisperCli => match backend {
                "cuda" => push(WHISPER_CUDA_DIR),
                "hip" => {
                    if let Some(arch) = rocm_arch_hint() {
                        push(arch);
                    } else {
                        push(WHISPER_ROCM_GFX110X_DIR);
                        push(WHISPER_ROCM_GFX1150_DIR);
                        push(WHISPER_ROCM_GFX1151_DIR);
                        push(WHISPER_ROCM_GFX120X_DIR);
                    }
                }
                "vulkan" => push(WHISPER_VULKAN_DIR),
                "cpu" => push(WHISPER_CPU_DIR),
                _ => {}
            },
            NativeBinaryKind::LlamaServer => match backend {
                "cuda" => push(LLAMA_CUDA_DIR),
                "vulkan" => push(LLAMA_VULKAN_DIR),
                "openvino" => push(LLAMA_OPENVINO_DIR),
                "cpu" => push(LLAMA_CPU_DIR),
                "hip" => {
                    push(LLAMA_VULKAN_DIR);
                    push(LLAMA_CPU_DIR);
                }
                _ => {}
            },
        }
    }

    // Candidates follow the CUDA/HIP/OpenVINO -> Vulkan -> CPU fallback order.
    // Every backend that might work is pushed; runtime probing (see
    // probe_selection) rejects the ones this machine cannot actually run, so
    // the cheap hardware checks here only prune obviously absent stacks. The
    // Vulkan and CPU directories are always appended by candidate_dirs.
    fn push_auto_candidates(self, push: &mut impl FnMut(&'static str)) {
        match self {
            NativeBinaryKind::WhisperCli => {
                if gpus().has_nvidia() {
                    push(WHISPER_CUDA_DIR);
                }
                if let Some(arch) = rocm_arch_hint() {
                    push(arch);
                }
            }
            NativeBinaryKind::LlamaServer => {
                if gpus().has_nvidia() {
                    push(LLAMA_CUDA_DIR);
                }
                if gpus().has_intel_accelerator() {
                    push(LLAMA_OPENVINO_DIR);
                }
            }
        }
    }
}

fn collect_component_candidates(
    kind: NativeBinaryKind,
    force_cpu: bool,
) -> Vec<NativeBinarySelection> {
    let explicit_backend = kind.explicit_backend();
    let candidate_dirs = kind.candidate_dirs(explicit_backend.as_deref(), force_cpu);
    let binary_name = kind.binary_name();
    let search_roots = kind.default_search_roots();
    let bin_env = match kind {
        NativeBinaryKind::WhisperCli => WHISPER_BIN_ENV,
        NativeBinaryKind::LlamaServer => LLAMA_BIN_ENV,
    };
    let backend_env = match kind {
        NativeBinaryKind::WhisperCli => WHISPER_BACKEND_ENV,
        NativeBinaryKind::LlamaServer => LLAMA_BACKEND_ENV,
    };
    let default_source = || {
        if let Some(backend) = explicit_backend.as_deref() {
            format!("env:{backend_env}={backend}")
        } else {
            "auto".to_string()
        }
    };

    let mut candidates: Vec<NativeBinarySelection> = Vec::new();
    let mut push = |selection: NativeBinarySelection| {
        if !candidates
            .iter()
            .any(|existing| existing.executable_path == selection.executable_path)
        {
            candidates.push(selection);
        }
    };

    // An explicit binary path from the environment always ranks first.
    if let Some(direct_path) = env_path(bin_env).filter(|path| path.is_file()) {
        let root = direct_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("/"));
        push(selection_from_executable(
            kind,
            &root,
            direct_path,
            format!("env:{bin_env}"),
        ));
    }

    for root in search_roots {
        let root_binary = root.join(binary_name);
        if is_executable_file(&root_binary) {
            push(selection_from_executable(
                kind,
                &root,
                root_binary,
                default_source(),
            ));
        }

        if let Some(executable) = candidate_exists(&root, "", binary_name) {
            push(selection_from_executable(
                kind,
                &root,
                executable,
                default_source(),
            ));
        }

        for relative_dir in &candidate_dirs {
            if let Some(executable) = candidate_exists(&root, relative_dir, binary_name) {
                push(selection_from_executable(
                    kind,
                    &root,
                    executable,
                    default_source(),
                ));
            }
        }
    }

    candidates
}

#[derive(Debug, Clone, Serialize)]
pub struct ProbeResult {
    pub ok: bool,
    /// Backend label detected from the probe output (see
    /// backend_runtime::backend_label_from_process_output), when any.
    pub device: Option<String>,
    /// Device description lines reported by `--list-devices`, when available.
    pub devices: Vec<String>,
    pub detail: Option<String>,
}

fn probe_enabled() -> bool {
    match env_optional_string("AI_ROUTER_NATIVE_PROBE") {
        Some(value) => !matches!(
            value.to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        None => true,
    }
}

const PROBE_TIMEOUT: Duration = Duration::from_secs(30);

/// Set when the process is stopping: a probe that runs is ended, the ones
/// that follow do not start (`cancel_probes`).
static PROBES_CANCELLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Ends the probe that runs and refuses the next ones. For a service that was
/// asked to stop while it was still probing: the program the probe started is
/// killed and waited for, not left to run out its time (the probe may take
/// 30 s) or to outlive the service.
pub fn cancel_probes() {
    PROBES_CANCELLED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Whether [`cancel_probes`] was called.
pub fn probes_cancelled() -> bool {
    PROBES_CANCELLED.load(std::sync::atomic::Ordering::Relaxed)
}

fn run_probe_command(
    selection: &NativeBinarySelection,
    args: &[&str],
) -> Result<(std::process::ExitStatus, String), String> {
    run_probe_command_until(selection, args, &PROBES_CANCELLED)
}

const PROBE_CANCELLED: &str = "probe cancelled: the process is stopping";

fn run_probe_command_until(
    selection: &NativeBinarySelection,
    args: &[&str],
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<(std::process::ExitStatus, String), String> {
    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(PROBE_CANCELLED.to_string());
    }
    let mut command = probe_command(&selection.executable_path);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Probes must not overwrite the backend state recorded by real runs.
        .env_remove("GGML_BACKEND_STATE_DIR");

    if matches!(selection.component.as_str(), "llama.cpp") {
        if let Some(search_path) = llama_library_search_path(selection) {
            command.env("LD_LIBRARY_PATH", search_path);
        }
    }

    let mut child = command
        .spawn()
        .map_err(|error| format!("failed to spawn: {error}"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut buffer = String::new();
        if let Some(mut pipe) = stdout {
            let _ = pipe.read_to_string(&mut buffer);
        }
        buffer
    });
    let stderr_reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut buffer = String::new();
        if let Some(mut pipe) = stderr {
            let _ = pipe.read_to_string(&mut buffer);
        }
        buffer
    });

    let deadline = Instant::now() + PROBE_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(PROBE_CANCELLED.to_string());
                }
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "probe timed out after {}s",
                        PROBE_TIMEOUT.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(format!("probe wait failed: {error}")),
        }
    };

    let mut output = stdout_reader.join().unwrap_or_default();
    let stderr_text = stderr_reader.join().unwrap_or_default();
    if !stderr_text.is_empty() {
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str(&stderr_text);
    }

    Ok((status, output))
}

fn parse_listed_devices(output: &str) -> Vec<String> {
    let mut devices = Vec::new();
    let mut in_list = false;
    for line in output.lines() {
        if line.to_ascii_lowercase().contains("available devices:") {
            in_list = true;
            continue;
        }
        if in_list {
            let trimmed = line.trim();
            if trimmed.is_empty() || !line.starts_with(' ') {
                in_list = false;
                continue;
            }
            devices.push(trimmed.to_string());
        }
    }
    devices
}

fn probe_requirement_met(
    kind: NativeBinaryKind,
    backend: &str,
    detected: Option<&str>,
    ran_list_devices: bool,
) -> Result<(), String> {
    let expected = match backend {
        "cuda" | "cuda-modern" | "cuda-legacy" => "cuda",
        other => other,
    };
    if matches!(expected, "cpu" | "unknown") {
        return Ok(());
    }

    match detected {
        Some(label) if label == expected => Ok(()),
        Some(label) => Err(format!(
            "bundle targets {expected} but the probe only initialized {label}"
        )),
        // `--list-devices` output is authoritative: when it ran and reported
        // no device for the bundle's backend, the backend is unusable here.
        None if ran_list_devices => Err(format!("probe listed no usable {expected} device")),
        // The binary started but printed no backend marker (e.g. statically
        // linked builds only initialize the GPU at model load). Fall back to
        // the cheap hardware heuristics.
        None => {
            let plausible = match expected {
                "cuda" => gpus().has_nvidia(),
                "vulkan" => vulkan_available(),
                "hip" => true,
                // A working OpenVINO build always reports an OPENVINO device
                // via --list-devices; whisper builds do not exist for it.
                "openvino" => matches!(kind, NativeBinaryKind::WhisperCli),
                _ => true,
            };
            if plausible {
                Ok(())
            } else {
                Err(format!("probe output showed no usable {expected} device"))
            }
        }
    }
}

fn probe_selection_uncached(
    kind: NativeBinaryKind,
    selection: &NativeBinarySelection,
) -> ProbeResult {
    if let Some(reason) = cuda_compute_cap_rejection(selection) {
        return ProbeResult {
            ok: false,
            device: None,
            devices: Vec::new(),
            detail: Some(reason),
        };
    }

    let arg_sets: &[&[&str]] = match kind {
        // --list-devices initializes the ggml backends and reports the devices
        // the bundle can actually use on this machine.
        NativeBinaryKind::LlamaServer => &[&["--list-devices"], &["--version"]],
        NativeBinaryKind::WhisperCli => &[&["--version"]],
    };

    let mut last_error = String::new();
    for args in arg_sets {
        match run_probe_command(selection, args) {
            Ok((status, output)) => {
                if !status.success() {
                    last_error = format!(
                        "`{}` exited with {}: {}",
                        args.join(" "),
                        status,
                        output.trim().chars().take(300).collect::<String>()
                    );
                    continue;
                }
                let detected = backend_runtime::backend_label_from_process_output(&output);
                let devices = parse_listed_devices(&output);
                let ran_list_devices = args.contains(&"--list-devices")
                    && output.to_ascii_lowercase().contains("available devices:");
                return match probe_requirement_met(
                    kind,
                    &selection.backend,
                    detected.as_deref(),
                    ran_list_devices,
                ) {
                    Ok(()) => ProbeResult {
                        ok: true,
                        device: detected,
                        devices,
                        detail: None,
                    },
                    Err(reason) => ProbeResult {
                        ok: false,
                        device: detected,
                        devices,
                        detail: Some(reason),
                    },
                };
            }
            Err(error) => {
                last_error = error;
            }
        }
    }

    ProbeResult {
        ok: false,
        device: None,
        devices: Vec::new(),
        detail: Some(last_error),
    }
}

/// Run (and cache) a startup probe that verifies the selected binary can
/// actually initialize its compute backend on this machine.
pub fn probe_selection(kind: NativeBinaryKind, selection: &NativeBinarySelection) -> ProbeResult {
    static CACHE: OnceLock<Mutex<HashMap<(String, PathBuf), ProbeResult>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (
        kind.binary_name().to_string(),
        selection.executable_path.clone(),
    );

    if let Ok(guard) = cache.lock() {
        if let Some(result) = guard.get(&key) {
            return result.clone();
        }
    }

    let result = probe_selection_uncached(kind, selection);
    // A probe that was cut short by a stop says nothing about the binary.
    if probes_cancelled() {
        return result;
    }
    // Not said here: whether a rejection matters depends on the other
    // candidates (one that comes after a candidate that passed is a fallback
    // of a fallback), and only the callers know them.
    if !result.ok {
        tracing::debug!(
            executable = %selection.executable_path.display(),
            backend = %selection.backend,
            detail = result.detail.as_deref().unwrap_or("unknown error"),
            "probe rejected the native binary"
        );
    }
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, result.clone());
    }
    result
}

/// Resolved candidate lists, per binary and CPU-only flag. Resolving runs
/// `vulkaninfo` / `ldconfig` and the bundles' probes and walks the binary tree, and the
/// status page, the chat and the index asked on every request, synchronously
/// on the async threads (PA-116). What is installed does not change while
/// the process runs.
type ResolutionCache = Mutex<HashMap<(NativeBinaryKind, bool), Vec<NativeBinarySelection>>>;

fn resolution_cache() -> &'static ResolutionCache {
    static CACHE: OnceLock<ResolutionCache> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Resolve every binary now, so the first request does not pay for it.
/// Blocking: call it from a blocking thread at startup.
pub fn warm_resolution_cache() {
    let _ = resolve_whisper_candidates();
    let _ = resolve_llama_candidates();
}

#[cfg(test)]
fn clear_resolution_cache() {
    if let Ok(mut cache) = resolution_cache().lock() {
        cache.clear();
    }
}

/// What resolving the candidates came to: the list in its order, and whether
/// the probes were run to the end. A resolution cut short by a stop says
/// nothing about the binaries (the probe that was ended is not a rejection),
/// so it is not kept and not worded.
#[derive(Debug)]
enum Resolved {
    Done(Vec<NativeBinarySelection>),
    Interrupted(Vec<NativeBinarySelection>),
}

/// All existing candidate binaries in fallback order
/// (CUDA/HIP/OpenVINO -> Vulkan -> CPU). The first candidate that passes the
/// startup probe is moved to the front so callers can use the list for
/// runtime fallback while starting from the verified binary. Cached, unless
/// the probes were cut short by a stop.
fn resolve_component_candidates(
    kind: NativeBinaryKind,
    force_cpu: bool,
) -> Vec<NativeBinarySelection> {
    resolve_cached((kind, force_cpu), || {
        resolve_component_candidates_uncached(kind, force_cpu)
    })
}

/// The cached list of `key`, or what `resolve` finds, kept when it was done.
fn resolve_cached(
    key: (NativeBinaryKind, bool),
    resolve: impl FnOnce() -> Resolved,
) -> Vec<NativeBinarySelection> {
    if let Ok(cache) = resolution_cache().lock() {
        if let Some(resolved) = cache.get(&key) {
            return resolved.clone();
        }
    }
    match resolve() {
        Resolved::Done(resolved) => {
            if let Ok(mut cache) = resolution_cache().lock() {
                cache.insert(key, resolved.clone());
            }
            resolved
        }
        Resolved::Interrupted(candidates) => candidates,
    }
}

fn resolve_component_candidates_uncached(kind: NativeBinaryKind, force_cpu: bool) -> Resolved {
    let candidates = collect_component_candidates(kind, force_cpu);
    if candidates.len() <= 1 || !probe_enabled() {
        return Resolved::Done(candidates);
    }
    order_by_probe(
        kind,
        candidates,
        |candidate| probe_selection(kind, candidate),
        probes_cancelled,
    )
}

/// `candidates` with the first that passes `probe` at the front. The probes
/// stop at the first that passes, so a rejection seen here is of a candidate
/// ahead of the one that will be used (or of all of them). A stop (`cancelled`)
/// seen after a probe ends it: that probe's result is the stop's, not the
/// binary's, and nothing is said of it.
fn order_by_probe(
    kind: NativeBinaryKind,
    candidates: Vec<NativeBinarySelection>,
    mut probe: impl FnMut(&NativeBinarySelection) -> ProbeResult,
    cancelled: impl Fn() -> bool,
) -> Resolved {
    for (index, candidate) in candidates.iter().enumerate() {
        let result = probe(candidate);
        if cancelled() {
            return Resolved::Interrupted(candidates);
        }
        if result.ok {
            let mut ordered = candidates;
            let verified = ordered.remove(index);
            ordered.insert(0, verified);
            return Resolved::Done(ordered);
        }
        tracing::warn!(
            candidate = %candidate.display_label(),
            backend = %candidate.backend,
            detail = result.detail.as_deref().unwrap_or("unknown error"),
            "probe rejected the native binary"
        );
    }
    tracing::warn!(
        binary = kind.binary_name(),
        "no candidate passed the startup probe; keeping the static order"
    );
    Resolved::Done(candidates)
}

fn resolve_component_binary(
    kind: NativeBinaryKind,
    force_cpu: bool,
) -> Option<NativeBinarySelection> {
    resolve_component_candidates(kind, force_cpu)
        .into_iter()
        .next()
}

/// `WHISPER_CPP_NO_GPU`: run whisper.cpp on the CPU even where a GPU bundle
/// works. The one reader ([`crate::whisper_cpp::WhisperCppParams`]
/// takes it from here).
pub fn whisper_force_cpu() -> bool {
    crate::env::env_opt_in("WHISPER_CPP_NO_GPU")
}

pub fn resolve_whisper_binary() -> Option<NativeBinarySelection> {
    resolve_component_binary(NativeBinaryKind::WhisperCli, whisper_force_cpu())
}

pub fn resolve_whisper_candidates() -> Vec<NativeBinarySelection> {
    resolve_component_candidates(NativeBinaryKind::WhisperCli, whisper_force_cpu())
}

pub fn resolve_llama_binary() -> Option<NativeBinarySelection> {
    resolve_component_binary(NativeBinaryKind::LlamaServer, false)
}

pub fn resolve_llama_candidates() -> Vec<NativeBinarySelection> {
    resolve_component_candidates(NativeBinaryKind::LlamaServer, false)
}

/// `LD_LIBRARY_PATH` for a run of the llama.cpp `selection`: its runtime
/// libraries ahead of what the process has. `None` when it brings none.
pub fn llama_library_search_path(selection: &NativeBinarySelection) -> Option<String> {
    let library_path = llama_runtime_library_path(selection)?;
    Some(match crate::env::env_optional_string("LD_LIBRARY_PATH") {
        Some(existing) => format!("{library_path}:{existing}"),
        None => library_path,
    })
}

pub fn llama_runtime_library_path(selection: &NativeBinarySelection) -> Option<String> {
    if let Some(path) = env_path("LLAMA_CPP_LIBRARY_PATH").filter(|path| path.is_dir()) {
        return Some(path.display().to_string());
    }

    let runtime_dir_name = selection.executable_path.parent().and_then(|directory| {
        let runtime_dir = if directory.file_name().and_then(|value| value.to_str()) == Some("bin") {
            directory.parent()?
        } else {
            directory
        };

        runtime_dir
            .file_name()
            .map(|value| value.to_string_lossy().to_string())
    });

    if let Some(runtime_dir_name) = runtime_dir_name {
        let llama_root = default_binary_root().join("llama.cpp");
        if let Ok(version_dirs) = std::fs::read_dir(&llama_root) {
            for version_dir in version_dirs.flatten() {
                let candidate = version_dir.path().join(&runtime_dir_name);
                if candidate.is_dir() {
                    return Some(candidate.display().to_string());
                }
            }
        }
    }

    let executable_dir = selection.executable_path.parent()?;
    let inferred_dir = if executable_dir.file_name().and_then(|value| value.to_str()) == Some("bin")
    {
        executable_dir.parent().unwrap_or(executable_dir)
    } else {
        executable_dir
    };

    Some(inferred_dir.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SD-44: a probe starts with an emptied environment: none of the
    /// backend's keys, the GPU runtimes' variables and the locale kept.
    #[test]
    fn a_probe_starts_with_an_emptied_environment() {
        const SECRET: &str = "AI_ROUTER_SD44_PROBE_INTERNAL_TOKEN";
        crate::env::set_for_test(SECRET, Some("a-full-token"));
        crate::env::set_for_test("CUDA_VISIBLE_DEVICES", Some("1"));
        let output = probe_command("sh").args(["-c", "echo \"[${AI_ROUTER_SD44_PROBE_INTERNAL_TOKEN-unset}][${CUDA_VISIBLE_DEVICES-unset}]\""]).output().unwrap();
        crate::env::set_for_test(SECRET, None);
        crate::env::set_for_test("CUDA_VISIBLE_DEVICES", None);
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "[unset][1]");
        assert!(command_succeeds("sh", &["-c", "exit 0"]));
        assert!(!command_succeeds("sh", &["-c", "exit 1"]));
    }

    /// Every program the probes start goes through `probe_command`.
    #[test]
    fn every_probe_goes_through_probe_command() {
        let text = std::fs::read_to_string(std::path::Path::new(crate::source_scan::BACKEND_DIR).join("core/src/native_binaries.rs")).unwrap();
        let starts = crate::source_scan::production_lines(&text)
            .into_iter()
            .filter(|(_, line)| line.contains("Command::new(") && !line.trim_start().starts_with("//"))
            .count();
        assert_eq!(starts, 1, "only probe_command starts a process here");
    }
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Mutex;
    use uuid::Uuid;

    /// A probe that runs when the process is asked to stop is killed and
    /// waited for at once, not left for its 30 s limit: the service would
    /// otherwise outlast the stop (early-sigterm-and-probe-warn-2026-11-15.md).
    #[test]
    fn a_probe_is_ended_when_the_process_is_stopping() {
        let dir = std::env::temp_dir().join(format!("ai-router-probe-cancel-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let program = dir.join("llama-server");
        fs::write(&program, format!("#!/bin/sh\necho $$ > {}/pid\nexec sleep 30\n", dir.display())).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let selection = NativeBinarySelection {
            component: "llama.cpp".into(),
            backend: "cpu".into(),
            bundle: String::new(),
            executable_path: program,
            source: "test".into(),
        };
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancel = cancelled.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        let began = Instant::now();
        let outcome = run_probe_command_until(&selection, &["--list-devices"], &cancelled);
        canceller.join().unwrap();
        assert!(outcome.unwrap_err().contains("cancelled"));
        assert!(began.elapsed() < Duration::from_secs(10), "{:?}", began.elapsed());
        let pid: libc::pid_t = fs::read_to_string(dir.join("pid")).unwrap().trim().parse().unwrap();
        // SAFETY: signal 0 only asks whether the process exists; the probe
        // waited for its child, so a zombie is not what is found.
        assert_ne!(unsafe { libc::kill(pid, 0) }, 0, "the probe's program is still there");
        // And once cancelled, the next one does not start.
        assert!(run_probe_command_until(&selection, &["--version"], &cancelled).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    static TEST_GUARD: Mutex<()> = Mutex::new(());

    fn selection_of(backend: &str) -> NativeBinarySelection {
        NativeBinarySelection {
            component: "llama.cpp".into(),
            backend: backend.into(),
            bundle: String::new(),
            executable_path: PathBuf::from(format!("/nonexistent/{backend}/llama-server")),
            source: "test".into(),
        }
    }

    fn probed(ok: bool) -> ProbeResult {
        ProbeResult { ok, device: None, devices: Vec::new(), detail: Some("not usable".into()) }
    }

    /// A stop that ends the probes is not "all the candidates failed": the
    /// ended probes' results are not worded (no WARN) and the list that
    /// came of them is not kept for the process
    /// (interrupted-start-quiet-2026-11-15.md).
    #[test]
    fn a_resolution_cut_short_by_a_stop_is_quiet_and_not_kept() {
        let _guard = TEST_GUARD.lock().expect("test mutex poisoned");
        clear_resolution_cache();
        let logs = crate::test_logs::Logs::capture();
        let stopping = std::sync::atomic::AtomicBool::new(false);
        let mut probes = 0;
        let resolved = order_by_probe(
            NativeBinaryKind::LlamaServer,
            vec![selection_of("cuda"), selection_of("vulkan"), selection_of("cpu")],
            |_| {
                probes += 1;
                // The probe is ended by the stop and answers that it did not pass.
                stopping.store(true, std::sync::atomic::Ordering::Relaxed);
                probed(false)
            },
            || stopping.load(std::sync::atomic::Ordering::Relaxed),
        );
        assert_eq!(probes, 1, "the probes went on after the stop");
        let Resolved::Interrupted(candidates) = resolved else { panic!("a cut short resolution is not done") };
        assert_eq!(candidates.len(), 3);
        assert_eq!(candidates[0].backend, "cuda", "the static order stays");
        let text = logs.text();
        assert!(!text.contains("probe rejected") && !text.contains("no candidate passed"), "{text}");
        assert!(!text.contains("WARN"), "{text}");

        // Not kept: the next resolution asks again, and keeps what is done.
        let key = (NativeBinaryKind::LlamaServer, false);
        let mut asked = 0;
        for _ in 0..2 {
            let list = resolve_cached(key, || {
                asked += 1;
                Resolved::Interrupted(vec![selection_of("cpu")])
            });
            assert_eq!(list.len(), 1);
        }
        assert_eq!(asked, 2, "an interrupted resolution was cached");
        for _ in 0..2 {
            resolve_cached(key, || {
                asked += 1;
                Resolved::Done(vec![selection_of("cpu")])
            });
        }
        assert_eq!(asked, 3, "a finished resolution was not cached");
        clear_resolution_cache();
    }

    /// Without a stop, a candidate that failed is still worded, and so is a
    /// list of which none passed; the first that passes goes to the front.
    #[test]
    fn rejections_that_are_not_a_stop_are_still_warned() {
        let _guard = TEST_GUARD.lock().expect("test mutex poisoned");
        let logs = crate::test_logs::Logs::capture();
        let passing_second = order_by_probe(
            NativeBinaryKind::LlamaServer,
            vec![selection_of("cuda"), selection_of("vulkan"), selection_of("cpu")],
            |candidate| probed(candidate.backend == "vulkan"),
            || false,
        );
        let Resolved::Done(ordered) = passing_second else { panic!("not done") };
        assert_eq!(ordered.iter().map(|c| c.backend.as_str()).collect::<Vec<_>>(), ["vulkan", "cuda", "cpu"]);
        let text = logs.text();
        assert_eq!(text.matches("probe rejected the native binary").count(), 1, "{text}");
        assert!(!text.contains("no candidate passed"), "{text}");

        let none = order_by_probe(NativeBinaryKind::LlamaServer, vec![selection_of("cuda"), selection_of("cpu")], |_| probed(false), || false);
        let Resolved::Done(kept) = none else { panic!("not done") };
        assert_eq!(kept[0].backend, "cuda");
        assert!(logs.text().contains("no candidate passed the startup probe"));
    }

    fn with_env<F, T>(vars: &[(&str, Option<&str>)], f: F) -> T
    where
        F: FnOnce() -> T,
    {
        let _guard = TEST_GUARD.lock().expect("test mutex poisoned");
        // Resolution is cached for the process; each test resolves afresh
        // under its own environment.
        clear_resolution_cache();
        let mut previous = Vec::with_capacity(vars.len());

        for (key, value) in vars {
            previous.push(((*key).to_string(), std::env::var(key).ok()));
            crate::env::set_for_test(key, *value);
        }

        let result = f();
        clear_resolution_cache();

        for (key, old_value) in previous.into_iter().rev() {
            crate::env::set_for_test(&key, old_value.as_deref());
        }

        result
    }

    fn make_executable(path: &std::path::Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent directories");
        }
        fs::write(path, b"#!/bin/sh\nexit 0\n").expect("write executable");
        let mut permissions = fs::metadata(path).expect("metadata").permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).expect("set executable bit");
    }

    /// PA-116: a second resolution is the cached answer, even after what it
    /// found on disk is gone.
    #[test]
    fn a_resolution_is_cached_for_the_process() {
        let temp_root = std::env::temp_dir().join(format!("ai-router-native-{}", Uuid::new_v4()));
        let llama_root = temp_root.join("llama.cpp/cuda13.2");
        let executable = llama_root.join("bin/llama-server");
        make_executable(&executable);
        let empty_root = temp_root.join("empty-root");
        fs::create_dir_all(&empty_root).expect("create empty root");
        let llama_root_string = llama_root.to_string_lossy().to_string();
        let empty_root_string = empty_root.to_string_lossy().to_string();
        with_env(
            &[
                ("AI_ROUTER_NATIVE_PROBE", Some("0")),
                ("LLAMA_CPP_BIN", Some(llama_root_string.as_str())),
                ("AI_ROUTER_NATIVE_BINARY_ROOT", Some(empty_root_string.as_str())),
                ("LLAMA_CPP_BACKEND", None),
                ("AI_ROUTER_NATIVE_BACKEND", None),
            ],
            || {
                let first = resolve_llama_binary().expect("selection");
                assert_eq!(first.executable_path, executable);
                fs::remove_dir_all(&temp_root).unwrap();
                let second = resolve_llama_binary().expect("cached selection");
                assert_eq!(second.executable_path, executable);
            },
        );
    }

    #[test]
    fn resolve_llama_binary_finds_direct_bin_directory() {
        let temp_root = std::env::temp_dir().join(format!("ai-router-native-{}", Uuid::new_v4()));
        let llama_root = temp_root.join("llama.cpp/cuda13.2");
        let executable = llama_root.join("bin/llama-server");
        make_executable(&executable);

        let empty_root = temp_root.join("empty-root");
        fs::create_dir_all(&empty_root).expect("create empty root");

        let llama_root_string = llama_root.to_string_lossy().to_string();
        let empty_root_string = empty_root.to_string_lossy().to_string();

        with_env(
            &[
                ("AI_ROUTER_NATIVE_PROBE", Some("0")),
                ("LLAMA_CPP_BIN", Some(llama_root_string.as_str())),
                ("AI_ROUTER_NATIVE_BINARY_ROOT", Some(empty_root_string.as_str())),
                ("LLAMA_CPP_BACKEND", None),
                ("AI_ROUTER_NATIVE_BACKEND", None),
            ],
            || {
                let selection = resolve_llama_binary().expect("expected llama selection");
                assert_eq!(selection.executable_path, executable);
            },
        );

        let _ = fs::remove_dir_all(temp_root);
    }

    #[test]
    fn resolve_llama_binary_prefers_openvino_candidate() {
        let temp_root = std::env::temp_dir().join(format!("ai-router-native-{}", Uuid::new_v4()));
        let llama_root = temp_root.join("llama-root");
        let executable = llama_root.join("llama.cpp/b10087/openvino/bin/llama-server");
        make_executable(&executable);

        let empty_root = temp_root.join("empty-root");
        fs::create_dir_all(&empty_root).expect("create empty root");

        let llama_root_string = llama_root.to_string_lossy().to_string();
        let empty_root_string = empty_root.to_string_lossy().to_string();

        with_env(
            &[
                ("AI_ROUTER_NATIVE_PROBE", Some("0")),
                ("LLAMA_CPP_BIN", Some(llama_root_string.as_str())),
                ("AI_ROUTER_NATIVE_BINARY_ROOT", Some(empty_root_string.as_str())),
                // The OpenVINO directory is only searched automatically when
                // an Intel accelerator is present; request it explicitly.
                ("LLAMA_CPP_BACKEND", Some("openvino")),
                ("AI_ROUTER_NATIVE_BACKEND", None),
            ],
            || {
                let selection = resolve_llama_binary().expect("expected llama selection");
                assert_eq!(selection.executable_path, executable);
            },
        );

        let _ = fs::remove_dir_all(temp_root);
    }

    #[test]
    fn llama_runtime_library_path_prefers_env_dir() {
        let temp_root = std::env::temp_dir().join(format!("ai-router-native-{}", Uuid::new_v4()));
        let env_root = temp_root.join("llama-libs");
        fs::create_dir_all(&env_root).expect("create env root");
        let llama_root = temp_root.join("llama.cpp/cuda13.2");
        let binary = llama_root.join("bin/llama-server");
        make_executable(&binary);
        let empty_root = temp_root.join("empty-root");
        fs::create_dir_all(&empty_root).expect("create empty root");

        let env_root_string = env_root.to_string_lossy().to_string();
        let llama_root_string = llama_root.to_string_lossy().to_string();
        let empty_root_string = empty_root.to_string_lossy().to_string();

        with_env(
            &[
                ("AI_ROUTER_NATIVE_PROBE", Some("0")),
                ("LLAMA_CPP_LIBRARY_PATH", Some(env_root_string.as_str())),
                ("LLAMA_CPP_BIN", Some(llama_root_string.as_str())),
                ("AI_ROUTER_NATIVE_BINARY_ROOT", Some(empty_root_string.as_str())),
            ],
            || {
                let selection = resolve_llama_binary().expect("selection");
                assert_eq!(
                    llama_runtime_library_path(&selection),
                    Some(env_root.display().to_string())
                );
            },
        );

        let _ = fs::remove_dir_all(temp_root);
    }

    #[test]
    fn llama_runtime_library_path_prefers_prebuilt_runtime_directory() {
        let temp_root = std::env::temp_dir().join(format!("ai-router-native-{}", Uuid::new_v4()));
        let build_root = temp_root.join("build/native/llama.cpp/cuda13.2");
        let executable = build_root.join("bin/llama-server");
        make_executable(&executable);

        let runtime_root = temp_root.join("prebuilt-binaries/llama.cpp/b10087/cuda13.2");
        fs::create_dir_all(&runtime_root).expect("create runtime root");
        let prebuilt_root = temp_root.join("prebuilt-binaries");
        fs::create_dir_all(prebuilt_root.join("llama.cpp/b10087")).expect("create llama root");

        with_env(
            &[
                ("AI_ROUTER_NATIVE_PROBE", Some("0")),
                ("LLAMA_CPP_LIBRARY_PATH", None),
                ("LLAMA_CPP_BIN", Some(build_root.to_string_lossy().as_ref())),
                (
                    "AI_ROUTER_NATIVE_BINARY_ROOT",
                    Some(prebuilt_root.to_string_lossy().as_ref()),
                ),
            ],
            || {
                let selection = resolve_llama_binary().expect("selection");
                assert_eq!(
                    llama_runtime_library_path(&selection),
                    Some(runtime_root.display().to_string())
                );
            },
        );

        let _ = fs::remove_dir_all(temp_root);
    }

    #[test]
    fn llama_runtime_library_path_infers_parent_of_bin_directory() {
        let temp_root = std::env::temp_dir().join(format!("ai-router-native-{}", Uuid::new_v4()));
        let llama_root = temp_root.join("llama.cpp/cuda13.2");
        let executable = llama_root.join("bin/llama-server");
        make_executable(&executable);

        let empty_root = temp_root.join("empty-root");
        fs::create_dir_all(&empty_root).expect("create empty root");

        with_env(
            &[
                ("AI_ROUTER_NATIVE_PROBE", Some("0")),
                ("LLAMA_CPP_LIBRARY_PATH", None),
                ("LLAMA_CPP_BIN", Some(llama_root.to_string_lossy().as_ref())),
                (
                    "AI_ROUTER_NATIVE_BINARY_ROOT",
                    Some(empty_root.to_string_lossy().as_ref()),
                ),
            ],
            || {
                let selection = resolve_llama_binary().expect("selection");
                assert_eq!(
                    llama_runtime_library_path(&selection),
                    Some(llama_root.display().to_string())
                );
            },
        );

        let _ = fs::remove_dir_all(temp_root);
    }

    #[test]
    fn backend_from_path_prefers_vulkan_over_rocm_hint() {
        let path = Path::new(
            "/opt/ai-router/native-stack/prebuilt-binaries/whisper.cpp-rocm/v1.8.4/vulkan/whisper-cli",
        );
        assert_eq!(backend_from_path(path), "vulkan");
    }

    #[test]
    fn backend_from_path_recognizes_rocm_hip_bundle() {
        let path = Path::new(
            "/opt/ai-router/native-stack/prebuilt-binaries/whisper.cpp-rocm/v1.8.4/rocm-gfx120X/whisper-cli",
        );
        assert_eq!(backend_from_path(path), "hip");
    }

    #[test]
    fn cuda_bundle_min_compute_cap_matches_toolkit_generations() {
        assert_eq!(
            cuda_bundle_min_compute_cap(
                "/opt/ai-router/native-stack/prebuilt-binaries/llama.cpp/b10087/cuda13.2/llama-server"
            ),
            Some((7, 5))
        );
        assert_eq!(
            cuda_bundle_min_compute_cap("/opt/native/whisper.cpp/cuda12.4/whisper-cli"),
            Some((5, 0))
        );
        assert_eq!(
            cuda_bundle_min_compute_cap("/opt/native/llama.cpp/b10087/vulkan/llama-server"),
            None
        );
        // A GTX 1080 (6.1) is below the CUDA 13 floor; 6.1 < 7.5 compares
        // as the pair, as 7.10 > 7.5 does.
        assert!((6, 1) < (7, 5) && (7, 10) > (7, 5));
    }

    #[test]
    fn an_amd_gpu_s_gfx_picks_its_rocm_bundle() {
        assert_eq!(rocm_dir_for_gfx("gfx1100"), Some(WHISPER_ROCM_GFX110X_DIR));
        assert_eq!(rocm_dir_for_gfx("gfx1102"), Some(WHISPER_ROCM_GFX110X_DIR));
        assert_eq!(rocm_dir_for_gfx("gfx1150"), Some(WHISPER_ROCM_GFX1150_DIR));
        assert_eq!(rocm_dir_for_gfx("gfx1151"), Some(WHISPER_ROCM_GFX1151_DIR));
        assert_eq!(rocm_dir_for_gfx("gfx1201"), Some(WHISPER_ROCM_GFX120X_DIR));
        assert_eq!(rocm_dir_for_gfx("gfx90a"), None);
    }
}
