"""The face and clip services' image routes (multipart only), and the OCR's.

The runtimes are stubbed, so these tests never load torch or download
weights; everything else — the app of each family, the multipart parsing and
face_worker.detect_faces_bytes / clip_worker.embed_images_bytes — is the
real code.
"""

import io
import json
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

from fastapi.testclient import TestClient
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import clip_worker  # noqa: E402
import face_worker  # noqa: E402
import main  # noqa: E402
import ocr_worker  # noqa: E402

HEADERS = {"X-Internal-Token": "test-token"}


def png_bytes(color: str) -> bytes:
    buffer = io.BytesIO()
    Image.new("RGB", (8, 8), color).save(buffer, format="PNG")
    return buffer.getvalue()


def image_parts(images: list, options: dict | None = None) -> list:
    """What the Rust client sends: ``name="images"; filename="image-<n>"``
    parts and a filename-less ``options`` text part."""
    files = [("images", (f"image-{index}", data, "application/octet-stream")) for index, data in enumerate(images)]
    if options is not None:
        files.append(("options", (None, json.dumps(options))))
    return files


class StubFaceRuntime:
    def __init__(self):
        self.detect_calls: list = []

    def detect_faces(self, image, frame_ms=None):
        self.detect_calls.append(frame_ms)
        if frame_ms == 666:
            raise RuntimeError("detector exploded")
        return [{"frame_ms": frame_ms, "detector_face_id": f"stub:{frame_ms}"}]


class StubClipRuntime:
    def __init__(self, batch_raises: bool = False):
        self.encode_images_calls: list[int] = []
        self.encode_image_calls = 0
        self.batch_raises = batch_raises

    def encode_images(self, images):
        self.encode_images_calls.append(len(images))
        if self.batch_raises:
            raise RuntimeError("simulated batched forward failure")
        return "stub/clip", [[float(index)] for index in range(len(images))]

    def encode_image(self, image):
        self.encode_image_calls += 1
        return "stub/clip", [99.0]


class FaceApiTests(unittest.TestCase):
    def setUp(self):
        self.runtime = StubFaceRuntime()
        self.client = TestClient(main.create_app("face"))
        for item in (patch.object(main, "INTERNAL_API_TOKEN", "test-token"), patch.object(face_worker, "face_runtime", self.runtime)):
            item.start()
            self.addCleanup(item.stop)

    def faces(self, images, options=None):
        return self.client.post("/api/ai/faces", files=image_parts(images, options), headers=HEADERS)

    def test_faces_of_each_image_come_back_in_input_order(self):
        response = self.faces([png_bytes("red"), png_bytes("lime"), png_bytes("blue")], {"frame_ms": [0, 1500, None]})
        self.assertEqual(response.status_code, 200, response.text)
        results = response.json()["results"]
        self.assertEqual([item["faces"][0]["frame_ms"] for item in results], [0, 1500, None])
        self.assertEqual(self.runtime.detect_calls, [0, 1500, None])

    def test_a_bad_element_does_not_fail_its_neighbours(self):
        response = self.faces([png_bytes("red"), b"not an image", png_bytes("blue")], {"frame_ms": [1, 2, 666]})
        results = response.json()["results"]
        self.assertEqual(len(results[0]["faces"]), 1)
        self.assertIn("failed to read image", results[1]["error"])
        self.assertIn("detector exploded", results[2]["error"])

    def test_requests_without_images_or_the_token_are_refused(self):
        self.assertEqual(self.client.post("/api/ai/faces", files=[("options", (None, "{}"))], headers=HEADERS).status_code, 400)
        self.assertEqual(self.client.post("/api/ai/faces", files=image_parts([png_bytes("red")])).status_code, 403)

    def test_the_face_service_has_no_other_familys_routes(self):
        # AR-104: one family per process, by construction.
        for path in ("/api/ai/embed", "/api/ai/encode-text", "/api/ai/ocr"):
            self.assertEqual(self.client.post(path, headers=HEADERS).status_code, 404, path)


