"""scripts/setup/gpu_probe.py: the GPUs a machine was given, by its device
nodes (architecture-review-gpu-probe-2026-10-19.md).

    python3 -m unittest discover -s scripts/tests
"""
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location("gpu_probe", Path(__file__).resolve().parents[1] / "setup/gpu_probe.py")
gpu_probe = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(gpu_probe)


def machine(root, render, accel=(), kfd=(), host_only=()):
    """A / with /dev/dri/<name> for each (name, vendor) of `render` (and the
    host's devices of `host_only` in sysfs alone), /dev/accel likewise, and
    KFD's topology nodes (gfx_target_version, drm_render_minor)."""
    root = Path(root)
    for directory, sysfs_class, nodes in (("dri", "drm", render), ("accel", "accel", accel)):
        for name, vendor in nodes:
            (root / "dev" / directory).mkdir(parents=True, exist_ok=True)
            (root / "dev" / directory / name).touch()
            (root / "sys/class" / sysfs_class / name / "device").mkdir(parents=True)
            (root / "sys/class" / sysfs_class / name / "device/vendor").write_text(f"{vendor}\n")
    for name, vendor in host_only:
        (root / "sys/class/drm" / name / "device").mkdir(parents=True)
        (root / "sys/class/drm" / name / "device/vendor").write_text(f"{vendor}\n")
    for index, (version, minor) in enumerate(kfd):
        node = root / "sys/class/kfd/kfd/topology/nodes" / str(index)
        node.mkdir(parents=True)
        node.joinpath("properties").write_text(f"cpu_cores_count 0\ngfx_target_version {version}\ndrm_render_minor {minor}\n")
    return root


class Probe(unittest.TestCase):
    def test_the_nodes_given_count_not_the_host_s_others(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = machine(
                tmp,
                render=[("renderD129", "0x1002"), ("renderD130", "0x8086"), ("renderD128", "0x10de")],
                accel=[("accel0", "0x8086")],
                kfd=[(110000, 129), (90010, 131)],
                host_only=[("renderD131", "0x1002")],
            )
            inventory = gpu_probe.probe(root, nvidia=[])
            self.assertEqual(inventory["amd"], [{"render_node": "/dev/dri/renderD129", "gfx": "gfx1100"}])
            self.assertEqual(inventory["intel"], [{"render_node": "/dev/dri/renderD130"}])
            self.assertEqual(inventory["intel_npu"], ["/dev/accel/accel0"])
            self.assertEqual(gpu_probe.kinds(inventory), ["amd", "intel"])

    def test_an_amd_gpu_kfd_does_not_list_has_no_gfx(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = machine(tmp, render=[("renderD128", "0x1002")])
            self.assertEqual(gpu_probe.probe(root, nvidia=[])["amd"], [{"render_node": "/dev/dri/renderD128", "gfx": None}])

    def test_gfx_names(self):
        self.assertEqual(gpu_probe.gfx_name(110000), "gfx1100")
        self.assertEqual(gpu_probe.gfx_name(110501), "gfx1151")
        self.assertEqual(gpu_probe.gfx_name(120001), "gfx1201")
        self.assertEqual(gpu_probe.gfx_name(100300), "gfx1030")
        self.assertEqual(gpu_probe.gfx_name(90010), "gfx90a")

    def test_a_machine_without_gpus(self):
        with tempfile.TemporaryDirectory() as tmp:
            inventory = gpu_probe.probe(Path(tmp), nvidia=[])
            self.assertEqual(inventory, {"nvidia": [], "amd": [], "intel": [], "intel_npu": []})
            self.assertEqual(gpu_probe.kinds(inventory), [])

    def test_the_file_is_written_whole_and_read_back(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "etc/gpu.json"
            inventory = {"nvidia": [{"name": "RTX 2060", "compute_capability": [7, 5]}], "amd": [], "intel": [], "intel_npu": []}
            gpu_probe.write(inventory, path)
            self.assertEqual(json.loads(path.read_text()), inventory)
            self.assertEqual(path.stat().st_mode & 0o777, 0o644)
            self.assertEqual([p.name for p in path.parent.iterdir()], ["gpu.json"])
            self.assertEqual(gpu_probe.kinds(json.loads(path.read_text())), ["nvidia"])


if __name__ == "__main__":
    unittest.main()
