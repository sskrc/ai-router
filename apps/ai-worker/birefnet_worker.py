"""The background remover: BiRefNet's ONNX weights, the first engine of the
``background-removal`` protocol (docs/backends/birefnet.md,
birefnet-background-removal-2026-12-01.md). One model family per process
(main.create_app).

A picture goes in and a PNG comes out in the same request: its colours with
the foreground's transparency (``rgba``), or the transparency alone (``mask``),
the size of the picture as it is shown. The model runs in a process of its own
(birefnet_engine.py), which decodes the picture too: onnxruntime gives back
the GPU memory of a session only when its process ends, so an unload ends it.
The weights are the setup's, fetched and checked (fetch_models.py): nothing is
fetched here.
"""

from __future__ import annotations

import multiprocessing
import os
import subprocess
import sys
import tempfile
import threading
import time
import uuid
from pathlib import Path
from typing import Optional

from ai_worker_common import drop_model_file_cache, log_error, log_info, settings, vram_meter
from heavy_protocol import ProtocolError
from photo_input import resolve_photo_gpu_index

MODEL_DIR = Path(os.getenv("AI_MODEL_DIR", "/var/lib/ai-router/ai-models")) / "birefnet"
# Where a request keeps its picture and the PNG made of it (the unit's own private /tmp).
WORK_DIR = Path(os.getenv("AI_WORKER_JOBS_DIR") or tempfile.gettempdir()) / "ai-router-birefnet"
# The picture the backend sends, as the router takes one (vision_api.rs).
INPUT_MAX_BYTES = 64 * 1024 * 1024
# The most pixels a picture may have: 6000 x 6000. Its RGBA is 144 MB raw.
MAX_PIXELS = 36_000_000
# One picture takes a second or two on a GPU and tens of seconds on a CPU; an
# engine that has not answered by then is stopped.
CUT_TIMEOUT_SECONDS = 300.0
# The script the engine process runs; the tests put theirs here.
ENGINE_SCRIPT = Path(__file__).resolve().with_name("birefnet_engine.py")
OUTPUTS = ("rgba", "mask")

# The models of this build: what the setup fetches (models.json, the set
# `birefnet`). The first is the default; the id is what the backend sends.
MODELS = [
    {
        "id": "general",
        "label": "BiRefNet general",
        "description": "General-purpose foreground: objects, people, products (1024 x 1024).",
        "file": "BiRefNet-general-epoch_244.onnx",
    },
    {
        "id": "matting",
        "label": "BiRefNet matting",
        "description": "Soft edges: hair, fur and see-through parts (1024 x 1024).",
        "file": "BiRefNet-matting-epoch_100.onnx",
    },
    {
        "id": "lite",
        "label": "BiRefNet lite",
        "description": "The general model on the small Swin backbone: faster and lighter, rougher edges (1024 x 1024).",
        "file": "BiRefNet-general-bb_swin_v1_tiny-epoch_232.onnx",
    },
]

ABOUT = {
    "engine": "birefnet",
    "version": "BiRefNet v1 (ONNX)",
    "model": "ZhengPeng7/BiRefNet",
    "license": "MIT",
    "credits": [
        {
            "text": "BiRefNet: Bilateral Reference for High-Resolution Dichotomous Image Segmentation, by Peng Zheng et al. (MIT).",
            "url": "https://github.com/ZhengPeng7/BiRefNet",
        },
    ],
}


def _model_ready(model: dict) -> bool:
    return (MODEL_DIR / model["file"]).is_file()


def models() -> list[dict]:
    """The protocol's model list: the models whose file the setup put in place."""
    return [{key: model[key] for key in ("id", "label", "description")} for model in MODELS if _model_ready(model)]


def check_options(options: object) -> tuple[dict, str]:
    """The model and the output an options object asks for (the first model
    and ``rgba`` when it names none); a ProtocolError when it is not the
    protocol's."""
    if not isinstance(options, dict):
        raise ProtocolError("invalid_request", "options must be a JSON object")
    unknown = set(options) - {"model", "output"}
    if unknown:
        raise ProtocolError("invalid_request", f"unknown option: {sorted(unknown)[0][:32]}")
    output = options.get("output", "rgba")
    if output not in OUTPUTS:
        raise ProtocolError("invalid_request", "output is rgba or mask")
    wanted = options.get("model")
    ready = [model for model in MODELS if _model_ready(model)]
    if wanted is None:
        if not ready:
            raise ProtocolError("unsupported", "no model is in place")
        return ready[0], output
    for model in ready:
        if model["id"] == wanted:
            return model, output
    raise ProtocolError("unsupported", f"unknown model: {str(wanted)[:64]}")


def _device() -> tuple[str, Optional[str]]:
    """Where the engine runs (`cuda` or `cpu`) and the `CUDA_VISIBLE_DEVICES`
    it is given: the photo services' device policy (PHOTO_AI_DEVICE_POLICY)."""
    policy = settings().device_policy
    if policy == "cpu" or policy == "mps":
        return "cpu", None
    index = resolve_photo_gpu_index(policy)
    configured = [item.strip() for item in (os.environ.get("CUDA_VISIBLE_DEVICES") or "").split(",") if item.strip()]
    if configured:
        return "cuda", configured[index] if index < len(configured) else configured[0]
    return "cuda", str(index)


