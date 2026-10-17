"""/api/ai/encode-text: the text tower of the photo embedding model (the clip
service).

Same shape as test_photo_services_api.py — the runtime is stubbed, so these
tests never load torch or download weights, while the request model, the
endpoint body and the module-level clip_worker entry point are the real code.
"""

import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from fastapi.testclient import TestClient

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import clip_worker  # noqa: E402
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
        self.client = TestClient(main.create_app("clip"))
        patches = [
            patch.object(main, "INTERNAL_API_TOKEN", "test-token"),
            patch.object(clip_worker, "clip_runtime", self.runtime),
        ]
        for item in patches:
            item.start()
            self.addCleanup(item.stop)

    def encode(self, body: dict):
        return self.client.post("/api/ai/encode-text", json=body, headers=HEADERS)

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

    def test_a_face_process_has_no_text_encoding(self):
        # AR-104: the face service is its own app, without the clip routes.
        client = TestClient(main.create_app("face"))
        response = client.post("/api/ai/encode-text", json={"texts": ["海"]}, headers=HEADERS)
        self.assertEqual(response.status_code, 404)
        self.assertEqual(self.runtime.encode_texts_calls, [])

    def test_token_is_still_required(self):
        response = self.client.post(
            "/api/ai/encode-text", json={"texts": ["海"]}
        )
        self.assertEqual(response.status_code, 403)
        self.assertEqual(self.runtime.encode_texts_calls, [])

    def test_the_token_is_checked_before_the_body_is_read(self):
        # SR-83: a body that is not even JSON is refused for the token (403),
        # not parsed first (FastAPI answered 422 for it before the token).
        response = self.client.post(
            "/api/ai/encode-text",
            content=b"{" * 4096,
            headers={"Content-Type": "application/json"},
        )
        self.assertEqual(response.status_code, 403)

    def test_a_body_past_the_cap_is_refused(self):
        oversized = b'{"texts": ["' + b"x" * main.MAX_ENCODE_TEXT_BODY_BYTES + b'"]}'
        response = self.client.post(
            "/api/ai/encode-text", content=oversized, headers=HEADERS
        )
        self.assertEqual(response.status_code, 413, response.text)

        # Without a Content-Length (chunked), reading stops at the cap.
        def chunks():
            yield b'{"texts": ["'
            for _ in range(main.MAX_ENCODE_TEXT_BODY_BYTES // 65536 + 1):
                yield b"x" * 65536
            yield b'"]}'

        response = self.client.post(
            "/api/ai/encode-text", content=chunks(), headers=HEADERS
        )
        self.assertEqual(response.status_code, 413, response.text)
        self.assertEqual(self.runtime.encode_texts_calls, [])

    def test_a_body_that_is_not_the_request_shape_is_a_400(self):
        for body in (b"not json", b"[]", b'"texts"', b'{"texts": "one"}'):
            response = self.client.post(
                "/api/ai/encode-text", content=body, headers=HEADERS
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
            clip_worker.text_padding_strategy("google/siglip2-base-patch16-256"),
            "max_length",
        )
        self.assertEqual(
            clip_worker.text_padding_strategy("local/checkpoint", "Siglip2Model"),
            "max_length",
        )

    def test_clip_keeps_longest_padding(self):
        self.assertIs(
            clip_worker.text_padding_strategy("openai/clip-vit-base-patch32", "CLIPModel"),
            True,
        )
        self.assertIs(clip_worker.text_padding_strategy("", ""), True)


class EmbeddingDimensionTests(unittest.TestCase):
    def test_projection_dim_wins_over_the_tower_widths(self):
        config = SimpleNamespace(
            projection_dim=512, text_config=SimpleNamespace(hidden_size=768)
        )
        self.assertEqual(clip_worker.config_embedding_dimension(config), 512)

    def test_siglip_style_config_falls_back_to_the_tower_width(self):
        config = SimpleNamespace(text_config=SimpleNamespace(hidden_size=768))
        self.assertEqual(clip_worker.config_embedding_dimension(config), 768)

    def test_nothing_loaded_reports_no_dimension(self):
        self.assertIsNone(clip_worker.config_embedding_dimension(None))
        self.assertIsNone(clip_worker.ClipRuntime().embedding_dimension())


class EncodeTextsRuntimeTests(unittest.TestCase):
    def test_empty_input_never_touches_the_model(self):
        runtime = clip_worker.ClipRuntime()
        with patch.object(runtime, "_load_embedding_model") as loader:
            self.assertEqual(runtime.encode_texts([]), (None, []))
        loader.assert_not_called()

    def test_a_disabled_model_answers_with_nulls_rather_than_raising(self):
        runtime = clip_worker.ClipRuntime()
        with patch.object(runtime, "_load_embedding_model", return_value=None):
            self.assertEqual(runtime.encode_texts(["a", "b"]), (None, [None, None]))


class UnloadedMeanwhileTests(unittest.TestCase):
    """An unload between the load and the use (the scheduler handing the
    group to another model) loads the model again once, instead of calling
    None."""

    def test_a_model_unloaded_before_use_is_loaded_again_once(self):
        import threading

        from PIL import Image
        from types import ModuleType

        runtime = clip_worker.ClipRuntime()
        loads = []

        class UnloadingLock:
            """Every time the encode takes the lock, an unload got there first."""

            def __init__(self):
                self.inner = threading.Lock()

            def __enter__(self):
                self.inner.acquire()
                runtime.embedding_model = None
                runtime.embedding_processor = None

            def __exit__(self, *_exc):
                self.inner.release()

        def fake_load(force_fp32: bool = False):
            loads.append(force_fp32)
            runtime.embedding_model = object()
            runtime.embedding_processor = object()

        runtime.lock = UnloadingLock()
        with patch.object(runtime, "_load_embedding_model", fake_load), patch.dict(sys.modules, {"torch": ModuleType("torch")}):
            self.assertEqual(runtime.encode_texts(["a"]), (None, [None]))
            self.assertEqual(runtime.encode_images([Image.new("RGB", (2, 2))]), (None, [None]))
        # Each call loaded once more after the first unload, and then gave up.
        self.assertEqual(len(loads), 4)


class EmbeddingResidencyTests(unittest.TestCase):
    """1-F: search keeps the model warm; an explicit unload still drops it.
    The backend sends queries only while semantic search is on, so a query
    encoded is what keeps the model."""

    def _runtime(self):
        runtime = clip_worker.ClipRuntime()
        runtime.embedding_model = object()
        runtime.embedding_processor = object()
        runtime.embedding_device = "cpu"
        runtime.embedding_last_used = 0.0
        return runtime

    def test_semantic_search_keeps_the_embedding_model_resident(self):
        runtime = self._runtime()
        runtime.text_encoded = True
        runtime.unload_idle(1.0)
        self.assertIsNotNone(runtime.embedding_model)

    def test_without_semantic_search_the_idle_model_is_dropped(self):
        runtime = self._runtime()
        with patch.object(clip_worker, "release_torch_memory", lambda: None):
            runtime.unload_idle(1.0)
        self.assertIsNone(runtime.embedding_model)

    def test_an_explicit_unload_drops_it_even_with_search_enabled(self):
        runtime = self._runtime()
        with patch.object(clip_worker, "bool_config", lambda key, default=False: True), patch.object(
            clip_worker, "release_torch_memory", lambda: None
        ):
            runtime.unload_embedding()
        self.assertIsNone(runtime.embedding_model)
        self.assertIsNone(runtime.embedding_processor)


if __name__ == "__main__":
    unittest.main()
