import json
import os
import sys
import tempfile
import unittest
import warnings
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import numpy
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))

import table_env  # noqa: E402

table_env.install()  # the worker's settings: the table's defaults

import ocr_worker  # noqa: E402
from ocr_worker import (  # noqa: E402
    _device_detector_preprocess,
    _normalize_detector_input_on_gpu,
    _run_recognizer_in_fp16,
)

try:
    import numpy as np
    import torch
    from yomitoku.text_detector import TextDetector
except ImportError:  # the CPU-only CI image may not carry the OCR stack
    np = torch = TextDetector = None


def _fake_detector(device):
    return SimpleNamespace(
        _cfg=SimpleNamespace(data=SimpleNamespace(shortest_size=1280, limit_size=1600)),
        device=device,
        preprocess=lambda img: ("numpy path", img),
    )


class DetectorPreprocessInstallTests(unittest.TestCase):
    def test_cpu_detector_keeps_yomitoku_preprocess(self):
        detector = _fake_detector(SimpleNamespace(type="cpu"))
        original = detector.preprocess
        _normalize_detector_input_on_gpu(SimpleNamespace(ocr=SimpleNamespace(detector=detector)))
        self.assertIs(detector.preprocess, original)

    def test_missing_attributes_leave_the_analyzer_usable(self):
        # A Yomitoku that renames .ocr / .detector must not stop OCR.
        with patch.object(ocr_worker, "log_info") as log:
            _normalize_detector_input_on_gpu(SimpleNamespace())
        log.assert_called_once()

    def test_failure_in_replacement_falls_back_to_numpy_path(self):
        detector = _fake_detector(SimpleNamespace(type="cuda"))

        def broken(img):
            raise RuntimeError("CUDA error: device-side assert")

        with patch.object(ocr_worker, "_device_detector_preprocess", return_value=broken), patch.object(
            ocr_worker, "log_info"
        ):
            _normalize_detector_input_on_gpu(SimpleNamespace(ocr=SimpleNamespace(detector=detector)))
            self.assertEqual(detector.preprocess("img"), ("numpy path", "img"))


@unittest.skipIf(TextDetector is None, "yomitoku/torch not installed")
class DetectorPreprocessEquivalenceTests(unittest.TestCase):
    """The replacement must hand DBNet the very same tensor, bit for bit, or
    the boxes (and so the OCR text) could move."""

    def _assert_bit_identical(self, height, width):
        rng = np.random.RandomState(height * 7 + width)
        img = rng.randint(0, 256, size=(height, width, 3), dtype=np.uint8)
        detector = _fake_detector(torch.device("cpu"))
        expected = TextDetector.preprocess(detector, img).contiguous()
        actual = _device_detector_preprocess(detector)(img)
        self.assertEqual(expected.shape, actual.shape)
        self.assertEqual(expected.dtype, actual.dtype)
        self.assertTrue(torch.equal(expected.view(torch.int32), actual.view(torch.int32)))

    def test_landscape_photo(self):
        self._assert_bit_identical(960, 1280)

    def test_portrait_page(self):
        self._assert_bit_identical(1491, 1054)

    def test_small_image_is_upscaled_the_same_way(self):
        self._assert_bit_identical(300, 500)


class _RecordingAutocast:
    """Stands in for torch.autocast so the test runs without a GPU."""

    active = False
    entered = []

    def __init__(self, device_type, dtype=None):
        self.device_type = device_type
        self.dtype = dtype

    def __enter__(self):
        _RecordingAutocast.active = True
        _RecordingAutocast.entered.append((self.device_type, self.dtype))
        return self

    def __exit__(self, *exc):
        _RecordingAutocast.active = False
        return False


def _fake_recognizer(device_type, forward):
    model = SimpleNamespace(forward=forward)
    return SimpleNamespace(ocr=SimpleNamespace(recognizer=SimpleNamespace(model=model, device=SimpleNamespace(type=device_type))))


