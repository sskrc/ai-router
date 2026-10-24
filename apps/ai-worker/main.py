import asyncio
import hmac
import json
import mimetypes
import os
import shutil
import signal
import tempfile
import threading
import time
from contextlib import asynccontextmanager
from pathlib import Path
from typing import Callable, List, Optional

from fastapi import FastAPI, Header, HTTPException, Request
from fastapi.responses import FileResponse, JSONResponse, Response
from pydantic import BaseModel

import ai_worker_common as _common

# Before any model loads or child starts (SC-47).
_common.forbid_inspection()

import clip_worker  # noqa: E402
import face_worker  # noqa: E402
import ocr_worker  # noqa: E402
import separator_worker  # noqa: E402
import tts_worker  # noqa: E402
from heavy_protocol import ProtocolError  # noqa: E402
from ai_worker_common import (  # noqa: E402
    INTERNAL_API_TOKEN,
    log_error,
    log_info,
    model_idle_timeout_seconds,
)

# The AI services, as the repository lists them for the setup, the backend
# and this worker (architecture-review-ai-services-2026-10-18.md): the modes
# this worker serves are the entries it runs (`runtime` `ai-worker`, whatever
# protocol each speaks: chat-features-2026-10-22.md S), and each listens on
# the entry's port.
AI_SERVICES = json.loads((Path(__file__).resolve().parents[2] / "deploy" / "ai-services.json").read_text())["services"]
FAMILY_PORTS = {service["name"]: service["port"] for service in AI_SERVICES if service.get("runtime") == "ai-worker"}

# One process serves ONE model family, by construction: `create_app(family)`
# registers that family's routes and runtime only (yomitoku: OCR, face:
# InsightFace, clip: the photo image embedding, its text tower and the
# perceptual hash). The process was one app with every route, each guarding
# itself with an `if` on the mode, and a missed `if` loaded another family's
# model (architecture-review-ai-worker-2026-10-18.md AR-104).
FAMILIES = tuple(FAMILY_PORTS)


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


# --- Images arrive as multipart/form-data only ------------------------------
#
# A spooled ``UploadFile`` spills to disk past a threshold, so a batch never
# exists as one decoded blob (base64 inside JSON was 33% more bytes and a
# whole-body parse, ~2.33x the original at the peak). The base64 JSON shapes,
# and the 415 that told an old backend to fall back to them, are gone (AR-108).


async def _read_form(request: Request):
    try:
        return await request.form()
    except Exception as exc:
        raise HTTPException(status_code=400, detail=f"Invalid multipart body: {exc}") from exc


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


async def _read_images(request: Request) -> tuple[List[tuple[bytes, Optional[int]]], dict]:
    """The ``images`` file parts (order = batch order) and the ``options``
    JSON text part (``frame_ms``: one per image, and the family's flags)."""
    form = await _read_form(request)
    try:
        uploads = [value for value in form.getlist("images") if hasattr(value, "read")]
        if not uploads:
            raise HTTPException(status_code=400, detail="images part is required")
        options: dict = {}
        raw_options = form.get("options")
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
        items: List[tuple[bytes, Optional[int]]] = []
        for index, upload in enumerate(uploads):
            frame_ms = frame_ms_list[index] if index < len(frame_ms_list) else None
            items.append((await upload.read(), frame_ms if isinstance(frame_ms, int) else None))
        return items, options
    finally:
        # Spooled parts can be real files on disk.
        await form.close()


async def _read_capped_body(request: Request, limit: int) -> bytes:
    """The request body, or a 413 past ``limit`` bytes.

    A declared length is checked before anything is read; a body without one
    (chunked) is read only up to the cap. uvicorn itself has no body limit.
    """
    too_large = HTTPException(status_code=413, detail=f"Request body must be at most {limit} bytes")
    declared = (request.headers.get("content-length") or "").strip()
    if declared.isdigit() and int(declared) > limit:
        raise too_large
    body = bytearray()
    async for chunk in request.stream():
        body.extend(chunk)
        if len(body) > limit:
            raise too_large
    return bytes(body)


async def _batched(lock: asyncio.Lock, items: list, run: Callable[[list], list]) -> list:
    """``run`` over ``items`` in chunks of ``MAX_INFERENCE_BATCH``, holding the
    inference lock once for the whole call: an oversized request cannot put
    an unbounded batch on the GPU."""
    results: list = []
    async with lock:
        for start in range(0, len(items), MAX_INFERENCE_BATCH):
            results.extend(await asyncio.to_thread(run, items[start : start + MAX_INFERENCE_BATCH]))
    return results


