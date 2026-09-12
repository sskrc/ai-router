import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from install_worker_requirements import (  # noqa: E402
    DEFAULT_CPU_INDEX_URL,
    DEFAULT_CU126_INDEX_URL,
    DEFAULT_ORT_CUDA12_INDEX_URL,
    choose_onnxruntime_index_url,
    choose_onnxruntime_package,
    choose_torch_index_url,
    normalize_requirement_name,
    onnxruntime_install_lines,
    run_pip,
    split_requirement_lines,
)


class InstallWorkerRequirementsTests(unittest.TestCase):
    def test_normalize_requirement_name_handles_simple_specs(self):
        self.assertEqual(normalize_requirement_name("torch"), "torch")
        self.assertEqual(normalize_requirement_name("torch==2.12.1"), "torch")
        self.assertEqual(
            normalize_requirement_name("torchvision[image]==0.27.1 ; platform_system == 'Linux'"),
            "torchvision",
        )
        self.assertIsNone(normalize_requirement_name("# comment"))
        self.assertIsNone(normalize_requirement_name("-r extra.txt"))

    def test_split_requirement_lines_filters_torch_family(self):
        torch_lines, onnxruntime_lines, other_lines = split_requirement_lines(
            [
                "# comment",
                "fastapi",
                "torch==2.12.1",
                "torchvision==0.27.1",
                "torchaudio==2.12.1",
                "onnxruntime",
                "-r extra.txt",
                "",
            ]
        )

        self.assertEqual(
            torch_lines,
            ["torch==2.12.1", "torchvision==0.27.1", "torchaudio==2.12.1"],
        )
        self.assertEqual(onnxruntime_lines, ["onnxruntime"])
        self.assertEqual(other_lines, ["# comment", "fastapi", "-r extra.txt", ""])

    def test_choose_onnxruntime_package_prefers_cuda_when_nvidia_present(self):
        package, reason = choose_onnxruntime_package(
            "auto",
            [("GeForce RTX 4090", (8, 9))],
        )

        self.assertEqual(package, "onnxruntime-gpu")
        self.assertIn("NVIDIA", reason)

    def test_choose_onnxruntime_package_honors_explicit_override(self):
        package, reason = choose_onnxruntime_package("openvino", [])

        self.assertEqual(package, "onnxruntime-openvino")
        self.assertIn("explicit", reason)

    def test_onnxruntime_install_lines_keeps_version_pins(self):
        self.assertEqual(
            onnxruntime_install_lines(["onnxruntime==1.20.1"], "onnxruntime-gpu"),
            ["onnxruntime-gpu==1.20.1"],
        )
        self.assertEqual(
            onnxruntime_install_lines(["onnxruntime"], "onnxruntime"),
            ["onnxruntime"],
        )

    def test_choose_torch_index_uses_cu126_for_pascal(self):
        index_url, reason = choose_torch_index_url(
            "auto",
            [("GeForce GTX 1080", (6, 1))],
        )

        self.assertEqual(index_url, DEFAULT_CU126_INDEX_URL)
        self.assertIn("legacy NVIDIA GPU", reason)

    def test_choose_torch_index_defaults_for_modern_gpu(self):
        index_url, reason = choose_torch_index_url(
            "auto",
            [("GeForce RTX 4090", (8, 9))],
        )

        self.assertIsNone(index_url)
        self.assertIn("default PyPI wheel", reason)

    def test_choose_torch_index_honors_explicit_cpu_override(self):
        index_url, reason = choose_torch_index_url("cpu", [])

        self.assertEqual(index_url, DEFAULT_CPU_INDEX_URL)
        self.assertIn("explicit AI_WORKER_TORCH_INDEX_URL", reason)

    def test_choose_onnxruntime_index_uses_cuda12_feed_with_cu126_torch(self):
        index_url, reason = choose_onnxruntime_index_url(
            "auto", "onnxruntime-gpu", DEFAULT_CU126_INDEX_URL
        )

        self.assertEqual(index_url, DEFAULT_ORT_CUDA12_INDEX_URL)
        self.assertIn("cu126", reason)

    def test_choose_onnxruntime_index_defaults_to_pypi_for_modern_gpu(self):
        index_url, _ = choose_onnxruntime_index_url("auto", "onnxruntime-gpu", None)

        self.assertIsNone(index_url)

    def test_choose_onnxruntime_index_ignores_cpu_package(self):
        index_url, _ = choose_onnxruntime_index_url(
            "auto", "onnxruntime", DEFAULT_CU126_INDEX_URL
        )

        self.assertIsNone(index_url)

    def test_choose_onnxruntime_index_honors_explicit_override(self):
        index_url, reason = choose_onnxruntime_index_url("cuda12", "onnxruntime", None)

        self.assertEqual(index_url, DEFAULT_ORT_CUDA12_INDEX_URL)
        self.assertIn("explicit", reason)

        index_url, _ = choose_onnxruntime_index_url(
            "pypi", "onnxruntime-gpu", DEFAULT_CU126_INDEX_URL
        )
        self.assertIsNone(index_url)


class RunPipTests(unittest.TestCase):
    @staticmethod
    def _fake_run(calls, failing_returncode=1):
        def fake_run(cmd, **_kwargs):
            calls.append(cmd)
            if "--no-cache-dir" in cmd:
                return SimpleNamespace(returncode=0)
            return SimpleNamespace(returncode=failing_returncode)

        return fake_run

    def test_run_pip_does_not_retry_when_pip_succeeds(self):
        calls: list[list[str]] = []
        with mock.patch(
            "install_worker_requirements.subprocess.run",
            lambda cmd, **_kwargs: calls.append(cmd) or SimpleNamespace(returncode=0),
        ):
            run_pip("python", "install", ["torch"])

        self.assertEqual(calls, [["python", "-m", "pip", "install", "torch"]])

    def test_run_pip_retries_without_the_http_cache(self):
        calls: list[list[str]] = []
        with mock.patch("install_worker_requirements.subprocess.run", self._fake_run(calls)):
            run_pip("python", "install", ["--index-url", "https://example.invalid", "torch"])

        self.assertEqual(
            calls,
            [
                ["python", "-m", "pip", "install", "--index-url", "https://example.invalid", "torch"],
                [
                    "python",
                    "-m",
                    "pip",
                    "install",
                    "--no-cache-dir",
                    "--index-url",
                    "https://example.invalid",
                    "torch",
                ],
            ],
        )

    def test_run_pip_raises_when_the_retry_also_fails(self):
        calls: list[list[str]] = []
        with mock.patch(
            "install_worker_requirements.subprocess.run",
            lambda cmd, **_kwargs: calls.append(cmd) or SimpleNamespace(returncode=2),
        ):
            with self.assertRaises(SystemExit):
                run_pip("python", "install", ["torch"])

        self.assertEqual(len(calls), 2)


if __name__ == "__main__":
    unittest.main()
