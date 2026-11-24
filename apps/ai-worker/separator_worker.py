"""The separator service: UVR-MDX-NET through python-audio-separator, the
first engine of the ``separation`` protocol (docs/ai-service-protocols.md,
chat-features-2026-10-22.md U). One model family per process
(main.create_app).

A separation is a job: the backend sends a WAV it made with its own ffmpeg
(this service reads nothing else: the user's file, with its container, never
reaches Python), asks about the job, fetches each stem, and deletes the job.
One job runs at a time; it runs in a process of its own
(separator_engine.py), so a delete stops it for real and an unload frees the
GPU whole. The weights and tables are the setup's, fetched and checked
(fetch_models.py): nothing is fetched here.
"""

from __future__ import annotations

import multiprocessing
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import uuid
from dataclasses import dataclass, field
from pathlib import Path
from typing import Optional

from ai_worker_common import log_error, log_info, pick_cuda_device
from heavy_protocol import ProtocolError

MODEL_DIR = Path(os.getenv("AI_MODEL_DIR", "/var/lib/ai-router/ai-models")) / "separator"
# Where jobs keep their input and stems (the unit's own private /tmp).
JOBS_DIR = Path(os.getenv("AI_WORKER_JOBS_DIR") or tempfile.gettempdir()) / "ai-router-separator-jobs"
# The WAV the backend sends: 30 minutes of 44.1 kHz stereo 16 bit is 318 MB.
INPUT_MAX_BYTES = 1024 * 1024 * 1024
# A finished job (and its stems) is kept this long for the backend to fetch
# from, then goes; the backend deletes it itself when it is done.
KEEP_SECONDS = 15 * 60
MAX_JOBS = 16
# The script the engine process runs; the tests put theirs here.
ENGINE_SCRIPT = Path(__file__).resolve().with_name("separator_engine.py")

# The models of this build: what the setup fetches (models.json) and what each
# makes. The first is the default. The id is what the backend sends; the
# stems are the protocol's lower-case names of what the model calls them.
MODELS = [
    {
        "id": "UVR-MDX-NET-Inst_HQ_3",
        "label": "UVR-MDX-NET Inst HQ 3 (vocals / instrumental)",
        "file": "UVR-MDX-NET-Inst_HQ_3.onnx",
        "files": ["UVR-MDX-NET-Inst_HQ_3.onnx"],
        "stems": {"vocals": "Vocals", "instrumental": "Instrumental"},
    },
    {
        "id": "htdemucs",
        "label": "HTDemucs (vocals / drums / bass / other)",
        "file": "htdemucs.yaml",
        "files": ["htdemucs.yaml", "955717e8-8726e21a.th"],
        "stems": {"vocals": "Vocals", "drums": "Drums", "bass": "Bass", "other": "Other"},
    },
    {
        "id": "htdemucs_6s",
        "label": "HTDemucs 6s (vocals / drums / bass / guitar / piano / other)",
        "file": "htdemucs_6s.yaml",
        "files": ["htdemucs_6s.yaml", "5c90dfd2-34c22ccb.th"],
        "stems": {
            "vocals": "Vocals",
            "drums": "Drums",
            "bass": "Bass",
            "guitar": "Guitar",
            "piano": "Piano",
            "other": "Other",
        },
    },
]

ABOUT = {
    "engine": "separator",
    "version": "python-audio-separator 0.47.1",
    "model": "UVR-MDX-NET / Demucs v4",
    "license": "MIT",
    "credits": [
        {
            "text": "python-audio-separator by Andrew Beveridge and contributors (MIT), running Ultimate Vocal Remover's MDX-Net and Demucs models.",
            "url": "https://github.com/nomadkaraoke/python-audio-separator",
        },
        {
            "text": "UVR-MDX-NET models by Anjok07 and aufr33, Ultimate Vocal Remover (MIT).",
            "url": "https://github.com/Anjok07/ultimatevocalremovergui",
        },
        {
            "text": "Hybrid Transformer Demucs (htdemucs, htdemucs_6s) by Meta Research (MIT).",
            "url": "https://github.com/facebookresearch/demucs",
        },
    ],
}


def _model_ready(model: dict) -> bool:
    return all((MODEL_DIR / name).is_file() for name in model["files"])


def models() -> list[dict]:
    """The protocol's model list: the models whose files the setup put in place."""
    return [
        {"id": model["id"], "label": model["label"], "stems": list(model["stems"])}
        for model in MODELS
        if _model_ready(model)
    ]


def _model(model_id: object) -> dict:
    for model in MODELS:
        if model["id"] == model_id and _model_ready(model):
            return model
    raise ProtocolError("unsupported", f"unknown model: {str(model_id)[:64]}")