# --- Each family's routes ---------------------------------------------------


def _ocr_routes(app: FastAPI, lock: asyncio.Lock) -> None:
    @app.post("/api/ai/ocr")
    async def post_ocr(
        request: Request,
        device: Optional[str] = None,
        x_internal_token: Optional[str] = Header(None),
    ):
        """OCR one image (the ``image`` part) on `device` (`auto`, `cpu`,
        `cuda:<n>`): the backend's setting, sent with each call."""
        require_internal_token(x_internal_token)
        runtime = ocr_worker.runtime
        form = await _read_form(request)
        filename: Optional[str] = None
        try:
            upload = form.get("image")
            if upload is None or not hasattr(upload, "read"):
                raise HTTPException(status_code=400, detail="image part is required")
            filename = getattr(upload, "filename", None)
            suffix = _ocr_suffix(filename, getattr(upload, "content_type", None))
            with tempfile.NamedTemporaryFile(suffix=suffix, delete=False) as tmp:
                shutil.copyfileobj(upload.file, tmp, length=1024 * 1024)
                tmp_path = tmp.name
        finally:
            await form.close()
        try:
            async with lock:
                result = await asyncio.to_thread(runtime.ocr, tmp_path, device)
            used_device = runtime.ocr_provider.runtime_device() if runtime.ocr_provider else "disabled"
            warnings = list(result.warnings or [])
            if result.provider == "disabled" and not warnings:
                warnings.append("OCR provider is disabled")
            return {
                "text": result.text,
                "layout": result.layout,
                "coordinate_space": result.coordinate_space,
                "image_size": result.image_size,
                "provider": result.provider,
                "device": used_device,
                "warnings": warnings,
            }
        except HTTPException:
            raise
        except Exception as e:
            log_error(f"OCR error for {filename or 'unknown'}: {e}")
            raise HTTPException(status_code=500, detail=str(e))
        finally:
            try:
                os.remove(tmp_path)
            except OSError:
                pass


def _face_routes(app: FastAPI, lock: asyncio.Lock) -> None:
    @app.post("/api/ai/faces")
    async def post_faces(request: Request, x_internal_token: Optional[str] = Header(None)):
        """The faces of each image: ``{"results": [{"faces": [...]} | {"error"}]}``
        in input order."""
        require_internal_token(x_internal_token)
        items, _options = await _read_images(request)
        try:
            return {"results": await _batched(lock, items, lambda chunk: face_worker.detect_faces_bytes(chunk))}
        except HTTPException:
            raise
        except Exception as e:
            log_error(f"Face detection error: {e}")
            raise HTTPException(status_code=500, detail=str(e))


def _clip_routes(app: FastAPI, lock: asyncio.Lock) -> None:
    @app.post("/api/ai/embed")
    async def post_embed(request: Request, x_internal_token: Optional[str] = Header(None)):
        """The embedding of each image, and its perceptual hash unless
        ``options.include_perceptual_hash`` is false: ``{"results": [...]}`` in
        input order, one forward pass per chunk."""
        require_internal_token(x_internal_token)
        items, options = await _read_images(request)
        include_perceptual_hash = options.get("include_perceptual_hash", True) is not False
        try:
            results = await _batched(
                lock, items, lambda chunk: clip_worker.embed_images_bytes(chunk, include_perceptual_hash)
            )
            return {"results": results}
        except HTTPException:
            raise
        except Exception as e:
            log_error(f"Image embedding error: {e}")
            raise HTTPException(status_code=500, detail=str(e))

    @app.post("/api/ai/encode-text")
    async def post_encode_text(request: Request, x_internal_token: Optional[str] = Header(None)):
        """Encode text with the same model that produced the image vectors.

        The response vectors are L2-normalised and live in the same space as
        the image embeddings, so the backend hands them straight to Qdrant as
        a query vector.
        """
        # The body is read after the token, and only up to a cap. Declared as
        # a model argument, FastAPI read and parsed all of it before this line
        # ran (security-review-2026-10-06.md SR-83).
        require_internal_token(x_internal_token)
        raw = await _read_capped_body(request, MAX_ENCODE_TEXT_BODY_BYTES)
        try:
            payload = PhotoEncodeTextRequest(**json.loads(raw or b"{}"))
        except (ValueError, TypeError) as exc:
            raise HTTPException(status_code=400, detail=f"Invalid request body: {exc}") from exc
        texts = list(payload.texts or [])
        if not texts or not any(text.strip() for text in texts):
            raise HTTPException(status_code=400, detail="texts must not be empty")
        if len(texts) > MAX_ENCODE_TEXTS:
            raise HTTPException(status_code=400, detail=f"texts must hold at most {MAX_ENCODE_TEXTS} entries")
        if any(len(text) > MAX_ENCODE_TEXT_CHARS for text in texts):
            raise HTTPException(
                status_code=400, detail=f"each text must be at most {MAX_ENCODE_TEXT_CHARS} characters"
            )
        try:
            model_id: Optional[str] = None
            vectors: List[Optional[List[float]]] = []
            # Deliberately NOT under the inference lock: a user waiting on a
            # search must not queue behind an image batch that can hold that
            # lock for up to 1200 seconds. The runtime's own lock already
            # serialises the actual GPU work, so the two paths interleave one
            # forward pass at a time.
            for start in range(0, len(texts), MAX_INFERENCE_BATCH):
                chunk = texts[start : start + MAX_INFERENCE_BATCH]
                chunk_model, chunk_vectors = await asyncio.to_thread(clip_worker.encode_texts, chunk)
                model_id = chunk_model or model_id
                vectors.extend(chunk_vectors)
            dimension = next((len(vector) for vector in vectors if vector is not None), None)
            return {"model": model_id, "dimension": dimension, "vectors": vectors}
        except HTTPException:
            raise
        except Exception as e:
            log_error(f"Photo text encode error: {e}")
            raise HTTPException(status_code=500, detail=str(e))


