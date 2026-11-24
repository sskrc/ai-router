from __future__ import annotations

import json
import math
import os
import tempfile
import threading
import time
from dataclasses import dataclass, field
from typing import Any, Dict, List, Optional, Tuple

from ai_worker_common import (
    cuda_has_fast_fp16,
    log_info,
    release_torch_memory,
    resolve_yomitoku_device,
)

# The most pixels a scan may have (issue-audit-fixes-2026-11-24.md). A page
# at 600 dpi is ~35 MP for A4 and ~70 MP for A3; OpenCV's own limit is 2^30
# pixels (3 GB as BGR, from a PNG of a few KB). The size is read from the
# header with Pillow before cv2 decodes anything, and OpenCV is given the same
# limit for the formats Pillow cannot read (cv2 reads the variable once, when
# it is imported; nothing imports it before this module).
MAX_OCR_PIXELS = 100_000_000
os.environ.setdefault("OPENCV_IO_MAX_IMAGE_PIXELS", str(MAX_OCR_PIXELS))


def _too_large_warning(image_path: str) -> Optional[str]:
    """The warning for a scan past MAX_OCR_PIXELS, judged from its header;
    None when it is within the limit or Pillow cannot read the header (cv2
    then tries, under its own limit)."""
    from PIL import Image

    try:
        with Image.open(image_path) as image:
            width, height = image.size
    except Image.DecompressionBombError:
        # Pillow refuses past twice its own limit, from the header too.
        return f"image too large (the limit is {MAX_OCR_PIXELS} pixels)"
    except Exception:
        return None
    if int(width) * int(height) > MAX_OCR_PIXELS:
        return f"image too large ({width}x{height} pixels; the limit is {MAX_OCR_PIXELS})"
    return None


def normalize_whitespace(text: str) -> str:
    return " ".join(str(text or "").split()).strip()


@dataclass
class OcrResult:
    text: str = ""
    layout: Dict[str, Any] = field(default_factory=dict)
    coordinate_space: str = "normalized"
    image_size: Dict[str, int] = field(default_factory=dict)
    provider: str = "none"
    warnings: List[str] = field(default_factory=list)


def _is_number(value: Any) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(float(value))


def _is_box_like(value: Any) -> bool:
    return isinstance(value, list) and len(value) == 4 and all(_is_number(item) for item in value)


def _is_points_like(value: Any) -> bool:
    return (
        isinstance(value, list)
        and len(value) == 4
        and all(isinstance(point, list) and len(point) >= 2 and _is_number(point[0]) and _is_number(point[1]) for point in value)
    )


def _layout_contains_absolute_coordinates(value: Any) -> bool:
    if isinstance(value, dict):
        for key, child in value.items():
            if key in {"box", "bbox"} and _is_box_like(child):
                if any(abs(float(item)) > 1.000001 for item in child):
                    return True
            elif key == "points" and _is_points_like(child):
                if any(abs(float(coord)) > 1.000001 for point in child for coord in point[:2]):
                    return True
            if isinstance(child, (dict, list)) and _layout_contains_absolute_coordinates(child):
                return True
        return False
    if isinstance(value, list):
        for child in value:
            if isinstance(child, (dict, list)) and _layout_contains_absolute_coordinates(child):
                return True
    return False


def _normalize_coordinate(value: Any, scale: int) -> Any:
    if not _is_number(value) or scale <= 0:
        return value
    return max(0.0, min(1.0, float(value) / float(scale)))


def _normalize_box(box: Any, width: int, height: int, should_normalize: bool) -> Any:
    if not _is_box_like(box):
        return box
    if not should_normalize:
        return [float(value) if _is_number(value) else value for value in box]
    x1, y1, x2, y2 = box
    return [
        _normalize_coordinate(x1, width),
        _normalize_coordinate(y1, height),
        _normalize_coordinate(x2, width),
        _normalize_coordinate(y2, height),
    ]


