"""The face service's model: InsightFace (buffalo_l) through ONNX Runtime,
and the OpenCV Haar cascade when it cannot load. One model family per
process (main.create_app, architecture-review-ai-worker-2026-10-18.md
AR-104): the image embedding is clip_worker.py's."""

import os
import threading
import time
from typing import List, Optional, Sequence

import numpy as np
from PIL import Image

from ai_worker_common import log_error, log_info, provider_signature, release_torch_memory, settings
from photo_input import load_image_bytes, resolve_photo_gpu_index, unreadable_image_error


def _normalized_bbox(
    x1: float, y1: float, x2: float, y2: float, size: tuple[int, int]
) -> Optional[dict]:
    """Turn a detector box in image pixels into 0〜1 fractions of that image.

    The detector never sees the original file: the backend ships a JPEG capped
    at its own analysis edge, `_prepare_face_image` can shrink it again, and a
    video frame arrives already scaled. The avatar, though, is cut from the
    full-size original. Pixels do not survive that change of scale — the
    fraction does (face-crop-scale-2026-09-21.md).
    """
    width, height = size
    if width <= 0 or height <= 0:
        return None
    left = min(max(x1, 0.0), float(width))
    top = min(max(y1, 0.0), float(height))
    right = min(max(x2, 0.0), float(width))
    bottom = min(max(y2, 0.0), float(height))
    if right <= left or bottom <= top:
        return None
    return {
        "bbox_x": left / width,
        "bbox_y": top / height,
        "bbox_w": (right - left) / width,
        "bbox_h": (bottom - top) / height,
    }


# CUDA, then the CPU: the onnxruntime builds the installer puts in are the
# CUDA one and the CPU one (install_worker_requirements.py). The ROCm and
# OpenVINO builds have no wheel for the venv's Python, and ONNX Runtime has no
# Vulkan provider, so on other GPUs the faces run on the CPU.
def face_analysis_provider_options(device_id: int = 0):
    return (("CUDAExecutionProvider", {"device_id": device_id}),)


FACE_ANALYSIS_PROVIDER_OPTIONS = face_analysis_provider_options(0)

FACE_ANALYSIS_PROVIDER_LABELS = {
    "CUDAExecutionProvider": "cuda",
    "CPUExecutionProvider": "cpu",
}

GPU_EXECUTION_PROVIDERS = {"CUDAExecutionProvider"}


def provider_name(provider_spec) -> str:
    if isinstance(provider_spec, tuple):
        return str(provider_spec[0])
    return str(provider_spec)


def provider_label(provider_name: str) -> str:
    return FACE_ANALYSIS_PROVIDER_LABELS.get(
        provider_name,
        provider_name.replace("ExecutionProvider", "").lower(),
    )


def available_onnxruntime_providers() -> set[str]:
    # onnxruntime-gpu links the CUDA runtime at import time; the libraries
    # ship with the torch wheels, so they must be preloaded before the first
    # onnxruntime import or the import itself fails on GPU machines.
    preload_gpu_runtime_libraries()
    try:
        import onnxruntime as ort

        return set(ort.get_available_providers())
    except Exception as error:
        log_error(f"onnxruntime is unavailable: {error}")
        return set()


def resolve_face_analysis_providers(
    available_providers: Optional[Sequence[str]] = None,
    *,
    force_cpu: bool = False,
    device_id: int = 0,
) -> tuple[str, List[object]]:
    if force_cpu:
        return "cpu", ["CPUExecutionProvider"]

    available = set(available_providers or [])
    providers: List[object] = [
        provider_spec
        for provider_spec in face_analysis_provider_options(device_id)
        if provider_spec[0] in available
    ]
    providers.append("CPUExecutionProvider")
    return provider_label(provider_name(providers[0])), providers


def active_session_providers(face_app) -> List[str]:
    """Execution providers the loaded ONNX sessions actually use.

    ONNX Runtime silently drops providers it cannot initialize (e.g. the CUDA
    provider without a working GPU), so the requested provider list is not a
    reliable source for status reporting.
    """
    providers: List[str] = []
    for model in getattr(face_app, "models", {}).values():
        session = getattr(model, "session", None)
        get_providers = getattr(session, "get_providers", None)
        if not callable(get_providers):
            continue
        try:
            for provider in get_providers():
                if provider not in providers:
                    providers.append(provider)
        except Exception:
            continue
    return providers


