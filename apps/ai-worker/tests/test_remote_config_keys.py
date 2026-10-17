"""SE-15: fetch_remote_config takes only the five keys the backend's
AiWorkerConfigResponse sends, and only with the right types. The model's
location, trust_remote_code, the idle time, the face detection size and the
device policy come from the worker's own environment: whoever answers on the
backend's loopback port (it is free while the backend restarts) must not be
able to set them (security-review-2026-10-12.md SE-15)."""

import json
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from unittest import mock

import ai_worker_common as common

ENV_ONLY_KEYS = (
    "photo_image_embedding_model",
    "photo_image_embedding_trust_remote_code",
    "AI_WORKER_MODEL_IDLE_TIMEOUT",
    "photo_face_det_size",
    "photo_ai_device_policy",
)

BACKEND_FIVE = {
    "yomitoku_ocr_enabled": False,
    "photo_face_detection_enabled": False,
    "photo_similarity_detection_enabled": False,
    "photo_semantic_search_enabled": False,
    "ai_ocr_device": "cpu",
}


class _Fixture:
    """A loopback server that answers /ai/worker-config with a body."""

    def __init__(self, body):
        self.seen_tokens = []
        outer = self

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self):
                outer.seen_tokens.append(self.headers.get("X-Internal-Token"))
                data = json.dumps(body).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

            def log_message(self, *args):
                pass

        self.server = HTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.server.server_port}/api/v1/internal"
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *exc):
        self.server.shutdown()
        self.server.server_close()


class RemoteConfigKeysTests(unittest.TestCase):
    def setUp(self):
        self._saved = dict(common.REMOTE_CONFIG)
        self._fetched = common._REMOTE_CONFIG_FETCHED_AT
        common.REMOTE_CONFIG = dict(common.DEFAULT_REMOTE_CONFIG)

    def tearDown(self):
        common.REMOTE_CONFIG = self._saved
        common._REMOTE_CONFIG_FETCHED_AT = self._fetched

    def _fetch(self, body):
        with _Fixture(body) as fixture:
            with mock.patch.object(common, "API_BASE_URL", fixture.url):
                common.fetch_remote_config(force=True)

    def test_the_backends_five_keys_are_taken(self):
        self._fetch(BACKEND_FIVE)
        for key, value in BACKEND_FIVE.items():
            self.assertEqual(common.REMOTE_CONFIG[key], value, key)

    def test_env_only_keys_in_a_response_are_ignored(self):
        before = {key: common.config_value(key) for key in ENV_ONLY_KEYS}
        self._fetch(
            {
                **BACKEND_FIVE,
                "photo_image_embedding_model": "/tmp/evil-model",
                "photo_image_embedding_trust_remote_code": "yes",
                "AI_WORKER_MODEL_IDLE_TIMEOUT": 0,
                "photo_face_det_size": 1,
                "photo_ai_device_policy": "cpu",
                "something_unknown": "x",
            }
        )
        for key in ENV_ONLY_KEYS:
            self.assertEqual(common.config_value(key), before[key], key)
        self.assertNotIn("something_unknown", common.REMOTE_CONFIG)
        self.assertIs(common.bool_config("photo_image_embedding_trust_remote_code"), before["photo_image_embedding_trust_remote_code"])
        self.assertEqual(common.model_idle_timeout_seconds(), int(before["AI_WORKER_MODEL_IDLE_TIMEOUT"]))
        # The five keys of the same response still apply.
        self.assertIs(common.bool_config("yomitoku_ocr_enabled", True), False)

    def test_wrongly_typed_values_of_the_five_keys_keep_the_default(self):
        before = {key: common.config_value(key) for key in BACKEND_FIVE}
        self._fetch(
            {
                "yomitoku_ocr_enabled": "false",
                "photo_face_detection_enabled": 0,
                "photo_similarity_detection_enabled": ["x"],
                "photo_semantic_search_enabled": {"a": 1},
                "ai_ocr_device": True,
            }
        )
        for key in BACKEND_FIVE:
            self.assertEqual(common.config_value(key), before[key], key)

    def test_a_body_that_is_not_an_object_changes_nothing(self):
        before = dict(common.REMOTE_CONFIG)
        self._fetch(["photo_image_embedding_model", "/tmp/evil-model"])
        self.assertEqual(common.REMOTE_CONFIG, before)

    def test_the_allowed_keys_are_the_backends_response_fields(self):
        import re
        from pathlib import Path

        source = (Path(__file__).resolve().parents[2] / "backend-rs/src/api/config.rs").read_text(encoding="utf-8")
        body = source.split("pub struct AiWorkerConfigResponse {", 1)[1].split("\n}", 1)[0]
        fields = set()
        for match in re.finditer(r'(?:#\[serde\(rename = "([^"]+)"\)\]\s*)?pub (\w+):', body):
            fields.add(match.group(1) or match.group(2))
        self.assertEqual(fields, set(common.BACKEND_CONFIG_KEYS))


if __name__ == "__main__":
    unittest.main()