@unittest.skipIf(torch is None, "torch not installed")
class RecognizerFp16Tests(unittest.TestCase):
    def setUp(self):
        _RecordingAutocast.active = False
        _RecordingAutocast.entered = []

    def test_cpu_recognizer_stays_fp32(self):
        forward = lambda *a, **k: None  # noqa: E731
        analyzer = _fake_recognizer("cpu", forward)
        _run_recognizer_in_fp16(analyzer)
        self.assertIs(analyzer.ocr.recognizer.model.forward, forward)

    def test_gpu_without_fast_fp16_stays_fp32(self):
        # Consumer Pascal: fp16 is 1/64 rate, autocast would be a slowdown.
        forward = lambda *a, **k: None  # noqa: E731
        analyzer = _fake_recognizer("cuda", forward)
        with patch.object(ocr_worker, "cuda_has_fast_fp16", return_value=False):
            _run_recognizer_in_fp16(analyzer)
        self.assertIs(analyzer.ocr.recognizer.model.forward, forward)

    def test_forward_runs_under_autocast_and_returns_float32(self):
        def forward(tokenizer, images):
            self.assertTrue(_RecordingAutocast.active)
            return torch.zeros(2, 3, dtype=torch.float16)

        analyzer = _fake_recognizer("cuda", forward)
        with patch.object(ocr_worker, "cuda_has_fast_fp16", return_value=True), patch.object(
            torch, "autocast", _RecordingAutocast
        ):
            _run_recognizer_in_fp16(analyzer)
            logits = analyzer.ocr.recognizer.model.forward("tok", "imgs")
        self.assertEqual(logits.dtype, torch.float32)
        self.assertEqual(_RecordingAutocast.entered, [("cuda", torch.float16)])

    def test_fp16_failure_falls_back_to_fp32_for_good(self):
        calls = []

        def forward(tokenizer, images):
            calls.append(_RecordingAutocast.active)
            if _RecordingAutocast.active:
                raise RuntimeError("\"LayerNormKernelImpl\" not implemented for 'Half'")
            return torch.ones(1, dtype=torch.float32)

        analyzer = _fake_recognizer("cuda", forward)
        with patch.object(ocr_worker, "cuda_has_fast_fp16", return_value=True), patch.object(
            torch, "autocast", _RecordingAutocast
        ), patch.object(ocr_worker, "log_info"):
            _run_recognizer_in_fp16(analyzer)
            wrapped = analyzer.ocr.recognizer.model.forward
            self.assertEqual(wrapped("tok", "imgs").item(), 1.0)
            self.assertEqual(wrapped("tok", "imgs").item(), 1.0)
        # fp16 tried once, then fp32 for that call and the next one.
        self.assertEqual(calls, [True, False, False])

    def test_missing_attributes_leave_the_analyzer_usable(self):
        with patch.object(ocr_worker, "log_info") as log:
            _run_recognizer_in_fp16(SimpleNamespace(ocr=SimpleNamespace()))
        log.assert_called_once()



class _FakeOcrResults:
    def to_json(self, path):
        with open(path, "w", encoding="utf-8") as out:
            json.dump({"paragraphs": [{"contents": "hello", "box": [0, 0, 4, 4]}]}, out)


class OcrUnloadRaceTests(unittest.TestCase):
    """The idle reaper unloads without the service's inference lock: an
    unload between the load and the analyzer's use reloads once, it does not
    call None (issue-audit-fixes-2026-11-24.md). cv2 is a stand-in, so these
    run where OpenCV is not installed."""

    def setUp(self):
        self.loads = 0
        self.analyzed = 0
        self.unload_on_read = 1
        test = self

        def load_on_device(provider, device):
            test.loads += 1

            def analyzer(_img):
                test.analyzed += 1
                return _FakeOcrResults(), None, None

            provider.analyzer = analyzer
            provider.device = device

        for item in (
            patch.object(ocr_worker.YomitokuOcrProvider, "_load_on_device", load_on_device),
            patch.object(ocr_worker, "release_torch_memory", lambda: None),
            patch.object(ocr_worker, "log_info"),
        ):
            item.start()
            self.addCleanup(item.stop)
        self.provider = ocr_worker.YomitokuOcrProvider("cpu")
        provider = self.provider

        def imread(_path):
            # The reaper's unload, between the load and the lock.
            if self.unload_on_read:
                self.unload_on_read -= 1
                provider.unload()
            return numpy.zeros((8, 8, 3), dtype=numpy.uint8)

        patcher = patch.dict(sys.modules, {"cv2": SimpleNamespace(imread=imread)})
        patcher.start()
        self.addCleanup(patcher.stop)
        tmp = tempfile.NamedTemporaryFile(suffix=".png", delete=False)
        tmp.close()
        self.addCleanup(os.remove, tmp.name)
        self.image_path = tmp.name
        Image.new("RGB", (8, 8), "white").save(self.image_path)

    def test_an_unload_between_the_load_and_the_lock_reloads_once(self):
        result = self.provider.analyze(self.image_path)
        self.assertEqual(result.text, "hello")
        self.assertEqual((self.loads, self.analyzed), (2, 1))

    def test_a_model_unloaded_again_is_an_error_not_empty_text(self):
        original_load = self.provider.load

        def load_then_unload():
            original_load()
            if self.loads >= 2:
                self.provider.unload()

        self.provider.load = load_then_unload
        with self.assertRaises(RuntimeError):
            self.provider.analyze(self.image_path)
        self.assertEqual(self.analyzed, 0)


