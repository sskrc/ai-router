import asyncio
import base64
import hmac
import json
import mimetypes
import os
import signal
import tempfile
import threading
import time
from contextlib import asynccontextmanager
from pathlib import Path
from typing import List, Optional

from fastapi import FastAPI, Header, HTTPException
from pydantic import BaseModel

try:
    from pillow_heif import register_heif_opener

    register_heif_opener()
except Exception:
    pass

from ai_worker_common import (
    INTERNAL_API_TOKEN,
    fetch_remote_config,
    log_error,
    log_info,
    model_idle_timeout_seconds,
)
from face_worker import analyze_face_image_bytes, analyze_face_images_bytes, face_runtime
from ocr_worker import runtime


class OcrRequest(BaseModel):
    image_b64: str
    filename: Optional[str] = None
    mime: Optional[str] = None


class FaceAnalyzeItem(BaseModel):
    image_b64: str
    frame_ms: Optional[int] = None


class FaceAnalyzeRequest(BaseModel):
    """Single image (``image_b64``) or a batch (``images``).

    Both shapes are accepted forever: the single form is what older backends
    and the startup benchmark send, the batch form is what the photo index
    worker uses so CLIP sees a real batch instead of one image per request.
    """

    image_b64: Optional[str] = None
    images: Optional[List[FaceAnalyzeItem]] = None
    frame_ms: Optional[int] = None
    include_embedding: bool = True
    include_faces: bool = True
    include_perceptual_hash: bool = True


# --- Service mode ---------------------------------------------------------
# One process serves ONE model family so load/unload and memory are isolated:
#   yomitoku (OCR) / face (InsightFace) / clip (image embedding + phash)
#   all      (legacy combined worker, used by tests)
AI_WORKER_MODE = (os.getenv("AI_WORKER_MODE") or "all").strip().lower()


def mode_allows(*modes: str) -> bool:
    return AI_WORKER_MODE == "all" or AI_WORKER_MODE in modes


# --- FastAPI -------------------------------------------------------------
@asynccontextmanager
async def _lifespan(_app: FastAPI):
    # Replaces the deprecated @app.on_event("startup") hook.
    start_model_reaper()
    yield


app = FastAPI(title=f"AI-Worker Service ({AI_WORKER_MODE})", lifespan=_lifespan)

# Simple in-process queue: inference requests are handled strictly one at a
# time; concurrent callers wait here in arrival order.
_INFERENCE_LOCK = asyncio.Lock()


def _max_inference_batch() -> int:
    """Largest group of images handed to the models in one forward pass.

    The photo index worker sends ~12, but the endpoint must not let an
    arbitrarily large request decide how much lands on the GPU at once, so a
    bigger batch is split into chunks of this size.
    """
    try:
        return max(1, int(os.getenv("AI_WORKER_MAX_INFERENCE_BATCH", "16")))
    except ValueError:
        return 16


MAX_INFERENCE_BATCH = _max_inference_batch()


def require_internal_token(x_internal_token: Optional[str]) -> None:
    if not INTERNAL_API_TOKEN:
        raise HTTPException(status_code=503, detail="Internal API token is not configured")
    # Constant-time compare: the token must not be recoverable byte-by-byte
    # through response timing, even on a loopback-only listener.
    if not hmac.compare_digest((x_internal_token or "").encode(), INTERNAL_API_TOKEN.encode()):
        raise HTTPException(status_code=403, detail="Invalid internal token")


def _decode_image_payload(image_b64: str) -> bytes:
    payload = (image_b64 or "").strip()
    if not payload:
        raise HTTPException(status_code=400, detail="image_b64 is required")
    if payload.startswith("data:") and "," in payload:
        payload = payload.split(",", 1)[1]
    try:
        return base64.b64decode(payload, validate=True)
    except Exception as exc:
        raise HTTPException(status_code=400, detail=f"Invalid image_b64: {exc}") from exc


def _ocr_suffix(filename: Optional[str], mime: Optional[str]) -> str:
    if filename:
        suffix = Path(filename).suffix
        if suffix:
            return suffix
    if mime:
        guessed = mimetypes.guess_extension(mime.split(";", 1)[0].strip().lower())
        if guessed:
            return guessed
    return ".png"


