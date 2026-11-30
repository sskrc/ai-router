"""scripts/setup/lxd_gpu_devices.py: whether a container already has the GPU
devices the setup would give it, so a setup run leaves a running container
alone when they are the same (lxd-keep-running-2026-11-30.md).

    python3 -m unittest discover -s scripts/tests
"""
import importlib.util
import json
import subprocess
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "setup/lxd_gpu_devices.py"
SPEC = importlib.util.spec_from_file_location("lxd_gpu_devices", SCRIPT)
lxd_gpu_devices = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(lxd_gpu_devices)

PROXY = {"type": "proxy", "listen": "tcp:0.0.0.0:28190", "connect": "tcp:127.0.0.1:18403"}


def gpu(device_id, mode="0666"):
    return {"gputype": "physical", "id": device_id, "mode": mode, "type": "gpu"}


def instance(**devices):
    return {"devices": {"ai_router": PROXY, **devices}}


class SameTest(unittest.TestCase):
    def test_the_devices_the_setup_wrote_are_the_same(self):
        # As LXD returns it for a container the setup gave all NVIDIA GPUs (the dev one).
        self.assertTrue(lxd_gpu_devices.same(instance(gpu=gpu("nvidia.com/gpu=all")), ["nvidia.com/gpu=all"]))
        two = instance(gpu=gpu("nvidia.com/gpu=0"), gpu1=gpu("amd.com/gpu=all"))
        self.assertTrue(lxd_gpu_devices.same(two, ["nvidia.com/gpu=0", "amd.com/gpu=all"]))

    def test_no_gpu_wanted_and_none_there_is_the_same(self):
        self.assertTrue(lxd_gpu_devices.same(instance(), []))
        self.assertTrue(lxd_gpu_devices.same({}, []))

    def test_anything_else_differs(self):
        cases = {
            "another id": (instance(gpu=gpu("nvidia.com/gpu=0")), ["nvidia.com/gpu=all"]),
            "another mode": (instance(gpu=gpu("nvidia.com/gpu=all", mode="0660")), ["nvidia.com/gpu=all"]),
            "a gpu left over": (instance(gpu=gpu("nvidia.com/gpu=0"), gpu1=gpu("nvidia.com/gpu=1")), ["nvidia.com/gpu=0"]),
            "a stale gpu127": (instance(gpu=gpu("nvidia.com/gpu=0"), gpu127=gpu("nvidia.com/gpu=1")), ["nvidia.com/gpu=0"]),
            "one missing": (instance(gpu=gpu("nvidia.com/gpu=0")), ["nvidia.com/gpu=0", "amd.com/gpu=all"]),
            "the order turned round": (instance(gpu=gpu("amd.com/gpu=all"), gpu1=gpu("nvidia.com/gpu=0")), ["nvidia.com/gpu=0", "amd.com/gpu=all"]),
            "a gpu but none wanted": (instance(gpu=gpu("nvidia.com/gpu=all")), []),
            "none but one wanted": (instance(), ["nvidia.com/gpu=all"]),
            "another key on it": (instance(gpu={**gpu("nvidia.com/gpu=all"), "gid": "44"}), ["nvidia.com/gpu=all"]),
        }
        for name, (found, ids) in cases.items():
            with self.subTest(name):
                self.assertFalse(lxd_gpu_devices.same(found, ids))

    def test_other_devices_are_not_looked_at(self):
        # Only the names the setup writes and removes: gpu, gpu1 … gpu127.
        found = instance(gpu=gpu("nvidia.com/gpu=all"), gpu128=gpu("x"), gpu01=gpu("x"), gpux=gpu("x"))
        self.assertTrue(lxd_gpu_devices.same(found, ["nvidia.com/gpu=all"]))

    def test_the_exit_status_is_the_answer(self):
        def run(found, *ids):
            return subprocess.run([sys.executable, "-I", str(SCRIPT), "same", *ids], input=json.dumps(found), text=True).returncode

        self.assertEqual(run(instance(gpu=gpu("nvidia.com/gpu=all")), "nvidia.com/gpu=all"), 0)
        self.assertEqual(run(instance(gpu=gpu("nvidia.com/gpu=all"))), 1)


if __name__ == "__main__":
    unittest.main()
