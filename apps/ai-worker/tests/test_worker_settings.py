"""The worker's settings are its own environment's, and it asks the backend
for none (architecture-review-ai-node-settings-2026-10-17.md). It used to fetch
the feature switches from the backend's worker-config, which an AI node could
not reach; and whoever answered on the backend's loopback port while the
backend restarted was the one it believed (security-review-2026-10-12.md
SE-15)."""

import re
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import ai_worker_common as common  # noqa: E402
import table_env  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]


class WorkerSettingsTests(unittest.TestCase):
    def test_the_settings_come_from_the_environment(self):
        env = {
            **table_env.worker_environment(),
            "PHOTO_IMAGE_EMBEDDING_MODEL": "/models/siglip",
            "PHOTO_IMAGE_EMBEDDING_TRUST_REMOTE_CODE": "yes",
            "PHOTO_FACE_DET_SIZE": "320",
            "PHOTO_AI_DEVICE_POLICY": "CPU",
            "AI_WORKER_MODEL_IDLE_TIMEOUT": "45",
            "AI_WORKER_MODEL_CACHE_DIRS": "/a:/b",
            "AI_WORKER_DROP_FILE_CACHE": "off",
        }
        current = common.WorkerSettings.read(env)
        self.assertEqual(current.image_embedding_model, "/models/siglip")
        self.assertIs(current.image_embedding_trust_remote_code, True)
        self.assertEqual(current.face_det_size, 320)
        self.assertEqual(current.device_policy, "cpu")
        self.assertEqual(current.model_idle_timeout, 45)
        self.assertEqual(current.model_cache_dirs, ["/a", "/b"])
        self.assertIs(current.drop_file_cache, False)

    def test_the_tables_defaults_are_the_workers_defaults(self):
        # The worker has none of its own: what the setup writes for an
        # operator who set nothing is what it reads.
        current = common.WorkerSettings.read(table_env.worker_environment())
        self.assertEqual(current.image_embedding_model, table_env.worker_environment()["PHOTO_IMAGE_EMBEDDING_MODEL"])
        self.assertEqual(current.face_det_size, 640)
        self.assertEqual(current.max_inference_batch, 16)
        self.assertEqual(current.idle_restart_seconds, 600)
        self.assertEqual(current.model_cache_dirs, [])

    def test_a_missing_or_unreadable_setting_stops_the_service(self):
        env = table_env.worker_environment()
        del env["PHOTO_FACE_DET_SIZE"]
        env["AI_WORKER_MAX_IDLE_RSS_MB"] = "lots"
        with self.assertRaises(common.SettingsError) as raised:
            common.WorkerSettings.read(env)
        message = str(raised.exception)
        self.assertIn("PHOTO_FACE_DET_SIZE is not set", message)
        self.assertIn("AI_WORKER_MAX_IDLE_RSS_MB", message)

    def test_every_setting_the_worker_reads_is_a_row_marked_for_its_env_file(self):
        reads = set(re.findall(r'variable\.\w+\("([A-Z_]+)"\)', (ROOT / "ai_worker_common.py").read_text(encoding="utf-8")))
        self.assertEqual(reads, set(table_env.worker_environment()))

    def test_no_python_default_repeats_a_row_of_the_table(self):
        # os.getenv("<a table name>", default) is the copy that drifted. The
        # names the setup writes outside the table (AI_MODEL_DIR, AI_WORKER_MODE)
        # are not rows, so they are not here.
        names = set(table_env.table_rows())
        found = []
        for path in ROOT.glob("*.py"):
            text = path.read_text(encoding="utf-8")
            for name in re.findall(r'(?:getenv|environ\.get)\(\s*"([A-Z][A-Z0-9_]*)"', text):
                if name in names:
                    found.append(f"{path.name}: {name}")
        self.assertEqual(found, [], "read the table's settings through ai_worker_common.settings()")

    def test_the_feature_switches_are_not_the_workers(self):
        # The backend calls only the features that are on, and sends the OCR
        # device with each call.
        fields = set(common.WorkerSettings.__dataclass_fields__)
        for key in ("yomitoku_ocr_enabled", "photo_face_detection_enabled", "photo_semantic_search_enabled", "ai_ocr_device"):
            self.assertNotIn(key, fields)

    def test_nothing_asks_the_backend(self):
        for path in ROOT.glob("*.py"):
            text = path.read_text(encoding="utf-8")
            for word in ("worker-config", "fetch_remote_config", "INTERNAL_BACKEND_API_URL", "load_dotenv"):
                self.assertNotIn(word, text, f"{path.name}: {word}")


if __name__ == "__main__":
    unittest.main()
