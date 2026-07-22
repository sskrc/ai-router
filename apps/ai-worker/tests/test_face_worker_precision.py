import sys
import unittest
from pathlib import Path
from types import ModuleType
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from face_worker import is_cuda_fp16_fallback_error, select_torch_dtype  # noqa: E402


class PrecisionFallbackHelperTests(unittest.TestCase):
    def test_select_torch_dtype_uses_fp32_when_cuda_fp16_is_unavailable(self):
        fake_torch = ModuleType("torch")
        fake_torch.float16 = object()
        fake_torch.float32 = object()

        with patch("face_worker.cuda_supports_fp16", return_value=False), patch.dict(
            sys.modules,
            {"torch": fake_torch},
        ):
            self.assertIs(select_torch_dtype("cuda"), fake_torch.float32)

    def test_select_torch_dtype_uses_fp16_when_cuda_fp16_is_available(self):
        fake_torch = ModuleType("torch")
        fake_torch.float16 = object()
        fake_torch.float32 = object()

        with patch("face_worker.cuda_supports_fp16", return_value=True), patch.dict(
            sys.modules,
            {"torch": fake_torch},
        ):
            self.assertIs(select_torch_dtype("cuda"), fake_torch.float16)

    def test_is_cuda_fp16_fallback_error_detects_precision_errors(self):
        self.assertTrue(is_cuda_fp16_fallback_error(RuntimeError("not implemented for 'Half'")))
        self.assertFalse(is_cuda_fp16_fallback_error(RuntimeError("CUDA out of memory")))


if __name__ == "__main__":
    unittest.main()
