"""The separator service's side of the ``separation`` protocol
(docs/ai-service-protocols.md): the models, a job per separation, its stems,
its deletion, and its refusals in the protocol's shape. The model is a stand-in
engine in a real engine process (fake_separator_engine.py), so the job, the
pipe and the kill on delete are the real code, and the tests load no model."""

import json
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

from fastapi.testclient import TestClient

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))

import table_env  # noqa: E402

table_env.install()  # the worker's settings: the table's defaults
sys.path.insert(0, str(Path(__file__).resolve().parent))

import fake_separator_engine  # noqa: E402
import main  # noqa: E402
import separator_worker  # noqa: E402

MODEL = "UVR-MDX-NET-Inst_HQ_3"


def wav(extra: bytes = b"") -> bytes:
    return b"RIFF" + (36).to_bytes(4, "little") + b"WAVEfmt " + b"\0" * 16 + b"data" + b"\0\0\0\0" + extra


class SeparatorApiTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: shutil.rmtree(self.root, ignore_errors=True))
        (self.root / "models").mkdir()
        (self.root / "models" / "UVR-MDX-NET-Inst_HQ_3.onnx").write_bytes(b"model")
        self.runtime = separator_worker.SeparatorRuntime()
        self.addCleanup(self.runtime._stop_engine)
        self.client = TestClient(main.create_app("separator"))
        for item in [
            patch.object(separator_worker, "separator_runtime", self.runtime),
            patch.object(separator_worker, "MODEL_DIR", self.root / "models"),
            patch.object(separator_worker, "JOBS_DIR", self.root / "jobs"),
            patch.object(separator_worker, "ENGINE_SCRIPT", Path(fake_separator_engine.__file__)),
        ]:
            item.start()
            self.addCleanup(item.stop)

    def separate(self, audio: bytes, **options):
        options = {"model": MODEL} | options
        return self.client.post(
            "/api/ai/separate",
            files={"audio": ("audio.wav", audio, "audio/wav")},
            data={"options": json.dumps(options)},
        )

    def until(self, job_id: str, states: set[str], seconds: float = 30.0) -> dict:
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            job = self.client.get(f"/api/ai/jobs/{job_id}").json()
            if job["state"] in states:
                return job
            time.sleep(0.05)
        self.fail(f"the job never reached {states}")

    def test_the_models_are_those_whose_files_the_setup_put_in_place(self):
        models = self.client.get("/api/ai/models").json()["models"]
        self.assertEqual([(model["id"], model["stems"]) for model in models], [(MODEL, ["vocals", "instrumental"])])
        (self.root / "models" / "UVR-MDX-NET-Inst_HQ_3.onnx").unlink()
        self.assertEqual(self.client.get("/api/ai/models").json()["models"], [])
        self.assertEqual(self.separate(wav()).status_code, 422)

    def test_a_job_runs_and_each_stem_is_fetched_then_the_job_is_deleted(self):
        response = self.separate(wav(b"song"))
        self.assertEqual(response.status_code, 202, response.text)
        job = response.json()["job"]
        self.assertRegex(job["id"], r"^[A-Za-z0-9_-]{1,64}$")
        done = self.until(job["id"], {"done", "failed"})
        self.assertEqual(done["state"], "done", done)
        self.assertEqual([output["name"] for output in done["outputs"]], ["vocals", "instrumental"])
        for index, output in enumerate(done["outputs"]):
            fetched = self.client.get(f"/api/ai/jobs/{job['id']}/outputs/{index}")
            self.assertEqual((fetched.status_code, fetched.headers["content-type"]), (200, "audio/wav"))
            self.assertEqual(len(fetched.content), output["bytes"])
            self.assertTrue(fetched.content.endswith(b"Vocals" if output["name"] == "vocals" else b"Instrumental"))
        self.assertEqual(self.client.get(f"/api/ai/jobs/{job['id']}/outputs/2").status_code, 404)
        self.assertEqual(self.client.delete(f"/api/ai/jobs/{job['id']}").status_code, 204)
        self.assertEqual(self.client.get(f"/api/ai/jobs/{job['id']}").status_code, 404)
        self.assertEqual(list((self.root / "jobs").glob("*/input.wav")), [], "the input is not kept")

    def test_only_the_stems_asked_for_are_kept(self):
        job = self.separate(wav(b"song"), stems=["instrumental"]).json()["job"]
        done = self.until(job["id"], {"done", "failed"})
        self.assertEqual([output["name"] for output in done["outputs"]], ["instrumental"])
        self.assertEqual(sorted(path.name for path in (self.root / "jobs" / job["id"]).iterdir()), ["instrumental.wav"])

    def test_a_failed_job_says_why_and_the_next_one_still_runs(self):
        failed = self.until(self.separate(wav(b"FAIL")).json()["job"]["id"], {"done", "failed"})
        self.assertEqual((failed["state"], failed["error"]["code"]), ("failed", "failed"))
        self.assertIn("out of memory", failed["error"]["message"])
        self.assertEqual(failed["outputs"], [])
        again = self.until(self.separate(wav(b"song")).json()["job"]["id"], {"done", "failed"})
        self.assertEqual(again["state"], "done")

    def test_a_delete_stops_the_running_job_and_the_engine_with_it(self):
        job = self.separate(wav(b"SLOW")).json()["job"]
        self.until(job["id"], {"running"})
        self.assertEqual(self.separate(wav()).status_code, 409, "one job at a time")
        self.assertTrue(self.runtime.busy())
        started = time.monotonic()
        self.assertEqual(self.client.delete(f"/api/ai/jobs/{job['id']}").status_code, 204)
        self.assertLess(time.monotonic() - started, 15)
        self.assertFalse(self.runtime.loaded(), "the engine process is gone")
        self.assertFalse(self.runtime.busy())
        self.assertFalse((self.root / "jobs" / job["id"]).exists())
        self.assertEqual(self.client.delete(f"/api/ai/jobs/{job['id']}").status_code, 404)
        # And the next one starts a new engine.
        self.assertEqual(self.until(self.separate(wav(b"song")).json()["job"]["id"], {"done", "failed"})["state"], "done")

    def engine_files(self, job_id: str) -> list:
        return list((self.root / "jobs" / "engine").glob(f"{job_id}-*"))

    def test_a_failed_job_leaves_no_stem_the_engine_made(self):
        # The stems are the user's audio (issue-audit-fixes-2026-11-24.md).
        failed = self.until(self.separate(wav(b"PARTIAL FAIL")).json()["job"]["id"], {"done", "failed"})
        self.assertEqual(failed["state"], "failed")
        # The state is set before the engine is stopped and its files go.
        deadline = time.monotonic() + 15
        while self.engine_files(failed["id"]) and time.monotonic() < deadline:
            time.sleep(0.05)
        self.assertEqual(self.engine_files(failed["id"]), [])

    def test_a_deleted_job_leaves_no_stem_the_engine_made(self):
        job = self.separate(wav(b"PARTIAL SLOW")).json()["job"]
        deadline = time.monotonic() + 30
        while not self.engine_files(job["id"]):
            self.assertLess(time.monotonic(), deadline, "the engine never wrote its first stem")
            time.sleep(0.05)
        self.assertEqual(self.client.delete(f"/api/ai/jobs/{job['id']}").status_code, 204)
        self.assertEqual(self.engine_files(job["id"]), [])

    def test_an_engine_that_outlives_its_kill_is_logged_not_raised(self):
        class Stuck:
            pid = 4242

            def poll(self):
                return None

            def kill(self):
                pass

            def wait(self, timeout=None):
                raise subprocess.TimeoutExpired("separator_engine", timeout)

        runtime = separator_worker.SeparatorRuntime()
        runtime.process = Stuck()
        with patch.object(separator_worker, "log_error") as logged:
            runtime._stop_engine()
        self.assertIsNone(runtime.process)
        self.assertIn("4242", logged.call_args.args[0])

    def test_an_unload_waits_for_no_job_and_refuses_while_one_runs(self):
        self.until(self.separate(wav(b"song")).json()["job"]["id"], {"done"})
        self.assertTrue(self.runtime.loaded())
        self.assertEqual(self.client.post("/api/ai/unload").status_code, 200)
        self.assertFalse(self.runtime.loaded())
        job = self.separate(wav(b"SLOW")).json()["job"]
        self.until(job["id"], {"running"})
        refused = self.client.post("/api/ai/unload")
        self.assertEqual((refused.status_code, refused.json()["error"]["code"]), (409, "busy"))
        self.client.delete(f"/api/ai/jobs/{job['id']}")

    def test_refusals_carry_the_protocols_code_and_status(self):
        cases = [
            (self.separate(b"ID3 an mp3, not a wav"), 415, "unsupported_media"),
            (self.separate(b""), 415, "unsupported_media"),
            (self.separate(wav(), model="nobody"), 422, "unsupported"),
            (self.separate(wav(), stems=["drums"]), 422, "unsupported"),
            (self.separate(wav(), stems=[]), 400, "invalid_request"),
            (self.client.post("/api/ai/separate", data={"options": "{}"}, files={"x": ("x", b"y")}), 422, "unsupported"),
            (self.client.post("/api/ai/separate", data={"options": "[1]"}, files={"audio": ("a", wav())}), 400, "invalid_request"),
            (self.client.get("/api/ai/jobs/nope"), 404, "not_found"),
        ]
        for response, status, code in cases:
            self.assertEqual((response.status_code, response.json()["error"]["code"]), (status, code), response.text)
        self.assertEqual(list((self.root / "jobs").glob("*/input.wav")), [], "a refused audio is not kept")

    def test_audio_past_the_limit_is_refused_while_it_is_read(self):
        with patch.object(separator_worker, "INPUT_MAX_BYTES", 1000):
            response = self.separate(wav(b"x" * 2000))
        self.assertEqual((response.status_code, response.json()["error"]["code"]), (413, "too_large"))
        self.assertEqual(list((self.root / "jobs").glob("*/*")), [])

    def test_no_route_asks_for_a_key(self):
        # The key is the AI gateway's to check (ai-backend-api-keys-2026-10-28.md).
        for method, path in [("get", "/api/ai/models"), ("get", "/api/ai/about"), ("post", "/api/ai/separate"), ("get", "/api/ai/jobs/x"), ("delete", "/api/ai/jobs/x"), ("get", "/api/ai/jobs/x/outputs/0")]:
            self.assertNotIn(getattr(self.client, method)(path).status_code, (401, 403, 503), path)

    def test_a_finished_job_is_forgotten_after_a_while(self):
        job = self.separate(wav(b"song")).json()["job"]
        self.until(job["id"], {"done"})
        with patch.object(separator_worker, "KEEP_SECONDS", -1):
            self.assertEqual(self.client.get(f"/api/ai/jobs/{job['id']}").status_code, 404)
        self.assertFalse((self.root / "jobs" / job["id"]).exists())

    def test_the_engine_fetches_nothing(self):
        import separator_engine

        source = Path(separator_engine.__file__).read_text(encoding="utf-8")
        self.assertIn("requests.get = refuse", source)

    def test_multi_stem_models_require_all_files_and_separate_instruments(self):
        models_dir = self.root / "models"
        (models_dir / "htdemucs.yaml").write_bytes(b"yaml")
        self.assertEqual(
            [m["id"] for m in self.client.get("/api/ai/models").json()["models"]],
            [MODEL],
            "a Demucs model without its weights file is not listed",
        )
        (models_dir / "955717e8-8726e21a.th").write_bytes(b"weights")
        (models_dir / "htdemucs_6s.yaml").write_bytes(b"yaml")
        (models_dir / "5c90dfd2-34c22ccb.th").write_bytes(b"weights")

        listed = self.client.get("/api/ai/models").json()["models"]
        self.assertEqual(
            [(m["id"], m["stems"]) for m in listed],
            [
                (MODEL, ["vocals", "instrumental"]),
                ("htdemucs", ["vocals", "drums", "bass", "other"]),
                ("htdemucs_6s", ["vocals", "drums", "bass", "guitar", "piano", "other"]),
            ],
        )

        four = self.until(self.separate(wav(b"song"), model="htdemucs").json()["job"]["id"], {"done", "failed"})
        self.assertEqual(four["state"], "done", four)
        self.assertEqual([o["name"] for o in four["outputs"]], ["vocals", "drums", "bass", "other"])

        six = self.until(
            self.separate(wav(b"song"), model="htdemucs_6s", stems=["guitar", "piano"]).json()["job"]["id"],
            {"done", "failed"},
        )
        self.assertEqual(six["state"], "done", six)
        self.assertEqual([o["name"] for o in six["outputs"]], ["guitar", "piano"])
        self.assertEqual(sorted(p.name for p in (self.root / "jobs" / six["id"]).iterdir()), ["guitar.wav", "piano.wav"])

        bad_stem = self.separate(wav(), model="htdemucs", stems=["guitar"])
        self.assertEqual((bad_stem.status_code, bad_stem.json()["error"]["code"]), (422, "unsupported"))


if __name__ == "__main__":
    unittest.main()
