"""What the photo services (face, clip) read: the image as the models want
it, and the device the photo pipeline runs on. Each service's model is its
own file (face_worker.py, clip_worker.py); this is what they share."""

from io import BytesIO

from PIL import Image

from ai_worker_common import pick_cuda_device, str_config

# HEIF/HEIC decoding is registered once per process.
try:
    import pillow_heif as _pillow_heif

    _pillow_heif.register_heif_opener()
except Exception:
    pass


def normalize_device(device: str) -> str:
    return str(device or "").strip().lower()


def cuda_index(device: str) -> int:
    """Device index from a torch device string like "cuda:1" (default 0)."""
    normalized = normalize_device(device)
    if ":" in normalized:
        try:
            return int(normalized.split(":", 1)[1])
        except ValueError:
            return 0
    return 0


def resolve_photo_gpu_index(policy: str) -> int:
    """GPU index for the photo pipeline: explicit "cuda:N" wins, else the
    device with the most free VRAM (0 when there is nothing to choose)."""
    normalized = normalize_device(policy)
    if normalized.startswith("cuda:"):
        try:
            return int(normalized.split(":", 1)[1])
        except ValueError:
            pass
    picked = pick_cuda_device()
    return 0 if picked is None else picked


def resolve_photo_device() -> str:
    policy = str_config("photo_ai_device_policy", "auto").lower()
    if policy == "cpu":
        return "cpu"
    try:
        import torch

        if (policy in {"auto", "cuda"} or policy.startswith("cuda:")) and torch.cuda.is_available():
            index = resolve_photo_gpu_index(policy)
            return f"cuda:{index}" if index else "cuda"
        if policy in {"auto", "mps"} and hasattr(torch.backends, "mps") and torch.backends.mps.is_available():
            return "mps"
    except Exception:
        pass
    return "cpu"


# Longest edge the models need: insightface detects at det_size 640 and CLIP
# sees 224 px. JPEGs larger than this are decoded at a reduced DCT scale
# (`Image.draft`), which skips most of the decode and the full-size RGB
# buffer (efficiency-fixes-2026-09-19.md 段 3).
ANALYSIS_DRAFT_EDGE = 1536


def prepare_image(image: Image.Image) -> Image.Image:
    from PIL import ImageOps

    if image.format == "JPEG":
        width, height = image.size
        longest = max(width, height)
        if longest > ANALYSIS_DRAFT_EDGE:
            # `draft` only picks a scale that keeps *both* edges at or above
            # the requested size, so ask for the aspect-correct box: for
            # 4000x3000 that is (1536, 1152) → decoded at 1/2 = 2000x1500.
            scale = ANALYSIS_DRAFT_EDGE / float(longest)
            requested = (max(1, int(width * scale)), max(1, int(height * scale)))
            try:
                image.draft("RGB", requested)
            except Exception:
                pass
    # `exif_transpose` returns a full copy even when nothing needs rotating;
    # only call it when the tag says otherwise.
    try:
        orientation = int(image.getexif().get(0x0112, 1) or 1)
    except Exception:
        orientation = 1
    if orientation != 1:
        image = ImageOps.exif_transpose(image)
    # `convert` always copies; skip it when the decoder already gave RGB.
    return image if image.mode == "RGB" else image.convert("RGB")


def load_image(path: str) -> Image.Image:
    return prepare_image(Image.open(path))


def load_image_bytes(data: bytes) -> Image.Image:
    return prepare_image(Image.open(BytesIO(data)))
