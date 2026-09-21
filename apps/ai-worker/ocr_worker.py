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
    bool_config,
    log_info,
    provider_signature,
    release_torch_memory,
    resolve_yomitoku_device,
    str_config,
)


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


class YomitokuOcrProvider:
    provider_id = "yomitoku"

    def __init__(self, device_policy: str):
        self.requested_device = device_policy
        self.device = resolve_yomitoku_device(device_policy)
        self.lock = threading.Lock()
        self.loaded = False
        self.DocumentAnalyzer = None
        self.analyzer = None
        self.load_error: Optional[str] = None
        self.last_used = 0.0

    def _load_on_device(self, device: str) -> None:
        from yomitoku import DocumentAnalyzer

        self.DocumentAnalyzer = DocumentAnalyzer
        # Yomitoku 0.4.x requires an explicit config mapping even when
        # all default detector settings are desired.
        self.analyzer = DocumentAnalyzer(configs={}, visualize=False, device=device)
        _disable_recognizer_dataloader_workers(self.analyzer)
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

    def analyze(self, image_path: str) -> OcrResult:
        try:
            self._load()
            self.last_used = time.monotonic()
            import cv2

            img_cv2 = cv2.imread(image_path)
            if img_cv2 is None:
                return OcrResult(provider=self.provider_id, warnings=["cv2 failed to load image"])
            image_height, image_width = img_cv2.shape[:2]
            with self.lock:
                results, _, _ = self.analyzer(img_cv2)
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
            return OcrResult(provider=self.provider_id, warnings=[str(e)])

    def unload(self) -> None:
        with self.lock:
            was_loaded = self.loaded
            self.analyzer = None
            self.DocumentAnalyzer = None
            self.loaded = False
            self.load_error = None
        if was_loaded:
            release_torch_memory()

    def runtime_device(self) -> str:
        return self.device

    def status(self, ensure_loaded: bool = False) -> dict:
        if ensure_loaded and not self.loaded:
            try:
                self._load()
                self.last_used = time.monotonic()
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
    def __init__(self):
        self.lock = threading.Lock()
        self.ocr_signature = ""
        self.ocr_provider: Optional[YomitokuOcrProvider] = None

    def _build_ocr_provider(self) -> Optional[YomitokuOcrProvider]:
        if not bool_config("yomitoku_ocr_enabled", True):
            return None
        return YomitokuOcrProvider(str_config("AI_OCR_DEVICE", "auto"))

    def refresh(self) -> None:
        ocr_sig = provider_signature(["yomitoku_ocr_enabled", "AI_OCR_DEVICE"])
        with self.lock:
            if ocr_sig != self.ocr_signature:
                if self.ocr_provider:
                    self.ocr_provider.unload()
                self.ocr_provider = self._build_ocr_provider()
                self.ocr_signature = ocr_sig
            elif not bool_config("yomitoku_ocr_enabled", True):
                if self.ocr_provider:
                    self.ocr_provider.unload()
                self.ocr_provider = None

    def ocr(self, image_path: str) -> OcrResult:
        self.refresh()
        if not self.ocr_provider:
            return OcrResult(provider="disabled")
        return self.ocr_provider.analyze(image_path)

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

    def ocr_status(self, ensure_loaded: bool = False) -> dict:
        self.refresh()
        if not self.ocr_provider:
            return {
                "provider": "disabled",
                "configured_device": str_config("AI_OCR_DEVICE", "auto"),
                "device": "none",
                "actual_device": None,
                "loaded": False,
                "supported_devices": ["cuda", "cpu"],
                "status": "disabled",
                "error": None,
            }
        return self.ocr_provider.status(ensure_loaded=ensure_loaded)

    def status(self) -> dict:
        return {
            "ocr": self.ocr_status(),
        }


runtime = RuntimeManager()
