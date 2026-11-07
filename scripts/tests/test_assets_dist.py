"""scripts/assets-dist.py: which bundles a node takes, an unpack that leaves a
bundle whose marker has its sha256 (architecture-review-assets-dist-2026-10-18.md),
and a file that is one asset of another repository's release, as the ui-kit's
tarball is (docs/setup.md).

    python3 -m unittest discover -s scripts/tests
"""
import hashlib
import importlib.util
import io
import json
import tarfile
import tempfile
import time
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location("assets_dist", Path(__file__).resolve().parents[1] / "assets-dist.py")
assets_dist = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(assets_dist)

ROOT = Path(__file__).resolve().parents[2]


def bundle_archive(directory, files):
    """A gzip tar of `files` ({name: bytes}) and its sha256, in `directory`."""
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz") as tar:
        for name, data in files.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            tar.addfile(info, io.BytesIO(data))
    data = buffer.getvalue()
    sha = hashlib.sha256(data).hexdigest()
    (Path(directory) / f"{sha}.tar.gz").write_bytes(data)
    return sha


class Selection(unittest.TestCase):
    def test_a_cpu_machine_takes_its_cpu_builds_the_sources_and_its_models(self):
        manifest = json.loads((ROOT / "native-stack.manifest.json").read_text())
        selection = assets_dist.parse_selection(["machine=x86_64", "backend=cpu", "component=llama,whisper,source"])
        names = {bundle["name"] for bundle in assets_dist.selected(manifest["bundles"], selection)}
        self.assertEqual(names, {"native-src.tar.gz", "llama.cpp-b10087-cpu.tar.gz", "whisper.cpp-v1.9.1-cpu.tar.gz"})
        models = {Path(entry["path"]).name for entry in assets_dist.selected(manifest["files"], selection)}
        self.assertEqual(models, {"ggml-large-v3-turbo.bin", "bge-m3-q8_0.gguf"})

    def test_an_nvidia_machine_adds_cuda_and_vulkan_and_no_arm64_or_rocm(self):
        manifest = json.loads((ROOT / "native-stack.manifest.json").read_text())
        selection = assets_dist.parse_selection(["machine=x86_64", "backend=cpu,cuda,vulkan", "component=llama,whisper,source"])
        names = {bundle["name"] for bundle in assets_dist.selected(manifest["bundles"], selection)}
        self.assertIn("llama.cpp-b10087-cuda13.2.tar.gz", names)
        self.assertIn("whisper.cpp-cuda13.2.tar.gz", names)
        self.assertIn("whisper.cpp-rocm-v1.8.4-vulkan.tar.gz", names)
        self.assertFalse(any("arm64" in name or "rocm-gfx" in name or "openvino" in name for name in names), names)

    def test_a_node_with_whisper_only_takes_no_llama(self):
        manifest = json.loads((ROOT / "native-stack.manifest.json").read_text())
        selection = assets_dist.parse_selection(["machine=x86_64", "backend=cpu", "component=whisper,source"])
        chosen = assets_dist.selected(manifest["bundles"] + manifest["files"], selection)
        self.assertFalse(any(entry.get("component") == "llama" for entry in chosen), chosen)

    def test_every_bundle_of_the_manifest_has_a_place_and_a_digest(self):
        manifest = json.loads((ROOT / "native-stack.manifest.json").read_text())
        self.assertEqual(manifest["version"], 2)
        self.assertEqual(manifest["repo"], "sskrc/ai-router", "the bundles are this repository's own release")
        for bundle in manifest["bundles"]:
            self.assertRegex(bundle["sha256"], r"^[0-9a-f]{64}$", bundle["name"])
            self.assertTrue(bundle["dir"] and not bundle["dir"].startswith("/"), bundle)


