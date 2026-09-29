import os
import threading
import time
from io import BytesIO
from functools import lru_cache
from typing import List, Optional, Sequence

from PIL import Image

import numpy as np

from ai_worker_common import (
    bool_config,
    int_config,
    log_error,
    log_info,
    pick_cuda_device,
    provider_signature,
    release_torch_memory,
    str_config,
)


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


def _normalize_device(device: str) -> str:
    return str(device or "").strip().lower()


def _cuda_index(device: str) -> int:
    """Device index from a torch device string like "cuda:1" (default 0)."""
    normalized = _normalize_device(device)
    if ":" in normalized:
        try:
            return int(normalized.split(":", 1)[1])
        except ValueError:
            return 0
    return 0


def cuda_supports_fp16(device_index: int = 0) -> bool:
    try:
        import torch

        if not torch.cuda.is_available():
            return False

        capability = torch.cuda.get_device_capability(device_index)
        if isinstance(capability, (list, tuple)) and capability:
            major = int(capability[0])
            return major >= 7
    except Exception:
        return False
    return False


def select_torch_dtype(device: str, *, force_fp32: bool = False):
    import torch

    normalized = _normalize_device(device)
    if not force_fp32 and normalized.startswith("cuda") and cuda_supports_fp16(_cuda_index(normalized)):
        return torch.float16
    return torch.float32


def is_cuda_fp16_fallback_error(error: Exception) -> bool:
    message = f"{type(error).__name__}: {error}".lower()
    if any(
        token in message
        for token in (
            "out of memory",
            "oom",
            "memory allocation failed",
            "cuda out of memory",
            "cublas status alloc failed",
        )
    ):
        return False

    return any(
        token in message
        for token in (
            "half",
            "fp16",
            "float16",
            "half precision",
            "not implemented for 'half'",
            "not implemented for 'float16'",
            "does not support half",
            "unsupported half",
            "scalar type half",
            "expected scalar type float but found half",
            "expected scalar type half but found float",
            "invalid device function",
            "no kernel image is available",
            "cudnn status not supported",
            "cublas status not supported",
            "cublas status execution failed",
        )
    )


# Fallback order: CUDA -> HIP (ROCm/MIGraphX) -> OpenVINO -> CPU.
# ONNX Runtime has no Vulkan execution provider, so the Vulkan tier used by
# the native llama.cpp/whisper.cpp stack has no equivalent here.
def face_analysis_provider_options(device_id: int = 0):
    return (
        ("CUDAExecutionProvider", {"device_id": device_id}),
        ("ROCMExecutionProvider", {"device_id": device_id}),
        ("MIGraphXExecutionProvider", {"device_id": device_id}),
        ("OpenVINOExecutionProvider", {"device_type": "AUTO"}),
    )


FACE_ANALYSIS_PROVIDER_OPTIONS = face_analysis_provider_options(0)

FACE_ANALYSIS_PROVIDER_LABELS = {
    "CUDAExecutionProvider": "cuda",
    "ROCMExecutionProvider": "hip",
    "MIGraphXExecutionProvider": "hip",
    "OpenVINOExecutionProvider": "openvino",
    "CPUExecutionProvider": "cpu",
}

GPU_EXECUTION_PROVIDERS = {
    "CUDAExecutionProvider",
    "ROCMExecutionProvider",
    "MIGraphXExecutionProvider",
}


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


def resolve_photo_gpu_index(policy: str) -> int:
    """GPU index for the photo pipeline: explicit "cuda:N" wins, else the
    device with the most free VRAM (0 when there is nothing to choose)."""
    normalized = _normalize_device(policy)
    if normalized.startswith("cuda:"):
        try:
            return int(normalized.split(":", 1)[1])
        except ValueError:
            pass
    picked = pick_cuda_device()
    return 0 if picked is None else picked


def resolve_photo_device() -> str:
    policy = str_config("photo_ai_device_policy", "auto").lower()
    if policy == "cpu":
        return "cpu"
    try:
        import torch

        if (policy in {"auto", "cuda"} or policy.startswith("cuda:")) and torch.cuda.is_available():
            index = resolve_photo_gpu_index(policy)
            return f"cuda:{index}" if index else "cuda"
        if policy in {"auto", "mps"} and hasattr(torch.backends, "mps") and torch.backends.mps.is_available():
            return "mps"
    except Exception:
        pass
    return "cpu"


