import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from install_worker_requirements import (  # noqa: E402
    DEFAULT_CPU_INDEX_URL,
    DEFAULT_CU126_INDEX_URL,
    choose_torch_index_url,
    normalize_requirement_name,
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
        torch_lines, other_lines = split_requirement_lines(
            [
                "# comment",
                "fastapi",
                "torch==2.12.1",
                "torchvision==0.27.1",
                "torchaudio==2.12.1",
                "-r extra.txt",
                "",
            ]
        )

        self.assertEqual(
            torch_lines,
            ["torch==2.12.1", "torchvision==0.27.1", "torchaudio==2.12.1"],
        )
        self.assertEqual(other_lines, ["# comment", "fastapi", "-r extra.txt", ""])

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


if __name__ == "__main__":
    unittest.main()
