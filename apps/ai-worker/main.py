import asyncio
import base64
import hmac
import json
import mimetypes
import os
import signal
import shutil
import tempfile
import threading
import time
from contextlib import asynccontextmanager
from dataclasses import dataclass
from pathlib import Path
from typing import List, Optional

from fastapi import FastAPI, Header, HTTPException, Request
from pydantic import BaseModel

try:
    from pillow_heif import register_heif_opener

    register_heif_opener()
except Exception:
    pass

import ai_worker_common as _common

# Before any model loads or child starts (SC-47).
_common.forbid_inspection()

from ai_worker_common import (
    INTERNAL_API_TOKEN,
    fetch_remote_config,
    log_error,
    log_info,
    model_idle_timeout_seconds,
)
from face_worker import (
    analyze_face_image_bytes,
    analyze_face_images_bytes,
    encode_texts,
    face_runtime,
)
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


class PhotoEncodeTextRequest(BaseModel):
    """Search queries to run through the text tower of the photo model."""

    texts: Optional[List[str]] = None


# A search query is short and a page of results needs a handful of them at
# most; these bounds keep one request from turning into a GPU batch job.
MAX_ENCODE_TEXTS = 64
MAX_ENCODE_TEXT_CHARS = 512
# The most an encode-text body may be. 64 queries of 512 characters fit even
# with every character escaped as a \u surrogate pair (12 bytes): ~400KB.
MAX_ENCODE_TEXT_BODY_BYTES = 1024 * 1024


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


# --- Binary upload path --------------------------------
#
# Images used to arrive only as base64 inside JSON: 33% more bytes on the
# wire, and FastAPI/pydantic parsed the whole body before anything ran, so the
# peak was roughly 2.33x the original for every request (a 12MP photo is ~5MB,
# and photo indexing sends batches). multipart/form-data hands us an
# ``UploadFile`` whose spooled file spills to disk past a threshold, so the
# batch never has to exist as one contiguous decoded blob.
#
# The JSON shapes stay accepted forever: an AI node is provisioned separately
# from the backend, so a newer backend regularly talks to an older worker.
# Nothing here declares ``UploadFile``/``Form`` in a route signature either —
# that would make FastAPI raise at import time when ``python-multipart`` is
# missing, taking down a worker that would otherwise serve JSON fine.

MULTIPART_CONTENT_TYPE = "multipart/form-data"
# Answered when a multipart request arrives at a worker without the parser.
# The Rust clients treat it as "this worker is JSON-only" and retry.
MULTIPART_UNSUPPORTED_DETAIL = "multipart is not supported by this worker"


def _is_multipart(request: Request) -> bool:
    return (request.headers.get("content-type") or "").lower().startswith(
        MULTIPART_CONTENT_TYPE
    )


async def _read_form(request: Request):
    """``request.form()``, or a 415 when ``python-multipart`` is absent."""
    try:
        return await request.form()
    except (ImportError, AssertionError, RuntimeError) as exc:
        log_error(f"multipart parse unavailable: {exc}")
        raise HTTPException(
            status_code=415, detail=MULTIPART_UNSUPPORTED_DETAIL
        ) from exc


def _form_bool(form, name: str, default: bool) -> bool:
    raw = form.get(name)
    if raw is None or hasattr(raw, "read"):
        return default
    return str(raw).strip().lower() in {"1", "true", "yes", "on"}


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
    """The status of this process's own model family only. Asked to load
    (`ensure_loaded`, the start-up benchmark), it loads only that family:
    the OCR process used to load InsightFace and the face process YomiToku,
    holding the VRAM until the idle unload (AR-104)."""
    refresh_worker_runtime()
    status: dict = {"status": "ok"}
    if mode_allows("yomitoku"):
        status["ocr"] = runtime.ocr_status(ensure_loaded=ensure_loaded)
    if mode_allows("face"):
        status["face"] = face_runtime.face_status(ensure_loaded=ensure_loaded)
    if mode_allows("clip"):
        if ensure_loaded:
            # dimension / text_encoder below can only be read off a loaded
            # model, and the warmup probe is exactly the caller that wants them.
            face_runtime._load_embedding_model()
        # The embedding model's width and whether it has a text tower; the
        # backend reads them from here to size its Qdrant photo collection.
        # Reported without loading anything (see embedding_status).
        status["image_embedding"] = face_runtime.embedding_status()
    return status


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


async def _ocr_temp_file(request: Request) -> tuple[str, Optional[str]]:
    """Write the request's image to a temp file; return (path, filename).

    multipart streams the part straight to disk, so neither the base64 text
    nor the decoded bytes are ever held whole in memory. JSON keeps the old
    decode-then-write path.
    """
    if _is_multipart(request):
        form = await _read_form(request)
        # Closing releases the spooled part, which starlette puts on disk once
        # it outgrows its in-memory threshold.
        try:
            upload = form.get("image")
            if upload is None or not hasattr(upload, "read"):
                raise HTTPException(status_code=400, detail="image part is required")
            filename = getattr(upload, "filename", None)
            suffix = _ocr_suffix(filename, getattr(upload, "content_type", None))
            with tempfile.NamedTemporaryFile(suffix=suffix, delete=False) as tmp:
                shutil.copyfileobj(upload.file, tmp, length=1024 * 1024)
                return tmp.name, filename
        finally:
            await form.close()
    body = OcrRequest(**(await request.json()))
    image_bytes = _decode_image_payload(body.image_b64)
    suffix = _ocr_suffix(body.filename, body.mime)
    with tempfile.NamedTemporaryFile(suffix=suffix, delete=False) as tmp:
        tmp.write(image_bytes)
        return tmp.name, body.filename