def check_options(options: object) -> tuple[dict, list[str]]:
    """The model and the stems an options object asks for; a ProtocolError
    when it is not the protocol's."""
    if not isinstance(options, dict):
        raise ProtocolError("invalid_request", "options must be a JSON object")
    model = _model(options.get("model"))
    asked = options.get("stems")
    if asked is None:
        return model, list(model["stems"])
    if not isinstance(asked, list) or not asked or not all(isinstance(stem, str) for stem in asked):
        raise ProtocolError("invalid_request", "stems must be a list of names")
    unknown = [stem for stem in asked if stem not in model["stems"]]
    if unknown:
        raise ProtocolError("unsupported", f"the model has no stem: {unknown[0][:32]}")
    return model, list(dict.fromkeys(asked))


def looks_like_wav(head: bytes) -> bool:
    return len(head) >= 12 and head[:4] == b"RIFF" and head[8:12] == b"WAVE"


def _visible_device() -> Optional[str]:
    """`CUDA_VISIBLE_DEVICES` for the engine: the visible GPU with the most
    free memory, or None to leave the choice to the library."""
    index = pick_cuda_device()
    if index is None:
        return None
    configured = [item.strip() for item in (os.environ.get("CUDA_VISIBLE_DEVICES") or "").split(",") if item.strip()]
    return configured[index] if configured else str(index)


@dataclass
class Job:
    id: str
    dir: Path
    model: dict
    stems: list[str]
    state: str = "queued"
    stage: Optional[str] = None
    error: Optional[dict] = None
    outputs: list[dict] = field(default_factory=list)
    finished_at: float = 0.0
    cancelled: threading.Event = field(default_factory=threading.Event)

    def view(self) -> dict:
        return {
            "id": self.id,
            "state": self.state,
            "progress": None,
            "stage": self.stage,
            "error": self.error,
            "outputs": [{key: output[key] for key in ("name", "content_type", "bytes")} for output in self.outputs],
        }


