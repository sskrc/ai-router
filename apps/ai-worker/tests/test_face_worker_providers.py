import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))

import table_env  # noqa: E402

table_env.install()  # the worker's settings: the table's defaults

import face_worker  # noqa: E402
from face_worker import (  # noqa: E402
    active_session_providers,
    effective_provider_name,
    resolve_face_analysis_providers,
)


class _FakeSession:
    def __init__(self, providers):
        self._providers = providers

    def get_providers(self):
        return self._providers


class _FakeModel:
    def __init__(self, providers):
        self.session = _FakeSession(providers)


class _FakeFaceApp:
    def __init__(self, providers_by_model):
        self.models = {
            name: _FakeModel(providers) for name, providers in providers_by_model.items()
        }


class FaceAnalysisProviderFallbackTests(unittest.TestCase):
    def test_resolve_face_analysis_providers_asks_for_cuda_then_the_cpu(self):
        device, providers = resolve_face_analysis_providers(
            ["CPUExecutionProvider", "CUDAExecutionProvider"], device_id=1
        )

        self.assertEqual(device, "cuda")
        self.assertEqual(
            providers,
            [("CUDAExecutionProvider", {"device_id": 1}), "CPUExecutionProvider"],
        )

    def test_providers_the_installer_does_not_put_in_are_not_asked_for(self):
        # onnxruntime's ROCm and OpenVINO builds have no wheel for the venv's
        # Python (install_worker_requirements.py): such a provider is not asked for.
        device, providers = resolve_face_analysis_providers(
            ["ROCMExecutionProvider", "OpenVINOExecutionProvider", "CPUExecutionProvider"]
        )

        self.assertEqual(device, "cpu")
        self.assertEqual(providers, ["CPUExecutionProvider"])

    def test_resolve_face_analysis_providers_can_force_cpu(self):
        device, providers = resolve_face_analysis_providers(
            ["CUDAExecutionProvider"],
            force_cpu=True,
        )

        self.assertEqual(device, "cpu")
        self.assertEqual(providers, ["CPUExecutionProvider"])

    def test_resolve_face_analysis_providers_falls_back_to_cpu_when_none_are_available(self):
        device, providers = resolve_face_analysis_providers([])

        self.assertEqual(device, "cpu")
        self.assertEqual(providers, ["CPUExecutionProvider"])

    def test_active_session_providers_collects_from_all_models(self):
        app = _FakeFaceApp(
            {
                "detection": ["CUDAExecutionProvider", "CPUExecutionProvider"],
                "recognition": ["CPUExecutionProvider"],
            }
        )

        self.assertEqual(
            active_session_providers(app),
            ["CUDAExecutionProvider", "CPUExecutionProvider"],
        )

    def test_effective_provider_name_prefers_priority_order(self):
        self.assertEqual(
            effective_provider_name(["CPUExecutionProvider", "CUDAExecutionProvider"]),
            "CUDAExecutionProvider",
        )
        self.assertEqual(
            effective_provider_name(["CPUExecutionProvider"]),
            "CPUExecutionProvider",
        )
        self.assertIsNone(effective_provider_name([]))

    def test_effective_provider_name_detects_silent_cpu_fallback(self):
        # ONNX Runtime dropped the requested CUDA provider; the sessions only
        # report CPU, so the status must say cpu rather than cuda.
        app = _FakeFaceApp({"detection": ["CPUExecutionProvider"]})

        self.assertEqual(
            effective_provider_name(active_session_providers(app)),
            "CPUExecutionProvider",
        )



class _DetectingApp:
    """insightface's FaceAnalysis, reduced to `get`: one face with an embedding."""

    def __init__(self):
        self.calls = 0

    def get(self, _bgr):
        self.calls += 1
        return [SimpleNamespace(bbox=[1.0, 1.0, 5.0, 5.0], det_score=0.9, normed_embedding=[1.0, 0.0])]


class FaceUnloadRaceTests(unittest.TestCase):
    """The idle reaper unloads without the service's inference lock. An
    unload between the load and the detector's use reloads once; it must not
    fall to the Haar cascade, whose faces have no embedding
    (issue-audit-fixes-2026-11-24.md)."""

    def setUp(self):
        self.runtime = face_worker.FaceRuntime()
        self.apps: list = []
        self.unload_after_load = [True]

        def load():
            if self.runtime.face_app is None:
                app = _DetectingApp()
                self.apps.append(app)
                self.runtime.face_app, self.runtime.face_device = app, "cuda"
            if self.unload_after_load and self.unload_after_load.pop(0):
                # The reaper, right after the load returned.
                self.runtime.unload_face()

        for item in (
            patch.object(self.runtime, "_load_face_app", load),
            patch.object(face_worker, "release_torch_memory", lambda: None),
            patch.object(face_worker, "log_info"),
            patch.object(self.runtime, "_detect_faces_opencv_fallback", lambda *_: self.fail("not the Haar cascade")),
        ):
            item.start()
            self.addCleanup(item.stop)

    def test_an_unload_between_the_load_and_the_lock_reloads_once(self):
        faces = self.runtime.detect_faces(Image.new("RGB", (8, 8)), frame_ms=7)
        self.assertEqual(len(self.apps), 2, "loaded again")
        self.assertEqual([app.calls for app in self.apps], [0, 1])
        self.assertEqual(len(faces), 1)
        self.assertEqual(faces[0]["embedding"], [1.0, 0.0])

    def test_a_detector_unloaded_again_is_an_error(self):
        self.unload_after_load = [True, True]
        with self.assertRaises(RuntimeError):
            self.runtime.detect_faces(Image.new("RGB", (8, 8)))

    def test_a_detector_that_failed_to_load_still_falls_to_the_haar_cascade(self):
        def failed_load():
            self.runtime.face_app, self.runtime.face_device = None, "opencv_cpu_fallback"

        haar = [{"detector_face_id": "opencv-haar:0:0", "embedding": None}]
        with patch.object(self.runtime, "_load_face_app", failed_load), patch.object(
            self.runtime, "_detect_faces_opencv_fallback", lambda *_: haar
        ):
            self.assertEqual(self.runtime.detect_faces(Image.new("RGB", (8, 8))), haar)


if __name__ == "__main__":
    unittest.main()
