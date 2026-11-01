"""The kokoro service's side of the ``tts`` protocol
(docs/ai-service-protocols.md): the voices, the speech, the credits, and its
refusals in the protocol's shape. The engine is stubbed, so these tests never
load torch or the weights; the request checks, the WAV writer and the routes
are the real code."""

import io
import sys
import tempfile
import unittest
import wave
from pathlib import Path
from unittest.mock import patch

from fastapi.testclient import TestClient

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))

import table_env  # noqa: E402

table_env.install()  # the worker's settings: the table's defaults

import main  # noqa: E402
import tts_worker  # noqa: E402



class StubRuntime:
    def __init__(self):
        self.calls = []

    def speak(self, text, voice, speed):
        self.calls.append((text, voice, speed))
        return tts_worker.wav_bytes([0.0, 0.5, -0.5, 1.5])

    def status(self, ensure_loaded=False, device=None):
        return {"busy": False, "loaded": False}

    def loaded(self):
        return False


class TtsApiTests(unittest.TestCase):
    def setUp(self):
        self.runtime = StubRuntime()
        self.client = TestClient(main.create_app("kokoro"))
        for item in [
            patch.object(tts_worker, "tts_runtime", self.runtime),
        ]:
            item.start()
            self.addCleanup(item.stop)

    def speak(self, **fields):
        body = {"text": "こんにちは。", "voice": "jf_alpha", "speed": 1.0, "lang": "ja"} | fields
        return self.client.post("/api/ai/speech", json=body)

    def test_a_request_comes_back_as_a_16_bit_mono_wav(self):
        response = self.speak()
        self.assertEqual(response.status_code, 200, response.text)
        self.assertEqual(response.headers["content-type"], "audio/wav")
        with wave.open(io.BytesIO(response.content)) as wav:
            self.assertEqual((wav.getnchannels(), wav.getsampwidth(), wav.getframerate()), (1, 2, 24000))
            self.assertEqual(wav.getnframes(), 4)
        self.assertEqual(self.runtime.calls, [("こんにちは。", "jf_alpha", 1.0)])

    def voices_with(self, letters):
        with patch.object(tts_worker, "available_letters", return_value=set(letters)):
            return self.client.get("/api/ai/voices").json()["voices"]

    def test_the_voices_are_the_models_json_with_their_language(self):
        voices = self.voices_with(tts_worker.LANGUAGES)
        by_id = {voice["id"]: voice["lang"] for voice in voices}
        self.assertEqual((by_id["jf_alpha"], by_id["af_heart"], by_id["bf_emma"], by_id["zf_xiaoxiao"]), ("ja", "en", "en", "zh"))
        self.assertEqual(set(by_id.values()), {"ja", "en", "es", "fr", "hi", "it", "pt", "zh"})
        self.assertTrue(all(voice["name"] for voice in voices))

    def test_a_language_is_offered_only_where_what_its_reading_needs_is_there(self):
        # Nothing but Japanese's own packages: the others are not in the list.
        self.assertEqual({voice["lang"] for voice in self.voices_with("j")}, {"ja"})
        # eSpeak NG gives the languages it reads alone; English needs spaCy's model as well.
        self.assertEqual({voice["lang"] for voice in self.voices_with("jefhip")}, {"ja", "es", "fr", "hi", "it", "pt"})
        self.assertEqual({voice["lang"] for voice in self.voices_with("jab")}, {"ja", "en"}, "(English is asked for only with both: available_letters)")

    def test_the_letters_follow_what_is_installed(self):
        with tempfile.TemporaryDirectory() as root:
            root = Path(root)
            lib, data, spacy_dir = root / "lib" / "libespeak-ng.so.1", root / "data", root / "spacy"
            lib.parent.mkdir()
            lib.touch()
            data.mkdir()
            patches = [
                patch.object(tts_worker, "ESPEAK_LIBRARIES", [str(lib)]),
                patch.object(tts_worker, "ESPEAK_DATA", [str(data)]),
                patch.object(tts_worker, "SPACY_DIR", spacy_dir),
                patch.object(tts_worker, "MANDARIN_MODULES", ("json",)),
            ]
            for item in patches:
                item.start()
                self.addCleanup(item.stop)
            # eSpeak's data counts only with its `phontab`.
            self.assertIsNone(tts_worker.system_espeak())
            self.assertEqual(tts_worker.available_letters(), {"j", "z"})
            (data / "phontab").touch()
            self.assertEqual(tts_worker.system_espeak(), (str(lib), str(data)))
            self.assertEqual(tts_worker.available_letters(), set("jzefhip"))
            # English wants the model, a directory with its config.
            (spacy_dir / "en_core_web_sm-3.8.0").mkdir(parents=True)
            self.assertIsNone(tts_worker.spacy_model_dir())
            (spacy_dir / "en_core_web_sm-3.8.0" / "config.cfg").touch()
            self.assertEqual(tts_worker.spacy_model_dir(), spacy_dir / "en_core_web_sm-3.8.0")
            self.assertEqual(tts_worker.available_letters(), set("jzefhipab"))
            with patch.object(tts_worker, "MANDARIN_MODULES", ("no_such_module_here",)):
                self.assertNotIn("z", tts_worker.available_letters())

    def test_an_eSpeak_reading_is_given_a_sentence_a_line(self):
        seen = []

        class Result:
            audio = None

        def pipeline(text, voice, speed):
            seen.append(text)
            return [Result()]

        runtime = tts_worker.TtsRuntime()
        with patch.object(runtime, "_load"), patch.object(runtime, "_pipeline", return_value=pipeline):
            runtime.speak("Hola. ¿Cómo estás? Muy bien; gracias.", "ef_dora", 1.0)
            runtime.speak("Hello. How are you?", "af_heart", 1.0)
            runtime.speak("你好。你好吗？", "zf_xiaoxiao", 1.0)
        self.assertEqual(seen, ["Hola.\n¿Cómo estás?\nMuy bien;\ngracias.", "Hello. How are you?", "你好。你好吗？"], "only the eSpeak languages are cut")

    def test_the_credits_say_where_the_training_data_came_from(self):
        about = self.client.get("/api/ai/about").json()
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
            ({"voice": "af_heart", "lang": "ja"}, 422, "unsupported"),
            # A language that cannot be read here is not a voice at all.
            ({"voice": "af_heart", "lang": "en"}, 422, "unsupported"),
        ]
        for fields, status, code in cases:
            with patch.object(tts_worker, "available_letters", return_value={"j"}):
                response = self.speak(**fields)
            self.assertEqual((response.status_code, response.json()["error"]["code"]), (status, code), fields)
        self.assertEqual(self.runtime.calls, [], "none of them reached the engine")

    def test_a_voice_of_an_offered_language_is_spoken(self):
        with patch.object(tts_worker, "available_letters", return_value=set(tts_worker.LANGUAGES)):
            self.assertEqual(self.speak(text="Hello.", voice="af_heart", lang="en").status_code, 200)
            self.assertEqual(self.speak(text="Hola.", voice="ef_dora", lang="es").status_code, 200)
            self.assertEqual(self.speak(text="你好。", voice="zm_yunxi", lang="zh").status_code, 200)
        self.assertEqual([call[1] for call in self.runtime.calls], ["af_heart", "ef_dora", "zm_yunxi"])

    def test_a_text_of_a_thousand_characters_is_taken(self):
        self.assertEqual(self.speak(text="あ" * 1000).status_code, 200)

    def test_a_body_that_is_not_an_object_is_refused(self):
        response = self.client.post("/api/ai/speech", content=b"[1]")
        self.assertEqual((response.status_code, response.json()["error"]["code"]), (400, "invalid_request"))
        response = self.client.post("/api/ai/speech", content=b"x" * (main.MAX_SPEECH_BODY_BYTES + 1))
        self.assertEqual((response.status_code, response.json()["error"]["code"]), (413, "too_large"))

    def test_no_route_asks_for_a_key(self):
        # The key is the AI gateway's to check (ai-backend-api-keys-2026-10-28.md).
        self.assertEqual(self.client.get("/api/ai/voices").status_code, 200)
        self.assertEqual(self.client.get("/api/ai/about").status_code, 200)
        self.assertEqual(self.client.post("/api/ai/speech", json={}).status_code, 400)

    def test_the_other_modes_do_not_serve_speech(self):
        other = TestClient(main.create_app("clip"))
        self.assertEqual(other.post("/api/ai/speech", json={}).status_code, 404)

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
