from __future__ import annotations

import ctypes
import hashlib
import json
import os
import subprocess
import sys
import time
import traceback
from dataclasses import dataclass
from datetime import datetime
from typing import Any, List, Mapping, Optional

import requests


def forbid_inspection() -> None:
    """Make this process undumpable, as the index worker and the Whisper
    service make themselves: the programs it starts run as the same user, and
    read the other requests' images and audio from /proc/<pid>/mem otherwise
    (security-review-2026-10-07.md SC-47). Called first thing at the start;
    a failure stops the service."""
    if not sys.platform.startswith("linux"):
        return
    libc = ctypes.CDLL(None, use_errno=True)
    pr_set_dumpable = 4
    if libc.prctl(pr_set_dumpable, 0, 0, 0, 0) != 0:
        errno = ctypes.get_errno()
        raise OSError(errno, f"PR_SET_DUMPABLE failed: {os.strerror(errno)}")

# NVML / nvidia-smi enumerate GPUs in PCI bus order while CUDA defaults to
# fastest-first, so free-VRAM queries would not map onto torch/onnxruntime
# device indices. Align the orders before anything initializes CUDA.
os.environ.setdefault("CUDA_DEVICE_ORDER", "PCI_BUS_ID")


class SettingsError(RuntimeError):
    """ai-worker.env lacks a setting, or holds one the worker cannot read."""


class _Variables:
    """Reads the variables of a mapping, keeping what is wrong with them so
    that one error names every one."""

    TRUE = {"1", "true", "yes", "on"}
    FALSE = {"0", "false", "no", "off"}

    def __init__(self, environ: Mapping[str, str]):
        self.environ = environ
        self.problems: List[str] = []

    def text(self, name: str) -> str:
        value = self.environ.get(name)
        if value is None:
            self.problems.append(f"{name} is not set")
            return ""
        return value.strip()

    def whole(self, name: str) -> int:
        value = self.text(name)
        try:
            return int(value)
        except ValueError:
            if name in self.environ:
                self.problems.append(f"{name}={value!r} is not a whole number")
            return 0

    def flag(self, name: str) -> bool:
        value = self.text(name).lower()
        if value not in self.TRUE | self.FALSE and name in self.environ:
            self.problems.append(f"{name}={value!r} is not true or false")
        return value in self.TRUE

    def paths(self, name: str) -> List[str]:
        return [path for path in (item.strip() for item in self.text(name).split(os.pathsep)) if path]


@dataclass(frozen=True)
class WorkerSettings:
    """The worker's own settings: its environment, ai-worker.env. The setup
    writes that file from its settings table (setup/host/10-settings.sh, the
    rows marked `a`), each row with the operator's value or the table's
    default. The worker keeps no
    default of its own: a copy here was one more place to change, and one
    that could drift from the table (ai-worker-settings-2026-10-30.md).
    A setting missing or unreadable stops the service at its start.

    Which features run is the backend's to decide: it calls only the ones
    that are on, and sends what a call needs with it (the OCR device). The
    worker used to ask the backend for the switches, which on an AI node it
    could not reach, so a switch changed on the settings screen did not reach
    a remote node (architecture-review-ai-node-settings-2026-10-17.md)."""

    # The photo models' device: auto, cpu, cuda, cuda:<n>, mps.
    device_policy: str
    image_embedding_model: str
    # It lets the weights repository execute its own Python inside this
    # process: only for a model that needs it.
    image_embedding_trust_remote_code: bool
    face_det_size: int
    # Idle seconds after which a model is dropped (0 or less: never).
    model_idle_timeout: int
    max_inference_batch: int
    # Fully idle seconds after which the process restarts (0 or less: never).
    idle_restart_seconds: int
    # The RSS above which the process restarts after an unload (0: never).
    max_idle_rss_mb: int
    drop_file_cache: bool
    # Empty: the family's own cache directories (_model_cache_dirs).
    model_cache_dirs: List[str]

    @classmethod
    def read(cls, environ: Mapping[str, str]) -> "WorkerSettings":
        variable = _Variables(environ)
        settings = cls(
            device_policy=variable.text("PHOTO_AI_DEVICE_POLICY").lower(),
            image_embedding_model=variable.text("PHOTO_IMAGE_EMBEDDING_MODEL"),
            image_embedding_trust_remote_code=variable.flag("PHOTO_IMAGE_EMBEDDING_TRUST_REMOTE_CODE"),
            face_det_size=variable.whole("PHOTO_FACE_DET_SIZE"),
            model_idle_timeout=variable.whole("AI_WORKER_MODEL_IDLE_TIMEOUT"),
            max_inference_batch=max(1, variable.whole("AI_WORKER_MAX_INFERENCE_BATCH")),
            idle_restart_seconds=variable.whole("AI_WORKER_IDLE_RESTART_SECONDS"),
            max_idle_rss_mb=variable.whole("AI_WORKER_MAX_IDLE_RSS_MB"),
            drop_file_cache=variable.flag("AI_WORKER_DROP_FILE_CACHE"),
            model_cache_dirs=variable.paths("AI_WORKER_MODEL_CACHE_DIRS"),
        )
        if variable.problems:
            raise SettingsError(
                "ai-worker.env, which the setup writes from its settings table: " + "; ".join(variable.problems)
            )
        return settings


