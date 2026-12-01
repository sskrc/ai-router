"""The background remover's side of the ``background-removal`` protocol
(docs/backends/birefnet.md): the models, one picture per request answered
with its PNG, the refusals in the protocol's shape, and the engine process
that an unload, a failure or a change of model ends. The service's half runs
a stand-in engine in a real engine process (fake_birefnet_engine.py); the
engine's half (birefnet_engine.cut) runs on a stand-in session, so no test
loads a model or needs onnxruntime."""

import io
import json
import shutil
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np
from fastapi.testclient import TestClient
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))

import table_env  # noqa: E402

table_env.install()  # the worker's settings: the table's defaults

import birefnet_engine  # noqa: E402
import birefnet_worker  # noqa: E402
import fake_birefnet_engine  # noqa: E402
import main  # noqa: E402


def png(size=(4, 4), mode="RGB") -> bytes:
    out = io.BytesIO()
    Image.new(mode, size, "red" if mode != "L" else 128).save(out, format="PNG")
    return out.getvalue()


class BirefnetApiTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: shutil.rmtree(self.root, ignore_errors=True))
        (self.root / "models").mkdir()
        for model in birefnet_worker.MODELS[:2]:
            (self.root / "models" / model["file"]).write_bytes(b"weights")
        self.runtime = birefnet_worker.BirefnetRuntime()
        self.addCleanup(self.runtime._stop_engine)
        self.client = TestClient(main.create_app("birefnet"))
        for item in [
            patch.object(birefnet_worker, "birefnet_runtime", self.runtime),
            patch.object(birefnet_worker, "MODEL_DIR", self.root / "models"),
            patch.object(birefnet_worker, "WORK_DIR", self.root / "work"),
            patch.object(birefnet_worker, "ENGINE_SCRIPT", Path(fake_birefnet_engine.__file__)),
        ]:
            item.start()
            self.addCleanup(item.stop)

    def remove(self, picture: bytes, **options):
        return self.client.post(
            "/api/ai/remove-background",
            files={"image": ("photo.png", picture, "image/png")},
            data={"options": json.dumps(options)},
        )

    def made(self, response) -> list[str]:
        self.assertEqual((response.status_code, response.headers["content-type"]), (200, "image/png"), response.text)
        return Image.open(io.BytesIO(response.content)).text["made"].split()

    def test_the_models_are_those_whose_file_the_setup_put_in_place(self):
        answer = self.client.get("/api/ai/background-removal").json()
        self.assertEqual([model["id"] for model in answer["models"]], ["general", "matting"])
        self.assertEqual(set(answer["models"][0]), {"id", "label", "description"})
        self.assertEqual(answer["max_pixels"], birefnet_worker.MAX_PIXELS)
        self.assertEqual(self.remove(png(), model="lite").json()["error"]["code"], "unsupported")
        self.assertEqual(self.client.get("/api/ai/about").json()["license"], "MIT")

    def test_a_picture_comes_back_as_a_png_by_the_first_model_unless_another_is_named(self):
        mode, model, _ = self.made(self.remove(png()))
        self.assertEqual((mode, model), ("rgba", "BiRefNet-general-epoch_244.onnx"))
        mode, model, _ = self.made(self.remove(png(), model="matting", output="mask"))
        self.assertEqual((mode, model), ("mask", "BiRefNet-matting-epoch_100.onnx"))
        self.assertEqual(list((self.root / "work").iterdir()), [], "the picture is not kept")

    def test_the_engine_stays_for_the_same_model_and_is_replaced_for_another(self):
        first = self.made(self.remove(png()))[2]
        self.assertEqual(self.made(self.remove(png()))[2], first, "the same engine process")
        self.assertNotEqual(self.made(self.remove(png(), model="matting"))[2], first, "a fresh engine for another model")

    def test_each_new_engine_is_measured_however_it_was_started(self):
        # The middleware measures only a request that finds the model out of memory; a change of
        # model starts a new process while one is held, and that one is measured too.
        class Meter:
            def __init__(self):
                self.learned = []

            def snapshot(self):
                return {"before": 1}

            def learn(self, before, loading):
                self.learned.append((before, loading))

        meter = Meter()
        with patch.object(birefnet_worker, "vram_meter", meter):
            self.made(self.remove(png()))
            self.made(self.remove(png()))
            self.made(self.remove(png(), model="matting"))
        self.assertEqual(meter.learned, [({"before": 1}, True), ({"before": 1}, True)], "the first engine and the matting one, not the warm call")

    def test_refusals_are_the_protocols(self):
        for options, code in [({"output": "jpeg"}, "invalid_request"), ({"colour": "red"}, "invalid_request"), ({"model": "nope"}, "unsupported")]:
            response = self.remove(png(), **options)
            self.assertEqual((response.status_code, response.json()["error"]["code"]), (422 if code == "unsupported" else 400, code))
        self.assertEqual(self.client.post("/api/ai/remove-background", data={"options": "{}"}).json()["error"]["code"], "invalid_request")
        self.assertEqual(self.remove(b"").status_code, 415)
        self.assertEqual(self.remove(b"HUGE").status_code, 413)
        self.assertEqual(self.remove(b"NOTPIC").status_code, 415)
        self.assertTrue(self.runtime.loaded(), "a picture refused leaves the engine as it was")
        with patch.object(birefnet_worker, "INPUT_MAX_BYTES", 8):
            self.assertEqual(self.remove(b"0123456789").status_code, 413)

    def test_a_failure_or_a_dead_engine_is_a_failed_and_the_next_picture_gets_a_new_engine(self):
        for body in (b"FAIL", b"DIE"):
            response = self.remove(body)
            self.assertEqual((response.status_code, response.json()["error"]["code"]), (500, "failed"), body)
            self.assertFalse(self.runtime.loaded())
            self.assertEqual(self.made(self.remove(png()))[0], "rgba")

    def test_load_starts_the_engine_and_unload_ends_it(self):
        self.assertFalse(self.client.get("/api/ai/status").json()["loaded"], "a status loads nothing")
        self.assertEqual(self.client.post("/api/ai/load").status_code, 200)
        status = self.client.get("/api/ai/status").json()
        self.assertEqual((status["loaded"], status["background_removal"]["models"]), (True, ["general", "matting"]))
        self.assertEqual(self.client.post("/api/ai/unload").status_code, 200)
        self.assertFalse(self.runtime.loaded())
        self.assertTrue(self.runtime.loaded_once())


