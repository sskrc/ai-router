import dataclasses
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))

import table_env  # noqa: E402

table_env.install()  # the worker's settings: the table's defaults

import ai_worker_common  # noqa: E402
from ai_worker_common import (  # noqa: E402
    _visible_gpu_inventory,
    drop_model_file_cache,
    pick_cuda_device,
)
from face_worker import resolve_face_analysis_providers  # noqa: E402
from photo_input import resolve_photo_gpu_index  # noqa: E402

TWO_GPUS = [
    {"index": 0, "uuid": "GPU-aaaa1111", "free_bytes": 1 * 1024**3},
    {"index": 1, "uuid": "GPU-bbbb2222", "free_bytes": 20 * 1024**3},
]


class VisibleGpuInventoryTests(unittest.TestCase):
    def test_no_spec_keeps_all_gpus_in_order(self):
        self.assertEqual(_visible_gpu_inventory(TWO_GPUS, None), TWO_GPUS)

    def test_numeric_spec_reorders_like_cuda(self):
        visible = _visible_gpu_inventory(TWO_GPUS, "1,0")
        self.assertEqual([gpu["index"] for gpu in visible], [1, 0])

    def test_uuid_prefix_spec_matches(self):
        visible = _visible_gpu_inventory(TWO_GPUS, "GPU-bbbb")
        self.assertEqual([gpu["index"] for gpu in visible], [1])

    def test_invalid_entry_stops_enumeration_like_cuda(self):
        visible = _visible_gpu_inventory(TWO_GPUS, "1,bogus,0")
        self.assertEqual([gpu["index"] for gpu in visible], [1])


class PickCudaDeviceTests(unittest.TestCase):
    def test_picks_gpu_with_most_free_vram(self):
        with (
            patch.object(ai_worker_common, "_query_gpu_inventory", return_value=TWO_GPUS),
            patch.dict(os.environ, {}, clear=False),
        ):
            os.environ.pop("CUDA_VISIBLE_DEVICES", None)
            self.assertEqual(pick_cuda_device(), 1)

    def test_returns_position_within_visible_ordering(self):
        # CUDA_VISIBLE_DEVICES=1,0 makes physical GPU 1 the torch cuda:0.
        with (
            patch.object(ai_worker_common, "_query_gpu_inventory", return_value=TWO_GPUS),
            patch.dict(os.environ, {"CUDA_VISIBLE_DEVICES": "1,0"}),
        ):
            self.assertEqual(pick_cuda_device(), 0)

    def test_returns_none_with_single_or_no_gpu(self):
        with patch.dict(os.environ, {}, clear=False):
            os.environ.pop("CUDA_VISIBLE_DEVICES", None)
            with patch.object(ai_worker_common, "_query_gpu_inventory", return_value=TWO_GPUS[:1]):
                self.assertIsNone(pick_cuda_device())
            with patch.object(ai_worker_common, "_query_gpu_inventory", return_value=[]):
                self.assertIsNone(pick_cuda_device())


class FaceProviderDeviceIdTests(unittest.TestCase):
    def test_device_id_is_wired_into_gpu_providers(self):
        device, providers = resolve_face_analysis_providers(
            ["CUDAExecutionProvider"],
            device_id=1,
        )
        self.assertEqual(device, "cuda")
        self.assertEqual(
            providers,
            [
                ("CUDAExecutionProvider", {"device_id": 1}),
                "CPUExecutionProvider",
            ],
        )

    def test_resolve_photo_gpu_index_prefers_explicit_policy(self):
        with patch("photo_input.pick_cuda_device", return_value=0):
            self.assertEqual(resolve_photo_gpu_index("cuda:1"), 1)

    def test_resolve_photo_gpu_index_uses_free_vram_pick(self):
        with patch("photo_input.pick_cuda_device", return_value=1):
            self.assertEqual(resolve_photo_gpu_index("auto"), 1)
        with patch("photo_input.pick_cuda_device", return_value=None):
            self.assertEqual(resolve_photo_gpu_index("auto"), 0)


class DropModelFileCacheTests(unittest.TestCase):
    def test_disabled_via_env_skips_cache_walk(self):
        with (
            patch.object(ai_worker_common, "settings", return_value=dataclasses.replace(ai_worker_common.settings(), drop_file_cache=False)),
            patch.object(ai_worker_common, "_model_cache_dirs") as cache_dirs,
        ):
            drop_model_file_cache()
            cache_dirs.assert_not_called()

    def test_drops_large_files_without_error(self):
        with tempfile.TemporaryDirectory() as tmp_dir:
            large = Path(tmp_dir) / "model.safetensors"
            large.write_bytes(b"\0" * (2 << 20))
            small = Path(tmp_dir) / "config.json"
            small.write_bytes(b"{}")
            with (
                patch.object(ai_worker_common, "_model_cache_dirs", return_value=[tmp_dir]),
            ):
                drop_model_file_cache()


if __name__ == "__main__":
    unittest.main()
