import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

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
    def test_resolve_face_analysis_providers_preserves_priority_order(self):
        device, providers = resolve_face_analysis_providers(
            [
                "CPUExecutionProvider",
                "OpenVINOExecutionProvider",
                "MIGraphXExecutionProvider",
                "CUDAExecutionProvider",
            ]
        )

        self.assertEqual(device, "cuda")
        self.assertEqual(
            providers,
            [
                ("CUDAExecutionProvider", {"device_id": 0}),
                ("MIGraphXExecutionProvider", {"device_id": 0}),
                ("OpenVINOExecutionProvider", {"device_type": "AUTO"}),
                "CPUExecutionProvider",
            ],
        )

    def test_resolve_face_analysis_providers_skips_missing_providers(self):
        device, providers = resolve_face_analysis_providers(["OpenVINOExecutionProvider"])

        self.assertEqual(device, "openvino")
        self.assertEqual(
            providers,
            [
                ("OpenVINOExecutionProvider", {"device_type": "AUTO"}),
                "CPUExecutionProvider",
            ],
        )

    def test_resolve_face_analysis_providers_can_force_cpu(self):
        device, providers = resolve_face_analysis_providers(
            ["CUDAExecutionProvider", "MIGraphXExecutionProvider"],
            force_cpu=True,
        )

        self.assertEqual(device, "cpu")
        self.assertEqual(providers, ["CPUExecutionProvider"])

    def test_resolve_face_analysis_providers_falls_back_to_cpu_when_none_are_available(self):
        device, providers = resolve_face_analysis_providers([])

        self.assertEqual(device, "cpu")
        self.assertEqual(providers, ["CPUExecutionProvider"])

    def test_resolve_face_analysis_providers_uses_rocm_for_amd(self):
        device, providers = resolve_face_analysis_providers(
            ["ROCMExecutionProvider", "CPUExecutionProvider"]
        )

        self.assertEqual(device, "hip")
        self.assertEqual(
            providers,
            [
                ("ROCMExecutionProvider", {"device_id": 0}),
                "CPUExecutionProvider",
            ],
        )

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


if __name__ == "__main__":
    unittest.main()
