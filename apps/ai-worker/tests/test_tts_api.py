"""The kokoro service's side of the ``tts`` protocol
(docs/ai-service-protocols.md): the voices, the speech, the credits, and its
refusals in the protocol's shape. The engine is stubbed, so these tests never
load torch or the weights; the request checks, the WAV writer and the routes
are the real code."""

import io
import sys
import unittest
import wave
from pathlib import Path
from unittest.mock import patch

from fastapi.testclient import TestClient

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import main  # noqa: E402
import tts_worker  # noqa: E402

HEADERS = {"X-Internal-Token": "test-token"}


class StubRuntime:
    def __init__(self):
        self.calls = []

    def speak(self, text, voice, speed):
        self.calls.append((text, voice, speed))
        return tts_worker.wav_bytes([0.0, 0.5, -0.5, 1.5])

    def status(self, ensure_loaded=False, device=None):
        return {"busy": False, "loaded": False}


class TtsApiTests(unittest.TestCase):
    def setUp(self):
        self.runtime = StubRuntime()
        self.client = TestClient(main.create_app("kokoro"))
        for item in [
            patch.object(main, "INTERNAL_API_TOKEN", "test-token"),
            patch.object(tts_worker, "tts_runtime", self.runtime),
        ]:
            item.start()
            self.addCleanup(item.stop)

    def speak(self, **fields):
        body = {"text": "こんにちは。", "voice": "jf_alpha", "speed": 1.0, "lang": "ja"} | fields
        return self.client.post("/api/ai/speech", json=body, headers=HEADERS)

    def test_a_request_comes_back_as_a_16_bit_mono_wav(self):
        response = self.speak()
        self.assertEqual(response.status_code, 200, response.text)
        self.assertEqual(response.headers["content-type"], "audio/wav")
        with wave.open(io.BytesIO(response.content)) as wav:
            self.assertEqual((wav.getnchannels(), wav.getsampwidth(), wav.getframerate()), (1, 2, 24000))
            self.assertEqual(wav.getnframes(), 4)
        self.assertEqual(self.runtime.calls, [("こんにちは。", "jf_alpha", 1.0)])

    def test_the_voices_are_the_models_json_with_their_language(self):
        voices = self.client.get("/api/ai/voices", headers=HEADERS).json()["voices"]
        by_id = {voice["id"]: voice["lang"] for voice in voices}
        self.assertEqual(by_id["jf_alpha"], "ja")
        self.assertEqual(set(by_id.values()), {"ja"}, "Japanese only (tts_worker.LANGUAGES)")
        self.assertTrue(all(voice["name"] for voice in voices))

    def test_the_credits_say_where_the_training_data_came_from(self):
        about = self.client.get("/api/ai/about", headers=HEADERS).json()
        self.assertEqual((about["engine"], about["license"]), ("kokoro", "Apache-2.0"))
        texts = " ".join(credit["text"] for credit in about["credits"])
        self.assertIn("CC BY 3.0", texts)
        self.assertIn("CC BY 4.0", texts)
        self.assertTrue(all(credit["url"].startswith("https://") for credit in about["credits"]))

    def test_refusals_carry_the_protocols_code_and_status(self):
        cases = [
            ({"text": ""}, 400, "invalid_request"),
            ({"text": "あ" * 1001}, 413, "too_large"),
            ({"speed": 3.0}, 400, "invalid_request"),
            ({"speed": True}, 400, "invalid_request"),
            ({"voice": "nobody"}, 422, "unsupported"),
            ({"voice": "../x"}, 422, "unsupported"),
            ({"lang": "en"}, 422, "unsupported"),
            ({"voice": "af_heart", "lang": "en"}, 422, "unsupported"),
        ]
        for fields, status, code in cases:
            response = self.speak(**fields)
            self.assertEqual((response.status_code, response.json()["error"]["code"]), (status, code), fields)
        self.assertEqual(self.runtime.calls, [], "none of them reached the engine")

    def test_a_text_of_a_thousand_characters_is_taken(self):
        self.assertEqual(self.speak(text="あ" * 1000).status_code, 200)

    def test_a_body_that_is_not_an_object_is_refused(self):
        response = self.client.post("/api/ai/speech", content=b"[1]", headers=HEADERS)
        self.assertEqual((response.status_code, response.json()["error"]["code"]), (400, "invalid_request"))
        response = self.client.post("/api/ai/speech", content=b"x" * (main.MAX_SPEECH_BODY_BYTES + 1), headers=HEADERS)
        self.assertEqual((response.status_code, response.json()["error"]["code"]), (413, "too_large"))

    def test_every_route_wants_the_token(self):
        self.assertEqual(self.client.get("/api/ai/voices").status_code, 403)
        self.assertEqual(self.client.get("/api/ai/about").status_code, 403)
        self.assertEqual(self.client.post("/api/ai/speech", json={}).status_code, 403)

    def test_the_other_modes_do_not_serve_speech(self):
        other = TestClient(main.create_app("clip"))
        self.assertEqual(other.post("/api/ai/speech", json={}, headers=HEADERS).status_code, 404)

    def test_missing_model_files_are_said_not_fetched(self):
        runtime = tts_worker.TtsRuntime()
        with patch.object(tts_worker, "MODEL_DIR", Path("/nonexistent/models")), patch.object(
            tts_worker, "KOKORO_DIR", Path("/nonexistent/models/kokoro")
        ), patch.object(tts_worker, "UNIDIC_DIR", Path("/nonexistent/models/unidic")):
            self.assertIn("kokoro/kokoro-v1_0.pth", runtime.missing_files())
            with self.assertRaises(tts_worker.ProtocolError) as raised:
                runtime.load()
        self.assertEqual(raised.exception.code, "failed")
        self.assertIn("the setup fetches them", raised.exception.message)


if __name__ == "__main__":
    unittest.main()
