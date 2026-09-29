"""/api/ai/photo/analyze: the batch form and the single-image form.

The runtime (CLIP / insightface) is stubbed, so these tests never load torch
or download weights; everything else — the request models, the endpoint body
and face_worker.analyze_face_images_bytes — is the real code.
"""

import base64
import io
import json
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

from fastapi.testclient import TestClient
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import face_worker  # noqa: E402
import main  # noqa: E402

HEADERS = {"X-Internal-Token": "test-token"}


def png_bytes(color: str) -> bytes:
    buffer = io.BytesIO()
    Image.new("RGB", (8, 8), color).save(buffer, format="PNG")
    return buffer.getvalue()


def png_b64(color: str) -> str:
    return base64.b64encode(png_bytes(color)).decode()


class StubVisionRuntime:
    """Records how the models were called without running any of them."""

    def __init__(self, batch_raises: bool = False):
        self.encode_images_calls: list[int] = []
        self.encode_image_calls = 0
        self.detect_calls: list = []
        self.batch_raises = batch_raises

    def encode_images(self, images):
        self.encode_images_calls.append(len(images))
        if self.batch_raises:
            raise RuntimeError("simulated batched forward failure")
        return "stub/clip", [[float(index)] for index in range(len(images))]

    def encode_image(self, image):
        self.encode_image_calls += 1
        return "stub/clip", [99.0]

    def detect_faces(self, image, frame_ms=None):
        self.detect_calls.append(frame_ms)
        return [{"frame_ms": frame_ms, "detector_face_id": f"stub:{frame_ms}"}]