class SeparatorRuntime:
    def __init__(self):
        self.lock = threading.Lock()
        self.jobs: dict[str, Job] = {}
        self.process: Optional[subprocess.Popen] = None
        self.connection = None
        self.loaded_ever = False
        self.last_used = 0.0

    # --- The engine process -------------------------------------------------

    def _engine(self):
        """The engine process, started when there is none."""
        if self.alive():
            return self.connection
        self._stop_engine()
        parent, child = multiprocessing.Pipe()
        # A program of its own, not a fork or a spawn of this one: a spawn runs
        # this module again, and the engine needs none of the service. It is
        # given the pipe.
        environment = dict(os.environ)
        device = _visible_device()
        if device is not None:
            environment["CUDA_VISIBLE_DEVICES"] = device
        try:
            self.process = subprocess.Popen(
                [sys.executable, str(ENGINE_SCRIPT), str(child.fileno()), str(MODEL_DIR), str(JOBS_DIR / "engine")],
                pass_fds=[child.fileno()],
                env=environment,
                stdin=subprocess.DEVNULL,
            )
        finally:
            child.close()
        self.connection = parent
        self.loaded_ever = True
        log_info("Separator engine started")
        return parent

    def alive(self) -> bool:
        return self.process is not None and self.process.poll() is None

    def _stop_engine(self) -> None:
        process, connection = self.process, self.connection
        self.process = self.connection = None
        if connection is not None:
            try:
                connection.close()
            except OSError:
                pass
        if process is not None and process.poll() is None:
            process.kill()
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                # Stuck in the kernel (a GPU driver call): it goes when that
                # returns. The caller carries on (issue-audit-fixes-2026-11-24.md).
                log_error(f"The separator engine (pid {process.pid}) did not exit within 10 s of SIGKILL")

    def _remove_engine_files(self, job: Job) -> None:
        """What the engine made for `job` and nobody took: the stems of a job
        that failed or was deleted midway, the user's audio
        (issue-audit-fixes-2026-11-24.md). Called once the engine is stopped."""
        for path in (JOBS_DIR / "engine").glob(f"{job.id}-*"):
            try:
                path.unlink(missing_ok=True)
            except OSError as error:
                log_error(f"Separation {job.id}: could not remove {path.name}: {error}")

    # --- Jobs ---------------------------------------------------------------

    def _sweep(self) -> None:
        now = time.monotonic()
        with self.lock:
            for job_id in [
                job.id for job in self.jobs.values() if job.finished_at and now - job.finished_at > KEEP_SECONDS
            ]:
                self._drop(job_id)

    def _drop(self, job_id: str) -> None:
        job = self.jobs.pop(job_id, None)
        if job is not None:
            shutil.rmtree(job.dir, ignore_errors=True)

    def busy(self) -> bool:
        with self.lock:
            return any(job.state in ("queued", "running") for job in self.jobs.values())

    def create(self, model: dict, stems: list[str], audio_path: Path, job_id: Optional[str] = None) -> Job:
        """A job on the WAV at `audio_path` (inside a directory made by
        `new_job_dir`), run in a thread of its own."""
        self._sweep()
        with self.lock:
            if any(job.state in ("queued", "running") for job in self.jobs.values()):
                raise ProtocolError("busy", "another separation is running")
            if len(self.jobs) >= MAX_JOBS:
                raise ProtocolError("busy", "too many jobs are kept; delete the finished ones")
            job = Job(id=job_id or audio_path.parent.name, dir=audio_path.parent, model=model, stems=stems)
            self.jobs[job.id] = job
        threading.Thread(target=self._run, args=(job, audio_path), name=f"separation-{job.id}", daemon=True).start()
        return job

    def _run(self, job: Job, audio_path: Path) -> None:
        try:
            job.state, job.stage = "running", "separating"
            connection = self._engine()
            # Every stem of the model is made whichever are asked for; only the
            # asked ones are kept.
            request_names = {name: f"{job.id}-{stem}" for stem, name in job.model["stems"].items()}
            connection.send({"model_file": job.model["file"], "input": str(audio_path), "names": request_names})
            answer = None
            while answer is None:
                if job.cancelled.is_set():
                    return
                if connection.poll(0.2):
                    answer = connection.recv()
                elif not self.alive():
                    raise RuntimeError("the separator engine stopped")
            if not answer.get("ok"):
                log_error(f"Separation {job.id} failed: {answer.get('trace') or answer.get('error')}")
                raise RuntimeError(str(answer.get("error")))
            outputs = []
            for stem in job.stems:
                made = Path(answer["files"][job.model["stems"][stem]])
                kept = job.dir / f"{stem}.wav"
                shutil.move(made, kept)
                outputs.append({"name": stem, "content_type": "audio/wav", "bytes": kept.stat().st_size, "path": kept})
            for stem in set(job.model["stems"]) - set(job.stems):
                Path(answer["files"][job.model["stems"][stem]]).unlink(missing_ok=True)
            audio_path.unlink(missing_ok=True)
            job.outputs = outputs
            job.state, job.stage = "done", None
            self.last_used = time.monotonic()
        except Exception as error:
            if job.cancelled.is_set():
                return
            log_error(f"Separation {job.id}: {error}")
            job.state, job.stage = "failed", None
            job.error = {"code": "failed", "message": str(error)[:900]}
            # An engine that failed may be in a bad state: the next job starts a fresh one.
            self._stop_engine()
            self._remove_engine_files(job)
        finally:
            job.finished_at = time.monotonic()

    def get(self, job_id: str) -> Job:
        self._sweep()
        with self.lock:
            job = self.jobs.get(job_id)
        if job is None:
            raise ProtocolError("not_found", "no such job")
        return job

    def delete(self, job_id: str) -> None:
        """Forget the job; one that is running stops (its engine is killed)."""
        with self.lock:
            job = self.jobs.get(job_id)
        if job is None:
            raise ProtocolError("not_found", "no such job")
        job.cancelled.set()
        if job.state in ("queued", "running"):
            job.state = "cancelled"
            self._stop_engine()
        self._remove_engine_files(job)
        with self.lock:
            self._drop(job_id)

    # The family's part of the service (main.create_app).
    def status(self, ensure_loaded: bool = False, device: Optional[str] = None) -> dict:
        return {
            "busy": self.busy(),
            "loaded": self.loaded(),
            "separator": {"models": [model["id"] for model in models()], "jobs": len(self.jobs)},
        }

    def load(self, device: Optional[str] = None) -> None:
        # The model loads with the first job; a started engine is the warm-up
        # there is.
        with self.lock:
            self._engine()

    def unload(self) -> None:
        if self.busy():
            raise ProtocolError("busy", "a separation is running")
        with self.lock:
            self._stop_engine()

    def unload_idle(self, idle_timeout_seconds: float) -> None:
        if idle_timeout_seconds > 0 and self.loaded() and not self.busy() and time.monotonic() - self.last_used > idle_timeout_seconds:
            log_info("Unloading the idle separator engine")
            with self.lock:
                self._stop_engine()

    def loaded(self) -> bool:
        return self.alive()

    def loaded_once(self) -> bool:
        return self.loaded_ever


separator_runtime = SeparatorRuntime()


def new_job_dir() -> Path:
    """A directory of a new job's own."""
    job_dir = JOBS_DIR / uuid.uuid4().hex[:24]
    job_dir.mkdir(parents=True, exist_ok=False)
    return job_dir