def text_padding_strategy(model_id: str, model_class_name: str = ""):
    """Padding for the text tower, per model family.

    SigLIP was trained with every caption padded to the model's full text
    context, and its retrieval measurably degrades when the batch is padded
    only to its longest member instead. CLIP was trained the other way round,
    so the plain ``padding=True`` stays the default.
    """
    haystack = f"{model_id or ''} {model_class_name or ''}".lower()
    if "siglip" in haystack:
        return "max_length"
    return True


def config_embedding_dimension(config, _depth: int = 0) -> Optional[int]:
    """Vector width from a transformers config.

    Two-tower CLIP configs carry ``projection_dim``; SigLIP has none and the
    shared width lives on the sub-configs as ``hidden_size``.
    """
    if config is None or _depth > 2:
        return None
    for attribute in ("projection_dim", "hidden_size"):
        value = getattr(config, attribute, None)
        if isinstance(value, int) and not isinstance(value, bool) and value > 0:
            return value
    for nested in ("text_config", "vision_config"):
        value = config_embedding_dimension(getattr(config, nested, None), _depth + 1)
        if value:
            return value
    return None


class FaceVisionRuntime:
    def __init__(self):
        self.lock = threading.Lock()
        self.face_signature = ""
        self.embedding_signature = ""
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
        self.embedding_model = None
        self.embedding_processor = None
        self.embedding_dtype = None
        self.embedding_device = "none"
        self.embedding_model_id = ""
        self.embedding_loaded_once = False
        self.embedding_last_used = 0.0
        # Set once fp16 inference has failed on this GPU: every later load
        # (after an idle unload or a settings change) goes straight to fp32
        # instead of failing in fp16 again (PA-169).
        self.embedding_force_fp32 = False
        # Whether the resident model was loaded under that rule.
        self.embedding_loaded_fp32_forced = False

    def _face_signature(self) -> str:
        return provider_signature(
            [
                "photo_face_detection_enabled",
                "photo_ai_device_policy",
                "photo_face_det_size",
            ]
        )

    def _embedding_signature(self) -> str:
        return provider_signature(
            [
                "photo_similarity_detection_enabled",
                "photo_semantic_search_enabled",
                "photo_ai_device_policy",
                "photo_image_embedding_model",
                "photo_image_embedding_trust_remote_code",
            ]
        )

    def _load_face_app(self) -> None:
        if not bool_config("photo_face_detection_enabled", True):
            self.face_app = None
            self.face_device = "disabled"
            self.face_loaded = False
            self.face_execution_provider = "disabled"
            self.face_execution_providers = []
            self.face_ctx_id = None
            self.face_load_error = None
            return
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
            device_policy = str_config("photo_ai_device_policy", "auto").lower()
            gpu_device_id = 0 if device_policy == "cpu" else resolve_photo_gpu_index(device_policy)
            requested_device, providers = resolve_face_analysis_providers(
                sorted(available_onnxruntime_providers()),
                force_cpu=device_policy == "cpu",
                device_id=gpu_device_id,
            )
            # Fallback chain: the resolved providers (CUDA/HIP/OpenVINO -> CPU
            # inside one session), then a pure-CPU session if that load blew
            # up, then the OpenCV Haar cascade as a last resort.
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
                    ctx_id = gpu_device_id if attempt_device in {"cuda", "hip", "migraphx"} else -1
                    app = FaceAnalysis(name="buffalo_l", providers=attempt_providers)
                    det_size = int_config("photo_face_det_size", 640)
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

    def _load_embedding_model(self, force_fp32: bool = False) -> None:
        # Two consumers share one model: similarity grouping (image tower) and
        # semantic search (both towers). It is only skipped when neither wants
        # it (1-D).
        if not bool_config("photo_similarity_detection_enabled", True) and not bool_config(
            "photo_semantic_search_enabled", True
        ):
            self.embedding_model = None
            self.embedding_processor = None
            self.embedding_dtype = None
            self.embedding_device = "disabled"
            return
        if force_fp32:
            self.embedding_force_fp32 = True
        force_fp32 = self.embedding_force_fp32
        signature = self._embedding_signature()

        def resident_is_current() -> bool:
            # A forced fp32 load replaces a resident fp16 model even though
            # the settings did not change: that is the whole point of the
            # retry, and returning early here made it re-run fp16 (PA-169).
            return (
                self.embedding_model is not None
                and signature == self.embedding_signature
                and (not force_fp32 or self.embedding_loaded_fp32_forced)
            )

        if resident_is_current():
            return
        with self.lock:
            if resident_is_current():
                return
            self.embedding_model = None
            self.embedding_processor = None
            self.embedding_device = "none"
            self.embedding_model_id = str_config("photo_image_embedding_model", "google/siglip2-base-patch16-256")
            trust_remote_code = bool_config("photo_image_embedding_trust_remote_code", False)
            try:
                import torch
                # Auto* rather than CLIP*: SigLIP / multilingual towers are a
                # different architecture but expose the same
                # get_image_features / get_text_features pair.
                # transformers resolves these classes lazily and re-raises any
                # underlying import failure (e.g. a broken torchvision) right
                # here, so this import must degrade like a load failure — the
                # API keeps serving with embeddings disabled instead of
                # turning every load/analyze request into a 500.
                from transformers import AutoModel, AutoProcessor
            except Exception as import_error:
                self.embedding_signature = signature
                self.embedding_device = "disabled"
                log_error(f"Photo image embedding unavailable: {import_error}")
                return

            # Fall back to CPU when the accelerator fails to load the model;
            # a broken GPU stack must not disable image embeddings entirely.
            preferred_device = resolve_photo_device()
            device_candidates = [preferred_device]
            if preferred_device != "cpu":
                device_candidates.append("cpu")

            last_error = None
            for device in device_candidates:
                dtype_candidates = [select_torch_dtype(device, force_fp32=force_fp32)]
                if device.startswith("cuda") and dtype_candidates[0] == torch.float16 and not force_fp32:
                    dtype_candidates.append(torch.float32)

                for dtype in dtype_candidates:
                    try:
                        processor = AutoProcessor.from_pretrained(
                            self.embedding_model_id, trust_remote_code=trust_remote_code
                        )
                        model = AutoModel.from_pretrained(
                            self.embedding_model_id,
                            torch_dtype=dtype,
                            trust_remote_code=trust_remote_code,
                        )
                        model.to(device)
                        model.eval()
                        self.embedding_processor = processor
                        self.embedding_model = model
                        self.embedding_dtype = dtype
                        self.embedding_device = device
                        self.embedding_loaded_fp32_forced = force_fp32
                        self.embedding_loaded_once = True
                        self.embedding_last_used = time.monotonic()
                        self.embedding_signature = signature
                        if device != preferred_device:
                            log_info(
                                f"Photo image embedding fell back from {preferred_device} to {device}: {last_error}"
                            )
                        log_info(f"Photo image embedding model {self.embedding_model_id} loaded on {device} dtype={dtype}")
                        return
                    except Exception as e:
                        last_error = e
                        self.embedding_processor = None
                        self.embedding_model = None
                        self.embedding_dtype = None
                        if dtype == torch.float16 and device.startswith("cuda") and not force_fp32 and is_cuda_fp16_fallback_error(e):
                            log_info(f"Photo image embedding fp16 failed on cuda; retrying with fp32: {e}")
                            continue
                        break

            self.embedding_signature = signature
            self.embedding_model = None
            self.embedding_processor = None
            self.embedding_dtype = None
            self.embedding_device = "disabled"
            log_error(f"Photo image embedding unavailable: {last_error}")

    def unload_face(self) -> None:
        with self.lock:
            if self.face_app is None:
                return
            log_info(f"Unloading idle face detector (device {self.face_device})")
            self.face_app = None
            self.face_loaded = False
        release_torch_memory()

    def unload_embedding(self) -> None:
        with self.lock:
            if self.embedding_model is None:
                return
            log_info(f"Unloading idle photo image embedding model (device {self.embedding_device})")
            self.embedding_model = None
            self.embedding_processor = None
            self.embedding_dtype = None
        release_torch_memory()

    def unload_idle(self, idle_timeout_seconds: float) -> None:
        if idle_timeout_seconds <= 0:
            return
        now = time.monotonic()
        if self.face_app is not None and now - self.face_last_used > idle_timeout_seconds:
            self.unload_face()
        # Semantic search encodes a query per search, so an idle unload would
        # put a cold load (several seconds of weights + CUDA context) in front
        # of a user waiting for results. The trade is ~0.8 GB of VRAM held for
        # as long as search is enabled. An explicit POST /api/ai/unload still
        # drops it — that call is the scheduler handing the GPU to another
        # model, and it must always win.
        if bool_config("photo_semantic_search_enabled", True):
            return
        if self.embedding_model is not None and now - self.embedding_last_used > idle_timeout_seconds:
            self.unload_embedding()

    def encode_image(self, image: Image.Image) -> tuple[Optional[str], Optional[List[float]]]:
        """Embed a single image (thin wrapper over the batched path)."""
        model_id, vectors = self.encode_images([image])
        return model_id, (vectors[0] if vectors else None)

    def encode_images(
        self, images: Sequence[Image.Image]
    ) -> tuple[Optional[str], List[Optional[List[float]]]]:
        """Embed several images with ONE ``get_image_features`` call.

        The processor stacks the whole list into a single ``pixel_values``
        tensor, so the GPU sees one forward pass instead of one per image —
        that is where the throughput of a bulk photo index comes from. The
        fp16 -> fp32 precision retry and the ``self.lock`` discipline are the
        same as for a single image.
        """
        if not images:
            return None, []
        self._load_embedding_model()
        if self.embedding_model is None or self.embedding_processor is None:
            return None, [None] * len(images)
        self.embedding_last_used = time.monotonic()
        import torch

        rgb_images = [image if image.mode == "RGB" else image.convert("RGB") for image in images]
        precision_retry_done = False
        while True:
            try:
                with self.lock:
                    inputs = self.embedding_processor(images=rgb_images, return_tensors="pt")
                    inputs = {key: value.to(self.embedding_device) for key, value in inputs.items()}
                    with torch.inference_mode():
                        features = self.embedding_model.get_image_features(**inputs)
                        if not hasattr(features, "norm"):
                            if hasattr(features, "pooler_output"):
                                features = features.pooler_output
                            elif hasattr(features, "last_hidden_state"):
                                features = features.last_hidden_state[:, 0]
                            else:
                                raise RuntimeError(f"unsupported image feature output: {type(features).__name__}")
                        features = features / features.norm(dim=-1, keepdim=True)
                    # One device→host copy for the whole batch, not one per row.
                    vectors: List[Optional[List[float]]] = (
                        features.detach().float().cpu().numpy().tolist()
                    )
                break
            except Exception as error:
                if (
                    not precision_retry_done
                    and str(self.embedding_device).startswith("cuda")
                    and self.embedding_dtype == torch.float16
                    and is_cuda_fp16_fallback_error(error)
                ):
                    log_info(f"Photo image embedding fp16 inference failed on cuda; retrying with fp32: {error}")
                    self._load_embedding_model(force_fp32=True)
                    if self.embedding_model is None or self.embedding_processor is None:
                        return None, [None] * len(images)
                    precision_retry_done = True
                    continue
                raise
        if len(vectors) != len(images):
            raise RuntimeError(
                f"image embedding returned {len(vectors)} vectors for {len(images)} images"
            )
        return self.embedding_model_id, vectors

    def encode_texts(
        self, texts: Sequence[str]
    ) -> tuple[Optional[str], List[Optional[List[float]]]]:
        """Embed several strings with ONE ``get_text_features`` call.

        The text tower of the same model that produced the image vectors, so
        a query vector lands in the same space as ``photo_assets.image_embedding``.
        Structure, locking and the fp16 -> fp32 retry are identical to
        ``encode_images``: ``_load_embedding_model`` runs BEFORE ``self.lock``
        is taken, because that lock is a plain (non-reentrant) threading.Lock
        and the loader takes it itself.
        """
        if not texts:
            return None, []
        self._load_embedding_model()
        if self.embedding_model is None or self.embedding_processor is None:
            return None, [None] * len(texts)
        self.embedding_last_used = time.monotonic()
        import torch

        prompts = [str(text) for text in texts]
        precision_retry_done = False
        while True:
            try:
                with self.lock:
                    padding = text_padding_strategy(
                        self.embedding_model_id, type(self.embedding_model).__name__
                    )
                    inputs = self.embedding_processor(
                        text=prompts,
                        padding=padding,
                        truncation=True,
                        return_tensors="pt",
                    )
                    inputs = {key: value.to(self.embedding_device) for key, value in inputs.items()}
                    with torch.inference_mode():
                        features = self.embedding_model.get_text_features(**inputs)
                        if not hasattr(features, "norm"):
                            if hasattr(features, "pooler_output"):
                                features = features.pooler_output
                            elif hasattr(features, "last_hidden_state"):
                                features = features.last_hidden_state[:, 0]
                            else:
                                raise RuntimeError(f"unsupported text feature output: {type(features).__name__}")
                        features = features / features.norm(dim=-1, keepdim=True)
                    # One device→host copy for the whole batch, not one per row.
                    vectors: List[Optional[List[float]]] = (
                        features.detach().float().cpu().numpy().tolist()
                    )
                break
            except Exception as error:
                if (
                    not precision_retry_done
                    and str(self.embedding_device).startswith("cuda")
                    and self.embedding_dtype == torch.float16
                    and is_cuda_fp16_fallback_error(error)
                ):
                    log_info(f"Photo text embedding fp16 inference failed on cuda; retrying with fp32: {error}")
                    self._load_embedding_model(force_fp32=True)
                    if self.embedding_model is None or self.embedding_processor is None:
                        return None, [None] * len(texts)
                    precision_retry_done = True
                    continue
                raise
        if len(vectors) != len(texts):
            raise RuntimeError(
                f"text embedding returned {len(vectors)} vectors for {len(texts)} texts"
            )
        return self.embedding_model_id, vectors

    def embedding_dimension(self) -> Optional[int]:
        """Width of the vectors the loaded model emits, or None when nothing
        is loaded. The backend sizes its Qdrant photo collection from this."""
        model = self.embedding_model
        if model is None:
            return None
        return config_embedding_dimension(getattr(model, "config", None))

    def has_text_encoder(self) -> bool:
        return callable(getattr(self.embedding_model, "get_text_features", None))

    def detect_faces(self, image: Image.Image, frame_ms: Optional[int] = None) -> List[dict]:
        self._load_face_app()
        if not bool_config("photo_face_detection_enabled", True):
            return []
        self.face_last_used = time.monotonic()
        if self.face_app is not None:
            rgb = np.asarray(image if image.mode == "RGB" else image.convert("RGB"))
            # A negative-stride view makes OpenCV/insightface copy internally;
            # make the BGR buffer contiguous once here instead.
            bgr = np.ascontiguousarray(rgb[:, :, ::-1])
            with self.lock:
                faces = self.face_app.get(bgr)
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
        if not bool_config("photo_face_detection_enabled", True):
            return {
                "provider": "disabled",
                "backend": "disabled",
                "device": "none",
                "loaded": False,
                "detector_model": "none",
                "execution_provider": "none",
                "execution_providers": [],
                "ctx_id": None,
                "det_size": int_config("photo_face_det_size", 640),
                "error": None,
            }

        actual_device = self.face_device
        if actual_device == "opencv_cpu_fallback":
            actual_device = "cpu"
        if self.face_app is not None:
            backend = "insightface"
            state = "loaded"
        elif self.face_device == "disabled":
            backend = "disabled"
            state = "disabled"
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

    def embedding_status(self) -> dict:
        """State of the image/text embedding model. Never loads anything — a
        status poll that loaded models would defeat the idle unloader."""
        embedding_provider = (
            "clip"
            if self.embedding_model is not None or self.embedding_loaded_once
            else self.embedding_device
        )
        return {
            "provider": embedding_provider,
            "model": self.embedding_model_id or str_config("photo_image_embedding_model", "google/siglip2-base-patch16-256"),
            "device": self.embedding_device,
            "loaded": self.embedding_model is not None,
            # For the backend: the vector width decides the Qdrant photo
            # collection, and text_encoder says whether this worker can
            # answer /api/ai/photo/encode-text at all. Both are null/false
            # until the model is actually in memory.
            "dimension": self.embedding_dimension(),
            "text_encoder": self.has_text_encoder(),
        }

    def status(self) -> dict:
        return {
            "face": self.face_status(),
            "image_embedding": self.embedding_status(),
        }


