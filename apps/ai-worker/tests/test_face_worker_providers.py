import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from face_worker import resolve_face_analysis_providers  # noqa: E402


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


if __name__ == "__main__":
    unittest.main()