_SETTINGS: Optional[WorkerSettings] = None


def settings() -> WorkerSettings:
    """The settings, read from the environment at the first call (the service
    makes it at its start, so a missing one stops it there); the service runs
    with these until it restarts. A test swaps them with `use_settings`."""
    global _SETTINGS
    if _SETTINGS is None:
        _SETTINGS = WorkerSettings.read(os.environ)
    return _SETTINGS


def use_settings(value: Optional[WorkerSettings]) -> None:
    """Replace the settings (None: read the environment again at the next call)."""
    global _SETTINGS
    _SETTINGS = value


def _query_gpu_inventory() -> List[dict]:
    """Physical NVIDIA GPUs as {index, uuid, free_bytes}, in PCI bus order.

    Queried via NVML (pynvml) or nvidia-smi so no CUDA context is created;
    initializing a context on every GPU just to read free memory would pin
    hundreds of MB of host RAM per device for the lifetime of the process.
    """
    try:
        import pynvml

        pynvml.nvmlInit()
        try:
            gpus = []
            for index in range(pynvml.nvmlDeviceGetCount()):
                handle = pynvml.nvmlDeviceGetHandleByIndex(index)
                memory = pynvml.nvmlDeviceGetMemoryInfo(handle)
                uuid = pynvml.nvmlDeviceGetUUID(handle)
                if isinstance(uuid, bytes):
                    uuid = uuid.decode()
                gpus.append({"index": index, "uuid": str(uuid), "free_bytes": int(memory.free)})
            return gpus
        finally:
            pynvml.nvmlShutdown()
    except Exception:
        pass
    try:
        output = subprocess.run(
            ["nvidia-smi", "--query-gpu=index,uuid,memory.free", "--format=csv,noheader,nounits"],
            capture_output=True,
            text=True,
            timeout=10,
            check=True,
        ).stdout
        gpus = []
        for line in output.strip().splitlines():
            parts = [item.strip() for item in line.split(",")]
            if len(parts) >= 3:
                gpus.append(
                    {
                        "index": int(parts[0]),
                        "uuid": parts[1],
                        "free_bytes": int(parts[2]) * 1024 * 1024,
                    }
                )
        return gpus
    except Exception:
        return []


def _visible_gpu_inventory(gpus: List[dict], visible_spec: Optional[str]) -> List[dict]:
    """Reorder/filter the physical inventory the way CUDA_VISIBLE_DEVICES does."""
    if visible_spec is None:
        return list(gpus)
    visible: List[dict] = []
    for entry in (item.strip() for item in visible_spec.split(",")):
        if not entry:
            continue
        if entry.lstrip("-").isdigit():
            match = next((gpu for gpu in gpus if gpu["index"] == int(entry)), None)
        else:
            match = next((gpu for gpu in gpus if str(gpu["uuid"]).startswith(entry)), None)
        if match is None:
            # CUDA stops enumerating at the first invalid entry.
            break
        visible.append(match)
    return visible


def _own_pids() -> set:
    """The numbers this process is known by: its own and the one it has in each
    namespace above it (the driver names a process by the host's number, and
    `NSpid` lists them from the outermost down)."""
    pids = {os.getpid()}
    try:
        with open("/proc/self/status", "r", encoding="utf-8") as status:
            for line in status:
                if line.startswith("NSpid:"):
                    pids.update(int(item) for item in line.split()[1:] if item.isdigit())
                    break
    except OSError:
        pass
    return pids


