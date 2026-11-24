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
        # AR-104: a process is one family by construction; an
        # ensure_loaded once made the OCR process load InsightFace and the face
        # process YomiToku.
        fakes = self.runtimes()
        for family, part in (("yomitoku", OCR), ("face", FACE), ("clip", CLIP)):
            client = TestClient(main.create_app(family))
            payload = client.get("/api/ai/status").json()
            # Whether the model is in memory is said at the top level too.
            self.assertEqual(payload, {"status": "ok", **part, "loaded": False, "vram_bytes": None}, family)
            client.get("/api/ai/status?ensure_loaded=true&device=cuda:1")
            # A plain status poll does not load; ensure_loaded does,
            # with the OCR device the backend sent.
            self.assertEqual(fakes[family].status_calls, [(False, None), (True, "cuda:1")], family)
        for family, fake in fakes.items():
            self.assertEqual(len(fake.status_calls), 2, family)

    def test_status_says_what_a_loaded_model_takes_of_the_gpu(self):
        # The AI-Router's arbiter loads models together by it; an unloaded
        # model takes nothing, and the process is not asked.
        fakes = self.runtimes()
        client = TestClient(main.create_app("face"))
        with patch.object(main.vram_meter, "bytes", return_value=3 * 1024**3) as asked:
            self.assertIsNone(client.get("/api/ai/status").json()["vram_bytes"])
            asked.assert_not_called()
            fakes["face"].in_memory = True
            self.assertEqual(client.get("/api/ai/status").json()["vram_bytes"], 3 * 1024**3)
        with patch.object(main.vram_meter, "bytes", return_value=None):
            self.assertIsNone(client.get("/api/ai/status").json()["vram_bytes"], "a machine that cannot tell")

    def test_the_meter_reads_this_process_by_the_numbers_it_has_when_none_is_learned(self):
        import ai_worker_common as common

        apps = {4242: 3072 * 1024 * 1024, 9999: 512 * 1024 * 1024}
        with patch.object(common, "_own_pids", return_value={4242, 7}):
            self.assertEqual(common.VramMeter(lambda: apps).bytes(), 3072 * 1024 * 1024, "the other process is not ours")
        with patch.object(common, "_own_pids", return_value={1}):
            self.assertIsNone(common.VramMeter(lambda: apps).bytes(), "not in the driver's view")
        self.assertIsNone(common.VramMeter(lambda: None).bytes(), "no nvidia-smi")

    def test_the_meter_finds_its_process_by_what_changed_in_the_drivers_list_around_a_load(self):
        import ai_worker_common as common

        GB = 1024**3
        listed = {10: GB}
        meter = common.VramMeter(lambda: dict(listed))
        with patch.object(common, "_own_pids", return_value={1}):  # another PID namespace
            before = meter.snapshot()
            self.assertEqual(before, {10: GB})
            listed[30] = 2 * GB
            meter.learn(before, loading=True)
            self.assertEqual(meter.bytes(), 2 * GB, "the one process that joined")
            listed[30] = 3 * GB
            self.assertEqual(meter.bytes(), 3 * GB, "its figure now, not the one of the load")
            # A later load with the context still there: the number is kept, even
            # if another process joins in that moment.
            before = meter.snapshot()
            listed[40] = GB
            meter.learn(before, loading=True)
            self.assertEqual(meter.bytes(), 3 * GB)
            # The process went away (a child stopped at unload): nothing is said
            # until the next load finds the new one.
            del listed[30]
            self.assertIsNone(meter.bytes())
            before = meter.snapshot()
            listed[50] = 4 * GB
            meter.learn(before, loading=True)
            self.assertEqual(meter.bytes(), 4 * GB)

    def test_a_load_that_made_a_process_take_more_names_it_though_it_was_listed_already(self):
        import ai_worker_common as common

        GB = 1024**3
        listed = {10: GB, 20: GB}
        meter = common.VramMeter(lambda: dict(listed))
        with patch.object(common, "_own_pids", return_value={1}):
            before = meter.snapshot()
            listed[20] = 3 * GB  # the context was there from an earlier load
            listed[10] = GB + 1024  # noise under the threshold
            meter.learn(before, loading=True)
            self.assertEqual(meter.bytes(), 3 * GB)

    def test_two_candidates_at_once_are_narrowed_by_the_next_change_and_nothing_is_said_before(self):
        import ai_worker_common as common

        GB = 1024**3
        listed = {10: 1}
        meter = common.VramMeter(lambda: dict(listed))
        with patch.object(common, "_own_pids", return_value={1}):
            before = meter.snapshot()
            listed.update({20: 5 * GB, 30: 6 * GB})  # ours and another service's
            meter.learn(before, loading=True)
            self.assertIsNone(meter.bytes(), "which of the two is ours is not known")
            # Our unload frees memory of one of them only.
            before = meter.snapshot()
            listed[20] = GB
            meter.learn(before, loading=False)
            self.assertEqual(meter.bytes(), GB, "the one that gave memory back is ours")
            self.assertTrue(meter.known)
            # A later change of another's does not move it.
            before = meter.snapshot()
            listed[30] = 2 * GB
            meter.learn(before, loading=False)
            self.assertEqual(meter.bytes(), GB)

    def test_a_model_that_did_not_load_or_a_driver_that_cannot_be_asked_learns_nothing(self):
        import ai_worker_common as common

        listed = {10: 1}
        meter = common.VramMeter(lambda: dict(listed))
        with patch.object(common, "_own_pids", return_value={1}):
            before = meter.snapshot()
            meter.learn(before, loading=True)
            self.assertIsNone(meter.bytes(), "nothing changed (a model on the CPU)")
            self.assertIsNone(common.VramMeter(lambda: None).snapshot(), "no driver to ask")
            meter.learn(None, loading=True)
            self.assertFalse(meter.known)

    def test_a_request_that_loads_the_model_teaches_the_meter(self):
        import ai_worker_common as common

        fakes = self.runtimes()
        listed = {10: 1024**3}
        meter = common.VramMeter(lambda: dict(listed))
        original = fakes["face"].load

        def load_and_join(device=None):
            original(device)
            listed[77] = 5 * 1024**3

        fakes["face"].load = load_and_join
        client = TestClient(main.create_app("face"))
        with patch.object(main, "vram_meter", meter), patch.object(common, "_own_pids", return_value={1}):
            self.assertIsNone(client.get("/api/ai/status").json()["vram_bytes"])
            client.post("/api/ai/load")
            self.assertEqual(client.get("/api/ai/status").json()["vram_bytes"], 5 * 1024**3)

    def test_an_unload_teaches_the_meter_only_while_it_does_not_know(self):
        import ai_worker_common as common

        GB = 1024**3
        fakes = self.runtimes()
        listed = {10: GB, 77: 5 * GB}
        asked = []
        meter = common.VramMeter(lambda: asked.append(1) or dict(listed))
        original = fakes["face"].unload

        def unload_and_shrink():
            original()
            listed[77] = GB

        fakes["face"].unload = unload_and_shrink
        client = TestClient(main.create_app("face"))
        fakes["face"].in_memory = True
        with patch.object(main, "vram_meter", meter), patch.object(common, "_own_pids", return_value={1}):
            client.post("/api/ai/unload")
            self.assertTrue(meter.known)
            fakes["face"].in_memory = True
            asked.clear()
            client.post("/api/ai/unload")
            self.assertEqual(asked, [], "known: the driver is not asked around an unload")

    def test_load_and_unload_reach_the_familys_runtime_only(self):
        fakes = self.runtimes()
        client = TestClient(main.create_app("face"))
        self.assertEqual(client.post("/api/ai/load?device=cpu").json(), {"status": "ok"})
        self.assertEqual(client.post("/api/ai/unload").json(), {"status": "ok"})
        self.assertEqual((fakes["face"].loads, fakes["face"].unloads), (["cpu"], 1))
        self.assertEqual((fakes["clip"].loads, fakes["clip"].unloads, fakes["yomitoku"].unloads), ([], 0, 0))

    def test_an_ocr_load_that_fails_is_an_error_not_ok(self):
        # The status call answers a failed load as a state; POST /api/ai/load
        # must not, or the caller warms nothing and is told "ok"
        # (issue-audit-fixes-2026-11-24.md).
        def broken(_provider, _device):
            raise RuntimeError("CUDA out of memory")

        with patch.object(ocr_worker, "runtime", ocr_worker.RuntimeManager()), patch.object(
            ocr_worker.YomitokuOcrProvider, "_load_on_device", broken
        ), patch.object(ocr_worker, "log_info"), patch.object(main, "log_error"):
            client = TestClient(main.create_app("yomitoku"))
            response = client.post("/api/ai/load?device=cpu")
            self.assertEqual(response.status_code, 500, response.text)
            self.assertIn("CUDA out of memory", response.json()["detail"])
            status = client.get("/api/ai/status?ensure_loaded=true&device=cpu").json()
            self.assertEqual((status["ocr"]["status"], status["loaded"]), ("error", False))

    def test_an_ocr_load_marks_the_model_used(self):
        def fine(provider, device):
            provider.analyzer = object()

        manager = ocr_worker.RuntimeManager()
        with patch.object(ocr_worker.YomitokuOcrProvider, "_load_on_device", fine):
            manager.load("cpu")
        self.assertTrue(manager.loaded())
        self.assertTrue(manager.loaded_once(), "the idle reaper counts from this load")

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