face_runtime = FaceVisionRuntime()
# Backward-compatible alias while callers are migrated.
photo_runtime = face_runtime


# HEIF/HEIC decoding is registered once per process (main.py does the same;
# this covers imports outside the service, e.g. tests). It used to be
# re-registered for every image.
try:
    import pillow_heif as _pillow_heif

    _pillow_heif.register_heif_opener()
except Exception:
    pass

# Longest edge the models need: insightface detects at det_size 640 and CLIP
# sees 224 px. JPEGs larger than this are decoded at a reduced DCT scale
# (`Image.draft`), which skips most of the decode and the full-size RGB
# buffer (efficiency-fixes-2026-09-19.md 段 3).
ANALYSIS_DRAFT_EDGE = 1536


def _prepare_face_image(image: Image.Image) -> Image.Image:
    from PIL import ImageOps

    if image.format == "JPEG":
        width, height = image.size
        longest = max(width, height)
        if longest > ANALYSIS_DRAFT_EDGE:
            # `draft` only picks a scale that keeps *both* edges at or above
            # the requested size, so ask for the aspect-correct box: for
            # 4000x3000 that is (1536, 1152) → decoded at 1/2 = 2000x1500.
            scale = ANALYSIS_DRAFT_EDGE / float(longest)
            requested = (max(1, int(width * scale)), max(1, int(height * scale)))
            try:
                image.draft("RGB", requested)
            except Exception:
                pass
    # `exif_transpose` returns a full copy even when nothing needs rotating;
    # only call it when the tag says otherwise.
    try:
        orientation = int(image.getexif().get(0x0112, 1) or 1)
    except Exception:
        orientation = 1
    if orientation != 1:
        image = ImageOps.exif_transpose(image)
    # `convert` always copies; skip it when the decoder already gave RGB.
    return image if image.mode == "RGB" else image.convert("RGB")


