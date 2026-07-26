from __future__ import annotations

import hashlib
import json
import os
import sys
import traceback
from datetime import datetime
from typing import Optional, Sequence

import requests
from dotenv import load_dotenv

load_dotenv()


API_BASE_URL = os.getenv(
    "INTERNAL_BACKEND_API_URL",
    "http://127.0.0.1:3000/api/v1/internal",
).rstrip("/")
INTERNAL_API_TOKEN = (os.getenv("FS_INTERNAL_API_TOKEN") or "").strip() or None


DEFAULT_REMOTE_CONFIG = {
    "yomitoku_ocr_enabled": True,
    "photo_face_detection_enabled": os.getenv("PHOTO_FACE_DETECTION_ENABLED", "true").lower() != "false",
    "photo_similarity_detection_enabled": os.getenv("PHOTO_SIMILARITY_DETECTION_ENABLED", "true").lower() != "false",
    "photo_ai_device_policy": os.getenv("PHOTO_AI_DEVICE_POLICY", "auto"),
    "photo_image_embedding_model": os.getenv("PHOTO_IMAGE_EMBEDDING_MODEL", "openai/clip-vit-base-patch32"),
    "photo_face_det_size": int(os.getenv("PHOTO_FACE_DET_SIZE", "640")),
    "AI_OCR_DEVICE": os.getenv("AI_OCR_DEVICE", "auto"),
}
REMOTE_CONFIG = dict(DEFAULT_REMOTE_CONFIG)


def resolve_yomitoku_device(device_policy: str) -> str:
    policy = str(device_policy or "").strip().lower()
    if policy == "cpu":
        return "cpu"
    try:
        import torch

        if (policy in {"auto", "cuda"} or policy.startswith("cuda")) and torch.cuda.is_available():
            return "cuda"
    except Exception:
        pass
    return "cpu"


def log_error(msg: str) -> None:
    timestamp = datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    formatted = f"[{timestamp}] ERROR: {msg}\n"
    print(formatted, file=sys.stderr)
    try:
        with open("ai_error.log", "a", encoding="utf-8") as f:
            f.write(formatted)
            if sys.exc_info()[0]:
                f.write(traceback.format_exc())
            f.write("-" * 40 + "\n")
    except Exception:
        pass


def log_info(msg: str) -> None:
    timestamp = datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    formatted = f"[{timestamp}] INFO: {msg}"
    print(formatted)
    try:
        with open("ai_error.log", "a", encoding="utf-8") as f:
            f.write(formatted + "\n")
    except Exception:
        pass


def backend_headers(user_id: Optional[int] = None, admin: bool = False) -> dict:
    headers = {}
    if user_id is not None:
        headers["X-User-ID"] = str(user_id)
    if admin:
        headers["X-Role"] = "admin"
    if INTERNAL_API_TOKEN:
        headers["X-Internal-Token"] = INTERNAL_API_TOKEN
    return headers


def fetch_remote_config() -> None:
    global REMOTE_CONFIG
    try:
        response = requests.get(
            f"{API_BASE_URL}/config",
            headers=backend_headers(),
            timeout=2,
        )
        if response.status_code == 200:
            merged = dict(DEFAULT_REMOTE_CONFIG)
            merged.update({k: v for k, v in response.json().items() if v is not None})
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


def release_torch_memory() -> None:
    """Return freed model memory to the OS / GPU after dropping references."""
    import gc

    gc.collect()
    try:
        import torch

        if torch.cuda.is_available():
            torch.cuda.empty_cache()
            torch.cuda.ipc_collect()
    except Exception:
        pass
