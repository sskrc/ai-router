"""The separator's child process: python-audio-separator with its model
loaded, answering one request at a time over a pipe. Run as a program
(`separator_engine.py <pipe fd> <model dir> <work dir>`), not imported.

The service (separator_worker.py) runs it as a process of its own so that it
can be stopped for real: a cancelled job, or an unload, kills it, and the GPU
memory, the CUDA context and whatever the library holds go with it. The
model stays loaded between jobs while the process lives. It reads nothing
the service did not hand it: a WAV the service wrote, a model file the setup
fetched (`model_file_dir`), and the library is given no way to fetch anything
(the model files and the three tables it would fetch are all in place).
"""

from __future__ import annotations

import os
import sys
import traceback
from multiprocessing.connection import Connection

# What MDX and Demucs models are run with: UVR's own defaults. Segments are
# read one at a time, so the memory stays that of one segment however long the
# recording.
MDX_PARAMS = {"batch_size": 1, "segment_size": 256, "overlap": 0.25, "hop_length": 1024, "enable_denoise": False}
DEMUCS_PARAMS = {"segment_size": "Default", "shifts": 2, "overlap": 0.25, "segments_enabled": True}


def serve(connection: Connection, model_dir: str, work_dir: str) -> None:
    """Answer requests until the pipe closes or `None` comes.

    A request is ``{"model_file", "input", "names": {stem name: file stem}}``.
    The answer is ``{"ok": True, "files": {stem name: path}}`` or
    ``{"ok": False, "error": text}``.
    """
    os.makedirs(work_dir, exist_ok=True)
    # The library fetches a model, and the tables it reads, when one is not in
    # place. Here nothing is: the setup fetched them, each against its sha256
    # (fetch_models.py), and a file that is missing is an error to say, not a
    # download from a host the setup did not name.
    import requests

    def refuse(*_args, **_kwargs):
        raise RuntimeError("the separator fetches no files: the setup puts the model files in place")

    requests.get = refuse
    separator = None
    loaded = None
    while True:
        try:
            request = connection.recv()
        except (EOFError, OSError):
            return
        if request is None:
            return
        try:
            if separator is None:
                from audio_separator.separator import Separator

                separator = Separator(
                    model_file_dir=model_dir,
                    output_dir=work_dir,
                    output_format="WAV",
                    log_level=30,
                    mdx_params=MDX_PARAMS,
                    demucs_params=DEMUCS_PARAMS,
                )
            if loaded != request["model_file"]:
                separator.load_model(model_filename=request["model_file"])
                loaded = request["model_file"]
            separator.separate(request["input"], custom_output_names=request["names"])
            files = {stem: os.path.join(work_dir, f"{name}.wav") for stem, name in request["names"].items()}
            missing = [stem for stem, path in files.items() if not os.path.isfile(path)]
            if missing:
                raise RuntimeError(f"the model did not make: {', '.join(missing)}")
            connection.send({"ok": True, "files": files})
        except Exception as error:  # the service says it, and stays up
            connection.send({"ok": False, "error": f"{type(error).__name__}: {error}", "trace": traceback.format_exc()[-2000:]})


if __name__ == "__main__":
    # A program of its own, so the service's PR_SET_DUMPABLE does not carry
    # over (execve sets it back): undumpable before the first request, as
    # main.py is, or a program of the same user reads the user's audio from
    # /proc/<pid>/mem (issue-audit-fixes-2026-11-24.md). The service watches
    # this process by its pipe and its exit only, and the VRAM meter asks the
    # driver: neither reads its /proc entries.
    from ai_worker_common import forbid_inspection

    forbid_inspection()
    descriptor, model_directory, work_directory = sys.argv[1:4]
    serve(Connection(int(descriptor)), model_directory, work_directory)