# A speech request is a short JSON object: the text is at most
# tts_worker.TEXT_MAX_CHARS characters.
MAX_SPEECH_BODY_BYTES = 64 * 1024


def _tts_routes(app: FastAPI, lock: asyncio.Lock) -> None:
    """The ``tts`` protocol (docs/ai-service-protocols.md): the voices, one
    speech per request, the engine's credits."""

    @app.get("/api/ai/voices")
    async def get_voices(x_internal_token: Optional[str] = Header(None)):
        require_internal_token(x_internal_token)
        return {"voices": tts_worker.voices()}

    @app.get("/api/ai/about")
    async def get_about(x_internal_token: Optional[str] = Header(None)):
        require_internal_token(x_internal_token)
        return tts_worker.ABOUT

    @app.post("/api/ai/speech")
    async def post_speech(request: Request, x_internal_token: Optional[str] = Header(None)):
        require_internal_token(x_internal_token)
        try:
            raw = await _read_capped_body(request, MAX_SPEECH_BODY_BYTES)
        except HTTPException as exc:
            raise ProtocolError("too_large", str(exc.detail)) from exc
        try:
            body = json.loads(raw or b"{}")
        except ValueError as exc:
            raise ProtocolError("invalid_request", f"the body is not JSON: {exc}") from exc
        if not isinstance(body, dict):
            raise ProtocolError("invalid_request", "the body is not a JSON object")
        text, voice, speed = tts_worker.check_request(body.get("text"), body.get("voice"), body.get("speed", 1.0), body.get("lang"))
        runtime = tts_worker.tts_runtime
        async with lock:
            wav = await asyncio.to_thread(runtime.speak, text, voice, speed)
        return Response(content=wav, media_type="audio/wav")