class OtherRepository(unittest.TestCase):
    """A bundle another project releases (its own `repo` and `release_tag`)."""

    def setUp(self):
        self.calls = []
        self.real_download = assets_dist.download_release_asset

    def tearDown(self):
        assets_dist.download_release_asset = self.real_download

    def fake_download(self, payload):
        def download(repo, tag, name, out):
            self.calls.append((repo, tag, name))
            Path(out).write_bytes(payload)
        assets_dist.download_release_asset = download

    def test_it_is_fetched_from_its_own_release(self):
        payload = b"bundle"
        self.fake_download(payload)
        data = {"repo": "me/app", "release_tag": "assets-1", "bundles": []}
        bundle = {"name": "x.tar.gz", "dir": "pre/x", "repo": "other/lib", "release_tag": "v2",
                  "sha256": hashlib.sha256(payload).hexdigest()}
        plain = {"name": "y.tar.gz", "dir": "pre/y", "sha256": hashlib.sha256(payload).hexdigest()}
        with tempfile.TemporaryDirectory() as cache:
            assets_dist.fetch_bundle(data, bundle, cache)
        with tempfile.TemporaryDirectory() as cache:
            assets_dist.fetch_bundle(data, plain, cache)
        self.assertEqual(self.calls, [("other/lib", "v2", "x.tar.gz"), ("me/app", "assets-1", "y.tar.gz")])

    def test_pin_points_it_at_a_release_with_the_assets_digest(self):
        payload = b"release two"
        self.fake_download(payload)
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "m.json"
            path.write_text(json.dumps({"version": 2, "repo": "me/app", "release_tag": "assets-1", "bundles": [
                {"name": "x.tar.gz", "dir": "pre/x", "repo": "other/lib", "release_tag": "v1", "size": 1, "sha256": "0" * 64, "parts": []},
            ]}))
            assets_dist.cmd_pin(type("Args", (), {"manifest": str(path), "name": "x.tar.gz", "tag": "v2"})())
            bundle = json.loads(path.read_text())["bundles"][0]
        self.assertEqual(self.calls, [("other/lib", "v2", "x.tar.gz")])
        self.assertEqual((bundle["release_tag"], bundle["size"], bundle["sha256"]),
                         ("v2", len(payload), hashlib.sha256(payload).hexdigest()))

    def test_pin_leaves_the_manifests_own_bundles_to_pack(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "m.json"
            path.write_text(json.dumps({"version": 2, "repo": "me/app", "release_tag": "assets-1", "bundles": [
                {"name": "y.tar.gz", "dir": "pre/y", "sha256": "0" * 64},
            ]}))
            with self.assertRaises(SystemExit):
                assets_dist.cmd_pin(type("Args", (), {"manifest": str(path), "name": "y.tar.gz", "tag": "v2"})())

    def test_a_file_that_is_an_asset_of_a_release_is_fetched_from_it_whole(self):
        payload = b"package tarball"
        self.fake_download(payload)
        data = {"repo": "other/lib", "release_tag": "v2", "bundles": []}
        entry = {"path": "vendor/p/a.tgz", "asset": "a.tgz", "sha256": hashlib.sha256(payload).hexdigest()}
        with tempfile.TemporaryDirectory() as cache, tempfile.TemporaryDirectory() as root:
            source = assets_dist.fetch_file(data, entry, cache)
            self.assertTrue(assets_dist.place_file(entry, source, root))
            self.assertEqual((Path(root) / entry["path"]).read_bytes(), payload)
        self.assertEqual(self.calls, [("other/lib", "v2", "a.tgz")])

    def test_a_released_file_with_another_digest_is_refused(self):
        self.fake_download(b"changed")
        data = {"repo": "other/lib", "release_tag": "v2", "bundles": []}
        entry = {"path": "vendor/p/a.tgz", "asset": "a.tgz", "sha256": hashlib.sha256(b"pinned").hexdigest()}
        with tempfile.TemporaryDirectory() as cache:
            with self.assertRaises(SystemExit):
                assets_dist.fetch_file(data, entry, cache)

    def test_pin_moves_a_released_file_and_pack_leaves_it_alone(self):
        payload = b"release two"
        self.fake_download(payload)
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "m.json"
            path.write_text(json.dumps({"version": 2, "repo": "other/lib", "release_tag": "v1", "bundles": [], "files": [
                {"path": "vendor/p/a.tgz", "asset": "a.tgz", "size": 1, "sha256": "0" * 64},
            ]}))
            assets_dist.cmd_pin(type("Args", (), {"manifest": str(path), "name": "a.tgz", "tag": "v2"})())
            entry = json.loads(path.read_text())["files"][0]
            self.assertEqual((entry["release_tag"], entry["size"], entry["sha256"]),
                             ("v2", len(payload), hashlib.sha256(payload).hexdigest()))
            assets_dist.cmd_pack(type("Args", (), {"manifest": str(path), "tag": "x"})())
            self.assertEqual(json.loads(path.read_text())["files"][0]["sha256"], hashlib.sha256(payload).hexdigest())

    def test_the_ui_kit_is_a_release_of_its_repository(self):
        manifest = json.loads((ROOT / "ui-kit-assets.manifest.json").read_text())
        self.assertEqual((manifest["version"], manifest["repo"], manifest["bundles"]), (2, "sskrc/ui-kit", []))
        self.assertRegex(manifest["release_tag"], r"^v\d+\.\d+\.\d+$")
        # What pnpm's `file:` names is where the manifest puts it (scripts/vendor-packages.py holds package.json to it).
        for entry in manifest["files"]:
            self.assertRegex(entry["asset"], r"^sskrc-[a-z-]+-\d+\.\d+\.\d+\.tgz$")
            self.assertRegex(entry["sha256"], r"^[0-9a-f]{64}$")
            self.assertEqual(entry["path"], f"vendor/ui-kit/{entry['asset']}")


class Unpack(unittest.TestCase):
    def test_a_bundle_is_unpacked_once_and_replaced_when_it_changes(self):
        with tempfile.TemporaryDirectory() as cache, tempfile.TemporaryDirectory() as root:
            first = bundle_archive(cache, {"bin/tool": b"one"})
            bundle = {"name": "t.tar.gz", "dir": "pre/tool", "sha256": first}
            archive = Path(cache) / f"{first}.tar.gz"
            self.assertTrue(assets_dist.unpack_bundle(bundle, archive, root))
            self.assertEqual((Path(root) / "pre/tool/bin/tool").read_bytes(), b"one")
            self.assertFalse(assets_dist.unpack_bundle(bundle, archive, root), "the marker matches: left")
            second = bundle_archive(cache, {"bin/tool": b"two"})
            bundle["sha256"] = second
            self.assertTrue(assets_dist.unpack_bundle(bundle, Path(cache) / f"{second}.tar.gz", root))
            self.assertEqual((Path(root) / "pre/tool/bin/tool").read_bytes(), b"two")
            self.assertEqual(sorted(p.name for p in (Path(root) / "pre").iterdir()), ["tool"], "no staging or old copy left")

    def test_a_file_takes_the_time_it_is_unpacked_not_the_archives(self):
        # The archive's files have time 0, as a reproducible release's do: a
        # changed file of the same size has to look changed to a server too.
        with tempfile.TemporaryDirectory() as cache, tempfile.TemporaryDirectory() as root:
            sha = bundle_archive(cache, {"embed.html": b"<script src=a.js>", "assets/a.js": b"1"})
            bundle = {"name": "w.tar.gz", "dir": "pre/web", "sha256": sha}
            before = int(time.time())
            assets_dist.unpack_bundle(bundle, Path(cache) / f"{sha}.tar.gz", root)
            for name in ("embed.html", "assets/a.js", "assets"):
                self.assertGreaterEqual((Path(root) / "pre/web" / name).stat().st_mtime, before, name)

    def test_a_bundle_cannot_write_outside_its_directory(self):
        with tempfile.TemporaryDirectory() as cache, tempfile.TemporaryDirectory() as root:
            sha = bundle_archive(cache, {"../escape": b"x"})
            bundle = {"name": "bad.tar.gz", "dir": "pre/bad", "sha256": sha}
            with self.assertRaises(tarfile.TarError):
                assets_dist.unpack_bundle(bundle, Path(cache) / f"{sha}.tar.gz", root)
            self.assertFalse((Path(root) / "pre/escape").exists())

    def test_a_model_is_placed_by_its_digest(self):
        with tempfile.TemporaryDirectory() as cache, tempfile.TemporaryDirectory() as root:
            data = b"model"
            sha = hashlib.sha256(data).hexdigest()
            source = Path(cache) / sha
            source.write_bytes(data)
            entry = {"path": "native/x/models/m.bin", "sha256": sha}
            self.assertTrue(assets_dist.place_file(entry, source, root))
            self.assertEqual((Path(root) / entry["path"]).read_bytes(), data)
            self.assertFalse(assets_dist.place_file(entry, source, root))


if __name__ == "__main__":
    unittest.main()
