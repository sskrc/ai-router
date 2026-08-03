import sys
import unittest
from pathlib import Path
from types import ModuleType
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from face_worker import (  # noqa: E402
    FaceVisionRuntime,
    is_cuda_fp16_fallback_error,
    select_torch_dtype,
)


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


class EmbeddingImportFallbackTests(unittest.TestCase):
    def test_load_embedding_model_disables_when_transformers_import_fails(self):
        """A broken transformers/torchvision stack must degrade to disabled
        embeddings instead of raising out of the load path (which turned
        every /api/ai/load and /api/ai/photo/analyze request into a 500)."""
        runtime = FaceVisionRuntime()

        broken_transformers = ModuleType("transformers")

        def _raise(name):
            raise RuntimeError(
                f"Could not import module '{name}'. Are this object's requirements defined correctly?"
            )

        broken_transformers.__getattr__ = _raise
        fake_torch = ModuleType("torch")

        with patch.dict(sys.modules, {"transformers": broken_transformers, "torch": fake_torch}):
            runtime._load_embedding_model()

        self.assertIsNone(runtime.embedding_model)
        self.assertIsNone(runtime.embedding_processor)
        self.assertEqual(runtime.embedding_device, "disabled")


if __name__ == "__main__":
    unittest.main()