def refresh_worker_runtime() -> None:
    fetch_remote_config()
    runtime.refresh()


def collect_device_status(ensure_loaded: bool = False) -> dict:
    refresh_worker_runtime()
    ocr_status = runtime.ocr_status(ensure_loaded=ensure_loaded)
    face_status = face_runtime.face_status(ensure_loaded=ensure_loaded)
    return {
        "status": "ok",
        "ocr": ocr_status,
        "face": face_status,
    }


_MODEL_REAPER_STARTED = threading.Event()
_inflight_requests = 0
_inflight_lock = threading.Lock()


@app.middleware("http")
async def _track_inflight_requests(request, call_next):
    global _inflight_requests
    with _inflight_lock:
        _inflight_requests += 1
    try:
        return await call_next(request)
    finally:
        with _inflight_lock:
            _inflight_requests -= 1


def idle_restart_seconds() -> int:
    """Idle seconds after which the whole worker process restarts.

    Unloading the models cannot return everything to the OS: the CUDA
    context, cuDNN handles and allocator fragmentation stay pinned in the
    process. systemd runs the worker with Restart=always, so a graceful exit
    after a fully idle period is the only complete reclaim. Torch and the
    models load lazily, so the fresh process stays small until the next
    request. Zero or a negative value disables the restart.
    """
    try:
        return int(os.getenv("AI_WORKER_IDLE_RESTART_SECONDS", "600"))
    except ValueError:
        return 600


def _any_model_loaded() -> bool:
    ocr_provider = runtime.ocr_provider
    return (
        face_runtime.face_app is not None
        or face_runtime.embedding_model is not None
        or (ocr_provider is not None and ocr_provider.loaded)
    )


def _any_model_loaded_once() -> bool:
    ocr_provider = runtime.ocr_provider
    return (
        face_runtime.face_loaded_once
        or face_runtime.embedding_loaded_once
        or (ocr_provider is not None and ocr_provider.last_used > 0)
    )


def _model_reaper_loop() -> None:
    # Drop models that have not served a request for a while so their (V)RAM
    # is available to the rest of the stack; they reload on the next request.
    fully_idle_since: Optional[float] = None
    while True:
        time.sleep(30)
        try:
            idle_timeout = model_idle_timeout_seconds()
            if idle_timeout > 0:
                face_runtime.unload_idle(idle_timeout)
                runtime.unload_idle(idle_timeout)

            restart_timeout = idle_restart_seconds()
            if restart_timeout <= 0:
                fully_idle_since = None
                continue
            with _inflight_lock:
                busy = _inflight_requests > 0
            if busy or _any_model_loaded() or not _any_model_loaded_once():
                fully_idle_since = None
                continue
            if fully_idle_since is None:
                fully_idle_since = time.monotonic()
                continue
            if time.monotonic() - fully_idle_since >= restart_timeout:
                log_info(
                    "Restarting idle AI worker to fully release model memory "
                    f"(idle for {int(time.monotonic() - fully_idle_since)}s; "
                    "systemd restarts the service)"
                )
                # SIGTERM lets uvicorn finish any request that slipped in and
                # exit cleanly; Restart=always brings the worker back fresh.
                os.kill(os.getpid(), signal.SIGTERM)
                return
        except Exception as error:
            log_error(f"Model idle unloader failed: {error}")


def start_model_reaper() -> None:
    if _MODEL_REAPER_STARTED.is_set():
        return
    _MODEL_REAPER_STARTED.set()
    threading.Thread(target=_model_reaper_loop, name="model-reaper", daemon=True).start()


