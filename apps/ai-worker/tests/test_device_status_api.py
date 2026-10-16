import os
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from fastapi.testclient import TestClient

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import main  # noqa: E402
from ai_worker_common import resolve_yomitoku_device  # noqa: E402


class FakeRuntime:
    def __init__(self):
        self.calls = []

    def ocr_status(self, ensure_loaded: bool = False) -> dict:
        self.calls.append(ensure_loaded)
        return {
            "provider": "yomitoku",
            "configured_device": "cuda",
            "device": "cuda",
            "actual_device": "cuda",
            "loaded": True,
            "supported_devices": ["cuda", "cpu"],
            "status": "ready",
            "error": None,
        }


class FakeFaceRuntime:
    def __init__(self):
        self.calls = []
        self.embedding_loads = 0

    def face_status(self, ensure_loaded: bool = False) -> dict:
        self.calls.append(ensure_loaded)
        return {
            "provider": "insightface",
            "backend": "insightface",
            "device": "openvino",
            "loaded": True,
            "detector_model": "buffalo_l",
            "execution_provider": "OpenVINOExecutionProvider",
            "execution_providers": ["OpenVINOExecutionProvider", "CPUExecutionProvider"],
            "ctx_id": -1,
            "det_size": 640,
            "error": None,
        }

    def _load_embedding_model(self, force_fp32: bool = False) -> None:
        self.embedding_loads += 1

    def embedding_status(self) -> dict:
        return {
            "provider": "clip",
            "model": "google/siglip2-base-patch16-256",
            "device": "cuda",
            "loaded": True,
            "dimension": 768,
            "text_encoder": True,
        }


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

    def test_device_status_endpoint_reports_ocr_and_face_runtime_devices(self):
        fake_runtime = FakeRuntime()
        fake_face_runtime = FakeFaceRuntime()
        client = TestClient(main.app)

        with (
            patch.object(main, "INTERNAL_API_TOKEN", "test-token"),
            patch.object(main, "refresh_worker_runtime", return_value=None),
            patch.object(main, "runtime", fake_runtime),
            patch.object(main, "face_runtime", fake_face_runtime),
        ):
            # Plain status polls must not force models into memory.
            response = client.get("/api/ai/device-status", headers={"X-Internal-Token": "test-token"})
            self.assertEqual(response.status_code, 200)
            payload = response.json()
            self.assertEqual(payload["status"], "ok")
            self.assertEqual(payload["ocr"]["provider"], "yomitoku")
            self.assertEqual(payload["ocr"]["device"], "cuda")
            self.assertEqual(payload["ocr"]["actual_device"], "cuda")
            self.assertEqual(payload["face"]["provider"], "insightface")
            self.assertEqual(payload["face"]["device"], "openvino")
            self.assertEqual(payload["face"]["execution_provider"], "OpenVINOExecutionProvider")
            # The backend reads the vector width and the text tower from here.
            self.assertEqual(payload["image_embedding"]["dimension"], 768)
            self.assertTrue(payload["image_embedding"]["text_encoder"])
            self.assertEqual(fake_runtime.calls, [False])
            self.assertEqual(fake_face_runtime.calls, [False])
            self.assertEqual(fake_face_runtime.embedding_loads, 0)

            # The benchmark warmup opts into loading via ensure_loaded=true.
            response = client.get(
                "/api/ai/status?ensure_loaded=true",
                headers={"X-Internal-Token": "test-token"},
            )
            self.assertEqual(response.status_code, 200)
            payload = response.json()
            self.assertEqual(payload["status"], "ok")
            self.assertEqual(fake_runtime.calls, [False, True])
            self.assertEqual(fake_face_runtime.calls, [False, True])
            # ensure_loaded=true is the one caller allowed to warm the
            # embedding model, so its dimension can be reported.
            self.assertEqual(fake_face_runtime.embedding_loads, 1)

    def test_a_single_family_process_reports_and_loads_only_its_own_models(self):
        # AR-104: the benchmark's ensure_loaded made the OCR process load
        # InsightFace and the face process YomiToku.
        fake_runtime = FakeRuntime()
        fake_face_runtime = FakeFaceRuntime()
        client = TestClient(main.app)

        with (
            patch.object(main, "INTERNAL_API_TOKEN", "test-token"),
            patch.object(main, "AI_WORKER_MODE", "yomitoku"),
            patch.object(main, "refresh_worker_runtime", return_value=None),
            patch.object(main, "runtime", fake_runtime),
            patch.object(main, "face_runtime", fake_face_runtime),
        ):
            response = client.get(
                "/api/ai/status?ensure_loaded=true",
                headers={"X-Internal-Token": "test-token"},
            )
            self.assertEqual(response.status_code, 200)
            payload = response.json()
            self.assertEqual(payload["ocr"]["provider"], "yomitoku")
            self.assertNotIn("face", payload)
            self.assertNotIn("image_embedding", payload)
            self.assertEqual(fake_runtime.calls, [True])
            self.assertEqual(fake_face_runtime.calls, [])
            self.assertEqual(fake_face_runtime.embedding_loads, 0)

        with (
            patch.object(main, "INTERNAL_API_TOKEN", "test-token"),
            patch.object(main, "AI_WORKER_MODE", "face"),
            patch.object(main, "refresh_worker_runtime", return_value=None),
            patch.object(main, "runtime", fake_runtime),
            patch.object(main, "face_runtime", fake_face_runtime),
        ):
            payload = client.get(
                "/api/ai/status?ensure_loaded=true",
                headers={"X-Internal-Token": "test-token"},
            ).json()
            self.assertNotIn("ocr", payload)
            self.assertEqual(payload["face"]["provider"], "insightface")
            self.assertEqual(fake_runtime.calls, [True])
            self.assertEqual(fake_face_runtime.calls, [True])
            self.assertEqual(fake_face_runtime.embedding_loads, 0)


class UnloadEndpointTests(unittest.TestCase):
    def test_unload_endpoint_unloads_all_models(self):
        calls = []

        class FakeOcrProvider:
            def unload(self):
                calls.append("ocr")

        class FakeOcrRuntime:
            ocr_provider = FakeOcrProvider()

        class FakeFace:
            def unload_face(self):
                calls.append("face")

            def unload_embedding(self):
                calls.append("embedding")

        client = TestClient(main.app)
        with (
            patch.object(main, "INTERNAL_API_TOKEN", "test-token"),
            patch.object(main, "runtime", FakeOcrRuntime()),
            patch.object(main, "face_runtime", FakeFace()),
        ):
            response = client.post(
                "/api/ai/unload", headers={"X-Internal-Token": "test-token"}
            )
            self.assertEqual(response.status_code, 200)
            self.assertEqual(response.json(), {"status": "ok"})
            self.assertEqual(sorted(calls), ["embedding", "face", "ocr"])

            response = client.post("/api/ai/unload")
            self.assertEqual(response.status_code, 403)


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
