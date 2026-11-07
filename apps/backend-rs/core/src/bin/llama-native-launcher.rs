use ai_router_core::backend_runtime::{self, LauncherSelection};
use ai_router_core::native_binaries::{self, NativeBinaryKind, NativeBinarySelection, ProbeResult};
use std::process::Command;

#[cfg(unix)]
use std::os::unix::process::CommandExt;

fn record_selection(selection: &NativeBinarySelection, probe: Option<&ProbeResult>) {
    let Some(state_dir) = backend_runtime::state_dir_from_env(
        "AI_EMBEDDING_NATIVE_BACKEND_STATE_DIR"
    ) else {
        return;
    };

    let record = LauncherSelection {
        component: selection.component.clone(),
        backend: selection.backend.clone(),
        bundle: selection.bundle.clone(),
        executable_path: selection.executable_path.clone(),
        device: probe
            .and_then(|probe| probe.device.clone())
            .or_else(|| Some(selection.backend.clone())),
        devices: probe.map(|probe| probe.devices.clone()).unwrap_or_default(),
        probe: probe.map(|probe| if probe.ok { "ok" } else { "failed" }.to_string()),
    };
    if let Err(error) = backend_runtime::write_launcher_selection(&state_dir, &record) {
        tracing::warn!(%error, "failed to record the launcher selection");
    }
}

fn main() {
    ai_router_core::logging::init();

    let candidates = native_binaries::resolve_llama_candidates();
    if candidates.is_empty() {
        tracing::error!(
            root = %native_binaries::default_binary_root().display(),
            "no suitable llama-server binary was found"
        );
        std::process::exit(127);
    }

    // Candidates are ordered CUDA/HIP/OpenVINO -> Vulkan -> CPU with the
    // probe-verified binary first; keep the rest as a fallback chain in case
    // the preferred one still fails to start.
    let mut selected: Option<(NativeBinarySelection, Option<ProbeResult>)> = None;
    for candidate in &candidates {
        let probe = native_binaries::probe_selection(NativeBinaryKind::LlamaServer, candidate);
        if probe.ok {
            selected = Some((candidate.clone(), Some(probe)));
            break;
        }
        tracing::warn!(
            candidate = %candidate.display_label(),
            backend = %candidate.backend,
            detail = probe.detail.as_deref().unwrap_or("probe failed"),
            "skipping candidate that failed the startup probe"
        );
    }
    let (selection, probe) = selected.unwrap_or_else(|| {
        let first = candidates[0].clone();
        tracing::warn!(
            candidate = %first.display_label(),
            "no candidate passed the startup probe; using the first one anyway"
        );
        (first, None)
    });

    tracing::info!(
        selection = %selection.display_label(),
        backend = %selection.backend,
        device = probe.as_ref().and_then(|probe| probe.device.as_deref()),
        "using llama-server binary"
    );
    record_selection(&selection, probe.as_ref());

    let mut command = Command::new(&selection.executable_path);
    command.args(std::env::args_os().skip(1));

    if let Some(search_path) = native_binaries::llama_library_search_path(&selection) {
        command.env("LD_LIBRARY_PATH", search_path);
    }

    #[cfg(unix)]
    {
        let error = command.exec();
        tracing::error!(
            executable = %selection.executable_path.display(),
            %error,
            "failed to exec the llama-server binary"
        );
        std::process::exit(127);
    }

    #[cfg(not(unix))]
    {
        let status = command.status().unwrap_or_else(|error| {
            tracing::error!(
                executable = %selection.executable_path.display(),
                %error,
                "failed to spawn the llama-server binary"
            );
            std::process::exit(127);
        });
        if !status.success() {
            std::process::exit(status.code().unwrap_or(1));
        }
    }
}
