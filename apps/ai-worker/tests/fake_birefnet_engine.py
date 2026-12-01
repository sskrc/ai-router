"""A stand-in for birefnet_engine.serve, run in the real engine process
(spawned, over the real pipe) by test_birefnet_api.py: it answers a PNG made
of the request (its mode and model in a text chunk), and refuses, fails or
dies when the picture's bytes say so."""

import os
import sys
from multiprocessing.connection import Connection

from PIL import Image, PngImagePlugin


def serve(connection, device):
    while True:
        try:
            request = connection.recv()
        except (EOFError, OSError):
            return
        if request is None:
            return
        if "input" not in request:
            connection.send({"ok": True, "device": device})
            continue
        data = open(request["input"], "rb").read()
        if b"DIE" in data:
            os._exit(3)
        if b"HUGE" in data:
            connection.send({"ok": False, "code": "too_large", "error": "the picture is 9000x9000"})
            continue
        if b"NOTPIC" in data:
            connection.send({"ok": False, "code": "unsupported_media", "error": "the picture cannot be read"})
            continue
        if b"FAIL" in data:
            connection.send({"ok": False, "code": "failed", "error": "RuntimeError: CUDA out of memory", "trace": ""})
            continue
        info = PngImagePlugin.PngInfo()
        info.add_text("made", f"{request['mode']} {os.path.basename(request['model_file'])} {os.getpid()}")
        Image.new("L" if request["mode"] == "mask" else "RGBA", (3, 2)).save(request["output"], format="PNG", pnginfo=info)
        connection.send({"ok": True, "device": device, "width": 3, "height": 2})


if __name__ == "__main__":
    serve(Connection(int(sys.argv[1])), sys.argv[2])
