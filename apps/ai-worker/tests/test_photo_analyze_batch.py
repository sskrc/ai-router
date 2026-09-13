"""/api/ai/photo/analyze: the batch form and the single-image form.

The runtime (CLIP / insightface) is stubbed, so these tests never load torch
or download weights; everything else — the request models, the endpoint body
and face_worker.analyze_face_images_bytes — is the real code.
"""

import base64
import io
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


def png_b64(color: str) -> str:
    buffer = io.BytesIO()
    Image.new("RGB", (8, 8), color).save(buffer, format="PNG")
    return base64.b64encode(buffer.getvalue()).decode()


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
            {"image_embedding_model", "image_embedding", "perceptual_hash", "faces"},
        )
        self.assertEqual(self.runtime.encode_image_calls, 1)
        self.assertTrue(str(payload["perceptual_hash"]).startswith("phash64:"))
        self.assertEqual(len(payload["faces"]), 1)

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


if __name__ == "__main__":
    unittest.main()
