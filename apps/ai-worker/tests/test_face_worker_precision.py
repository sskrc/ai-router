import sys
import unittest
from pathlib import Path
from types import ModuleType
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import face_worker  # noqa: E402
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
        # The import is what degraded, not the enable gate below: only the
        # load path stamps the signature.
        self.assertNotEqual(runtime.embedding_signature, "")


class EmbeddingGateTests(unittest.TestCase):
    """The model serves two features, so one of them is enough to load it."""

    @staticmethod
    def _flags(similarity: bool, semantic_search: bool):
        values = {
            "photo_similarity_detection_enabled": similarity,
            "photo_semantic_search_enabled": semantic_search,
        }
        return lambda key, default=False: values.get(key, default)

    def _load_with(self, similarity: bool, semantic_search: bool) -> FaceVisionRuntime:
        runtime = FaceVisionRuntime()
        broken_transformers = ModuleType("transformers")

        def _raise(name):
            raise RuntimeError(f"Could not import module '{name}'")

        broken_transformers.__getattr__ = _raise
        with patch.object(
            face_worker, "bool_config", self._flags(similarity, semantic_search)
        ), patch.dict(
            sys.modules,
            {"transformers": broken_transformers, "torch": ModuleType("torch")},
        ):
            runtime._load_embedding_model()
        return runtime

    def test_semantic_search_alone_still_loads_the_model(self):
        runtime = self._load_with(similarity=False, semantic_search=True)
        # It got past the gate and into the (deliberately broken) load path,
        # which is the only place that stamps the signature.
        self.assertNotEqual(runtime.embedding_signature, "")
        self.assertEqual(runtime.embedding_device, "disabled")

    def test_similarity_alone_still_loads_the_model(self):
        runtime = self._load_with(similarity=True, semantic_search=False)
        self.assertNotEqual(runtime.embedding_signature, "")

    def test_both_disabled_skips_the_load_entirely(self):
        runtime = self._load_with(similarity=False, semantic_search=False)
        self.assertEqual(runtime.embedding_signature, "")
        self.assertEqual(runtime.embedding_device, "disabled")


class EmbeddingFp32RetryTests(unittest.TestCase):
    """PA-169: the fp32 retry after an fp16 inference failure really loads an
    fp32 model, and later loads stay fp32."""

    def _fakes(self):
        fake_torch = ModuleType("torch")
        fake_torch.float16 = "fp16"
        fake_torch.float32 = "fp32"
        loaded = []

        class FakeModel:
            def __init__(self, dtype):
                self.dtype = dtype

            def to(self, device):
                return self

            def eval(self):
                return self

        class AutoModel:
            @staticmethod
            def from_pretrained(model_id, torch_dtype=None, trust_remote_code=False):
                loaded.append(torch_dtype)
                return FakeModel(torch_dtype)

        class AutoProcessor:
            @staticmethod
            def from_pretrained(model_id, trust_remote_code=False):
                return object()

        fake_transformers = ModuleType("transformers")
        fake_transformers.AutoModel = AutoModel
        fake_transformers.AutoProcessor = AutoProcessor
        return fake_torch, fake_transformers, loaded

    def test_the_fp32_retry_replaces_the_fp16_model_and_is_remembered(self):
        fake_torch, fake_transformers, loaded = self._fakes()
        runtime = FaceVisionRuntime()
        with patch.dict(sys.modules, {"torch": fake_torch, "transformers": fake_transformers}), patch.object(
            face_worker, "resolve_photo_device", return_value="cuda:0"
        ), patch.object(face_worker, "cuda_supports_fp16", return_value=True), patch.object(
            face_worker, "bool_config", lambda key, default=False: default
        ):
            runtime._load_embedding_model()
            self.assertEqual(runtime.embedding_dtype, "fp16")
            # The retry: same settings, but it must not keep the fp16 model.
            runtime._load_embedding_model(force_fp32=True)
            self.assertEqual(runtime.embedding_dtype, "fp32")
            self.assertEqual(loaded, ["fp16", "fp32"])
            # Already fp32: no third load.
            runtime._load_embedding_model(force_fp32=True)
            self.assertEqual(loaded, ["fp16", "fp32"])
            # After an idle unload, the next ordinary load goes straight to fp32.
            runtime.embedding_model = None
            runtime._load_embedding_model()
            self.assertEqual(loaded, ["fp16", "fp32", "fp32"])
            self.assertEqual(runtime.embedding_dtype, "fp32")


if __name__ == "__main__":
    unittest.main()
