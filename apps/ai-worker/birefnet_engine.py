"""The background remover's child process: BiRefNet's ONNX weights on
onnxruntime, answering one request at a time over a pipe. Run as a program
(`birefnet_engine.py <pipe fd> <device>`), not imported.

The service (birefnet_worker.py) runs it as a process of its own: onnxruntime
keeps the GPU memory of a session after the session is dropped (the process
held all of it until it ended, birefnet-onnx-probe-2026-12-01.md), so an unload
ends this process, and the memory, the CUDA context and the arena go with it.
The picture is decoded here too, so a picture that breaks the decoder ends
this process and not the service.

A request is one of

    {"model_file": path}                              load the model, nothing else
    {"model_file", "input", "output", "mode", "max_pixels"}

and the answer ``{"ok": True, "width", "height", "device"}`` or
``{"ok": False, "code", "error"}``: `code` is the protocol's (`too_large`,
`unsupported_media`, `failed`). It reads nothing the service did not name: a
picture the service wrote, a model file the setup fetched.
"""

from __future__ import annotations

import os
import sys
import traceback
from multiprocessing.connection import Connection

# What the router lets in (sniff.rs): the decoders tried, and no other.
FORMATS = ("PNG", "JPEG", "GIF", "WEBP", "BMP", "TIFF")
# BiRefNet's training normalisation (ImageNet's).
MEAN = (0.485, 0.456, 0.406)
STD = (0.229, 0.224, 0.225)


class Refused(Exception):
    def __init__(self, code: str, message: str):
        super().__init__(message)
        self.code = code


def session_options(ort):
    """The arena is given back after each run and grows by what is asked:
    with onnxruntime's defaults it grew to 7 to 11 GB on a 12 GB card, with
    these the general model holds about 1.2 GB at the same speed
    (birefnet-onnx-probe-2026-12-01.md). The CPU threads are counted, so
    onnxruntime does not pin them (which a container refuses)."""
    options = ort.SessionOptions()
    options.enable_mem_pattern = False
    options.log_severity_level = 3
    try:
        options.intra_op_num_threads = max(1, len(os.sched_getaffinity(0)))
    except (AttributeError, OSError):
        options.intra_op_num_threads = max(1, os.cpu_count() or 1)
    options.inter_op_num_threads = 1
    return options


def providers(ort, device: str) -> list:
    if device == "cuda" and "CUDAExecutionProvider" in ort.get_available_providers():
        return [("CUDAExecutionProvider", {"device_id": 0, "arena_extend_strategy": "kSameAsRequested"}), "CPUExecutionProvider"]
    return ["CPUExecutionProvider"]


def open_picture(path: str, max_pixels: int):
    """The picture as it is shown (its EXIF orientation applied), and its own
    transparency (an L image) or None."""
    from PIL import Image, ImageOps

    # Past the limit, the size is refused before the pixels are read; the
    # bomb guard is the same number, for a decoder that reads more than it says.
    Image.MAX_IMAGE_PIXELS = max_pixels
    try:
        picture = Image.open(path, formats=FORMATS)
        width, height = picture.size
        if width <= 0 or height <= 0:
            raise Refused("unsupported_media", "the picture has no pixels")
        if width * height > max_pixels:
            raise Refused("too_large", f"the picture is {width}x{height}; at most {max_pixels} pixels")
        picture.load()
        picture = ImageOps.exif_transpose(picture)
    except Refused:
        raise
    except Image.DecompressionBombError as error:
        raise Refused("too_large", str(error)) from error
    except Exception as error:  # not a picture this reads
        raise Refused("unsupported_media", f"the picture cannot be read: {type(error).__name__}") from error
    has_alpha = picture.mode in ("RGBA", "LA", "PA", "RGBa", "La") or "transparency" in picture.info
    rgba = picture.convert("RGBA")
    return rgba, (rgba.getchannel("A") if has_alpha else None)


def run_options(ort, device: str):
    """Each run gives its arenas back (session_options): the GPU's arena is
    named only when the session runs there (onnxruntime refuses a run that
    names an arena it has not)."""
    run = ort.RunOptions()
    run.add_run_config_entry("memory.enable_memory_arena_shrinkage", "cpu:0;gpu:0" if device == "cuda" else "cpu:0")
    return run


def foreground(session, rgb, run=None) -> "object":
    """The model's foreground (0 to 255, an L image of the model's side)."""
    import numpy as np
    from PIL import Image

    feed = session.get_inputs()[0]
    height, width = int(feed.shape[2]), int(feed.shape[3])
    pixels = np.asarray(rgb.resize((width, height), Image.BILINEAR), dtype=np.float32) / 255.0
    pixels = (pixels - np.array(MEAN, dtype=np.float32)) / np.array(STD, dtype=np.float32)
    batch = pixels.transpose(2, 0, 1)[None].astype(np.float32)
    logits = session.run(None, {feed.name: batch}, run)[0][0, 0]
    # The weights answer logits: the sigmoid makes them the foreground's odds.
    odds = 1.0 / (1.0 + np.exp(-np.clip(logits, -60.0, 60.0)))
    return Image.fromarray(np.round(odds * 255.0).astype(np.uint8), mode="L")


def cut(session, request: dict, run=None) -> dict:
    from PIL import Image, ImageChops

    rgba, alpha = open_picture(request["input"], int(request["max_pixels"]))
    mask = foreground(session, rgba.convert("RGB"), run).resize(rgba.size, Image.BILINEAR)
    if alpha is not None:
        # What was transparent stays so.
        mask = ImageChops.multiply(mask, alpha)
    if request["mode"] == "mask":
        made = mask
    else:
        made = rgba
        made.putalpha(mask)
    made.save(request["output"], format="PNG", compress_level=3)
    return {"width": rgba.size[0], "height": rgba.size[1]}


def serve(connection: Connection, device: str) -> None:
    """Answer requests until the pipe closes or `None` comes."""
    import onnxruntime as ort

    try:
        ort.preload_dlls()
    except Exception:
        pass
    session = run = None
    loaded = None
    while True:
        try:
            request = connection.recv()
        except (EOFError, OSError):
            return
        if request is None:
            return
        try:
            if loaded != request["model_file"]:
                session = loaded = None
                session = ort.InferenceSession(request["model_file"], session_options(ort), providers=providers(ort, device))
                loaded = request["model_file"]
            used = "cuda" if session.get_providers()[0] == "CUDAExecutionProvider" else "cpu"
            run = run_options(ort, used)
            answer = {"ok": True, "device": used}
            if "input" in request:
                answer.update(cut(session, request, run))
            connection.send(answer)
        except Refused as refused:
            connection.send({"ok": False, "code": refused.code, "error": str(refused)})
        except Exception as error:  # the service says it, and starts another engine
            connection.send({"ok": False, "code": "failed", "error": f"{type(error).__name__}: {error}", "trace": traceback.format_exc()[-2000:]})


if __name__ == "__main__":
    # A program of its own, so the service's PR_SET_DUMPABLE does not carry
    # over (execve sets it back): undumpable before the first request, as
    # main.py is, or a program of the same user reads the user's picture from
    # /proc/<pid>/mem. The service watches this process by its pipe and its
    # exit only, and the VRAM meter asks the driver.
    from ai_worker_common import forbid_inspection

    forbid_inspection()
    descriptor, device_name = sys.argv[1:3]
    serve(Connection(int(descriptor)), device_name)