def _normalize_points(points: Any, width: int, height: int, should_normalize: bool) -> Any:
    if not _is_points_like(points):
        return points
    normalized_points = []
    for point in points:
        x, y = point[:2]
        if should_normalize:
            normalized_points.append([
                _normalize_coordinate(x, width),
                _normalize_coordinate(y, height),
            ])
        else:
            normalized_points.append([
                float(x) if _is_number(x) else x,
                float(y) if _is_number(y) else y,
            ])
    return normalized_points


def _normalize_layout_coordinates(value: Any, width: int, height: int, should_normalize: bool) -> Any:
    if isinstance(value, dict):
        normalized = {}
        for key, child in value.items():
            if key in {"box", "bbox"}:
                normalized[key] = _normalize_box(child, width, height, should_normalize)
            elif key == "points":
                normalized[key] = _normalize_points(child, width, height, should_normalize)
            else:
                normalized[key] = _normalize_layout_coordinates(child, width, height, should_normalize)
        return normalized
    if isinstance(value, list):
        return [_normalize_layout_coordinates(item, width, height, should_normalize) for item in value]
    return value


def _collect_text_segments(value: Any) -> List[str]:
    if value is None:
        return []
    if isinstance(value, str):
        text = normalize_whitespace(value)
        return [text] if text else []
    if isinstance(value, dict):
        for key in ("contents", "content", "text"):
            if key in value:
                segments = _collect_text_segments(value.get(key))
                if segments:
                    return segments
        for key in ("paragraphs", "cells", "words"):
            if key in value:
                segments = _collect_text_segments(value.get(key))
                if segments:
                    return segments
        segments: List[str] = []
        for child in value.values():
            if isinstance(child, (dict, list, str)):
                segments.extend(_collect_text_segments(child))
        return segments
    if isinstance(value, list):
        segments: List[str] = []
        for item in value:
            segments.extend(_collect_text_segments(item))
        return segments
    text = normalize_whitespace(str(value))
    return [text] if text else []


def _block_text(value: Any) -> str:
    return normalize_whitespace(" ".join(_collect_text_segments(value)))


def _layout_sort_key(item: Any) -> Tuple[int, float, float]:
    if not isinstance(item, dict):
        return (2, 0.0, 0.0)
    order = item.get("order")
    if _is_number(order):
        return (0, float(order), 0.0)
    box = item.get("box")
    if _is_box_like(box):
        return (1, float(box[1]), float(box[0]))
    points = item.get("points")
    if _is_points_like(points):
        xs = [float(point[0]) for point in points]
        ys = [float(point[1]) for point in points]
        return (1, min(ys), min(xs))
    return (2, 0.0, 0.0)


def _table_text(table: Any) -> str:
    if not isinstance(table, dict):
        return ""
    cells = table.get("cells")
    if not isinstance(cells, list):
        return ""

    rows: Dict[int, List[Tuple[int, str]]] = {}
    for cell in cells:
        if not isinstance(cell, dict):
            continue
        row = cell.get("row")
        col = cell.get("col")
        if not _is_number(row) or not _is_number(col):
            continue
        row_index = int(row)
        col_index = int(col)
        text = _block_text(cell.get("contents"))
        if not text:
            text = _block_text(cell)
        if not text:
            continue
        rows.setdefault(row_index, []).append((col_index, text))

    lines: List[str] = []
    for row_index in sorted(rows):
        row_cells = sorted(rows[row_index], key=lambda item: item[0])
        row_text = " | ".join(text for _, text in row_cells if text)
        if row_text:
            lines.append(normalize_whitespace(row_text))
    return "\n".join(lines).strip()