def _separator_routes(app: FastAPI, lock: asyncio.Lock) -> None:
    """The ``separation`` protocol (docs/ai-service-protocols.md): the models,
    and a job per separation: made, asked about, its stems fetched, deleted.
    The WAV is the backend's, made by its ffmpeg; nothing else is read."""

    @app.get("/api/ai/models")
    async def get_models(x_internal_token: Optional[str] = Header(None)):
        require_internal_token(x_internal_token)
        return {"models": separator_worker.models()}

    @app.get("/api/ai/about")
    async def get_about(x_internal_token: Optional[str] = Header(None)):
        require_internal_token(x_internal_token)
        return separator_worker.ABOUT

    @app.post("/api/ai/separate", status_code=202)
    async def post_separate(request: Request, x_internal_token: Optional[str] = Header(None)):
        require_internal_token(x_internal_token)
        limit = separator_worker.INPUT_MAX_BYTES
        declared = (request.headers.get("content-length") or "").strip()
        if declared.isdigit() and int(declared) > limit + 64 * 1024:
            raise ProtocolError("too_large", f"the audio is at most {limit} bytes")
        runtime = separator_worker.separator_runtime
        form = await _read_form(request)
        job_dir = None
        try:
            try:
                options = json.loads(form.get("options") or "{}")
            except (TypeError, ValueError) as exc:
                raise ProtocolError("invalid_request", f"options is not JSON: {exc}") from exc
            model, stems = separator_worker.check_options(options)
            upload = form.get("audio")
            if upload is None or not hasattr(upload, "read"):
                raise ProtocolError("invalid_request", "the audio part is required")
            if runtime.busy():
                raise ProtocolError("busy", "another separation is running")
            job_dir = separator_worker.new_job_dir()
            audio_path = job_dir / "input.wav"
            received = 0
            with audio_path.open("wb") as out:
                head = b""
                while chunk := await upload.read(1024 * 1024):
                    if not head:
                        head = chunk[:12]
                        if not separator_worker.looks_like_wav(head):
                            raise ProtocolError("unsupported_media", "the audio is not a WAV")
                    received += len(chunk)
                    if received > limit:
                        raise ProtocolError("too_large", f"the audio is at most {limit} bytes")
                    out.write(chunk)
            if not received:
                raise ProtocolError("unsupported_media", "the audio is not a WAV")
            job = runtime.create(model, stems, audio_path)
            job_dir = None
            return {"job": job.view()}
        finally:
            await form.close()
            if job_dir is not None:
                shutil.rmtree(job_dir, ignore_errors=True)

    @app.get("/api/ai/jobs/{job_id}")
    async def get_job(job_id: str, x_internal_token: Optional[str] = Header(None)):
        require_internal_token(x_internal_token)
        return separator_worker.separator_runtime.get(job_id).view()

    @app.delete("/api/ai/jobs/{job_id}", status_code=204)
    async def delete_job(job_id: str, x_internal_token: Optional[str] = Header(None)):
        require_internal_token(x_internal_token)
        await asyncio.to_thread(separator_worker.separator_runtime.delete, job_id)
        return Response(status_code=204)

    @app.get("/api/ai/jobs/{job_id}/outputs/{index}")
    async def get_output(job_id: str, index: int, x_internal_token: Optional[str] = Header(None)):
        require_internal_token(x_internal_token)
        job = separator_worker.separator_runtime.get(job_id)
        if job.state != "done" or not 0 <= index < len(job.outputs):
            raise ProtocolError("not_found", "no such output")
        output = job.outputs[index]
        return FileResponse(output["path"], media_type=output["content_type"])


# The family's runtime, read at call time (a test swaps it out), and its routes.
_RUNTIMES = {
    "yomitoku": lambda: ocr_worker.runtime,
    "face": lambda: face_worker.face_runtime,
    "clip": lambda: clip_worker.clip_runtime,
    "kokoro": lambda: tts_worker.tts_runtime,
    "separator": lambda: separator_worker.separator_runtime,
}
_ROUTES = {"yomitoku": _ocr_routes, "face": _face_routes, "clip": _clip_routes, "kokoro": _tts_routes, "separator": _separator_routes}


# --- Memory: idle unload and restart ----------------------------------------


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
    log_info(f"RSS {rss}MB still above {limit}MB after unload; restarting worker (systemd brings it back in seconds)")

    def _restart() -> None:
        time.sleep(0.5)
        os.kill(os.getpid(), signal.SIGTERM)

    threading.Thread(target=_restart, daemon=True).start()


class _Inflight:
    """Requests being served: an idle restart waits for none."""

    def __init__(self):
        self.count = 0
        self.lock = threading.Lock()


def _model_reaper_loop(runtime_of: Callable[[], object], inflight: _Inflight) -> None:
    # Drop the model when it has not served a request for a while so its
    # (V)RAM is available to the rest of the stack; it reloads on the next
    # request.
    fully_idle_since: Optional[float] = None
    while True:
        time.sleep(30)
        try:
            runtime = runtime_of()
            idle_timeout = model_idle_timeout_seconds()
            if idle_timeout > 0:
                runtime.unload_idle(idle_timeout)
            restart_timeout = idle_restart_seconds()
            if restart_timeout <= 0:
                fully_idle_since = None
                continue
            with inflight.lock:
                busy = inflight.count > 0
            if busy or runtime.loaded() or not runtime.loaded_once():
                fully_idle_since = None
                continue
            if fully_idle_since is None:
                fully_idle_since = time.monotonic()
                continue
            if time.monotonic() - fully_idle_since >= restart_timeout:
                log_info(
                    "Restarting idle AI worker to fully release model memory "
                    f"(idle for {int(time.monotonic() - fully_idle_since)}s; systemd restarts the service)"
                )
                # SIGTERM lets uvicorn finish any request that slipped in and
                # exit cleanly; Restart=always brings the worker back fresh.
                os.kill(os.getpid(), signal.SIGTERM)
                return
        except Exception as error:
            log_error(f"Model idle unloader failed: {error}")


