import asyncio
import base64
import json
import mimetypes
import os
import tempfile
import threading
import time
from pathlib import Path
from typing import Optional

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
from face_worker import analyze_face_image_bytes, face_runtime
from ocr_worker import runtime


class OcrRequest(BaseModel):
    image_b64: str
    filename: Optional[str] = None
    mime: Optional[str] = None


class FaceAnalyzeRequest(BaseModel):
    image_b64: str
    frame_ms: Optional[int] = None
    include_embedding: bool = True
    include_faces: bool = True
    include_perceptual_hash: bool = True


# --- FastAPI -------------------------------------------------------------
app = FastAPI(title="AI-Worker Service")


def require_internal_token(x_internal_token: Optional[str]) -> None:
    if not INTERNAL_API_TOKEN:
        raise HTTPException(status_code=503, detail="Internal API token is not configured")
    if x_internal_token != INTERNAL_API_TOKEN:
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


def _model_reaper_loop() -> None:
    # Drop models that have not served a request for a while so their (V)RAM
    # is available to the rest of the stack; they reload on the next request.
    while True:
        time.sleep(30)
        try:
            idle_timeout = model_idle_timeout_seconds()
            if idle_timeout <= 0:
                continue
            face_runtime.unload_idle(idle_timeout)
            runtime.unload_idle(idle_timeout)
        except Exception as error:
            log_error(f"Model idle unloader failed: {error}")


def start_model_reaper() -> None:
    if _MODEL_REAPER_STARTED.is_set():
        return
    _MODEL_REAPER_STARTED.set()
    threading.Thread(target=_model_reaper_loop, name="model-reaper", daemon=True).start()


@app.on_event("startup")
async def _startup_model_reaper() -> None:
    start_model_reaper()


@app.post("/api/ai/ocr")
async def post_ocr(request: OcrRequest, x_internal_token: Optional[str] = Header(None)):
    require_internal_token(x_internal_token)
    try:
        refresh_worker_runtime()
        image_bytes = _decode_image_payload(request.image_b64)
        suffix = _ocr_suffix(request.filename, request.mime)
        with tempfile.NamedTemporaryFile(suffix=suffix, delete=False) as tmp:
            tmp.write(image_bytes)
            tmp_path = tmp.name
        try:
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
    if not any(
        [
            request.include_embedding,
            request.include_faces,
            request.include_perceptual_hash,
        ]
    ):
        raise HTTPException(status_code=400, detail="At least one analysis output must be requested")

    try:
        refresh_worker_runtime()
        image_bytes = _decode_image_payload(request.image_b64)
        result = await asyncio.to_thread(
            analyze_face_image_bytes,
            image_bytes,
            request.frame_ms,
            request.include_embedding,
            request.include_faces,
            request.include_perceptual_hash,
        )
        return result
    except HTTPException:
        raise
    except Exception as e:
        log_error(f"Photo analysis fetch error: {e}")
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
        port=int(os.getenv("AI_WORKER_PORT", "8000")),
    )