def _extract_text_from_layout(layout: Any) -> str:
    if not isinstance(layout, dict):
        return _block_text(layout)

    blocks: List[str] = []

    paragraphs = layout.get("paragraphs")
    if isinstance(paragraphs, list):
        for paragraph in sorted(paragraphs, key=_layout_sort_key):
            text = _block_text(paragraph.get("contents") if isinstance(paragraph, dict) else paragraph)
            if not text and isinstance(paragraph, dict):
                text = _block_text(paragraph)
            if text:
                blocks.append(text)

    tables = layout.get("tables")
    if isinstance(tables, list):
        for table in sorted(tables, key=_layout_sort_key):
            text = _table_text(table)
            if text:
                blocks.append(text)

    figures = layout.get("figures")
    if isinstance(figures, list):
        for figure in sorted(figures, key=_layout_sort_key):
            text = _block_text(figure.get("paragraphs") if isinstance(figure, dict) else figure)
            if not text and isinstance(figure, dict):
                text = _block_text(figure)
            if text:
                blocks.append(text)

    if not blocks:
        words = layout.get("words")
        if isinstance(words, list):
            for word in sorted(words, key=_layout_sort_key):
                text = _block_text(word.get("content") if isinstance(word, dict) else word)
                if not text and isinstance(word, dict):
                    text = _block_text(word)
                if text:
                    blocks.append(text)

    return "\n\n".join(blocks).strip()


def _disable_recognizer_dataloader_workers(analyzer: Any) -> None:
    """Crop and resize the text boxes inline instead of in worker processes.

    Yomitoku rebuilds a DataLoader on every ``__call__``, and Python 3.14 starts
    multiprocessing children with forkserver, so each of the four default workers
    re-imports torch from scratch. That costs ~5s per image -- even for a photo
    with no text at all, where the workers spin up only to find an empty dataset.
    The crops themselves take 0.10s for a 42-line page, so there is nothing here
    worth parallelizing (yomitoku-ocr-slow-2026-09-21.md).
    """
    try:
        analyzer.ocr.recognizer._cfg.data.num_workers = 0
    except AttributeError as error:
        log_info(f"Yomitoku recognizer dataloader workers left at their default: {error}")


# yomitoku.data.functions.standardization_image's defaults. The unit test
# checks the result against Yomitoku's own preprocess bit for bit, so a change
# upstream shows up there rather than as quietly different boxes.
_DETECTOR_MEAN = (0.485, 0.456, 0.406)
_DETECTOR_STD = (0.229, 0.224, 0.225)


def _device_detector_preprocess(detector: Any) -> Any:
    """Build a drop-in for ``TextDetector.preprocess`` that normalizes on ``detector.device``.

    Yomitoku normalizes the resized page in numpy with float64 constants, so
    each image allocates two float64 temporaries of ~45 MB. That is above
    glibc's largest mmap threshold (32 MB), so every temporary is a fresh mmap
    and ~11,000 page faults, paid again on the next image. On dev that was two
    thirds of the detector's time over 376 photos (132 s of 190 s; 0.11 s at
    the median, 1.1 s at p90, 2.8 s at worst, depending on how short of memory
    the host is), while the DBNet forward is a steady 0.15 s and the box
    post-processing a few ms however many candidates there are
    (yomitoku-ocr-slow-remaining-2026-09-28.md).

    The arithmetic is the same (float32 divide by 255, then float64 mean/std,
    then round to float32) and the tensor comes out bit-identical. 255 is a
    device tensor on purpose: torch turns division by a CPU scalar into
    multiplication by its reciprocal on CUDA, which is 1 ulp off numpy.
    """
    import numpy as np
    import torch
    from yomitoku.data.functions import resize_shortest_edge

    shortest_size = detector._cfg.data.shortest_size
    limit_size = detector._cfg.data.limit_size
    device = detector.device
    mean = torch.tensor(_DETECTOR_MEAN, dtype=torch.float64, device=device)
    std = torch.tensor(_DETECTOR_STD, dtype=torch.float64, device=device)
    divisor = torch.tensor(255.0, dtype=torch.float32, device=device)

    def preprocess(img: Any) -> Any:
        # Same steps as TextDetector.preprocess: BGR -> RGB float32, resize in
        # float32, then standardization_image flips the channels back.
        resized = resize_shortest_edge(img[:, :, ::-1].astype(np.float32), shortest_size, limit_size)
        tensor = torch.from_numpy(resized).to(device).flip(-1) / divisor
        tensor = ((tensor.double() - mean) / std).float()
        return tensor.permute(2, 0, 1).unsqueeze(0).contiguous()

    return preprocess