@app.post("/api/ai/ocr")
async def post_ocr(request: Request, x_internal_token: Optional[str] = Header(None)):
    require_internal_token(x_internal_token)
    if not mode_allows("yomitoku"):
        raise HTTPException(status_code=404, detail=f"OCR is not served by mode {AI_WORKER_MODE}")
    filename: Optional[str] = None
    try:
        refresh_worker_runtime()
        tmp_path, filename = await _ocr_temp_file(request)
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
        log_error(f"OCR fetch error for {filename or 'unknown'}: {e}")
        raise HTTPException(status_code=500, detail=str(e))


@dataclass
class _AnalyzeInput:
    """Both request shapes normalized to raw bytes.

    Re-encoding a multipart part back into base64 just to reuse the pydantic
    model would undo the point of the change, so the shared code below works
    from bytes and each shape fills this in its own way.
    """

    items: List[tuple[Optional[bytes], Optional[int]]]
    decode_errors: dict
    batched: bool
    include_embedding: bool
    include_faces: bool
    include_perceptual_hash: bool


def _analyze_input_from_json(body: FaceAnalyzeRequest) -> _AnalyzeInput:
    if body.images is not None and body.image_b64 is not None:
        raise HTTPException(status_code=400, detail="Send either image_b64 or images, not both")
    batched = body.images is not None
    if batched and not body.images:
        raise HTTPException(status_code=400, detail="images must not be empty")

    items: List[tuple[Optional[bytes], Optional[int]]] = []
    decode_errors: dict = {}
    if batched:
        # Decode up front so a broken base64 payload becomes that element's
        # error instead of a 400 for the whole request.
        for index, item in enumerate(body.images or []):
            try:
                items.append((_decode_image_payload(item.image_b64), item.frame_ms))
            except HTTPException as error:
                items.append((None, item.frame_ms))
                decode_errors[index] = str(error.detail)
    else:
        items.append((_decode_image_payload(body.image_b64 or ""), body.frame_ms))
    return _AnalyzeInput(
        items=items,
        decode_errors=decode_errors,
        batched=batched,
        include_embedding=body.include_embedding,
        include_faces=body.include_faces,
        include_perceptual_hash=body.include_perceptual_hash,
    )


async def _analyze_input_from_multipart(request: Request) -> _AnalyzeInput:
    """Images as repeated ``images`` file parts (order = batch order), with
    everything else in an ``options`` JSON text part."""
    form = await _read_form(request)
    try:
        return await _analyze_input_from_form(form)
    finally:
        # See the OCR path: spooled parts can be real files on disk.
        await form.close()


async def _analyze_input_from_form(form) -> _AnalyzeInput:
    uploads = [value for value in form.getlist("images") if hasattr(value, "read")]
    if not uploads:
        raise HTTPException(status_code=400, detail="images part is required")

    raw_options = form.get("options")
    options: dict = {}
    if isinstance(raw_options, str) and raw_options.strip():
        try:
            parsed = json.loads(raw_options)
        except ValueError as exc:
            raise HTTPException(status_code=400, detail=f"Invalid options: {exc}") from exc
        if isinstance(parsed, dict):
            options = parsed

    frame_ms_list = options.get("frame_ms")
    if not isinstance(frame_ms_list, list):
        frame_ms_list = []

    def flag(name: str) -> bool:
        value = options.get(name)
        return value if isinstance(value, bool) else _form_bool(form, name, True)

    items: List[tuple[Optional[bytes], Optional[int]]] = []
    for index, upload in enumerate(uploads):
        data = await upload.read()
        frame_ms = frame_ms_list[index] if index < len(frame_ms_list) else None
        items.append((data, frame_ms if isinstance(frame_ms, int) else None))

    batched = options.get("batch")
    if not isinstance(batched, bool):
        batched = len(items) > 1
    return _AnalyzeInput(
        items=items,
        decode_errors={},
        batched=batched,
        include_embedding=flag("include_embedding"),
        include_faces=flag("include_faces"),
        include_perceptual_hash=flag("include_perceptual_hash"),
    )