class PhotoAnalyzeApiTests(unittest.TestCase):
    def setUp(self):
        self.runtime = StubVisionRuntime()
        self.client = TestClient(main.app)
        patches = [
            patch.object(main, "INTERNAL_API_TOKEN", "test-token"),
            patch.object(main, "refresh_worker_runtime", return_value=None),
            patch.object(main, "face_runtime", self.runtime),
            patch.object(face_worker, "face_runtime", self.runtime),
        ]
        for item in patches:
            item.start()
            self.addCleanup(item.stop)

    def analyze(self, body: dict):
        return self.client.post("/api/ai/photo/analyze", json=body, headers=HEADERS)

    def test_single_image_body_keeps_its_flat_response(self):
        """Older backends and the startup benchmark still send one image."""
        response = self.analyze({"image_b64": png_b64("red")})
        self.assertEqual(response.status_code, 200)
        payload = response.json()
        self.assertEqual(
            set(payload),
            {"image_embedding_model", "image_embedding", "perceptual_hash", "faces", "faces_skipped"},
        )
        self.assertIsNone(payload["faces_skipped"])
        self.assertEqual(self.runtime.encode_image_calls, 1)
        self.assertTrue(str(payload["perceptual_hash"]).startswith("phash64:"))
        self.assertEqual(len(payload["faces"]), 1)

    def test_switched_off_face_detection_says_so_instead_of_finding_nobody(self):
        """PA-24: an empty `faces` read as "nobody here" and wiped the faces on
        record, manual work included. Switched off, it says why instead."""
        real_bool_config = face_worker.bool_config

        def config(name, default):
            if name == "photo_face_detection_enabled":
                return False
            return real_bool_config(name, default)

        with patch.object(face_worker, "bool_config", config):
            single = self.analyze({"image_b64": png_b64("red")}).json()
            batch = self.analyze({"images": [{"image_b64": png_b64("red")}, {"image_b64": png_b64("blue")}]}).json()
        self.assertEqual(single["faces_skipped"], face_worker.FACES_DISABLED)
        self.assertEqual(single["faces"], [])
        self.assertEqual([item["faces_skipped"] for item in batch["results"]], [face_worker.FACES_DISABLED] * 2)
        self.assertEqual(self.runtime.detect_calls, [])

    def test_batch_runs_one_clip_pass_and_answers_in_input_order(self):
        response = self.analyze(
            {
                "images": [
                    {"image_b64": png_b64("red"), "frame_ms": 0},
                    {"image_b64": png_b64("lime"), "frame_ms": 1500},
                    {"image_b64": png_b64("blue")},
                ]
            }
        )
        self.assertEqual(response.status_code, 200)
        results = response.json()["results"]
        self.assertEqual(len(results), 3)
        # The whole point: one forward pass for the whole batch.
        self.assertEqual(self.runtime.encode_images_calls, [3])
        self.assertEqual([item["image_embedding"] for item in results], [[0.0], [1.0], [2.0]])
        # insightface has no batch API, but it still costs only one round trip.
        self.assertEqual(self.runtime.detect_calls, [0, 1500, None])
        self.assertTrue(all(item.get("error") is None for item in results))

    def test_a_bad_element_does_not_fail_its_neighbours(self):
        response = self.analyze(
            {
                "images": [
                    {"image_b64": png_b64("red")},
                    {"image_b64": "!!! not base64 !!!"},
                    {"image_b64": base64.b64encode(b"not an image").decode()},
                    {"image_b64": png_b64("blue")},
                ]
            }
        )
        self.assertEqual(response.status_code, 200)
        results = response.json()["results"]
        self.assertIn("Invalid image_b64", results[1]["error"])
        self.assertIn("failed to read image", results[2]["error"])
        self.assertIsNone(results[0].get("error"))
        self.assertIsNone(results[3].get("error"))
        self.assertEqual(self.runtime.encode_images_calls, [2])

    def test_a_failed_batched_forward_falls_back_to_one_image_at_a_time(self):
        self.runtime.batch_raises = True
        response = self.analyze(
            {"images": [{"image_b64": png_b64("red")}, {"image_b64": png_b64("blue")}]}
        )
        self.assertEqual(response.status_code, 200)
        self.assertEqual(self.runtime.encode_images_calls, [2])
        self.assertEqual(self.runtime.encode_image_calls, 2)
        results = response.json()["results"]
        self.assertEqual([item["image_embedding"] for item in results], [[99.0], [99.0]])

    def test_an_oversized_batch_is_chunked_instead_of_rejected(self):
        count = main.MAX_INFERENCE_BATCH + 3
        response = self.analyze({"images": [{"image_b64": png_b64("red")}] * count})
        self.assertEqual(response.status_code, 200)
        self.assertEqual(len(response.json()["results"]), count)
        self.assertEqual(
            self.runtime.encode_images_calls, [main.MAX_INFERENCE_BATCH, 3]
        )

    def test_request_validation(self):
        for body, expected in (
            ({}, "image_b64 is required"),
            ({"images": []}, "images must not be empty"),
            (
                {"image_b64": png_b64("red"), "images": [{"image_b64": png_b64("red")}]},
                "not both",
            ),
            (
                {
                    "images": [{"image_b64": png_b64("red")}],
                    "include_embedding": False,
                    "include_faces": False,
                    "include_perceptual_hash": False,
                },
                "At least one analysis output",
            ),
        ):
            response = self.analyze(body)
            self.assertEqual(response.status_code, 400, response.text)
            self.assertIn(expected, response.json()["detail"])

    def test_dedicated_processes_still_refuse_the_other_family(self):
        with patch.object(main, "mode_allows", lambda *modes: "clip" in modes):
            response = self.analyze(
                {
                    "images": [{"image_b64": png_b64("red")}],
                    "include_embedding": True,
                    "include_faces": True,
                }
            )
            self.assertEqual(response.status_code, 200)
            self.assertEqual(self.runtime.detect_calls, [])
            self.assertIsNotNone(response.json()["results"][0]["image_embedding"])

        self.runtime.encode_images_calls.clear()
        with patch.object(main, "mode_allows", lambda *modes: "face" in modes):
            response = self.analyze(
                {
                    "images": [{"image_b64": png_b64("red")}],
                    "include_embedding": True,
                    "include_faces": True,
                }
            )
            self.assertEqual(response.status_code, 200)
            self.assertEqual(self.runtime.encode_images_calls, [])
            self.assertNotEqual(response.json()["results"][0]["faces"], [])

        with patch.object(main, "mode_allows", lambda *modes: False):
            self.assertEqual(
                self.analyze({"images": [{"image_b64": png_b64("red")}]}).status_code, 404
            )

    def test_token_is_still_required(self):
        response = self.client.post(
            "/api/ai/photo/analyze", json={"images": [{"image_b64": png_b64("red")}]}
        )
        self.assertEqual(response.status_code, 403)