def _normalize_detector_input_on_gpu(analyzer: Any) -> None:
    """Swap the text detector's numpy normalization for the GPU one above.

    Only on CUDA: on the CPU fallback torch would allocate the same float64
    temporaries numpy does. Anything missing (a renamed attribute, a moved
    helper) leaves Yomitoku's own preprocess in place, which is slower but
    gives the same boxes; so does a failure while running the replacement.
    """
    try:
        detector = analyzer.ocr.detector
        if getattr(detector.device, "type", str(detector.device)) != "cuda":
            return
        original = detector.preprocess
        replacement = _device_detector_preprocess(detector)
    except (AttributeError, ImportError) as error:
        log_info(f"Yomitoku text detector keeps its numpy preprocessing: {error}")
        return

    def preprocess(img: Any) -> Any:
        try:
            return replacement(img)
        except Exception as error:
            log_info(f"Yomitoku GPU preprocessing failed, using the numpy path: {error}")
            return original(img)

    detector.preprocess = preprocess


def _run_recognizer_in_fp16(analyzer: Any) -> None:
    """Run the PARSeq forward under fp16 autocast on GPUs with fast fp16.

    The recognizer is the larger half of the OCR time on pages with text: on
    48 text-bearing images on dev its forward went from 34.4 s to 19.4 s, and a
    whole analyzer call from 50.9 s to 35.8 s over 67 images. Of 1,764 boxes,
    16 read differently, and all 16 were ones the fp32 model was already unsure
    of (confidence <= 0.40, median 0.002); on five synthetic Japanese pages the
    text scored the same against the ground truth
    (yomitoku-ocr-slow-remaining-2026-09-28.md).

    This wraps ``model.forward`` rather than the ``analyzer(img)`` call because
    autocast is thread-local, and DocumentAnalyzer runs the OCR in a thread
    pool: an autocast around ``analyzer(img)`` never reaches the recognizer.
    The logits go back to float32 so the softmax and the per-box confidence
    (a product of up to 101 probabilities, which underflows in fp16) stay as
    they were. If fp16 ever fails on a GPU, that call and every later one runs
    in fp32.
    """
    try:
        recognizer = analyzer.ocr.recognizer
        model = recognizer.model
        device = recognizer.device
        forward = model.forward
    except AttributeError as error:
        log_info(f"Yomitoku recognizer keeps fp32: {error}")
        return
    if getattr(device, "type", str(device)) != "cuda" or not cuda_has_fast_fp16(device):
        return
    import torch

    fp16_failed = False

    def fp16_forward(*args: Any, **kwargs: Any) -> Any:
        nonlocal fp16_failed
        if not fp16_failed:
            try:
                with torch.autocast("cuda", dtype=torch.float16):
                    logits = forward(*args, **kwargs)
                return logits.float()
            except Exception as error:
                fp16_failed = True
                log_info(f"Yomitoku recognizer fp16 failed, falling back to fp32: {error}")
        return forward(*args, **kwargs)

    model.forward = fp16_forward


