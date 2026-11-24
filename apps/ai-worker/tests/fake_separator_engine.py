"""A stand-in for separator_engine.serve, run in the real engine process
(spawned, over the real pipe) by test_separator_api.py: it makes a stem file
per name from the input's bytes, slowly when the input says so, and fails
when asked to (having made one stem first, when asked to)."""

import os
import sys
import time
from multiprocessing.connection import Connection


def serve(connection, model_dir, work_dir):
    os.makedirs(work_dir, exist_ok=True)
    while True:
        try:
            request = connection.recv()
        except (EOFError, OSError):
            return
        if request is None:
            return
        data = open(request["input"], "rb").read()
        if b"PARTIAL" in data:
            # The first stem is written before the rest fails or stalls.
            name = next(iter(request["names"].values()))
            with open(os.path.join(work_dir, f"{name}.wav"), "wb") as out:
                out.write(data[:44])
        if b"SLOW" in data:
            time.sleep(60)
        if b"FAIL" in data:
            connection.send({"ok": False, "error": "RuntimeError: out of memory", "trace": ""})
            continue
        files = {}
        for stem, name in request["names"].items():
            path = os.path.join(work_dir, f"{name}.wav")
            with open(path, "wb") as out:
                out.write(data[:44] + stem.encode())
            files[stem] = path
        connection.send({"ok": True, "files": files})


if __name__ == "__main__":
    serve(Connection(int(sys.argv[1])), sys.argv[2], sys.argv[3])