def load_face_image(path: str) -> Image.Image:
    return _prepare_face_image(Image.open(path))


def load_face_image_bytes(data: bytes) -> Image.Image:
    return _prepare_face_image(Image.open(BytesIO(data)))


FACES_DISABLED = "face detection is disabled"


def _detect_or_skip(image: Image.Image, frame_ms: Optional[int], include_faces: bool) -> tuple[list, Optional[str]]:
    """The faces, or why none were looked for.

    With face detection switched off, ``detect_faces`` returns an empty list
    that reads as "looked, found nobody"; the backend then replaced the
    faces on record (and the manual work on them) with nothing (PA-24).
    The reason travels as ``faces_skipped`` instead.
    """
    if not include_faces:
        return [], None
    if not bool_config("photo_face_detection_enabled", True):
        return [], FACES_DISABLED
    return face_runtime.detect_faces(image, frame_ms=frame_ms), None


def analyze_face_image(
    image: Image.Image,
    *,
    frame_ms: Optional[int] = None,
    include_embedding: bool = True,
    include_faces: bool = True,
    include_perceptual_hash: bool = True,
) -> dict:
    image_embedding_model = None
    image_embedding = None
    if include_embedding:
        image_embedding_model, image_embedding = face_runtime.encode_image(image)

    perceptual_hash = image_perceptual_hash(image) if include_perceptual_hash else None
    faces, faces_skipped = _detect_or_skip(image, frame_ms, include_faces)
    return {
        "image_embedding_model": image_embedding_model,
        "image_embedding": image_embedding,
        "perceptual_hash": perceptual_hash,
        "faces": faces,
        "faces_skipped": faces_skipped,
    }


