import json
import os
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from fastapi.testclient import TestClient

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))

import table_env  # noqa: E402

table_env.install()  # the worker's settings: the table's defaults

import clip_worker  # noqa: E402
import face_worker  # noqa: E402
import main  # noqa: E402
import ocr_worker  # noqa: E402
from ai_worker_common import resolve_yomitoku_device  # noqa: E402


ROOT = Path(__file__).resolve().parents[3]


class FakeFamilyRuntime:
    """A family's runtime: what it was asked, and its status."""

    def __init__(self, part: dict):
        self.part = part
        self.status_calls: list = []
        self.loads: list = []
        self.unloads = 0
        self.in_memory = False

    def status(self, ensure_loaded: bool = False, device=None) -> dict:
        self.status_calls.append((ensure_loaded, device))
        if ensure_loaded:
            self.in_memory = True
        return dict(self.part)

    def load(self, device=None) -> None:
        self.loads.append(device)
        self.in_memory = True

    def unload(self) -> None:
        self.unloads += 1
        self.in_memory = False

    def loaded(self) -> bool:
        return self.in_memory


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
            payload = client.get("/api/ai/status").json()
            # Whether the model is in memory is said at the top level too.
            self.assertEqual(payload, {"status": "ok", **part, "loaded": False, "vram_bytes": None}, family)
            client.get("/api/ai/status?ensure_loaded=true&device=cuda:1")
            # A plain status poll does not load; the benchmark's warmup does,
            # with the OCR device the backend sent.
            self.assertEqual(fakes[family].status_calls, [(False, None), (True, "cuda:1")], family)
        for family, fake in fakes.items():
            self.assertEqual(len(fake.status_calls), 2, family)

    def test_status_says_what_a_loaded_model_takes_of_the_gpu(self):
        # The AI-Router's arbiter loads models together by it; an unloaded
        # model takes nothing, and the process is not asked.
        fakes = self.runtimes()
        client = TestClient(main.create_app("face"))
        with patch.object(main, "process_vram_bytes", return_value=3 * 1024**3) as asked:
            self.assertIsNone(client.get("/api/ai/status").json()["vram_bytes"])
            asked.assert_not_called()
            fakes["face"].in_memory = True
            self.assertEqual(client.get("/api/ai/status").json()["vram_bytes"], 3 * 1024**3)
        with patch.object(main, "process_vram_bytes", return_value=None):
            self.assertIsNone(client.get("/api/ai/status").json()["vram_bytes"], "a machine that cannot tell")

    def test_process_vram_is_the_drivers_figure_for_this_process_only(self):
        import ai_worker_common as common

        output = "4242, 2048\n9999, 512\n4242, 1024\n"
        result = SimpleNamespace(stdout=output)
        with patch.dict(sys.modules, {"pynvml": None}), patch.object(common, "_own_pids", return_value={4242, 7}):
            with patch.object(common.subprocess, "run", return_value=result):
                # Two devices, one process: the sum; the other process is not ours.
                self.assertEqual(common.process_vram_bytes(), 3072 * 1024 * 1024)
            with patch.object(common, "_own_pids", return_value={1}):
                with patch.object(common.subprocess, "run", return_value=result):
                    self.assertIsNone(common.process_vram_bytes(), "not in the driver's view")
            with patch.object(common.subprocess, "run", side_effect=FileNotFoundError):
                self.assertIsNone(common.process_vram_bytes(), "no nvidia-smi")

    def test_load_and_unload_reach_the_familys_runtime_only(self):
        fakes = self.runtimes()
        client = TestClient(main.create_app("face"))
        self.assertEqual(client.post("/api/ai/load?device=cpu").json(), {"status": "ok"})
        self.assertEqual(client.post("/api/ai/unload").json(), {"status": "ok"})
        self.assertEqual((fakes["face"].loads, fakes["face"].unloads), (["cpu"], 1))
        self.assertEqual((fakes["clip"].loads, fakes["clip"].unloads, fakes["yomitoku"].unloads), ([], 0, 0))

    def test_each_family_keeps_the_lifecycle_the_shared_example_gives(self):
        # docs/ai-service-lifecycle.json: the Rust whisper service
        # (core/src/whisper_service) is tested against the same example. The
        # two implementations stay two; the agreement is the example
        # (ai-worker-lifecycle-contract-2026-10-30.md).
        contract = json.loads((ROOT / "docs" / "ai-service-lifecycle.json").read_text(encoding="utf-8"))
        self.assertGreaterEqual(len(contract["scenarios"]), 3, "the example lost its scenarios")
        for family in ("yomitoku", "face", "clip"):
            for scenario in contract["scenarios"]:
                label = f"{family}: {scenario['name']}"
                fakes = self.runtimes()
                fakes[family].in_memory = scenario["initially"]["loaded"]
                loads_before = len(fakes[family].loads)
                client = TestClient(main.create_app(family))
                for step in scenario["steps"]:
                    request = step["request"]
                    response = {
                        "status": lambda: client.get("/api/ai/status"),
                        "load": lambda: client.post("/api/ai/load"),
                        "unload": lambda: client.post("/api/ai/unload"),
                    }[request]()
                    self.assertEqual(response.status_code, 200, f"{label}: {request}")
                    body = response.json()
                    for field, value in step["expect"].items():
                        self.assertEqual(body.get(field), value, f"{label}: {request}: {field} in {body}")
                    if request == "status":
                        self.assertIsInstance(body["loaded"], bool, label)
                        self.assertIsInstance(body.get("busy", False), bool, label)
                self.assertEqual(fakes[family].in_memory, scenario["finally"]["loaded"], label)
                if scenario["name"] == "poll_does_not_load":
                    self.assertEqual(len(fakes[family].loads), loads_before, label)

    def test_an_unknown_family_is_refused(self):
        with self.assertRaises(ValueError):
            main.create_app("all")


class IdleRestartConfigTests(unittest.TestCase):
    def test_the_restart_limits_are_the_settings(self):
        from ai_worker_common import WorkerSettings, use_settings

        env = {**table_env.worker_environment(), "AI_WORKER_IDLE_RESTART_SECONDS": "900", "AI_WORKER_MAX_IDLE_RSS_MB": "0"}
        try:
            use_settings(WorkerSettings.read(env))
            self.assertEqual(main.idle_restart_seconds(), 900)
            self.assertEqual(main.max_idle_rss_mb(), 0)
        finally:
            table_env.install()
        self.assertEqual(main.idle_restart_seconds(), 600)


if __name__ == "__main__":
    unittest.main()
