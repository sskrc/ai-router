"""The kokoro service's model: Kokoro TTS (hexgrad/Kokoro-82M), the first
engine of the ``tts`` protocol (docs/ai-service-protocols.md,
chat-features-2026-10-22.md F1). One model family per process
(main.create_app).

The weights, the voices and UniDic (the dictionary of the Japanese reading)
are the setup's, fetched and checked against their sha256 into AI_MODEL_DIR
(fetch_models.py, models.json); nothing is fetched here. Japanese goes
through misaki's reading (fugashi on UniDic). Mandarin goes through misaki's
too (jieba, pypinyin, cn2an). English, Spanish, French, Hindi, Italian and
Portuguese go through eSpeak NG, the system's library (the setup installs the
package), and English also through spaCy's en_core_web_sm, which the setup
fetches (tts-languages-2026-10-24.md).
"""

from __future__ import annotations

import glob
import importlib.util
import io
import json
import os
import re
import threading
import time
import wave
from pathlib import Path
from typing import Optional

from ai_worker_common import log_error, log_info, pick_cuda_device, release_torch_memory
from heavy_protocol import ProtocolError

MODEL_DIR = Path(os.getenv("AI_MODEL_DIR", "/var/lib/ai-router/ai-models"))
KOKORO_DIR = MODEL_DIR / "kokoro"
UNIDIC_DIR = MODEL_DIR / "unidic"
SPACY_DIR = MODEL_DIR / "spacy" / "en_core_web_sm"
SPACY_MODEL = "en_core_web_sm"
REPO_ID = "hexgrad/Kokoro-82M"
SAMPLE_RATE = 24_000
TEXT_MAX_CHARS = 1000
SPEED_MIN, SPEED_MAX = 0.5, 2.0
# Kokoro names a voice by its language's letter (and the speaker's sex), which
# is also the letter of its pipeline: the languages Kokoro reads. A language is
# offered only where what its reading needs is in place (`available_letters`):
# Japanese and Mandarin need their packages and, for Japanese, UniDic;
# Spanish, French, Hindi, Italian and Portuguese need eSpeak NG; English
# (American `a`, British `b`) needs both that and spaCy's model. Where one is
# missing the language is not in the voice list, and a request for it is
# refused. The eSpeak NG library of espeakng-loader 0.2.4 ends the whole
# process when it starts ("Error processing file .../phontab"), so the
# system's is used (tts-languages-2026-10-24.md).
LANGUAGES = {"a": "en", "b": "en", "e": "es", "f": "fr", "h": "hi", "i": "it", "j": "ja", "p": "pt", "z": "zh"}
ESPEAK_LETTERS = "efhip"
ENGLISH_LETTERS = "ab"
# Where a distribution puts the system's eSpeak NG (Debian and Ubuntu: under
# the multiarch directory).
ESPEAK_LIBRARIES = ["/usr/lib/*-linux-gnu/libespeak-ng.so.1", "/usr/lib/libespeak-ng.so.1", "/usr/lib64/libespeak-ng.so.1"]
ESPEAK_DATA = ["/usr/lib/*-linux-gnu/espeak-ng-data", "/usr/lib/espeak-ng-data", "/usr/lib64/espeak-ng-data", "/usr/share/espeak-ng-data"]
# What Mandarin's reading imports.
MANDARIN_MODULES = ("jieba", "pypinyin", "cn2an", "ordered_set")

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
        {
            "text": "Mandarin readings: misaki with jieba, pypinyin and cn2an (MIT).",
            "url": "https://github.com/hexgrad/misaki",
        },
        {
            "text": "English, Spanish, French, Hindi, Italian and Portuguese readings: eSpeak NG (GPL-3.0), the system's library, and for English spaCy's en_core_web_sm (MIT).",
            "url": "https://github.com/espeak-ng/espeak-ng",
        },
    ],
}


def _first_match(patterns: list[str], needs: str = "") -> Optional[str]:
    """The first path of the glob patterns that exists (and holds `needs`)."""
    for pattern in patterns:
        for path in sorted(glob.glob(pattern)):
            if not needs or os.path.exists(os.path.join(path, needs)):
                return path
    return None


def system_espeak() -> Optional[tuple[str, str]]:
    """The system's eSpeak NG library and its data directory, when both are installed."""
    library = _first_match(ESPEAK_LIBRARIES)
    data = _first_match(ESPEAK_DATA, "phontab")
    return (library, data) if library and data else None


def spacy_model_dir() -> Optional[Path]:
    """The directory of spaCy's en_core_web_sm the setup fetched, when it is there."""
    for path in sorted(SPACY_DIR.glob(f"{SPACY_MODEL}-*")):
        if (path / "config.cfg").is_file():
            return path
    return None


def available_letters() -> set[str]:
    """The languages (by Kokoro's letter) whose reading has what it needs."""
    letters = {"j"}
    if all(importlib.util.find_spec(name) for name in MANDARIN_MODULES):
        letters.add("z")
    if system_espeak():
        letters.update(ESPEAK_LETTERS)
        if spacy_model_dir():
            letters.update(ENGLISH_LETTERS)
    return letters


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
    """The protocol's voice list: id, a name and the language, of the
    languages that can be read here."""
    letters = available_letters()
    return [
        {"id": voice, "name": voice.split("_", 1)[-1].replace("_", " ").title(), "lang": LANGUAGES[voice[0]]}
        for voice in _voice_ids()
        if voice[:1] in LANGUAGES and voice[0] in letters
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

    @staticmethod
    def _use_system_espeak() -> None:
        """Point phonemizer (which misaki's eSpeak reading goes through) at the
        system's library and data: misaki points it at espeakng-loader's when
        it is imported, so this is done after kokoro is."""
        found = system_espeak()
        if not found:
            raise ProtocolError("unsupported", "eSpeak NG is not installed")
        from phonemizer.backend.espeak.wrapper import EspeakWrapper

        EspeakWrapper.set_library(found[0])
        EspeakWrapper.set_data_path(found[1])

    @staticmethod
    def _use_local_spacy() -> None:
        """Have misaki's English reading load the setup's en_core_web_sm: it
        asks spaCy for the model by name and downloads it when no package of
        that name is installed, and nothing is fetched here."""
        model = spacy_model_dir()
        if model is None:
            raise ProtocolError("unsupported", "spaCy's English model is not installed")
        import spacy

        if getattr(spacy.load, "_ai_router_local", False):
            return
        loader, is_package = spacy.load, spacy.util.is_package

        def load(name, *args, **kwargs):
            return loader(str(model) if name == SPACY_MODEL else name, *args, **kwargs)

        load._ai_router_local = True  # type: ignore[attr-defined]
        spacy.load = load
        spacy.util.is_package = lambda name: True if name == SPACY_MODEL else is_package(name)

    def _pipeline(self, letter: str):
        if letter not in self.pipelines:
            from kokoro import KPipeline

            if letter in ESPEAK_LETTERS + ENGLISH_LETTERS:
                self._use_system_espeak()
            if letter in ENGLISH_LETTERS:
                self._use_local_spacy()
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
                if voice[0] in ESPEAK_LETTERS:
                    # Kokoro does not cut an eSpeak reading and drops what is
                    # past its limit: one sentence a line.
                    text = re.sub(r"([.!?;:。？！])[ \t]+", r"\1\n", text)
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