class Session:
    """A stand-in onnxruntime session of an 8 x 8 model: the left half is the
    foreground."""

    class Feed:
        name = "input_image"
        shape = [1, 3, 8, 8]

    def __init__(self):
        self.fed = None

    def get_inputs(self):
        return [self.Feed()]

    def run(self, _outputs, feeds, _run=None):
        self.fed = feeds["input_image"]
        logits = np.full((1, 1, 8, 8), -20.0, dtype=np.float32)
        logits[..., :4] = 20.0
        return [logits]


class BirefnetEngineTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: shutil.rmtree(self.root, ignore_errors=True))

    def cut(self, picture: Image.Image, mode: str = "rgba", max_pixels: int = 10_000, **save) -> Image.Image:
        source = self.root / "input"
        picture.save(source, format=save.pop("format", "PNG"), **save)
        output = self.root / "made.png"
        birefnet_engine.cut(Session(), {"input": str(source), "output": str(output), "mode": mode, "max_pixels": max_pixels})
        return Image.open(output)

    def test_the_foreground_keeps_its_colour_and_the_background_goes(self):
        made = self.cut(Image.new("RGB", (40, 20), (10, 200, 30)))
        self.assertEqual((made.mode, made.size), ("RGBA", (40, 20)))
        self.assertEqual(made.getpixel((2, 10)), (10, 200, 30, 255))
        self.assertEqual(made.getpixel((37, 10))[3], 0)

    def test_the_model_is_fed_its_side_normalised(self):
        session = Session()
        source = self.root / "input"
        Image.new("RGB", (40, 20), (255, 255, 255)).save(source, format="PNG")
        birefnet_engine.cut(session, {"input": str(source), "output": str(self.root / "m.png"), "mode": "mask", "max_pixels": 10_000})
        self.assertEqual(session.fed.shape, (1, 3, 8, 8))
        self.assertAlmostEqual(float(session.fed[0, 0, 0, 0]), (1 - 0.485) / 0.229, places=4)

    def test_a_mask_is_the_transparency_alone(self):
        made = self.cut(Image.new("RGB", (40, 20)), mode="mask")
        self.assertEqual((made.mode, made.getpixel((2, 10)), made.getpixel((37, 10))), ("L", 255, 0))

    def test_what_was_transparent_stays_so(self):
        picture = Image.new("RGBA", (40, 20), (50, 60, 70, 255))
        picture.paste((50, 60, 70, 0), (0, 0, 40, 10))
        made = self.cut(picture)
        self.assertEqual((made.getpixel((2, 5))[3], made.getpixel((2, 15))[3]), (0, 255))

    def test_the_picture_is_turned_as_its_exif_says(self):
        picture = Image.new("RGB", (40, 20), (0, 0, 255))
        exif = Image.Exif()
        exif[0x0112] = 6  # rotate 90 degrees to be shown
        made = self.cut(picture, format="JPEG", exif=exif.tobytes())
        self.assertEqual(made.size, (20, 40))

    def test_too_many_pixels_or_no_picture_is_refused(self):
        with self.assertRaises(birefnet_engine.Refused) as refused:
            self.cut(Image.new("RGB", (200, 100)), max_pixels=10_000)
        self.assertEqual(refused.exception.code, "too_large")
        (self.root / "input").write_bytes(b"%PDF-1.4 not a picture")
        with self.assertRaises(birefnet_engine.Refused) as refused:
            birefnet_engine.cut(Session(), {"input": str(self.root / "input"), "output": str(self.root / "m.png"), "mode": "rgba", "max_pixels": 10_000})
        self.assertEqual(refused.exception.code, "unsupported_media")


if __name__ == "__main__":
    unittest.main()