class YomitokuOcrProvider:
    provider_id = "yomitoku"

    def __init__(self, device_policy: str):
        self.requested_device = device_policy
        self.device = resolve_yomitoku_device(device_policy)
        self.lock = threading.Lock()
        self.loaded = False
        self.analyzer = None
        self.load_error: Optional[str] = None
        self.last_used = 0.0

    def _load_on_device(self, device: str) -> None:
        from yomitoku import DocumentAnalyzer

        # Yomitoku 0.4.x requires an explicit config mapping even when
        # all default detector settings are desired.
        self.analyzer = DocumentAnalyzer(configs={}, visualize=False, device=device)
        _disable_recognizer_dataloader_workers(self.analyzer)
        _normalize_detector_input_on_gpu(self.analyzer)
        _run_recognizer_in_fp16(self.analyzer)
        self.device = device

    def _load(self) -> None:
        if self.loaded:
            return
        with self.lock:
            if self.loaded:
                return
            self.load_error = None
            # Re-resolve on every (re)load: the GPU with the most free VRAM
            # may have changed since the model was idle-unloaded.
            self.device = resolve_yomitoku_device(self.requested_device)
            try:
                self._load_on_device(self.device)
            except Exception as error:
                if self.device != "cpu":
                    log_info(f"Yomitoku OCR device fallback to cpu: {error}")
                    try:
                        self._load_on_device("cpu")
                    except Exception as fallback_error:
                        self.load_error = str(fallback_error)
                        raise
                else:
                    self.load_error = str(error)
                    raise
            self.loaded = True

    def load(self) -> None:
        """Load the model, raising what stopped it (POST /api/ai/load answers
        an error then, not "ok": issue-audit-fixes-2026-11-24.md)."""
        self._load()
        self.last_used = time.monotonic()

    def analyze(self, image_path: str) -> OcrResult:
        try:
            # Like an image cv2 cannot decode, a scan past the limit is a
            # warning: it will not get smaller by trying again.
            too_large = _too_large_warning(image_path)
            if too_large is not None:
                return OcrResult(provider=self.provider_id, warnings=[too_large])
            self.load()
            import cv2

            try:
                img_cv2 = cv2.imread(image_path)
            except cv2.error as error:
                # OpenCV raises, not answers None, for a header past its
                # limit (a format Pillow could not size above).
                log_info(f"cv2 refused {image_path}: {error}")
                img_cv2 = None
            if img_cv2 is None:
                return OcrResult(provider=self.provider_id, warnings=["cv2 failed to load image"])
            image_height, image_width = img_cv2.shape[:2]
            reloaded = False
            while True:
                with self.lock:
                    # The idle reaper (or a call for another device) may
                    # unload between the load above and this lock
                    # (issue-audit-fixes-2026-11-24.md).
                    analyzer = self.analyzer
                    if analyzer is not None:
                        results, _, _ = analyzer(img_cv2)
                if analyzer is not None:
                    break
                # `_load` takes `self.lock`: reload with it released, once.
                if reloaded:
                    raise RuntimeError("the Yomitoku OCR model was unloaded while in use")
                reloaded = True
                self.load()
            with tempfile.NamedTemporaryFile(suffix=".json", delete=False) as json_tmp:
                json_path = json_tmp.name
            try:
                results.to_json(json_path)
                with open(json_path, "r", encoding="utf-8") as json_file:
                    layout = json.load(json_file)
            finally:
                try:
                    os.remove(json_path)
                except OSError:
                    pass
            should_normalize = _layout_contains_absolute_coordinates(layout)
            normalized_layout = _normalize_layout_coordinates(layout, image_width, image_height, should_normalize)
            text = _extract_text_from_layout(normalized_layout)
            return OcrResult(
                text=text,
                layout=normalized_layout if isinstance(normalized_layout, dict) else {"layout": normalized_layout},
                coordinate_space="normalized",
                image_size={"width": int(image_width), "height": int(image_height)},
                provider=self.provider_id,
            )
        except Exception as e:
            # A failure (CUDA OOM, a model that will not load) is not "this
            # image has no text": answered as an empty 200 under this
            # provider, it replaced the OCR the backend had with nothing.
            # It goes up to the endpoint, which answers 500, so the backend
            # keeps what it has and retries (PA-170).
            log_info(f"Yomitoku OCR failed for {image_path}: {e}")
            raise

    def unload(self) -> None:
        with self.lock:
            was_loaded = self.loaded
            self.analyzer = None
            self.loaded = False
            self.load_error = None
        if was_loaded:
            release_torch_memory()

    def runtime_device(self) -> str:
        return self.device

    def status(self, ensure_loaded: bool = False) -> dict:
        if ensure_loaded and not self.loaded:
            try:
                self.load()
            except Exception as error:
                return {
                    "provider": self.provider_id,
                    "configured_device": self.requested_device,
                    "device": self.device,
                    "actual_device": None,
                    "loaded": False,
                    "supported_devices": ["cuda", "cpu"],
                    "status": "error",
                    "error": str(error),
                }

        actual_device = self.runtime_device() if self.loaded else None
        return {
            "provider": self.provider_id,
            "configured_device": self.requested_device,
            "device": actual_device if actual_device is not None else self.device,
            "actual_device": actual_device,
            "loaded": self.loaded,
            "supported_devices": ["cuda", "cpu"],
            "status": "ready" if self.loaded else "unloaded",
            "error": self.load_error,
        }


