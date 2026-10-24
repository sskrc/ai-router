"""The kokoro service's model: Kokoro TTS (hexgrad/Kokoro-82M), the first
engine of the ``tts`` protocol (docs/ai-service-protocols.md,
chat-features-2026-10-22.md F1). One model family per process
(main.create_app).

The weights, the voices and UniDic (the dictionary of the Japanese reading)
are the setup's, fetched and checked against their sha256 into AI_MODEL_DIR
(fetch_models.py, models.json); nothing is fetched here. Japanese goes
through misaki's reading (fugashi on UniDic).
"""

from __future__ import annotations

import io
import json
import os
import threading
import time
import wave
from pathlib import Path
from typing import Optional

from ai_worker_common import log_error, log_info, pick_cuda_device, release_torch_memory
from heavy_protocol import ProtocolError

MODEL_DIR = Path(os.getenv("AI_MODEL_DIR", "/var/lib/rag-system/ai-models"))
KOKORO_DIR = MODEL_DIR / "kokoro"
UNIDIC_DIR = MODEL_DIR / "unidic"
REPO_ID = "hexgrad/Kokoro-82M"
SAMPLE_RATE = 24_000
TEXT_MAX_CHARS = 1000
SPEED_MIN, SPEED_MAX = 0.5, 2.0
# Kokoro names a voice by its language's letter (and the speaker's sex), which
# is also the letter of its pipeline: the languages this service reads.
# Japanese only: the English reading needs espeak-ng, whose library from
# espeakng-loader 0.2.4 ends the whole process when it starts (exit status 1,
# with "Error processing file .../phontab" naming the CI's path, wherever
# the data path is pointed). A voice of another language is not offered until
# that works (tts-kokoro-2026-10-24.md).
LANGUAGES = {"j": "ja"}

ABOUT = {
    "engine": "kokoro",
    "version": "0.9.4",
    "model": f"{REPO_ID} v1.0",
    "license": "Apache-2.0",
    "credits": [
        {
            "text": "Kokoro-82M by hexgrad (Apache-2.0), after StyleTTS 2 by yl4579.",
            "url": "https://huggingface.co/hexgrad/Kokoro-82M",
        },
        {
            "text": "Kokoro v1.0 was trained in part on Koniwa (tnc), CC BY 3.0.",
            "url": "https://github.com/koniwa/koniwa",
        },
        {
            "text": "Kokoro v1.0 was trained in part on SIWIS, CC BY 4.0.",
            "url": "https://datashare.ed.ac.uk/handle/10283/2353",
        },
        {
            "text": "Japanese readings: UniDic 3.1.0 (NINJAL), with fugashi and misaki.",
            "url": "https://clrd.ninjal.ac.jp/unidic/",
        },
    ],
}


def _voice_ids() -> list[str]:
    """The voices of the setup's set (models.json): what it fetched."""
    manifest = json.loads(Path(__file__).resolve().with_name("models.json").read_text(encoding="utf-8"))
    prefix = "kokoro/voices/"
    return [
        entry["path"][len(prefix) : -len(".pt")]
        for entry in manifest["sets"]["kokoro"]["files"]
        if entry["path"].startswith(prefix) and entry["path"].endswith(".pt")
    ]


def voices() -> list[dict]:
    """The protocol's voice list: id, a name and the language."""
    return [
        {"id": voice, "name": voice.split("_", 1)[-1].replace("_", " ").title(), "lang": LANGUAGES[voice[0]]}
        for voice in _voice_ids()
        if voice[:1] in LANGUAGES
    ]


def check_request(text: object, voice: object, speed: object, lang: object) -> tuple[str, str, float]:
    """The request's text, voice and speed when they are the protocol's; a
    ProtocolError otherwise."""
    if not isinstance(text, str) or not text.strip():
        raise ProtocolError("invalid_request", "text must be a non-empty string")
    if len(text) > TEXT_MAX_CHARS:
        raise ProtocolError("too_large", f"text must be at most {TEXT_MAX_CHARS} characters")
    if isinstance(speed, bool) or not isinstance(speed, (int, float)) or not SPEED_MIN <= float(speed) <= SPEED_MAX:
        raise ProtocolError("invalid_request", f"speed must be {SPEED_MIN} to {SPEED_MAX}")
    known = {entry["id"]: entry["lang"] for entry in voices()}
    if not isinstance(voice, str) or voice not in known:
        raise ProtocolError("unsupported", f"unknown voice: {str(voice)[:64]}")
    if lang != known[voice]:
        raise ProtocolError("unsupported", f"the voice {voice} reads {known[voice]}, not {str(lang)[:16]}")
    return text, voice, float(speed)