class BirefnetRuntime:
    def __init__(self):
        self.lock = threading.Lock()
        self.process: Optional[subprocess.Popen] = None
        self.connection = None
        self.loaded_ever = False
        self.last_used = 0.0
        self.working = False
        self.device: Optional[str] = None
        self.model: Optional[str] = None

    # --- The engine process -------------------------------------------------

    def _engine(self):
        """The engine process, started when there is none."""
        if self.alive():
            return self.connection
        self._stop_engine()
        parent, child = multiprocessing.Pipe()
        environment = dict(os.environ)
        device, visible = _device()
        if visible is not None:
            environment["CUDA_VISIBLE_DEVICES"] = visible
        try:
            self.process = subprocess.Popen(
                [sys.executable, str(ENGINE_SCRIPT), str(child.fileno()), device],
                pass_fds=[child.fileno()],
                env=environment,
                stdin=subprocess.DEVNULL,
            )
        finally:
            child.close()
        self.connection = parent
        self.loaded_ever = True
        self.model = None
        log_info(f"BiRefNet engine started ({device})")
        return parent

    def alive(self) -> bool:
        return self.process is not None and self.process.poll() is None

    def _stop_engine(self) -> None:
        process, connection = self.process, self.connection
        self.process = self.connection = None
        self.model = None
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
                # Stuck in the kernel (a GPU driver call): it goes when that returns.
                log_error(f"The BiRefNet engine (pid {process.pid}) did not exit within 10 s of SIGKILL")

    def _ask(self, request: dict) -> dict:
        """One request to the engine (started when there is none), and its
        answer. An engine that dies or does not answer in time is stopped.
        An engine holding another model is stopped first: the memory of the
        session it had would stay with the process beside the new one."""
        if self.alive() and self.model is not None and self.model != request["model_file"]:
            self._stop_engine()
        # A new engine is a new process of the driver's list. The service's
        # middleware learns it only for a request that finds the model out of
        # memory; a change of model, or an engine that ended, start one while
        # the service holds a model, so it is learned here (VramMeter).
        before = None if self.alive() else vram_meter.snapshot()
        connection = self._engine()
        connection.send(request)
        deadline = time.monotonic() + CUT_TIMEOUT_SECONDS
        while not connection.poll(0.2):
            if not self.alive():
                self._stop_engine()
                raise ProtocolError("failed", "the BiRefNet engine stopped (the picture may have broken its decoder)")
            if time.monotonic() > deadline:
                self._stop_engine()
                raise ProtocolError("failed", "the BiRefNet engine did not answer in time")
        try:
            answer = connection.recv()
        except (EOFError, OSError):
            # It ended (the pipe closed) before it answered.
            self._stop_engine()
            raise ProtocolError("failed", "the BiRefNet engine stopped (the picture may have broken its decoder)")
        if not answer.get("ok"):
            code = answer.get("code") if answer.get("code") in ("too_large", "unsupported_media") else "failed"
            if code == "failed":
                log_error(f"BiRefNet failed: {answer.get('trace') or answer.get('error')}")
                # An engine that failed may be in a bad state: the next request starts a fresh one.
                self._stop_engine()
            raise ProtocolError(code, str(answer.get("error") or "the engine failed"))
        self.device = answer.get("device") or self.device
        self.model = request["model_file"]
        if before is not None:
            try:
                vram_meter.learn(before, True)
            except Exception as error:
                log_error(f"VRAM measure failed: {error}")
        return answer

    # --- The work -----------------------------------------------------------

    def cut(self, model: dict, picture: Path, output: str) -> bytes:
        """The PNG of `picture` (a file of the request's own) made by `model`."""
        made = picture.with_name("made.png")
        with self.lock:
            self.working = True
            try:
                self._ask(
                    {
                        "model_file": str(MODEL_DIR / model["file"]),
                        "input": str(picture),
                        "output": str(made),
                        "mode": output,
                        "max_pixels": MAX_PIXELS,
                    }
                )
                return made.read_bytes()
            finally:
                self.working = False
                self.last_used = time.monotonic()

    # The family's part of the service (main.create_app).
    def status(self, ensure_loaded: bool = False, device: Optional[str] = None) -> dict:
        if ensure_loaded:
            self.load(device)
        return {
            "busy": self.working,
            "loaded": self.loaded(),
            "background_removal": {
                "models": [model["id"] for model in models()],
                "device": self.device if self.loaded() else None,
            },
        }

    def load(self, device: Optional[str] = None) -> None:
        """The engine with the first model loaded: the warm-up before a batch."""
        ready = [model for model in MODELS if _model_ready(model)]
        if not ready:
            raise ProtocolError("unsupported", "no model is in place")
        with self.lock:
            wanted = str(MODEL_DIR / ready[0]["file"])
            if not (self.alive() and self.model is not None):
                self._ask({"model_file": wanted})
            self.last_used = time.monotonic()

    def unload(self) -> None:
        with self.lock:
            was = self.alive()
            self._stop_engine()
        if was:
            drop_model_file_cache()

    def unload_idle(self, idle_timeout_seconds: float) -> None:
        if idle_timeout_seconds > 0 and self.alive() and not self.working and time.monotonic() - self.last_used > idle_timeout_seconds:
            log_info("Unloading the idle BiRefNet engine")
            self.unload()

    def loaded(self) -> bool:
        return self.alive()

    def loaded_once(self) -> bool:
        return self.loaded_ever


birefnet_runtime = BirefnetRuntime()


def new_work_dir() -> Path:
    """A directory of a request's own."""
    work_dir = WORK_DIR / uuid.uuid4().hex[:24]
    work_dir.mkdir(parents=True, exist_ok=False)
    return work_dir