@app.post("/api/ai/ocr")
async def post_ocr(request: OcrRequest, x_internal_token: Optional[str] = Header(None)):
    require_internal_token(x_internal_token)
    if not mode_allows("yomitoku"):
        raise HTTPException(status_code=404, detail=f"OCR is not served by mode {AI_WORKER_MODE}")
    try:
        refresh_worker_runtime()
        image_bytes = _decode_image_payload(request.image_b64)
        suffix = _ocr_suffix(request.filename, request.mime)
        with tempfile.NamedTemporaryFile(suffix=suffix, delete=False) as tmp:
            tmp.write(image_bytes)
            tmp_path = tmp.name
        try:
            async with _INFERENCE_LOCK:
                result = await asyncio.to_thread(runtime.ocr, tmp_path)
            device = runtime.ocr_provider.runtime_device() if runtime.ocr_provider else "disabled"
            warnings = list(result.warnings or [])
            if result.provider == "disabled" and not warnings:
                warnings.append("OCR provider is disabled")
            return {
                "text": result.text,
                "layout": result.layout,
                "coordinate_space": result.coordinate_space,
                "image_size": result.image_size,
                "provider": result.provider,
                "device": device,
                "warnings": warnings,
            }
        finally:
            try:
                os.remove(tmp_path)
            except OSError:
                pass
    except HTTPException:
        raise
    except Exception as e:
        log_error(f"OCR fetch error for {request.filename or 'unknown'}: {e}")
        raise HTTPException(status_code=500, detail=str(e))


@app.post("/api/ai/photo/analyze")
async def post_photo_analyze(
    request: FaceAnalyzeRequest,
    x_internal_token: Optional[str] = Header(None),
):
    require_internal_token(x_internal_token)
    if not mode_allows("face", "clip"):
        raise HTTPException(
            status_code=404,
            detail=f"Photo analysis is not served by mode {AI_WORKER_MODE}",
        )
    # A dedicated process must never load the other family's model, even if
    # a caller sends the wrong flags.
    include_embedding = request.include_embedding and mode_allows("clip")
    include_faces = request.include_faces and mode_allows("face")
    include_perceptual_hash = request.include_perceptual_hash
    if not any([include_embedding, include_faces, include_perceptual_hash]):
        raise HTTPException(status_code=400, detail="At least one analysis output must be requested")
    if request.images is not None and request.image_b64 is not None:
        raise HTTPException(status_code=400, detail="Send either image_b64 or images, not both")

    batched = request.images is not None
    if batched and not request.images:
        raise HTTPException(status_code=400, detail="images must not be empty")

    try:
        refresh_worker_runtime()
        if not batched:
            image_bytes = _decode_image_payload(request.image_b64 or "")
            async with _INFERENCE_LOCK:
                result = await asyncio.to_thread(
                    analyze_face_image_bytes,
                    image_bytes,
                    request.frame_ms,
                    include_embedding,
                    include_faces,
                    include_perceptual_hash,
                )
            return result

        # Batch form: decode up front so a broken base64 payload becomes that
        # element's error instead of a 400 for the whole request.
        items: List[tuple[Optional[bytes], Optional[int]]] = []
        decode_errors: dict[int, str] = {}
        for index, item in enumerate(request.images):
            try:
                items.append((_decode_image_payload(item.image_b64), item.frame_ms))
            except HTTPException as error:
                items.append((None, item.frame_ms))
                decode_errors[index] = str(error.detail)

        results: List[dict] = []
        async with _INFERENCE_LOCK:
            # Chunked so an oversized request cannot put an unbounded batch on
            # the GPU; the whole call still holds the lock once.
            for start in range(0, len(items), MAX_INFERENCE_BATCH):
                chunk = items[start : start + MAX_INFERENCE_BATCH]
                results.extend(
                    await asyncio.to_thread(
                        analyze_face_images_bytes,
                        chunk,
                        include_embedding,
                        include_faces,
                        include_perceptual_hash,
                    )
                )
        for index, detail in decode_errors.items():
            if index < len(results):
                results[index] = {"error": detail}
        return {"results": results}
    except HTTPException:
        raise
    except Exception as e:
        log_error(f"Photo analysis fetch error: {e}")
        raise HTTPException(status_code=500, detail=str(e))


def _current_rss_mb() -> int:
    try:
        with open("/proc/self/status", "r", encoding="utf-8") as status:
            for line in status:
                if line.startswith("VmRSS"):
                    return int(line.split()[1]) // 1024
    except Exception:
        pass
    return 0