class PhotoAnalyzeMultipartTests(PhotoAnalyzeApiTests):
    """The same endpoint reached as multipart/form-data (remaining.md W-20).

    Inherits the JSON suite so both shapes are held to one set of
    expectations; the JSON-only cases below are skipped rather than
    translated, since they test the base64 decoding that multipart removes.

    These build the request with httpx, so they pin the *contract* but not
    the Rust client's encoder. That half was checked once by dumping the real
    bytes ``reqwest`` puts on the wire and replaying them here: the parts come
    out as ``name="images"; filename="image-<n>"`` plus a filename-less
    ``name="options"`` text part, which is what the shapes below reproduce.
    """

    def analyze(self, body: dict):
        files = []
        frame_ms = []
        if body.get("images") is not None:
            for item in body["images"]:
                files.append(("images", ("image.png", base64.b64decode(item["image_b64"]), "image/png")))
                frame_ms.append(item.get("frame_ms"))
            batch = True
        elif body.get("image_b64") is not None:
            files.append(("images", ("image.png", base64.b64decode(body["image_b64"]), "image/png")))
            frame_ms.append(body.get("frame_ms"))
            batch = False
        else:
            # No image at all: multipart reports the missing part rather than
            # "image_b64 is required".
            return self.client.post(
                "/api/ai/photo/analyze", files=[("options", (None, "{}"))], headers=HEADERS
            )
        options = {
            "batch": batch,
            "frame_ms": frame_ms,
            "include_embedding": body.get("include_embedding", True),
            "include_faces": body.get("include_faces", True),
            "include_perceptual_hash": body.get("include_perceptual_hash", True),
        }
        files.append(("options", (None, json.dumps(options))))
        return self.client.post("/api/ai/photo/analyze", files=files, headers=HEADERS)

    def test_a_bad_element_does_not_fail_its_neighbours(self):
        self.skipTest("base64 decode errors cannot occur on the multipart path")

    def test_request_validation(self):
        # Only the cases that still mean something without base64.
        self.assertEqual(self.analyze({}).status_code, 400)
        self.assertIn("images part is required", self.analyze({}).json()["detail"])
        response = self.analyze(
            {
                "images": [{"image_b64": png_b64("red")}],
                "include_embedding": False,
                "include_faces": False,
                "include_perceptual_hash": False,
            }
        )
        self.assertEqual(response.status_code, 400, response.text)
        self.assertIn("At least one analysis output", response.json()["detail"])

    def test_token_is_still_required(self):
        response = self.client.post(
            "/api/ai/photo/analyze",
            files=[("images", ("image.png", png_bytes("red"), "image/png"))],
        )
        self.assertEqual(response.status_code, 403)

    def test_a_worker_without_the_multipart_parser_answers_415(self):
        """The Rust clients read 415 as "JSON-only worker" and retry, so an AI
        node that has not been re-provisioned keeps working."""
        with patch.object(
            main.Request, "form", side_effect=ImportError("python-multipart is not installed")
        ):
            response = self.analyze({"images": [{"image_b64": png_b64("red")}]})
        self.assertEqual(response.status_code, 415)
        self.assertEqual(response.json()["detail"], main.MULTIPART_UNSUPPORTED_DETAIL)


class OcrUploadTests(unittest.TestCase):
    """/api/ai/ocr accepts the image as a multipart part or as base64 JSON."""

    def setUp(self):
        self.client = TestClient(main.app)
        self.seen: list[str] = []

        class StubOcrResult:
            text = "hello"
            layout = []
            coordinate_space = "image"
            image_size = [8, 8]
            provider = "stub"
            warnings = []

        def fake_ocr(path: str):
            self.seen.append(path)
            with open(path, "rb") as handle:
                self.payload = handle.read()
            return StubOcrResult()

        patches = [
            patch.object(main, "INTERNAL_API_TOKEN", "test-token"),
            patch.object(main, "refresh_worker_runtime", return_value=None),
            patch.object(main.runtime, "ocr", fake_ocr),
            patch.object(main.runtime, "ocr_provider", None),
        ]
        for item in patches:
            item.start()
            self.addCleanup(item.stop)

    def test_multipart_part_lands_in_the_temp_file_with_its_extension(self):
        image = png_bytes("red")
        response = self.client.post(
            "/api/ai/ocr",
            files=[("image", ("scan.png", image, "image/png"))],
            headers=HEADERS,
        )
        self.assertEqual(response.status_code, 200, response.text)
        self.assertEqual(response.json()["text"], "hello")
        self.assertEqual(self.payload, image)
        self.assertTrue(self.seen[0].endswith(".png"))
        # The temp file is removed whichever shape was used.
        self.assertFalse(Path(self.seen[0]).exists())

    def test_json_base64_still_works(self):
        image = png_bytes("blue")
        response = self.client.post(
            "/api/ai/ocr",
            json={"image_b64": base64.b64encode(image).decode(), "filename": "scan.jpg"},
            headers=HEADERS,
        )
        self.assertEqual(response.status_code, 200, response.text)
        self.assertEqual(self.payload, image)
        self.assertTrue(self.seen[0].endswith(".jpg"))

    def test_multipart_without_an_image_part_is_a_400(self):
        response = self.client.post(
            "/api/ai/ocr", files=[("other", (None, "x"))], headers=HEADERS
        )
        self.assertEqual(response.status_code, 400)
        self.assertIn("image part is required", response.json()["detail"])

    def test_token_is_still_required(self):
        response = self.client.post(
            "/api/ai/ocr", files=[("image", ("scan.png", png_bytes("red"), "image/png"))]
        )
        self.assertEqual(response.status_code, 403)


if __name__ == "__main__":
    unittest.main()