def process_vram_bytes() -> Optional[int]:
    """What this process takes of the GPUs' memory, for the status the AI-Router
    reads (the arbiter loads as many models on a group as its memory allows,
    ai-router-2026-11-01.md section 3). None when it cannot be told: no NVML or
    nvidia-smi, or this process is not in the driver's view (the number the
    driver gives need not be one of ours in another PID namespace). Read from
    the driver, so no CUDA context is created for it."""
    pids = _own_pids()
    try:
        import pynvml

        pynvml.nvmlInit()
        try:
            found = False
            total = 0
            for index in range(pynvml.nvmlDeviceGetCount()):
                handle = pynvml.nvmlDeviceGetHandleByIndex(index)
                for process in pynvml.nvmlDeviceGetComputeRunningProcesses(handle):
                    used = getattr(process, "usedGpuMemory", None)
                    if process.pid in pids and used is not None:
                        found = True
                        total += int(used)
            return total if found else None
        finally:
            pynvml.nvmlShutdown()
    except Exception:
        pass
    try:
        output = subprocess.run(
            ["nvidia-smi", "--query-compute-apps=pid,used_memory", "--format=csv,noheader,nounits"],
            capture_output=True,
            text=True,
            timeout=10,
            check=True,
        ).stdout
    except Exception:
        return None
    found = False
    total = 0
    for line in output.strip().splitlines():
        parts = [item.strip() for item in line.split(",")]
        if len(parts) >= 2 and parts[0].isdigit() and parts[1].isdigit() and int(parts[0]) in pids:
            found = True
            total += int(parts[1]) * 1024 * 1024
    return total if found else None


def pick_cuda_device() -> Optional[int]:
    """CUDA device index (torch/onnxruntime numbering) with the most free VRAM.

    Returns None when there is nothing to choose (zero or one visible GPU, or
    no NVML/nvidia-smi available); callers then keep their single-GPU default.
    """
    gpus = _query_gpu_inventory()
    visible = _visible_gpu_inventory(gpus, os.environ.get("CUDA_VISIBLE_DEVICES"))
    if len(visible) <= 1:
        return None
    best = max(range(len(visible)), key=lambda position: visible[position]["free_bytes"])
    chosen = visible[best]
    log_info(
        f"Selected cuda:{best} ({chosen['uuid']}, "
        f"{chosen['free_bytes'] // (1024 * 1024)} MiB free) among {len(visible)} GPUs"
    )
    return best


def cuda_has_fast_fp16(device: Any = 0) -> bool:
    """Whether a CUDA device runs fp16 fast: Volta (7.x) and newer. Consumer
    Pascal runs fp16 at 1/64 of fp32, so half precision there would be
    slower, not faster. The CLIP model and the OCR recognizer go by it."""
    try:
        import torch

        if not torch.cuda.is_available():
            return False
        major, _minor = torch.cuda.get_device_capability(device)
    except Exception:
        return False
    return int(major) >= 7


def resolve_yomitoku_device(device_policy: str) -> str:
    policy = str(device_policy or "").strip().lower()
    if policy == "cpu":
        return "cpu"
    try:
        import torch

        if not torch.cuda.is_available():
            return "cpu"
        if policy.startswith("cuda:"):
            try:
                return f"cuda:{int(policy.split(':', 1)[1])}"
            except ValueError:
                return "cuda"
        if policy in {"auto", "cuda"}:
            picked = pick_cuda_device()
            return "cuda" if picked is None else f"cuda:{picked}"
    except Exception:
        pass
    return "cpu"


# Logging goes to stdout/stderr only. The workers run under systemd, so
# journald handles retention and rotation; the old CWD-relative
# ``ai_error.log`` grew without bound and duplicated the journal.
def log_error(msg: str) -> None:
    timestamp = datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    print(f"[{timestamp}] ERROR: {msg}", file=sys.stderr)
    if sys.exc_info()[0]:
        print(traceback.format_exc(), file=sys.stderr, end="")
    sys.stderr.flush()


def log_info(msg: str) -> None:
    timestamp = datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    print(f"[{timestamp}] INFO: {msg}", flush=True)