def max_idle_rss_mb() -> int:
    """RSS ceiling after an unload; above it the process restarts itself so
    the memory is guaranteed back to the OS. 0 disables."""
    try:
        return int(os.getenv("AI_WORKER_MAX_IDLE_RSS_MB", "2048"))
    except ValueError:
        return 2048


def _maybe_restart_after_unload() -> None:
    limit = max_idle_rss_mb()
    if limit <= 0:
        return
    rss = _current_rss_mb()
    if rss <= limit:
        return
    log_info(
        f"RSS {rss}MB still above {limit}MB after unload; restarting worker "
        "(systemd brings it back in seconds)"
    )

    def _restart() -> None:
        time.sleep(0.5)
        os.kill(os.getpid(), signal.SIGTERM)

    threading.Thread(target=_restart, daemon=True).start()


@app.post("/api/ai/load")
async def post_load(x_internal_token: Optional[str] = Header(None)):
    """Warm this service's model ahead of a batch."""
    require_internal_token(x_internal_token)
    try:
        def _load() -> dict:
            # A batch is starting: take the current settings, not a cached copy.
            fetch_remote_config(force=True)
            if mode_allows("yomitoku"):
                runtime.refresh()
                runtime.ocr_status(ensure_loaded=True)
            if mode_allows("face"):
                face_runtime.face_status(ensure_loaded=True)
            if mode_allows("clip"):
                face_runtime._load_embedding_model()
            return {"status": "ok"}

        async with _INFERENCE_LOCK:
            return await asyncio.to_thread(_load)
    except HTTPException:
        raise
    except Exception as e:
        log_error(f"Load request failed: {e}")
        raise HTTPException(status_code=500, detail=str(e))


@app.post("/api/ai/unload")
async def post_unload(x_internal_token: Optional[str] = Header(None)):
    """Unload all models immediately.

    Called by the scheduler when this service's group is handed to another
    model. If the process still holds too much memory afterwards it restarts
    itself (the API returns first; systemd restores it within seconds).
    """
    require_internal_token(x_internal_token)
    try:
        def _unload_all() -> dict:
            face_runtime.unload_face()
            face_runtime.unload_embedding()
            provider = runtime.ocr_provider
            if provider is not None:
                provider.unload()
            return {"status": "ok"}

        async with _INFERENCE_LOCK:
            result = await asyncio.to_thread(_unload_all)
        _maybe_restart_after_unload()
        return result
    except HTTPException:
        raise
    except Exception as e:
        log_error(f"Unload request failed: {e}")
        raise HTTPException(status_code=500, detail=str(e))


@app.get("/api/ai/status")
@app.get("/api/ai/device-status")
async def get_device_status(
    ensure_loaded: bool = False,
    x_internal_token: Optional[str] = Header(None),
):
    """Report worker/model state.

    Plain status polls must not force models into memory — they would defeat
    the idle unloader. Pass ensure_loaded=true (used by the startup benchmark
    warmup) to load the models and verify their devices.
    """
    require_internal_token(x_internal_token)
    try:
        return await asyncio.to_thread(collect_device_status, ensure_loaded)
    except HTTPException:
        raise
    except Exception as e:
        log_error(f"Device status fetch error: {e}")
        raise HTTPException(status_code=500, detail=str(e))


if __name__ == "__main__":
    import uvicorn

    fetch_remote_config()
    runtime.refresh()
    log_info(f"AI worker ready: {json.dumps(runtime.status(), ensure_ascii=False)}")
    log_info("Starting AI Worker API in API-only mode")
    uvicorn.run(
        app,
        host=os.getenv("AI_WORKER_HOST", "127.0.0.1"),
        # AI_WORKER_SERVICE_PORT wins over the shared env file's
        # AI_WORKER_PORT (systemd EnvironmentFile overrides Environment=).
        port=int(os.getenv("AI_WORKER_SERVICE_PORT") or os.getenv("AI_WORKER_PORT", "8000")),
    )
