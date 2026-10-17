"""The worker's settings are its own environment's, and it asks the backend
for none (architecture-review-ai-node-settings-2026-10-17.md). It used to fetch
the feature switches from the backend's worker-config, which an AI node could
not reach; and whoever answered on the backend's loopback port while the
backend restarted was the one it believed (security-review-2026-10-12.md
SE-15)."""

import importlib
import os
import unittest
from pathlib import Path
from unittest import mock

import ai_worker_common as common

ROOT = Path(__file__).resolve().parents[1]


class WorkerSettingsTests(unittest.TestCase):
    def test_the_settings_come_from_the_environment(self):
        env = {
            "PHOTO_IMAGE_EMBEDDING_MODEL": "/models/siglip",
            "PHOTO_IMAGE_EMBEDDING_TRUST_REMOTE_CODE": "yes",
            "PHOTO_FACE_DET_SIZE": "320",
            "PHOTO_AI_DEVICE_POLICY": "cpu",
            "AI_WORKER_MODEL_IDLE_TIMEOUT": "45",
        }
        try:
            with mock.patch.dict(os.environ, env):
                reloaded = importlib.reload(common)
                self.assertEqual(reloaded.str_config("photo_image_embedding_model"), "/models/siglip")
                self.assertIs(reloaded.bool_config("photo_image_embedding_trust_remote_code"), True)
                self.assertEqual(reloaded.int_config("photo_face_det_size", 640), 320)
                self.assertEqual(reloaded.str_config("photo_ai_device_policy"), "cpu")
                self.assertEqual(reloaded.model_idle_timeout_seconds(), 45)
        finally:
            importlib.reload(common)

    def test_the_feature_switches_are_not_the_workers(self):
        # The backend calls only the features that are on, and sends the OCR
        # device with each call.
        for key in ("yomitoku_ocr_enabled", "photo_face_detection_enabled", "photo_semantic_search_enabled", "ai_ocr_device"):
            self.assertIsNone(common.config_value(key), key)

    def test_nothing_asks_the_backend(self):
        for path in ROOT.glob("*.py"):
            text = path.read_text(encoding="utf-8")
            for word in ("worker-config", "fetch_remote_config", "INTERNAL_BACKEND_API_URL", "load_dotenv"):
                self.assertNotIn(word, text, f"{path.name}: {word}")


if __name__ == "__main__":
    unittest.main()