def effective_provider_name(active_providers: Sequence[str]) -> Optional[str]:
    for provider_spec in FACE_ANALYSIS_PROVIDER_OPTIONS:
        if provider_spec[0] in active_providers:
            return provider_spec[0]
    if "CPUExecutionProvider" in active_providers:
        return "CPUExecutionProvider"
    return active_providers[0] if active_providers else None


def preload_gpu_runtime_libraries() -> None:
    """Load the CUDA/cuDNN shared libraries that ship with the torch wheels.

    onnxruntime-gpu does not bundle them; importing torch first brings the
    pip-installed NVIDIA libraries into the process so the CUDA execution
    provider can resolve them. onnxruntime >= 1.21 also offers preload_dlls()
    which searches the pip-installed NVIDIA packages directly.
    """
    try:
        import torch  # noqa: F401
    except Exception:
        pass
    try:
        import onnxruntime as ort

        preload = getattr(ort, "preload_dlls", None)
        if callable(preload):
            preload()
    except Exception:
        pass


class FaceRuntime:
    def __init__(self):
        self.lock = threading.Lock()
        self.face_signature = ""
        self.face_app = None
        self.face_device = "none"
        self.face_loaded = False
        self.face_execution_provider = "none"
        self.face_execution_providers: List[str] = []
        self.face_ctx_id: Optional[int] = None
        self.face_det_size = 640
        self.face_model_name = "buffalo_l"
        self.face_load_error: Optional[str] = None
        self.face_loaded_once = False
        self.face_last_used = 0.0

    def _face_signature(self) -> str:
        return provider_signature("device_policy", "face_det_size")

    def _load_face_app(self) -> None:
        signature = self._face_signature()
        if self.face_app is not None and signature == self.face_signature:
            return
        with self.lock:
            if self.face_app is not None and signature == self.face_signature:
                return
            self.face_app = None
            self.face_device = "none"
            self.face_loaded = False
            self.face_execution_provider = "none"
            self.face_execution_providers = []
            self.face_ctx_id = None
            self.face_load_error = None
            device_policy = settings().device_policy
            gpu_device_id = 0 if device_policy == "cpu" else resolve_photo_gpu_index(device_policy)
            requested_device, providers = resolve_face_analysis_providers(
                sorted(available_onnxruntime_providers()),
                force_cpu=device_policy == "cpu",
                device_id=gpu_device_id,
            )
            # Fallback chain: the resolved providers (CUDA -> CPU inside one
            # session), then a pure-CPU session if that load blew up, then the
            # OpenCV Haar cascade as a last resort.
            attempts = [(requested_device, providers)]
            if providers != ["CPUExecutionProvider"]:
                attempts.append(("cpu", ["CPUExecutionProvider"]))

            last_error: Optional[Exception] = None
            for attempt_device, attempt_providers in attempts:
                try:
                    from insightface.app import FaceAnalysis

                    if any(
                        provider_name(provider) in GPU_EXECUTION_PROVIDERS
                        for provider in attempt_providers
                    ):
                        preload_gpu_runtime_libraries()
                    ctx_id = gpu_device_id if attempt_device == "cuda" else -1
                    app = FaceAnalysis(name="buffalo_l", providers=attempt_providers)
                    det_size = settings().face_det_size
                    app.prepare(ctx_id=ctx_id, det_size=(det_size, det_size))

                    # Report the provider ONNX Runtime actually initialized;
                    # it silently drops providers it cannot load.
                    active_providers = active_session_providers(app)
                    effective = effective_provider_name(active_providers)
                    if effective is not None:
                        device = provider_label(effective)
                        execution_provider = effective
                        execution_providers = active_providers
                    else:
                        device = attempt_device
                        execution_provider = (
                            provider_name(attempt_providers[0])
                            if attempt_providers
                            else "CPUExecutionProvider"
                        )
                        execution_providers = [
                            provider_name(provider) for provider in attempt_providers
                        ]
                    if device != attempt_device:
                        log_info(
                            f"Face detector requested {attempt_device} but ONNX Runtime "
                            f"initialized {device}; active providers={active_providers}"
                        )

                    self.face_app = app
                    self.face_device = device
                    self.face_loaded = True
                    self.face_loaded_once = True
                    self.face_last_used = time.monotonic()
                    self.face_execution_providers = execution_providers
                    self.face_execution_provider = execution_provider
                    self.face_ctx_id = ctx_id
                    self.face_det_size = det_size
                    self.face_model_name = "buffalo_l"
                    self.face_signature = signature
                    log_info(f"Face detector loaded on {device} providers={execution_providers}")
                    return
                except Exception as e:
                    last_error = e
                    log_error(
                        f"Face detector failed to load with providers {attempt_providers}: {e}"
                    )

            self.face_signature = signature
            self.face_app = None
            self.face_device = "opencv_cpu_fallback"
            self.face_loaded = False
            self.face_execution_provider = "opencv_haar"
            self.face_execution_providers = ["OpenCV Haar Cascade"]
            self.face_ctx_id = None
            self.face_load_error = str(last_error)
            log_error(
                f"Photo face detector unavailable; using fallback without embeddings: {last_error}"
            )

    def unload_face(self) -> None:
        with self.lock:
            if self.face_app is None:
                return
            log_info(f"Unloading idle face detector (device {self.face_device})")
            self.face_app = None
            self.face_loaded = False
        release_torch_memory()

    def unload_idle(self, idle_timeout_seconds: float) -> None:
        if idle_timeout_seconds <= 0:
            return
        if self.face_app is not None and time.monotonic() - self.face_last_used > idle_timeout_seconds:
            self.unload_face()

    def detect_faces(self, image: Image.Image, frame_ms: Optional[int] = None) -> List[dict]:
        bgr = None
        reloaded = False
        while True:
            self._load_face_app()
            self.face_last_used = time.monotonic()
            if bgr is None:
                rgb = np.asarray(image if image.mode == "RGB" else image.convert("RGB"))
                # A negative-stride view makes OpenCV/insightface copy internally;
                # make the BGR buffer contiguous once here instead.
                bgr = np.ascontiguousarray(rgb[:, :, ::-1])
            with self.lock:
                # The idle reaper may unload between the load above and this
                # lock. A detector that is gone is told apart from one that
                # failed to load by the device: a failed load sets the Haar
                # fallback's, an unload leaves it (issue-audit-fixes-2026-11-24.md).
                face_app = self.face_app
                fallback = face_app is None and self.face_device == "opencv_cpu_fallback"
                faces = face_app.get(bgr) if face_app is not None else None
            if faces is not None or fallback:
                break
            # `_load_face_app` takes `self.lock`: reload with it released.
            if reloaded:
                raise RuntimeError("the face detector was unloaded while in use")
            reloaded = True
        if faces is not None:
            results = []
            for index, face in enumerate(faces):
                bbox = getattr(face, "bbox", None)
                if bbox is None or len(bbox) < 4:
                    continue
                x1, y1, x2, y2 = [float(v) for v in bbox[:4]]
                box = _normalized_bbox(x1, y1, x2, y2, image.size)
                if box is None:
                    continue
                embedding = getattr(face, "normed_embedding", None)
                if embedding is None:
                    embedding = getattr(face, "embedding", None)
                if embedding is not None:
                    embedding = np.asarray(embedding, dtype=np.float32)
                    norm = float(np.linalg.norm(embedding))
                    embedding = (embedding / norm).tolist() if norm > 0 else embedding.tolist()
                results.append(
                    {
                        "frame_ms": frame_ms,
                        "detector_face_id": f"insightface:{frame_ms or 0}:{index}",
                        **box,
                        "confidence": float(getattr(face, "det_score", 0.0) or 0.0),
                        "embedding_model": "insightface/buffalo_l",
                        "embedding": embedding,
                    }
                )
            return results
        return self._detect_faces_opencv_fallback(image, frame_ms)

    def _detect_faces_opencv_fallback(self, image: Image.Image, frame_ms: Optional[int]) -> List[dict]:
        try:
            import cv2

            gray = cv2.cvtColor(np.asarray(image.convert("RGB")), cv2.COLOR_RGB2GRAY)
            cascade_path = os.path.join(cv2.data.haarcascades, "haarcascade_frontalface_default.xml")
            cascade = cv2.CascadeClassifier(cascade_path)
            boxes = cascade.detectMultiScale(gray, scaleFactor=1.1, minNeighbors=5, minSize=(32, 32))
            results = []
            for index, (x, y, w, h) in enumerate(boxes):
                box = _normalized_bbox(
                    float(x), float(y), float(x + w), float(y + h), image.size
                )
                if box is None:
                    continue
                results.append(
                    {
                        "frame_ms": frame_ms,
                        "detector_face_id": f"opencv-haar:{frame_ms or 0}:{index}",
                        **box,
                        "confidence": None,
                        "embedding_model": None,
                        "embedding": None,
                    }
                )
            return results
        except Exception as e:
            log_info(f"OpenCV face fallback failed: {e}")
            return []

    def face_status(self, ensure_loaded: bool = False) -> dict:
        if ensure_loaded:
            self._load_face_app()
        actual_device = self.face_device
        if actual_device == "opencv_cpu_fallback":
            actual_device = "cpu"
        if self.face_app is not None:
            backend = "insightface"
            state = "loaded"
        elif self.face_device == "opencv_cpu_fallback":
            backend = "opencv_cpu_fallback"
            state = "fallback"
        elif self.face_loaded_once:
            # Model was verified on this device and is currently unloaded to
            # free (V)RAM; it reloads on the next request.
            backend = "insightface"
            state = "idle"
        else:
            backend = self.face_device
            state = "unverified"
        execution_provider = self.face_execution_provider
        if not self.face_loaded and self.face_device == "opencv_cpu_fallback":
            execution_provider = "opencv_haar"
        execution_providers = list(self.face_execution_providers)
        if not self.face_loaded and self.face_device == "opencv_cpu_fallback":
            execution_providers = ["OpenCV Haar Cascade"]
        return {
            "provider": backend,
            "backend": backend,
            "device": actual_device,
            "loaded": self.face_loaded,
            "state": state,
            "detector_model": self.face_model_name,
            "execution_provider": execution_provider,
            "execution_providers": execution_providers,
            "ctx_id": self.face_ctx_id,
            "det_size": self.face_det_size,
            "error": self.face_load_error,
        }

    # The family's part of the service (main.create_app).
    def status(self, ensure_loaded: bool = False, device: Optional[str] = None) -> dict:
        return {"face": self.face_status(ensure_loaded=ensure_loaded)}

    def load(self, device: Optional[str] = None) -> None:
        self._load_face_app()

    def unload(self) -> None:
        self.unload_face()

    def loaded(self) -> bool:
        return self.face_app is not None

    def loaded_once(self) -> bool:
        return self.face_loaded_once


face_runtime = FaceRuntime()


def detect_faces_bytes(items: Sequence[tuple[bytes, Optional[int]]]) -> List[dict]:
    """The faces of each image, in input order: ``{"faces": [...]}``, or
    ``{"error": ...}`` for an image that failed. insightface has no batch
    API, so each image is one call (one round trip for all of them still);
    a failure of one image never fails its neighbours."""
    results: List[dict] = []
    for data, frame_ms in items:
        try:
            image = load_image_bytes(data)
        except Exception as error:
            results.append({"error": unreadable_image_error(error)})
            continue
        try:
            results.append({"faces": face_runtime.detect_faces(image, frame_ms=frame_ms)})
        except Exception as error:
            # Fixed text for the caller; the details to the log
            # (issue-audit-fixes-2026-11-24.md).
            log_error(f"Face detection failed: {error}")
            results.append({"error": "face detection failed"})
    return results