class RuntimeManager:
    """The OCR provider, for the device the calls ask for. The backend sends
    its setting (`ai_ocr_device`) with each call, so the admin screen's
    choice applies from the next OCR on any node; a call for another device
    than the loaded one rebuilds the provider."""

    def __init__(self):
        self.lock = threading.Lock()
        self.ocr_provider: Optional[YomitokuOcrProvider] = None

    def provider_for(self, device: Optional[str]) -> YomitokuOcrProvider:
        requested = (device or "auto").strip() or "auto"
        with self.lock:
            if self.ocr_provider is None or self.ocr_provider.requested_device != requested:
                if self.ocr_provider:
                    self.ocr_provider.unload()
                self.ocr_provider = YomitokuOcrProvider(requested)
            return self.ocr_provider

    def ocr(self, image_path: str, device: Optional[str] = None) -> OcrResult:
        return self.provider_for(device).analyze(image_path)

    def unload_idle(self, idle_timeout_seconds: float) -> None:
        if idle_timeout_seconds <= 0:
            return
        with self.lock:
            provider = self.ocr_provider
        if (
            provider is not None
            and provider.loaded
            and time.monotonic() - provider.last_used > idle_timeout_seconds
        ):
            log_info(f"Unloading idle Yomitoku OCR model (device {provider.device})")
            provider.unload()

    def ocr_status(self, ensure_loaded: bool = False, device: Optional[str] = None) -> dict:
        """The provider's state. Asked to load (a batch
        about to start), it loads for `device`; otherwise it reports the one
        the last call made, or that none is loaded yet."""
        if ensure_loaded:
            return self.provider_for(device).status(ensure_loaded=True)
        with self.lock:
            provider = self.ocr_provider
        if provider is None:
            return {
                "provider": "yomitoku",
                "configured_device": device or "auto",
                "device": "none",
                "actual_device": None,
                "loaded": False,
                "supported_devices": ["cuda", "cpu"],
                "status": "unloaded",
                "error": None,
            }
        return provider.status(ensure_loaded=False)

    # The family's part of the service (main.create_app).
    def status(self, ensure_loaded: bool = False, device: Optional[str] = None) -> dict:
        return {"ocr": self.ocr_status(ensure_loaded=ensure_loaded, device=device)}

    def load(self, device: Optional[str] = None) -> None:
        # Not through `status`, which answers a failed load as a state.
        self.provider_for(device).load()

    def unload(self) -> None:
        with self.lock:
            provider = self.ocr_provider
        if provider is not None:
            provider.unload()

    def loaded(self) -> bool:
        provider = self.ocr_provider
        return provider is not None and provider.loaded

    def loaded_once(self) -> bool:
        provider = self.ocr_provider
        return provider is not None and provider.last_used > 0


runtime = RuntimeManager()
