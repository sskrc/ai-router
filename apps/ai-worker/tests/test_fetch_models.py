"""fetch_models.py: a model file is kept only when it is the pinned bytes."""

import hashlib
import http.server
import io
import json
import shutil
import sys
import tempfile
import threading
import unittest
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import fetch_models  # noqa: E402


def serve(files: dict[str, bytes]):
    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            body = files.get(self.path)
            self.send_response(200 if body is not None else 404)
            self.end_headers()
            if body is not None:
                self.wfile.write(body)

        def log_message(self, *args):
            pass

    server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def entry(path: str, url: str, body: bytes, **extra) -> dict:
    return {"path": path, "url": url, "bytes": len(body), "sha256": hashlib.sha256(body).hexdigest(), **extra}


class FetchModelsTests(unittest.TestCase):
    def setUp(self):
        self.dest = Path(tempfile.mkdtemp())
        self.cache = self.dest / ".cache"
        self.cache.mkdir()
        self.addCleanup(lambda: shutil.rmtree(self.dest, ignore_errors=True))

    def test_the_manifest_pins_every_file(self):
        for name in json.loads(fetch_models.MANIFEST.read_text())["sets"]:
            for item in fetch_models.load_set(name):
                self.assertRegex(item["sha256"], r"^[0-9a-f]{64}$")
                self.assertGreater(item["bytes"], 0)
                self.assertTrue(item["url"].startswith("https://"))

    def test_a_file_is_fetched_checked_and_then_left_alone(self):
        body = b"weights" * 100
        server = serve({"/m.bin": body})
        item = entry("kokoro/m.bin", f"http://127.0.0.1:{server.server_port}/m.bin", body)
        fetch_models.fetch([item], self.dest, self.cache)
        self.assertEqual((self.dest / "kokoro/m.bin").read_bytes(), body)
        server.shutdown()
        # In place and right: no request is made (the server is gone).
        fetch_models.fetch([item], self.dest, self.cache)

    def test_bytes_that_are_not_the_pinned_ones_leave_nothing(self):
        server = serve({"/m.bin": b"something else entirely"})
        self.addCleanup(server.shutdown)
        item = entry("m.bin", f"http://127.0.0.1:{server.server_port}/m.bin", b"the real weights")
        with self.assertRaises(SystemExit):
            fetch_models.fetch([item], self.dest, self.cache)
        self.assertEqual([path.name for path in self.dest.iterdir() if path.name != ".cache"], [])

    def test_a_body_longer_than_pinned_is_cut_off(self):
        body = b"x" * 100
        server = serve({"/m.bin": body + b"y" * 5000})
        self.addCleanup(server.shutdown)
        with self.assertRaises(SystemExit):
            fetch_models.download(
                f"http://127.0.0.1:{server.server_port}/m.bin", self.dest / "m.bin", 100, hashlib.sha256(body).hexdigest()
            )
        self.assertFalse((self.dest / "m.bin").exists())

    def test_a_wrong_file_in_place_is_fetched_again(self):
        body = b"right"
        server = serve({"/m.bin": body})
        self.addCleanup(server.shutdown)
        (self.dest / "m.bin").write_bytes(b"wrong")
        fetch_models.fetch([entry("m.bin", f"http://127.0.0.1:{server.server_port}/m.bin", body)], self.dest, self.cache)
        self.assertEqual((self.dest / "m.bin").read_bytes(), body)

    def test_an_archive_is_unpacked_under_its_directory_and_marked(self):
        archive = io.BytesIO()
        with zipfile.ZipFile(archive, "w") as zipped:
            zipped.writestr("unidic/sys.dic", b"dictionary")
            zipped.writestr("unidic/licenses/BSD", b"license")
            zipped.writestr("other/ignored", b"no")
        body = archive.getvalue()
        server = serve({"/u.zip": body})
        item = entry("unidic", f"http://127.0.0.1:{server.server_port}/u.zip", body, unzip="unidic", empty_files=["mecabrc"])
        fetch_models.fetch([item], self.dest, self.cache)
        server.shutdown()
        self.assertEqual((self.dest / "unidic/sys.dic").read_bytes(), b"dictionary")
        self.assertTrue((self.dest / "unidic/mecabrc").is_file())
        self.assertFalse((self.dest / "unidic/ignored").exists())
        self.assertEqual(list(self.cache.iterdir()), [], "the archive is not kept")
        fetch_models.fetch([item], self.dest, self.cache)  # marked: nothing is fetched

    def test_an_archive_member_cannot_lead_outside(self):
        archive = io.BytesIO()
        with zipfile.ZipFile(archive, "w") as zipped:
            zipped.writestr("unidic/../../escape", b"no")
        path = self.cache / "bad.zip"
        path.write_bytes(archive.getvalue())
        with self.assertRaises(SystemExit):
            fetch_models.unpack(path, "unidic", self.dest / "out", "x", [])
        self.assertFalse((self.dest.parent / "escape").exists())

    def test_a_path_outside_the_directory_or_a_plain_http_url_is_refused(self):
        manifest = self.dest / "m.json"
        for bad in [{"path": "../x", "url": "https://h/x"}, {"path": "/x", "url": "https://h/x"}, {"path": "x", "url": "http://h/x"}]:
            manifest.write_text(json.dumps({"sets": {"s": {"files": [bad | {"bytes": 1, "sha256": "0" * 64}]}}}))
            with self.assertRaises(SystemExit):
                fetch_models.load_set("s", manifest)


if __name__ == "__main__":
    unittest.main()