def analyze_face_image_bytes(
    data: bytes,
    frame_ms: Optional[int] = None,
    include_embedding: bool = True,
    include_faces: bool = True,
    include_perceptual_hash: bool = True,
) -> dict:
    image = load_face_image_bytes(data)
    return analyze_face_image(
        image,
        frame_ms=frame_ms,
        include_embedding=include_embedding,
        include_faces=include_faces,
        include_perceptual_hash=include_perceptual_hash,
    )


def analyze_face_images_bytes(
    items: Sequence[tuple[Optional[bytes], Optional[int]]],
    include_embedding: bool = True,
    include_faces: bool = True,
    include_perceptual_hash: bool = True,
) -> List[dict]:
    """Analyze several images in one call, in input order.

    Only CLIP can actually batch: every decodable image goes through a single
    ``get_image_features`` pass. insightface exposes no batch API, so face
    detection stays per image (it just avoids one HTTP round trip each), and
    the perceptual hash is CPU-side per image.

    A failure that belongs to one element (undecodable bytes, a detector
    error) becomes that element's ``{"error": ...}`` entry; it never fails
    its neighbours. If the batched embedding pass itself fails, the images
    are re-encoded one by one so a single poisonous image cannot lose the
    whole group.
    """
    results: List[Optional[dict]] = [None] * len(items)
    images: List[Image.Image] = []
    positions: List[int] = []
    errors: List[Optional[str]] = []
    for index, (data, _frame_ms) in enumerate(items):
        if data is None:
            results[index] = {"error": "image data is missing"}
            continue
        try:
            images.append(load_face_image_bytes(data))
        except Exception as error:
            results[index] = {"error": f"failed to read image: {error}"}
            continue
        positions.append(index)
        errors.append(None)

    embedding_model_id: Optional[str] = None
    vectors: List[Optional[List[float]]] = [None] * len(images)
    if include_embedding and images:
        try:
            embedding_model_id, vectors = face_runtime.encode_images(images)
        except Exception as batch_error:
            log_error(
                f"Batched image embedding failed for {len(images)} image(s); "
                f"retrying one by one: {batch_error}"
            )
            vectors = []
            for offset, image in enumerate(images):
                try:
                    model_id, vector = face_runtime.encode_image(image)
                    embedding_model_id = model_id or embedding_model_id
                    vectors.append(vector)
                except Exception as error:
                    errors[offset] = f"image embedding failed: {error}"
                    vectors.append(None)

    for offset, index in enumerate(positions):
        if errors[offset]:
            results[index] = {"error": errors[offset]}
            continue
        image = images[offset]
        frame_ms = items[index][1]
        try:
            perceptual_hash = image_perceptual_hash(image) if include_perceptual_hash else None
            faces, faces_skipped = _detect_or_skip(image, frame_ms, include_faces)
        except Exception as error:
            results[index] = {"error": str(error)}
            continue
        results[index] = {
            "image_embedding_model": embedding_model_id,
            "image_embedding": vectors[offset],
            "perceptual_hash": perceptual_hash,
            "faces": faces,
            "faces_skipped": faces_skipped,
        }

    return [result if result is not None else {"error": "no analysis result"} for result in results]


