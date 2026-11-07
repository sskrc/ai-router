//! The GPUs this machine was given, from the inventory the setup wrote
//! (`AI_ROUTER_GPU_FILE` in setup/constants.json, by scripts/setup/gpu_probe.py).
//! The native binaries' candidates (CUDA by compute capability, ROCm by gfx
//! target, OpenVINO beside an Intel accelerator) and ffmpeg's VAAPI device go
//! by it, as the ai-worker installer and Ollama's install do; nothing here
//! looks at the devices itself (architecture-review-gpu-probe-2026-10-19.md).
//! A process on a machine without the file (started outside the setup) sees
//! no GPU, and an explicit backend (`AI_ROUTER_NATIVE_BACKEND`, `AI_ROUTER_FFMPEG_HWACCEL`)
//! still picks one.

use std::sync::LazyLock;

#[derive(Debug, Default, serde::Deserialize)]
pub struct GpuInventory {
    #[serde(default)]
    pub nvidia: Vec<NvidiaGpu>,
    #[serde(default)]
    pub amd: Vec<AmdGpu>,
    #[serde(default)]
    pub intel: Vec<IntelGpu>,
    /// Intel NPUs' device nodes (`/dev/accel/accelN`).
    #[serde(default)]
    pub intel_npu: Vec<String>,
}

#[derive(Debug, serde::Deserialize)]
pub struct NvidiaGpu {
    pub name: String,
    /// (major, minor), as nvidia-smi reports it.
    pub compute_capability: (u32, u32),
}

#[derive(Debug, serde::Deserialize)]
pub struct AmdGpu {
    pub render_node: String,
    /// The gfx target ROCm builds are made for (`gfx1100`); none when the
    /// kernel's KFD does not list the GPU.
    pub gfx: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
pub struct IntelGpu {
    pub render_node: String,
}

impl GpuInventory {
    pub fn parse(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    pub fn has_nvidia(&self) -> bool {
        !self.nvidia.is_empty()
    }

    /// The highest compute capability of the NVIDIA GPUs.
    pub fn best_compute_capability(&self) -> Option<(u32, u32)> {
        self.nvidia.iter().map(|gpu| gpu.compute_capability).max()
    }

    /// The gfx targets of the AMD GPUs KFD lists.
    pub fn amd_gfx(&self) -> impl Iterator<Item = &str> {
        self.amd.iter().filter_map(|gpu| gpu.gfx.as_deref())
    }

    /// An Intel GPU or NPU, which OpenVINO's builds are worth trying on. (Its
    /// CPU plugin runs on any x86 machine and reports a device of its own, so
    /// without one it would take the CPU's place.)
    pub fn has_intel_accelerator(&self) -> bool {
        !self.intel.is_empty() || !self.intel_npu.is_empty()
    }

    /// The render nodes VAAPI can open: the AMD and Intel GPUs'.
    pub fn vaapi_render_nodes(&self) -> impl Iterator<Item = &str> {
        self.amd
            .iter()
            .map(|gpu| gpu.render_node.as_str())
            .chain(self.intel.iter().map(|gpu| gpu.render_node.as_str()))
    }
}

static INVENTORY: LazyLock<GpuInventory> = LazyLock::new(|| {
    let path = &crate::setup_constants::get().gpu_file;
    let read = std::fs::read_to_string(path)
        .map_err(|error| error.to_string())
        .and_then(|text| GpuInventory::parse(&text).map_err(|error| error.to_string()));
    match read {
        Ok(inventory) => inventory,
        Err(error) => {
            tracing::warn!("GPU inventory {path} unreadable ({error}); no GPU is used");
            GpuInventory::default()
        }
    }
});

/// This machine's inventory (read once).
pub fn get() -> &'static GpuInventory {
    &INVENTORY
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file gpu_probe.py writes: its own example, from its docstring.
    #[test]
    fn an_inventory_is_read() {
        let inventory = GpuInventory::parse(
            r#"{
              "nvidia": [{"name": "NVIDIA GeForce GTX 1080", "compute_capability": [6, 1]},
                         {"name": "NVIDIA GeForce RTX 2060", "compute_capability": [7, 5]}],
              "amd": [{"render_node": "/dev/dri/renderD129", "gfx": "gfx1100"},
                      {"render_node": "/dev/dri/renderD131", "gfx": null}],
              "intel": [{"render_node": "/dev/dri/renderD130"}],
              "intel_npu": []
            }"#,
        )
        .expect("inventory");
        assert!(inventory.has_nvidia());
        assert_eq!(inventory.best_compute_capability(), Some((7, 5)));
        assert_eq!(inventory.amd_gfx().collect::<Vec<_>>(), ["gfx1100"]);
        assert!(inventory.has_intel_accelerator());
        assert_eq!(
            inventory.vaapi_render_nodes().collect::<Vec<_>>(),
            ["/dev/dri/renderD129", "/dev/dri/renderD131", "/dev/dri/renderD130"]
        );

        let none = GpuInventory::parse(r#"{"nvidia": [], "amd": [], "intel": [], "intel_npu": []}"#).expect("empty");
        assert!(!none.has_nvidia() && !none.has_intel_accelerator());
        assert_eq!(none.best_compute_capability(), None);
    }

    /// The probe's example in its docstring is the shape this reads.
    #[test]
    fn the_probe_documents_this_shape() {
        let probe = include_str!("../../../../scripts/setup/gpu_probe.py");
        let start = probe.find("    {\n      \"nvidia\"").expect("the example in gpu_probe.py");
        let end = start + probe[start..].find("\n    }\n").expect("its end") + 6;
        let inventory = GpuInventory::parse(&probe[start..end]).expect("the example parses");
        assert_eq!(inventory.amd_gfx().collect::<Vec<_>>(), ["gfx1100"]);
        assert_eq!(inventory.intel_npu, ["/dev/accel/accel0"]);
    }
}