class OcrPixelLimitTests(unittest.TestCase):
    """A scan past MAX_OCR_PIXELS is a warning, judged from its header before
    the model loads or cv2 decodes it (issue-audit-fixes-2026-11-24.md)."""

    def analyze(self, width, height):
        with tempfile.NamedTemporaryFile(suffix=".png") as image:
            # 1 bit and flat: a few KB on disk.
            Image.new("1", (width, height)).save(image.name, format="PNG")
            provider = ocr_worker.YomitokuOcrProvider("cpu")
            fake_cv2 = SimpleNamespace(imread=lambda _path: self.fail("cv2 must not decode it"))
            with patch.object(provider, "_load", lambda: self.fail("the model must not load for it")), patch.dict(
                sys.modules, {"cv2": fake_cv2}
            ), warnings.catch_warnings():
                warnings.simplefilter("ignore", Image.DecompressionBombWarning)
                return provider.analyze(image.name)

    def test_a_scan_just_past_the_limit_is_a_warning(self):
        result = self.analyze(11000, 10000)
        self.assertEqual(result.text, "")
        self.assertEqual(result.warnings, ["image too large (11000x10000 pixels; the limit is 100000000)"])

    def test_a_scan_past_pillows_own_limit_is_a_warning_too(self):
        result = self.analyze(20000, 20000)
        self.assertEqual(result.warnings, ["image too large (the limit is 100000000 pixels)"])

    def test_a_scan_cv2_refuses_is_a_warning_not_an_error(self):
        class Cv2Error(Exception):
            pass

        def imread(_path):
            raise Cv2Error("pixels <= CV_IO_MAX_IMAGE_PIXELS")

        provider = ocr_worker.YomitokuOcrProvider("cpu")
        provider.loaded = True
        with tempfile.NamedTemporaryFile(suffix=".pgx") as image, patch.dict(
            sys.modules, {"cv2": SimpleNamespace(imread=imread, error=Cv2Error)}
        ), patch.object(ocr_worker, "log_info"):
            image.write(b"a format Pillow cannot size")
            image.flush()
            result = provider.analyze(image.name)
        self.assertEqual(result.warnings, ["cv2 failed to load image"])

    def test_opencv_is_given_the_same_limit(self):
        self.assertEqual(os.environ.get("OPENCV_IO_MAX_IMAGE_PIXELS"), str(ocr_worker.MAX_OCR_PIXELS))


if __name__ == "__main__":
    unittest.main()


class OcrFailureTests(unittest.TestCase):
    """PA-170: a failed OCR is an error, not an image without text."""

    def _provider(self):
        provider = ocr_worker.YomitokuOcrProvider.__new__(ocr_worker.YomitokuOcrProvider)
        provider.provider_id = "yomitoku"
        provider.lock = __import__("threading").Lock()
        provider.loaded = True
        provider.last_used = 0.0
        return provider

    def test_an_analyzer_failure_is_raised_not_returned_as_empty_text(self):
        try:
            import cv2  # noqa: F401
        except ImportError:
            self.skipTest("cv2 is not installed")
        import tempfile

        provider = self._provider()

        def broken(_img):
            raise RuntimeError("CUDA out of memory")

        provider.analyzer = broken
        with tempfile.NamedTemporaryFile(suffix=".png") as image:
            __import__("PIL.Image", fromlist=["Image"]).new("RGB", (8, 8), "white").save(image.name)
            with patch.object(ocr_worker, "log_info"):
                with self.assertRaises(RuntimeError):
                    provider.analyze(image.name)

    def test_an_image_that_cannot_be_decoded_is_still_a_warning(self):
        try:
            import cv2  # noqa: F401
        except ImportError:
            self.skipTest("cv2 is not installed")
        import tempfile

        provider = self._provider()
        provider.analyzer = lambda _img: self.fail("the analyzer must not run")
        with tempfile.NamedTemporaryFile(suffix=".png") as image:
            image.write(b"not an image")
            image.flush()
            result = provider.analyze(image.name)
        self.assertEqual(result.text, "")
        self.assertIn("cv2 failed to load image", result.warnings)
