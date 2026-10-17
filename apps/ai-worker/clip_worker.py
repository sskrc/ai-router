"""The clip service's model: the photo image embedding (SigLIP 2 by
default) with its text tower for search queries, and the perceptual hash.
One model family per process (main.create_app,
architecture-review-ai-worker-2026-10-18.md AR-104): the faces are
face_worker.py's."""

import threading
import time
from functools import lru_cache
from typing import List, Optional, Sequence

import numpy as np
from PIL import Image

from ai_worker_common import bool_config, log_error, log_info, provider_signature, release_torch_memory, str_config
from photo_input import cuda_index, load_image_bytes, normalize_device, resolve_photo_device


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

    normalized = normalize_device(device)
    if not force_fp32 and normalized.startswith("cuda") and cuda_supports_fp16(cuda_index(normalized)):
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


class _UnloadedMeanwhile(Exception):
    """The model was unloaded between its load and its use."""


class ClipRuntime:
    def __init__(self):
        self.lock = threading.Lock()
        self.embedding_signature = ""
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
        # Whether a search query has been encoded: the model then stays
        # through idle periods (see unload_idle).
        self.text_encoded = False

    def _embedding_signature(self) -> str:
        return provider_signature(
            [
                "photo_ai_device_policy",
                "photo_image_embedding_model",
                "photo_image_embedding_trust_remote_code",
            ]
        )

    def _load_embedding_model(self, force_fp32: bool = False) -> None:
        # Two consumers share one model: similarity grouping (image tower) and
        # semantic search (both towers). The backend asks only for what is
        # switched on, so a call is the reason to load it.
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
        # Semantic search encodes a query per search, so an idle unload would
        # put a cold load (several seconds of weights + CUDA context) in front
        # of a user waiting for results. Once a query has been encoded (the
        # backend sends them only while semantic search is on), the model
        # stays: ~0.8 GB of VRAM. An explicit POST /api/ai/unload still drops
        # it — that call is the scheduler handing the GPU to another model,
        # and it must always win.
        if self.text_encoded:
            return
        if self.embedding_model is not None and time.monotonic() - self.embedding_last_used > idle_timeout_seconds:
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
        reloaded = False
        while True:
            try:
                with self.lock:
                    # An unload (the group handed to another model) may have
                    # come between the load above and this lock.
                    if self.embedding_model is None or self.embedding_processor is None:
                        raise _UnloadedMeanwhile()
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
            except _UnloadedMeanwhile:
                if reloaded:
                    return None, [None] * len(images)
                reloaded = True
                self._load_embedding_model()
                continue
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
        self.text_encoded = True
        import torch

        prompts = [str(text) for text in texts]
        precision_retry_done = False
        reloaded = False
        while True:
            try:
                with self.lock:
                    # An unload (the group handed to another model) may have
                    # come between the load above and this lock.
                    if self.embedding_model is None or self.embedding_processor is None:
                        raise _UnloadedMeanwhile()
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
            except _UnloadedMeanwhile:
                if reloaded:
                    return None, [None] * len(texts)
                reloaded = True
                self._load_embedding_model()
                continue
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

    # The family's part of the service (main.create_app).
    def status(self, ensure_loaded: bool = False, device: Optional[str] = None) -> dict:
        if ensure_loaded:
            # dimension / text_encoder can only be read off a loaded model,
            # and the warmup probe is exactly the caller that wants them.
            self._load_embedding_model()
        return {"image_embedding": self.embedding_status()}

    def load(self, device: Optional[str] = None) -> None:
        self._load_embedding_model()

    def unload(self) -> None:
        self.unload_embedding()

    def loaded(self) -> bool:
        return self.embedding_model is not None

    def loaded_once(self) -> bool:
        return self.embedding_loaded_once


clip_runtime = ClipRuntime()


def embed_images_bytes(
    items: Sequence[tuple[bytes, Optional[int]]],
    include_perceptual_hash: bool = True,
) -> List[dict]:
    """The embedding (and the perceptual hash) of each image, in input order.

    Every decodable image goes through a single ``get_image_features`` pass;
    the perceptual hash is CPU-side per image. A failure that belongs to one
    element (undecodable bytes) becomes that element's ``{"error": ...}``
    entry; it never fails its neighbours. If the batched pass itself fails,
    the images are encoded one by one so a single poisonous image cannot
    lose the whole group.
    """
    results: List[Optional[dict]] = [None] * len(items)
    images: List[Image.Image] = []
    positions: List[int] = []
    errors: List[Optional[str]] = []
    for index, (data, _frame_ms) in enumerate(items):
        try:
            images.append(load_image_bytes(data))
        except Exception as error:
            results[index] = {"error": f"failed to read image: {error}"}
            continue
        positions.append(index)
        errors.append(None)

    model_id: Optional[str] = None
    vectors: List[Optional[List[float]]] = [None] * len(images)
    if images:
        try:
            model_id, vectors = clip_runtime.encode_images(images)
        except Exception as batch_error:
            log_error(
                f"Batched image embedding failed for {len(images)} image(s); "
                f"retrying one by one: {batch_error}"
            )
            vectors = []
            for offset, image in enumerate(images):
                try:
                    one_model, vector = clip_runtime.encode_image(image)
                    model_id = one_model or model_id
                    vectors.append(vector)
                except Exception as error:
                    errors[offset] = f"image embedding failed: {error}"
                    vectors.append(None)

    for offset, index in enumerate(positions):
        if errors[offset]:
            results[index] = {"error": errors[offset]}
            continue
        try:
            perceptual_hash = image_perceptual_hash(images[offset]) if include_perceptual_hash else None
        except Exception as error:
            results[index] = {"error": str(error)}
            continue
        results[index] = {
            "image_embedding_model": model_id,
            "image_embedding": vectors[offset],
            "perceptual_hash": perceptual_hash,
        }
    return [result if result is not None else {"error": "no analysis result"} for result in results]


def encode_texts(texts: Sequence[str]) -> tuple[Optional[str], List[Optional[List[float]]]]:
    """The text tower: resolves ``clip_runtime`` at call time, so a test can
    swap the runtime out."""
    return clip_runtime.encode_texts(texts)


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
