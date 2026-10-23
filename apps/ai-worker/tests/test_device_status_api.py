import os
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from fastapi.testclient import TestClient

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import clip_worker  # noqa: E402
import face_worker  # noqa: E402
import main  # noqa: E402
import ocr_worker  # noqa: E402
from ai_worker_common import resolve_yomitoku_device  # noqa: E402


class FakeFamilyRuntime:
    """A family's runtime: what it was asked, and its status."""

    def __init__(self, part: dict):
        self.part = part
        self.status_calls: list = []
        self.loads: list = []
        self.unloads = 0

    def status(self, ensure_loaded: bool = False, device=None) -> dict:
        self.status_calls.append((ensure_loaded, device))
        return dict(self.part)

    def load(self, device=None) -> None:
        self.loads.append(device)

    def unload(self) -> None:
        self.unloads += 1

    def loaded(self) -> bool:
        return len(self.status_calls) > 1


OCR = {"ocr": {"provider": "yomitoku", "device": "cuda", "actual_device": "cuda"}}
FACE = {"face": {"provider": "insightface", "device": "cuda", "execution_provider": "CUDAExecutionProvider"}}
CLIP = {"image_embedding": {"provider": "clip", "dimension": 768, "text_encoder": True}}


class DeviceStatusApiTests(unittest.TestCase):
    def test_resolve_yomitoku_device_limits_to_cuda_or_cpu(self):
        fake_torch_cuda = SimpleNamespace(cuda=SimpleNamespace(is_available=lambda: True))
        with patch.dict(sys.modules, {"torch": fake_torch_cuda}):
            with patch("ai_worker_common.pick_cuda_device", return_value=None):
                self.assertEqual(resolve_yomitoku_device("auto"), "cuda")
                self.assertEqual(resolve_yomitoku_device("cuda"), "cuda")
            self.assertEqual(resolve_yomitoku_device("cuda:0"), "cuda:0")
            self.assertEqual(resolve_yomitoku_device("mps"), "cpu")
            self.assertEqual(resolve_yomitoku_device("xpu"), "cpu")

        fake_torch_cpu = SimpleNamespace(cuda=SimpleNamespace(is_available=lambda: False))
        with patch.dict(sys.modules, {"torch": fake_torch_cpu}):
            self.assertEqual(resolve_yomitoku_device("auto"), "cpu")
            self.assertEqual(resolve_yomitoku_device("cuda"), "cpu")

    def test_resolve_yomitoku_device_picks_gpu_with_most_free_vram(self):
        fake_torch_cuda = SimpleNamespace(cuda=SimpleNamespace(is_available=lambda: True))
        with patch.dict(sys.modules, {"torch": fake_torch_cuda}):
            with patch("ai_worker_common.pick_cuda_device", return_value=1):
                self.assertEqual(resolve_yomitoku_device("auto"), "cuda:1")
                self.assertEqual(resolve_yomitoku_device("cuda"), "cuda:1")
            # An explicit index always wins over the free-VRAM pick.
            self.assertEqual(resolve_yomitoku_device("cuda:1"), "cuda:1")

    def runtimes(self):
        fakes = {"yomitoku": FakeFamilyRuntime(OCR), "face": FakeFamilyRuntime(FACE), "clip": FakeFamilyRuntime(CLIP)}
        patches = [
            patch.object(main, "INTERNAL_API_TOKEN", "test-token"),
            patch.object(ocr_worker, "runtime", fakes["yomitoku"]),
            patch.object(face_worker, "face_runtime", fakes["face"]),
            patch.object(clip_worker, "clip_runtime", fakes["clip"]),
        ]
        for item in patches:
            item.start()
            self.addCleanup(item.stop)
        return fakes

    def test_each_family_reports_and_loads_only_its_own_model(self):
        # AR-104: a process is one family by construction; the benchmark's
        # ensure_loaded made the OCR process load InsightFace and the face
        # process YomiToku.
        fakes = self.runtimes()
        for family, part in (("yomitoku", OCR), ("face", FACE), ("clip", CLIP)):
            client = TestClient(main.create_app(family))
            payload = client.get("/api/ai/status", headers={"X-Internal-Token": "test-token"}).json()
            # Whether the model is in memory is said at the top level too.
            self.assertEqual(payload, {"status": "ok", **part, "loaded": False}, family)
            client.get("/api/ai/status?ensure_loaded=true&device=cuda:1", headers={"X-Internal-Token": "test-token"})
            # A plain status poll does not load; the benchmark's warmup does,
            # with the OCR device the backend sent.
            self.assertEqual(fakes[family].status_calls, [(False, None), (True, "cuda:1")], family)
        for family, fake in fakes.items():
            self.assertEqual(len(fake.status_calls), 2, family)

    def test_load_and_unload_reach_the_familys_runtime_only(self):
        fakes = self.runtimes()
        client = TestClient(main.create_app("face"))
        headers = {"X-Internal-Token": "test-token"}
        self.assertEqual(client.post("/api/ai/load?device=cpu", headers=headers).json(), {"status": "ok"})
        self.assertEqual(client.post("/api/ai/unload", headers=headers).json(), {"status": "ok"})
        self.assertEqual((fakes["face"].loads, fakes["face"].unloads), (["cpu"], 1))
        self.assertEqual((fakes["clip"].loads, fakes["clip"].unloads, fakes["yomitoku"].unloads), ([], 0, 0))
        self.assertEqual(client.post("/api/ai/unload").status_code, 403)

    def test_an_unknown_family_is_refused(self):
        with self.assertRaises(ValueError):
            main.create_app("all")


class IdleRestartConfigTests(unittest.TestCase):
    def test_idle_restart_seconds_env_parsing(self):
        with patch.dict(os.environ, {"AI_WORKER_IDLE_RESTART_SECONDS": "0"}):
            self.assertEqual(main.idle_restart_seconds(), 0)
        with patch.dict(os.environ, {"AI_WORKER_IDLE_RESTART_SECONDS": "900"}):
            self.assertEqual(main.idle_restart_seconds(), 900)
        with patch.dict(os.environ, {"AI_WORKER_IDLE_RESTART_SECONDS": "bogus"}):
            self.assertEqual(main.idle_restart_seconds(), 600)
        with patch.dict(os.environ, {}, clear=False):
            os.environ.pop("AI_WORKER_IDLE_RESTART_SECONDS", None)
            self.assertEqual(main.idle_restart_seconds(), 600)


if __name__ == "__main__":
    unittest.main()