class EmbedApiTests(unittest.TestCase):
    def setUp(self):
        self.runtime = StubClipRuntime()
        self.client = TestClient(main.create_app("clip"))
        for item in (patch.object(main, "INTERNAL_API_TOKEN", "test-token"), patch.object(clip_worker, "clip_runtime", self.runtime)):
            item.start()
            self.addCleanup(item.stop)

    def embed(self, images, options=None):
        return self.client.post("/api/ai/embed", files=image_parts(images, options), headers=HEADERS)

    def test_a_batch_runs_one_forward_pass_and_answers_in_input_order(self):
        response = self.embed([png_bytes("red"), png_bytes("lime"), png_bytes("blue")])
        self.assertEqual(response.status_code, 200, response.text)
        results = response.json()["results"]
        self.assertEqual(self.runtime.encode_images_calls, [3])
        self.assertEqual([item["image_embedding"] for item in results], [[0.0], [1.0], [2.0]])
        self.assertTrue(all(item["perceptual_hash"].startswith("phash64:") for item in results))
        self.assertTrue(all(item["image_embedding_model"] == "stub/clip" for item in results))

    def test_the_perceptual_hash_is_left_out_when_not_asked(self):
        results = self.embed([png_bytes("red")], {"include_perceptual_hash": False}).json()["results"]
        self.assertIsNone(results[0]["perceptual_hash"])

    def test_a_bad_element_does_not_fail_its_neighbours(self):
        results = self.embed([png_bytes("red"), b"not an image", png_bytes("blue")]).json()["results"]
        self.assertIn("failed to read image", results[1]["error"])
        self.assertIsNone(results[0].get("error"))
        self.assertEqual(self.runtime.encode_images_calls, [2])

    def test_a_failed_batched_forward_falls_back_to_one_image_at_a_time(self):
        self.runtime.batch_raises = True
        results = self.embed([png_bytes("red"), png_bytes("blue")]).json()["results"]
        self.assertEqual(self.runtime.encode_image_calls, 2)
        self.assertEqual([item["image_embedding"] for item in results], [[99.0], [99.0]])

    def test_an_oversized_batch_is_chunked_instead_of_rejected(self):
        count = main.MAX_INFERENCE_BATCH + 3
        response = self.embed([png_bytes("red")] * count)
        self.assertEqual(len(response.json()["results"]), count)
        self.assertEqual(self.runtime.encode_images_calls, [main.MAX_INFERENCE_BATCH, 3])

    def test_base64_json_is_no_longer_taken(self):
        # AR-108: images arrive as multipart only.
        response = self.client.post("/api/ai/embed", json={"image_b64": "AAAA"}, headers=HEADERS)
        self.assertEqual(response.status_code, 400)
        self.assertEqual(self.runtime.encode_images_calls, [])

    def test_the_clip_service_has_no_faces_route(self):
        self.assertEqual(self.client.post("/api/ai/faces", headers=HEADERS).status_code, 404)


class OcrApiTests(unittest.TestCase):
    def setUp(self):
        self.client = TestClient(main.create_app("yomitoku"))
        self.seen: list[str] = []
        self.devices: list = []

        class StubOcrResult:
            text = "hello"
            layout = []
            coordinate_space = "image"
            image_size = [8, 8]
            provider = "stub"
            warnings = []

        def fake_ocr(path: str, device=None):
            self.seen.append(path)
            self.devices.append(device)
            with open(path, "rb") as handle:
                self.payload = handle.read()
            return StubOcrResult()

        for item in (
            patch.object(main, "INTERNAL_API_TOKEN", "test-token"),
            patch.object(ocr_worker.runtime, "ocr", fake_ocr),
            patch.object(ocr_worker.runtime, "ocr_provider", None),
        ):
            item.start()
            self.addCleanup(item.stop)

    def test_the_image_part_lands_in_the_temp_file_with_its_extension(self):
        image = png_bytes("red")
        response = self.client.post("/api/ai/ocr?device=cuda:1", files=[("image", ("scan.png", image, "image/png"))], headers=HEADERS)
        self.assertEqual(response.status_code, 200, response.text)
        self.assertEqual(response.json()["text"], "hello")
        # The device is the backend's setting, sent with the call.
        self.assertEqual(self.devices, ["cuda:1"])
        self.assertEqual(self.payload, image)
        self.assertTrue(self.seen[0].endswith(".png"))
        self.assertFalse(Path(self.seen[0]).exists(), "the temp file is removed")

    def test_requests_without_the_image_part_or_the_token_are_refused(self):
        response = self.client.post("/api/ai/ocr", files=[("other", (None, "x"))], headers=HEADERS)
        self.assertEqual(response.status_code, 400)
        self.assertIn("image part is required", response.json()["detail"])
        response = self.client.post("/api/ai/ocr", files=[("image", ("scan.png", png_bytes("red"), "image/png"))])
        self.assertEqual(response.status_code, 403)
        response = self.client.post("/api/ai/ocr", json={"image_b64": "AAAA"}, headers=HEADERS)
        self.assertEqual(response.status_code, 400, "base64 JSON is no longer taken")


if __name__ == "__main__":
    unittest.main()