@app.post("/api/ai/photo/analyze")
async def post_photo_analyze(
    request: Request,
    x_internal_token: Optional[str] = Header(None),
):
    require_internal_token(x_internal_token)
    if not mode_allows("face", "clip"):
        raise HTTPException(
            status_code=404,
            detail=f"Photo analysis is not served by mode {AI_WORKER_MODE}",
        )
    if _is_multipart(request):
        parsed = await _analyze_input_from_multipart(request)
    else:
        parsed = _analyze_input_from_json(FaceAnalyzeRequest(**(await request.json())))

    # A dedicated process must never load the other family's model, even if
    # a caller sends the wrong flags.
    include_embedding = parsed.include_embedding and mode_allows("clip")
    include_faces = parsed.include_faces and mode_allows("face")
    include_perceptual_hash = parsed.include_perceptual_hash
    if not any([include_embedding, include_faces, include_perceptual_hash]):
        raise HTTPException(status_code=400, detail="At least one analysis output must be requested")

    try:
        refresh_worker_runtime()
        if not parsed.batched:
            image_bytes, frame_ms = parsed.items[0]
            async with _INFERENCE_LOCK:
                result = await asyncio.to_thread(
                    analyze_face_image_bytes,
                    image_bytes,
                    frame_ms,
                    include_embedding,
                    include_faces,
                    include_perceptual_hash,
                )
            return result

        results: List[dict] = []
        async with _INFERENCE_LOCK:
            # Chunked so an oversized request cannot put an unbounded batch on
            # the GPU; the whole call still holds the lock once.
            for start in range(0, len(parsed.items), MAX_INFERENCE_BATCH):
                chunk = parsed.items[start : start + MAX_INFERENCE_BATCH]
                results.extend(
                    await asyncio.to_thread(
                        analyze_face_images_bytes,
                        chunk,
                        include_embedding,
                        include_faces,
                        include_perceptual_hash,
                    )
                )
        for index, detail in parsed.decode_errors.items():
            if index < len(results):
                results[index] = {"error": detail}
        return {"results": results}
    except HTTPException:
        raise
    except Exception as e:
        log_error(f"Photo analysis fetch error: {e}")
        raise HTTPException(status_code=500, detail=str(e))


async def _read_capped_body(request: Request, limit: int) -> bytes:
    """The request body, or a 413 past ``limit`` bytes.

    A declared length is checked before anything is read; a body without one
    (chunked) is read only up to the cap. uvicorn itself has no body limit.
    """
    too_large = HTTPException(
        status_code=413, detail=f"Request body must be at most {limit} bytes"
    )
    declared = (request.headers.get("content-length") or "").strip()
    if declared.isdigit() and int(declared) > limit:
        raise too_large
    body = bytearray()
    async for chunk in request.stream():
        body.extend(chunk)
        if len(body) > limit:
            raise too_large
    return bytes(body)


@app.post("/api/ai/photo/encode-text")
async def post_photo_encode_text(
    request: Request,
    x_internal_token: Optional[str] = Header(None),
):
    """Encode text with the same model that produced the image vectors.

    The response vectors are L2-normalised and live in the same space as
    ``photo_assets.image_embedding``, so the backend can hand them straight
    to Qdrant as a query vector.
    """
    # The body is read after the token, and only up to a cap. Declared as a
    # model argument, FastAPI read and parsed all of it before this line ran
    # (security-review-2026-10-06.md SR-83).
    require_internal_token(x_internal_token)
    if not mode_allows("clip"):
        raise HTTPException(
            status_code=404,
            detail=f"Text encoding is not served by mode {AI_WORKER_MODE}",
        )
    raw = await _read_capped_body(request, MAX_ENCODE_TEXT_BODY_BYTES)
    try:
        payload = PhotoEncodeTextRequest(**json.loads(raw or b"{}"))
    except (ValueError, TypeError) as exc:
        raise HTTPException(status_code=400, detail=f"Invalid request body: {exc}") from exc
    texts = list(payload.texts or [])
    if not texts or not any(text.strip() for text in texts):
        raise HTTPException(status_code=400, detail="texts must not be empty")
    if len(texts) > MAX_ENCODE_TEXTS:
        raise HTTPException(
            status_code=400,
            detail=f"texts must hold at most {MAX_ENCODE_TEXTS} entries",
        )
    if any(len(text) > MAX_ENCODE_TEXT_CHARS for text in texts):
        raise HTTPException(
            status_code=400,
            detail=f"each text must be at most {MAX_ENCODE_TEXT_CHARS} characters",
        )

    try:
        refresh_worker_runtime()
        model_id: Optional[str] = None
        vectors: List[Optional[List[float]]] = []
        # Deliberately NOT under _INFERENCE_LOCK: a user waiting on a search
        # must not queue behind an image batch that can hold that lock for up
        # to 1200 seconds. face_runtime.lock already serialises the actual GPU
        # work, so the two paths interleave one forward pass at a time.
        for start in range(0, len(texts), MAX_INFERENCE_BATCH):
            chunk = texts[start : start + MAX_INFERENCE_BATCH]
            chunk_model, chunk_vectors = await asyncio.to_thread(encode_texts, chunk)
            model_id = chunk_model or model_id
            vectors.extend(chunk_vectors)
        dimension = next((len(vector) for vector in vectors if vector is not None), None)
        return {"model": model_id, "dimension": dimension, "vectors": vectors}
    except HTTPException:
        raise
    except Exception as e:
        log_error(f"Photo text encode error: {e}")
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