def wav_bytes(samples) -> bytes:
    """Float samples in -1..1 as a 16-bit mono PCM WAV at SAMPLE_RATE."""
    import numpy as np

    pcm = (np.clip(np.asarray(samples, dtype=np.float32), -1.0, 1.0) * 32767.0).astype("<i2")
    out = io.BytesIO()
    with wave.open(out, "wb") as writer:
        writer.setnchannels(1)
        writer.setsampwidth(2)
        writer.setframerate(SAMPLE_RATE)
        writer.writeframes(pcm.tobytes())
    return out.getvalue()


class TtsRuntime:
    def __init__(self):
        self.lock = threading.Lock()
        self.model = None
        self.pipelines: dict = {}
        self.device = "none"
        self.loaded_ever = False
        self.last_used = 0.0
        self.busy = False

    def missing_files(self) -> list[str]:
        needed = [KOKORO_DIR / "config.json", KOKORO_DIR / "kokoro-v1_0.pth", UNIDIC_DIR / "sys.dic"]
        needed += [KOKORO_DIR / "voices" / f"{voice}.pt" for voice in _voice_ids()]
        return [str(path.relative_to(MODEL_DIR)) for path in needed if not path.is_file()]

    def _load(self) -> None:
        if self.model is not None:
            return
        missing = self.missing_files()
        if missing:
            raise ProtocolError("failed", f"model files missing (the setup fetches them): {', '.join(missing[:5])}")
        # Nothing is fetched at run time: the hub is not asked for a file the
        # setup did not put in place.
        os.environ["HF_HUB_OFFLINE"] = "1"
        import torch
        import unidic

        # fugashi's tagger reads the dictionary the unidic package names; the
        # one checked into the model directory, not one in the venv.
        unidic.DICDIR = str(UNIDIC_DIR)
        from kokoro import KModel

        preferred = "cpu"
        if torch.cuda.is_available():
            index = pick_cuda_device()
            preferred = f"cuda:{index}" if index else "cuda"
        last_error: Optional[Exception] = None
        for device in dict.fromkeys([preferred, "cpu"]):
            try:
                model = KModel(repo_id=REPO_ID, config=str(KOKORO_DIR / "config.json"), model=str(KOKORO_DIR / "kokoro-v1_0.pth"))
                self.model = model.to(device).eval()
                self.device = device
                self.loaded_ever = True
                log_info(f"Kokoro loaded on {device}")
                return
            except Exception as error:
                last_error = error
                log_error(f"Kokoro did not load on {device}: {error}")
        raise ProtocolError("failed", f"Kokoro did not load: {last_error}")

    def _pipeline(self, letter: str):
        if letter not in self.pipelines:
            from kokoro import KPipeline

            self.pipelines[letter] = KPipeline(lang_code=letter, repo_id=REPO_ID, model=self.model)
        return self.pipelines[letter]

    def speak(self, text: str, voice: str, speed: float) -> bytes:
        """The WAV of `text` read by `voice` at `speed`."""
        import numpy as np

        with self.lock:
            self.busy = True
            try:
                self._load()
                pipeline = self._pipeline(voice[0])
                chunks = []
                for result in pipeline(text, voice=str(KOKORO_DIR / "voices" / f"{voice}.pt"), speed=speed):
                    if result.audio is not None:
                        chunks.append(result.audio.detach().cpu().numpy())
                self.last_used = time.monotonic()
                return wav_bytes(np.concatenate(chunks) if chunks else np.zeros(0, dtype=np.float32))
            finally:
                self.busy = False

    # The family's part of the service (main.create_app).
    def status(self, ensure_loaded: bool = False, device: Optional[str] = None) -> dict:
        if ensure_loaded:
            with self.lock:
                self._load()
        return {
            "busy": self.busy,
            "loaded": self.model is not None,
            "tts": {"engine": ABOUT["engine"], "device": self.device, "voices": len(voices()), "missing": self.missing_files()},
        }

    def load(self, device: Optional[str] = None) -> None:
        with self.lock:
            self._load()

    def unload(self) -> None:
        with self.lock:
            if self.model is None:
                return
            log_info(f"Unloading Kokoro (device {self.device})")
            self.model = None
            self.pipelines = {}
            self.device = "none"
        release_torch_memory()

    def unload_idle(self, idle_timeout_seconds: float) -> None:
        if idle_timeout_seconds > 0 and self.model is not None and time.monotonic() - self.last_used > idle_timeout_seconds:
            self.unload()

    def loaded(self) -> bool:
        return self.model is not None

    def loaded_once(self) -> bool:
        return self.loaded_ever


tts_runtime = TtsRuntime()