def provider_signature(*names: str) -> str:
    """A hash of the named settings: a resident model is current while it is the same."""
    current = settings()
    data = {name: getattr(current, name) for name in names}
    return hashlib.sha256(json.dumps(data, sort_keys=True).encode()).hexdigest()


def model_idle_timeout_seconds() -> int:
    """Idle seconds after which loaded models are dropped to free (V)RAM.

    Zero or a negative value disables idle unloading.
    """
    return settings().model_idle_timeout


def _malloc_trim() -> None:
    """Return freed heap pages to the OS.

    glibc keeps freed memory inside its malloc arenas, so dropping a multi-GB
    model leaves the RSS (anonymous memory) almost unchanged until the arenas
    are explicitly trimmed.
    """
    try:
        ctypes.CDLL("libc.so.6").malloc_trim(0)
    except Exception:
        pass


def _model_cache_dirs() -> List[str]:
    current = settings()
    if current.model_cache_dirs:
        return list(current.model_cache_dirs)
    home = os.path.expanduser("~")
    xdg_cache = os.getenv("XDG_CACHE_HOME") or os.path.join(home, ".cache")
    hf_home = os.getenv("HF_HOME") or os.path.join(xdg_cache, "huggingface")
    model_dir = os.getenv("AI_MODEL_DIR", "/var/lib/rag-system/ai-models")
    by_mode = {
        "clip": [os.getenv("HUGGINGFACE_HUB_CACHE") or os.path.join(hf_home, "hub")],
        "face": [os.path.join(home, ".insightface")],
        "yomitoku": [os.path.join(xdg_cache, "yomitoku")],
        # The setup's fetched models (fetch_models.py), read-only to the service.
        "kokoro": [os.path.join(model_dir, "kokoro"), os.path.join(model_dir, "unidic")],
        "separator": [os.path.join(model_dir, "separator")],
    }
    # The three services (yomitoku / face / clip) share one HOME. Evicting
    # every cache directory from any of them threw away the *other*
    # processes' weights too, so each reload was a cold read from disk. Only
    # this process's own models are dropped (efficiency-fixes-2026-09-19.md 段 3).
    # A process is one family (main.create_app); without one (a test), all.
    family = (os.getenv("AI_WORKER_MODE") or "").strip().lower()
    dirs = by_mode.get(family) or [path for paths in by_mode.values() for path in paths]
    return [path for path in dirs if os.path.isdir(path)]


_LAST_FILE_CACHE_DROP = 0.0
# `unload_idle` can release two models within the same reaper tick; one walk
# of the cache directory covers both.
_FILE_CACHE_DROP_MIN_INTERVAL_SECONDS = 5.0


def drop_model_file_cache() -> None:
    """Ask the kernel to evict model weight files from the page cache.

    Reading multi-GB weights leaves their pages cached and attributed to this
    service's cgroup, which keeps memory pressure (systemd-oomd) high long
    after the models are unloaded. The files are read-only, so the pages are
    clean and droppable; the next model load re-reads them from disk.
    """
    if not settings().drop_file_cache:
        return
    fadvise = getattr(os, "posix_fadvise", None)
    if fadvise is None:
        return
    global _LAST_FILE_CACHE_DROP
    now = time.monotonic()
    if now - _LAST_FILE_CACHE_DROP < _FILE_CACHE_DROP_MIN_INTERVAL_SECONDS:
        return
    _LAST_FILE_CACHE_DROP = now
    for cache_dir in _model_cache_dirs():
        for dirpath, _dirnames, filenames in os.walk(cache_dir):
            for filename in filenames:
                path = os.path.join(dirpath, filename)
                try:
                    if os.path.getsize(path) < (1 << 20):
                        continue
                    fd = os.open(path, os.O_RDONLY)
                    try:
                        fadvise(fd, 0, 0, os.POSIX_FADV_DONTNEED)
                    finally:
                        os.close(fd)
                except OSError:
                    continue


def release_torch_memory() -> None:
    """Return freed model memory to the OS / GPU after dropping references."""
    import gc

    # Two passes so objects released by finalizers in the first pass are
    # collected too (torch modules commonly form reference cycles).
    gc.collect()
    gc.collect()
    try:
        import torch

        if torch.cuda.is_available():
            torch.cuda.empty_cache()
            torch.cuda.ipc_collect()
    except Exception:
        pass
    _malloc_trim()
    drop_model_file_cache()
