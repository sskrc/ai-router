from __future__ import annotations

import ctypes
import hashlib
import json
import os
import subprocess
import sys
import time
import traceback
from datetime import datetime
from typing import List, Optional, Sequence

import requests
from dotenv import load_dotenv

load_dotenv()


def forbid_inspection() -> None:
    """Make this process undumpable, as the index worker and the Whisper
    service make themselves: the programs it starts run as the same user, and
    read its AI token from /proc/<pid>/environ otherwise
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


# Unset falls back to the backend's own port (FS_API_PORT) instead of a fixed
# 3000, the same default the index worker and async-setup.sh use (PA-248).
# Set-but-empty is deliberate on an AI-only node and stays empty.
API_BASE_URL = os.getenv(
    "INTERNAL_BACKEND_API_URL",
    f"http://127.0.0.1:{(os.getenv('FS_API_PORT') or '3000').strip()}/api/v1/internal",
).rstrip("/")
# Prefer the AI-node token. It is accepted on the worker-config endpoint only
# and never selects a user id, so a compromised inference node cannot use it to
# reach anyone's files; the shared FS_INTERNAL_API_TOKEN can (remaining.md 12).
# Falling back keeps nodes that have not been re-provisioned working.
INTERNAL_API_TOKEN = (
    (os.getenv("FS_AI_INTERNAL_API_TOKEN") or "").strip()
    or (os.getenv("FS_INTERNAL_API_TOKEN") or "").strip()
    or None
)


DEFAULT_REMOTE_CONFIG = {
    "yomitoku_ocr_enabled": True,
    "photo_face_detection_enabled": os.getenv("PHOTO_FACE_DETECTION_ENABLED", "true").lower() != "false",
    "photo_similarity_detection_enabled": os.getenv("PHOTO_SIMILARITY_DETECTION_ENABLED", "true").lower() != "false",
    "photo_semantic_search_enabled": os.getenv("PHOTO_SEMANTIC_SEARCH_ENABLED", "true").lower() != "false",
    "photo_ai_device_policy": os.getenv("PHOTO_AI_DEVICE_POLICY", "auto"),
    "photo_image_embedding_model": os.getenv("PHOTO_IMAGE_EMBEDDING_MODEL", "google/siglip2-base-patch16-256"),
    # Off by default: it lets the weights repository execute its own Python
    # inside this process. Only turn it on for a model that needs it.
    "photo_image_embedding_trust_remote_code": os.getenv(
        "PHOTO_IMAGE_EMBEDDING_TRUST_REMOTE_CODE", "false"
    ).strip().lower() in {"1", "true", "yes", "on"},
    "photo_face_det_size": int(os.getenv("PHOTO_FACE_DET_SIZE", "640")),
    "AI_OCR_DEVICE": os.getenv("AI_OCR_DEVICE", "auto"),
    # The backend's worker-config does not carry this one, so the setting
    # reaches the worker through ai-worker.env (PA-324; int_config parses it).
    "AI_WORKER_MODEL_IDLE_TIMEOUT": os.getenv("AI_WORKER_MODEL_IDLE_TIMEOUT", "120"),
}
REMOTE_CONFIG = dict(DEFAULT_REMOTE_CONFIG)
# The keys of the backend's AiWorkerConfigResponse (api/config.rs), with the
# type each carries. Only these are taken from a response: whoever answers on
# the backend's loopback port is not authenticated, so the model's location,
# trust_remote_code, the idle time, the face detection size and the device
# policy stay with the worker's own environment (security-review-2026-10-12.md
# SE-15). A test keeps this table in step with the response struct.
BACKEND_CONFIG_KEYS = {
    "yomitoku_ocr_enabled": bool,
    "photo_face_detection_enabled": bool,
    "photo_similarity_detection_enabled": bool,
    "photo_semantic_search_enabled": bool,
    "AI_OCR_DEVICE": str,
}
# How long a fetched copy of the backend config stays usable. The backend
# probes this worker's /api/ai/status on a 2s budget, and that handler refreshes
# the runtime config: without a TTL every poll called back into the backend's
# /config, so backend load turned into worker status timeouts (and vice versa).
REMOTE_CONFIG_TTL_SECONDS = 30.0
_REMOTE_CONFIG_FETCHED_AT: float = 0.0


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


def backend_headers(user_id: Optional[int] = None, admin: bool = False) -> dict:
    headers = {}
    if user_id is not None:
        headers["X-User-ID"] = str(user_id)
    if admin:
        headers["X-Role"] = "admin"
    if INTERNAL_API_TOKEN:
        headers["X-Internal-Token"] = INTERNAL_API_TOKEN
    return headers


def fetch_remote_config(force: bool = False) -> None:
    global REMOTE_CONFIG, _REMOTE_CONFIG_FETCHED_AT
    # An AI-only node has no backend to ask (INTERNAL_BACKEND_API_URL is set
    # empty there); run on the env-derived defaults instead of probing.
    if not API_BASE_URL:
        return
    now = time.monotonic()
    if not force and now - _REMOTE_CONFIG_FETCHED_AT < REMOTE_CONFIG_TTL_SECONDS:
        return
    # Stamped before the request, so a slow or unreachable backend costs at
    # most one attempt per TTL instead of one per status poll.
    _REMOTE_CONFIG_FETCHED_AT = now
    try:
        response = requests.get(
            f"{API_BASE_URL}/ai/worker-config",
            headers=backend_headers(),
            timeout=2,
        )
        if response.status_code == 200:
            body = response.json()
            if isinstance(body, dict):
                merged = dict(DEFAULT_REMOTE_CONFIG)
                for key, kind in BACKEND_CONFIG_KEYS.items():
                    value = body.get(key)
                    if isinstance(value, kind):
                        merged[key] = value
                REMOTE_CONFIG = merged
    except Exception as e:
        log_info(f"Failed to fetch remote config: {e}")


def config_value(key: str, default=None):
    return REMOTE_CONFIG.get(key, DEFAULT_REMOTE_CONFIG.get(key, default))


def str_config(key: str, default: str = "") -> str:
    value = config_value(key, default)
    return str(value).strip() if value is not None else default


def bool_config(key: str, default: bool = False) -> bool:
    value = config_value(key, default)
    if isinstance(value, bool):
        return value
    if value is None:
        return default
    return str(value).strip().lower() in {"1", "true", "yes", "on"}


def int_config(key: str, default: int) -> int:
    value = config_value(key, default)
    try:
        return int(value)
    except Exception:
        return default


def provider_signature(keys: Sequence[str]) -> str:
    data = {key: config_value(key) for key in keys}
    return hashlib.sha256(json.dumps(data, sort_keys=True).encode()).hexdigest()


def model_idle_timeout_seconds() -> int:
    """Idle seconds after which loaded models are dropped to free (V)RAM.

    Zero or a negative value disables idle unloading.
    """
    return int_config("AI_WORKER_MODEL_IDLE_TIMEOUT", 120)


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
    configured = os.getenv("AI_WORKER_MODEL_CACHE_DIRS")
    if configured:
        return [path for path in (item.strip() for item in configured.split(os.pathsep)) if path]
    home = os.path.expanduser("~")
    xdg_cache = os.getenv("XDG_CACHE_HOME") or os.path.join(home, ".cache")
    hf_home = os.getenv("HF_HOME") or os.path.join(xdg_cache, "huggingface")
    by_mode = {
        "clip": [os.getenv("HUGGINGFACE_HUB_CACHE") or os.path.join(hf_home, "hub")],
        "face": [os.path.join(home, ".insightface")],
        "yomitoku": [os.path.join(xdg_cache, "yomitoku")],
    }
    # The three services (yomitoku / face / clip) share one HOME. Evicting
    # every cache directory from any of them threw away the *other*
    # processes' weights too, so each reload was a cold read from disk. Only
    # this process's own models are dropped (efficiency-fixes-2026-09-19.md 段 3).
    mode = (os.getenv("AI_WORKER_MODE") or "all").strip().lower()
    if mode in by_mode:
        dirs = by_mode[mode]
    else:
        dirs = [path for paths in by_mode.values() for path in paths]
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
    if os.getenv("AI_WORKER_DROP_FILE_CACHE", "true").strip().lower() in {"0", "false", "no", "off"}:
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
