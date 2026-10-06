"""/api/ai/photo/encode-text: the text tower of the photo embedding model.

Same shape as test_photo_analyze_batch.py — the runtime is stubbed, so these
tests never load torch or download weights, while the request model, the
endpoint body and the module-level face_worker entry point are the real code.
"""

import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from fastapi.testclient import TestClient

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import face_worker  # noqa: E402
import main  # noqa: E402

HEADERS = {"X-Internal-Token": "test-token"}


class StubVisionRuntime:
    """Records how the text tower was called without running it."""

    def __init__(self):
        self.encode_texts_calls: list[int] = []
        self.model_id = "stub/clip"
        self.dimension = 3

    def encode_texts(self, texts):
        self.encode_texts_calls.append(len(texts))
        return self.model_id, [
            [float(index)] * self.dimension for index in range(len(texts))
        ]


class EncodeTextApiTests(unittest.TestCase):
    def setUp(self):
        self.runtime = StubVisionRuntime()
        self.client = TestClient(main.app)
        patches = [
            patch.object(main, "INTERNAL_API_TOKEN", "test-token"),
            patch.object(main, "refresh_worker_runtime", return_value=None),
            patch.object(main, "face_runtime", self.runtime),
            patch.object(face_worker, "face_runtime", self.runtime),
        ]
        for item in patches:
            item.start()
            self.addCleanup(item.stop)

    def encode(self, body: dict):
        return self.client.post("/api/ai/photo/encode-text", json=body, headers=HEADERS)

    def test_queries_come_back_as_vectors_with_the_model_and_dimension(self):
        response = self.encode({"texts": ["海の写真", "a photo of a receipt"]})
        self.assertEqual(response.status_code, 200, response.text)
        payload = response.json()
        self.assertEqual(set(payload), {"model", "dimension", "vectors"})
        self.assertEqual(payload["model"], "stub/clip")
        self.assertEqual(payload["dimension"], 3)
        self.assertEqual(payload["vectors"], [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]])
        # One forward pass for the whole (small) request.
        self.assertEqual(self.runtime.encode_texts_calls, [2])

    def test_dimension_is_null_when_the_model_could_not_encode(self):
        self.runtime.encode_texts = lambda texts: (None, [None] * len(texts))
        response = self.encode({"texts": ["海"]})
        self.assertEqual(response.status_code, 200, response.text)
        payload = response.json()
        self.assertIsNone(payload["model"])
        self.assertIsNone(payload["dimension"])
        self.assertEqual(payload["vectors"], [None])

    def test_an_oversized_request_is_chunked_instead_of_rejected(self):
        count = main.MAX_INFERENCE_BATCH + 3
        if count > main.MAX_ENCODE_TEXTS:
            self.skipTest("AI_WORKER_MAX_INFERENCE_BATCH leaves no room under the cap")
        response = self.encode({"texts": ["query"] * count})
        self.assertEqual(response.status_code, 200, response.text)
        self.assertEqual(len(response.json()["vectors"]), count)
        self.assertEqual(
            self.runtime.encode_texts_calls, [main.MAX_INFERENCE_BATCH, 3]
        )

    def test_request_validation(self):
        for body, expected in (
            ({}, "texts must not be empty"),
            ({"texts": []}, "texts must not be empty"),
            ({"texts": ["   "]}, "texts must not be empty"),
            (
                {"texts": ["q"] * (main.MAX_ENCODE_TEXTS + 1)},
                f"at most {main.MAX_ENCODE_TEXTS} entries",
            ),
            (
                {"texts": ["x" * (main.MAX_ENCODE_TEXT_CHARS + 1)]},
                f"at most {main.MAX_ENCODE_TEXT_CHARS} characters",
            ),
        ):
            response = self.encode(body)
            self.assertEqual(response.status_code, 400, response.text)
            self.assertIn(expected, response.json()["detail"])
            self.assertEqual(self.runtime.encode_texts_calls, [])

    def test_a_face_only_process_does_not_serve_text_encoding(self):
        with patch.object(main, "mode_allows", lambda *modes: "face" in modes):
            response = self.encode({"texts": ["海"]})
        self.assertEqual(response.status_code, 404)
        self.assertIn("not served by mode", response.json()["detail"])
        self.assertEqual(self.runtime.encode_texts_calls, [])

    def test_token_is_still_required(self):
        response = self.client.post(
            "/api/ai/photo/encode-text", json={"texts": ["海"]}
        )
        self.assertEqual(response.status_code, 403)
        self.assertEqual(self.runtime.encode_texts_calls, [])

    def test_the_token_is_checked_before_the_body_is_read(self):
        # SR-83: a body that is not even JSON is refused for the token (403),
        # not parsed first (FastAPI answered 422 for it before the token).
        response = self.client.post(
            "/api/ai/photo/encode-text",
            content=b"{" * 4096,
            headers={"Content-Type": "application/json"},
        )
        self.assertEqual(response.status_code, 403)

    def test_a_body_past_the_cap_is_refused(self):
        oversized = b'{"texts": ["' + b"x" * main.MAX_ENCODE_TEXT_BODY_BYTES + b'"]}'
        response = self.client.post(
            "/api/ai/photo/encode-text", content=oversized, headers=HEADERS
        )
        self.assertEqual(response.status_code, 413, response.text)

        # Without a Content-Length (chunked), reading stops at the cap.
        def chunks():
            yield b'{"texts": ["'
            for _ in range(main.MAX_ENCODE_TEXT_BODY_BYTES // 65536 + 1):
                yield b"x" * 65536
            yield b'"]}'

        response = self.client.post(
            "/api/ai/photo/encode-text", content=chunks(), headers=HEADERS
        )
        self.assertEqual(response.status_code, 413, response.text)
        self.assertEqual(self.runtime.encode_texts_calls, [])

    def test_a_body_that_is_not_the_request_shape_is_a_400(self):
        for body in (b"not json", b"[]", b'"texts"', b'{"texts": "one"}'):
            response = self.client.post(
                "/api/ai/photo/encode-text", content=body, headers=HEADERS
            )
            self.assertEqual(response.status_code, 400, (body, response.text))
        self.assertEqual(self.runtime.encode_texts_calls, [])

    def test_an_unexpected_runtime_failure_is_a_500(self):
        def _boom(texts):
            raise RuntimeError("text tower exploded")

        self.runtime.encode_texts = _boom
        response = self.encode({"texts": ["海"]})
        self.assertEqual(response.status_code, 500)


class TextPaddingStrategyTests(unittest.TestCase):
    """SigLIP needs the full-context padding it was trained with."""

    def test_siglip_pads_to_the_model_context(self):
        self.assertEqual(
            face_worker.text_padding_strategy("google/siglip2-base-patch16-256"),
            "max_length",
        )
        self.assertEqual(
            face_worker.text_padding_strategy("local/checkpoint", "Siglip2Model"),
            "max_length",
        )

    def test_clip_keeps_longest_padding(self):
        self.assertIs(
            face_worker.text_padding_strategy("openai/clip-vit-base-patch32", "CLIPModel"),
            True,
        )
        self.assertIs(face_worker.text_padding_strategy("", ""), True)


class EmbeddingDimensionTests(unittest.TestCase):
    def test_projection_dim_wins_over_the_tower_widths(self):
        config = SimpleNamespace(
            projection_dim=512, text_config=SimpleNamespace(hidden_size=768)
        )
        self.assertEqual(face_worker.config_embedding_dimension(config), 512)

    def test_siglip_style_config_falls_back_to_the_tower_width(self):
        config = SimpleNamespace(text_config=SimpleNamespace(hidden_size=768))
        self.assertEqual(face_worker.config_embedding_dimension(config), 768)

    def test_nothing_loaded_reports_no_dimension(self):
        self.assertIsNone(face_worker.config_embedding_dimension(None))
        self.assertIsNone(face_worker.FaceVisionRuntime().embedding_dimension())


class EncodeTextsRuntimeTests(unittest.TestCase):
    def test_empty_input_never_touches_the_model(self):
        runtime = face_worker.FaceVisionRuntime()
        with patch.object(runtime, "_load_embedding_model") as loader:
            self.assertEqual(runtime.encode_texts([]), (None, []))
        loader.assert_not_called()

    def test_a_disabled_model_answers_with_nulls_rather_than_raising(self):
        runtime = face_worker.FaceVisionRuntime()
        with patch.object(runtime, "_load_embedding_model", return_value=None):
            self.assertEqual(runtime.encode_texts(["a", "b"]), (None, [None, None]))


class EmbeddingResidencyTests(unittest.TestCase):
    """1-F: search keeps the model warm; an explicit unload still drops it."""

    def _runtime(self):
        runtime = face_worker.FaceVisionRuntime()
        runtime.embedding_model = object()
        runtime.embedding_processor = object()
        runtime.embedding_device = "cpu"
        runtime.embedding_last_used = 0.0
        return runtime

    def test_semantic_search_keeps_the_embedding_model_resident(self):
        runtime = self._runtime()
        with patch.object(face_worker, "bool_config", lambda key, default=False: True):
            runtime.unload_idle(1.0)
        self.assertIsNotNone(runtime.embedding_model)

    def test_without_semantic_search_the_idle_model_is_dropped(self):
        runtime = self._runtime()
        with patch.object(face_worker, "bool_config", lambda key, default=False: False), patch.object(
            face_worker, "release_torch_memory", lambda: None
        ):
            runtime.unload_idle(1.0)
        self.assertIsNone(runtime.embedding_model)

    def test_an_explicit_unload_drops_it_even_with_search_enabled(self):
        runtime = self._runtime()
        with patch.object(face_worker, "bool_config", lambda key, default=False: True), patch.object(
            face_worker, "release_torch_memory", lambda: None
        ):
            runtime.unload_embedding()
        self.assertIsNone(runtime.embedding_model)
        self.assertIsNone(runtime.embedding_processor)


if __name__ == "__main__":
    unittest.main()