def encode_texts(texts: Sequence[str]) -> tuple[Optional[str], List[Optional[List[float]]]]:
    """Module-level entry point for the text tower.

    Same shape as ``analyze_face_images_bytes``: the API layer imports this
    function, and it resolves ``face_runtime`` at call time so a test can
    swap the runtime out.
    """
    return face_runtime.encode_texts(texts)


# Backward-compatible aliases while callers are migrated.
PhotoVisionRuntime = FaceVisionRuntime
load_photo_image = load_face_image
load_photo_image_bytes = load_face_image_bytes
analyze_photo_image = analyze_face_image
analyze_photo_image_bytes = analyze_face_image_bytes
analyze_photo_images_bytes = analyze_face_images_bytes


@lru_cache(maxsize=4)
def _dct_matrix(size: int) -> np.ndarray:
    indices = np.arange(size, dtype=np.float32)
    basis = np.cos(((2.0 * indices[None, :] + 1.0) * indices[:, None] * np.pi) / (2.0 * size))
    basis[0, :] *= np.sqrt(1.0 / size)
    basis[1:, :] *= np.sqrt(2.0 / size)
    return basis.astype(np.float32)


def image_perceptual_hash(image: Image.Image) -> str:
    gray = image.convert("L")
    # LANCZOS straight from full resolution to 32x32 is the slowest way to
    # shrink; a box `reduce` to roughly 64 px first is near free and the
    # final LANCZOS pass keeps the hash bits stable.
    factor = min(gray.width, gray.height) // 64
    if factor > 1:
        gray = gray.reduce(factor)
    small = gray.resize((32, 32), Image.Resampling.LANCZOS)
    pixels = np.asarray(small, dtype=np.float32)
    dct = _dct_matrix(32) @ pixels @ _dct_matrix(32).T
    low = dct[:8, :8]
    median = float(np.median(low.flatten()[1:]))
    bits = 0
    for value in low.flatten():
        bits = (bits << 1) | (1 if float(value) >= median else 0)
    return f"phash64:{bits:016x}"