# --- The app ------------------------------------------------------------------


def create_app(family: str) -> FastAPI:
    """The service of one model family: its routes, and the status, load and
    unload of its runtime only."""
    if family not in FAMILIES:
        raise ValueError(f"AI_WORKER_MODE must be one of {', '.join(FAMILIES)}, not {family!r}")
    runtime_of = _RUNTIMES[family]
    inflight = _Inflight()
    reaper = threading.Event()

    @asynccontextmanager
    async def lifespan(_app: FastAPI):
        if not reaper.is_set():
            reaper.set()
            threading.Thread(
                target=_model_reaper_loop, args=(runtime_of, inflight), name="model-reaper", daemon=True
            ).start()
        yield

    app = FastAPI(title=f"AI-Worker Service ({family})", lifespan=lifespan)

    @app.exception_handler(ProtocolError)
    async def protocol_error(_request: Request, error: ProtocolError):
        # The heavy services' refusals, in their protocol's shape
        # (heavy_protocol.py).
        if error.status >= 500:
            log_error(f"{family}: {error.message}")
        return JSONResponse(status_code=error.status, content=error.body())
    # Inference requests are handled strictly one at a time; concurrent
    # callers wait here in arrival order.
    lock = asyncio.Lock()

    @app.middleware("http")
    async def track_inflight_requests(request, call_next):
        with inflight.lock:
            inflight.count += 1
        try:
            return await call_next(request)
        finally:
            with inflight.lock:
                inflight.count -= 1

    @app.get("/api/ai/status")
    async def get_status(
        ensure_loaded: bool = False,
        device: Optional[str] = None,
        x_internal_token: Optional[str] = Header(None),
    ):
        """The state of this family's model. A plain status poll must not
        force the model into memory — it would defeat the idle unloader;
        ``ensure_loaded=true`` (the start-up benchmark) loads it, on `device`
        for the OCR (the backend's setting)."""
        require_internal_token(x_internal_token)
        try:
            payload = await asyncio.to_thread(runtime_of().status, ensure_loaded, device)
            # Every AI service says whether its model is in memory at the top
            # level, as the Whisper service does (the settings screen's row state).
            return {"status": "ok", **payload, "loaded": runtime_of().loaded()}
        except Exception as e:
            log_error(f"Status error: {e}")
            raise HTTPException(status_code=500, detail=str(e))

    @app.post("/api/ai/load")
    async def post_load(device: Optional[str] = None, x_internal_token: Optional[str] = Header(None)):
        """Warm the model ahead of a batch (the OCR on `device`)."""
        require_internal_token(x_internal_token)
        try:
            async with lock:
                await asyncio.to_thread(runtime_of().load, device)
            return {"status": "ok"}
        except ProtocolError:
            raise
        except Exception as e:
            log_error(f"Load request failed: {e}")
            raise HTTPException(status_code=500, detail=str(e))

    @app.post("/api/ai/unload")
    async def post_unload(x_internal_token: Optional[str] = Header(None)):
        """Unload the model now: the GPU group is handed to another model. If
        the process still holds too much memory afterwards it restarts itself
        (the API answers first; systemd restores it within seconds)."""
        require_internal_token(x_internal_token)
        try:
            async with lock:
                await asyncio.to_thread(runtime_of().unload)
            _maybe_restart_after_unload()
            return {"status": "ok"}
        except ProtocolError:
            raise
        except Exception as e:
            log_error(f"Unload request failed: {e}")
            raise HTTPException(status_code=500, detail=str(e))

    _ROUTES[family](app, lock)
    return app


if __name__ == "__main__":
    import uvicorn

    family = (os.getenv("AI_WORKER_MODE") or "").strip().lower()
    app = create_app(family)
    log_info(f"AI worker ({family}) ready")
    uvicorn.run(
        app,
        host=os.getenv("AI_WORKER_HOST", "127.0.0.1"),
        # The family's port of the list: the setup's routes and the default
        # endpoint table read the same one.
        port=FAMILY_PORTS[family],
    )
