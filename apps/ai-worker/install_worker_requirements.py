#!/usr/bin/env python3
"""Install the ai-worker requirements from the hashed list that fits the GPU.

Which torch wheel and which onnxruntime build fit the machine is decided here
(NVIDIA and its compute capability, an Intel accelerator, or neither); the
versions and the hashes of every package, the dependencies included, come
from ``locks/<choice>-<machine>.txt`` next to requirements.txt, which
``scripts/hashed-locks.sh`` writes. pip installs one list, with
``--require-hashes --only-binary :all: --no-deps``: whatever an index (or
the way to it) hands over must be the file the list names, and no source
distribution runs code at install time, but the few in ``SDIST_PACKAGES``
(pure Python, published only as source), which are hashed too and build with
the venv's own setuptools from its hashed bootstrap list
(security-review-2026-10-07.md SC-72, hashed-installs-2026-10-10.md).

A choice with no list (onnxruntime-openvino, which has no wheel for the venv's
Python, or an index URL of one's own) stops the install rather than taking
packages unchecked.
"""

from __future__ import annotations

import argparse
import csv
import os
import platform
import re
import subprocess
from pathlib import Path
from typing import Sequence

ONNXRUNTIME_NAMES = {"onnxruntime", "onnxruntime-gpu", "onnxruntime-openvino"}
DEFAULT_CU126_INDEX_URL = "https://download.pytorch.org/whl/cu126"
DEFAULT_CPU_INDEX_URL = "https://download.pytorch.org/whl/cpu"
# PyPI onnxruntime-gpu is a CUDA 13 build, and CUDA 13 dropped Pascal/Volta
# (sm < 7.5). Machines that get the cu126 torch wheel need the CUDA 12 build
# of onnxruntime-gpu, published on this Azure Artifacts feed (it proxies PyPI
# for transitive dependencies). Its list also raises the NVIDIA runtime the
# cu126 torch pins to the 12.x that build needs.
DEFAULT_ORT_CUDA12_INDEX_URL = (
    "https://aiinfra.pkgs.visualstudio.com/PublicPackages/_packaging/"
    "onnxruntime-cuda-12/pypi/simple/"
)
PYPI_INDEX_URL = "https://pypi.org/simple"
LOCKS_DIRNAME = "locks"
# Published only as source, and pure Python: allowed to build, from the hashed
# sdist (the same list as ai_sdists in scripts/hashed-locks.sh).
SDIST_PACKAGES = ("antlr4-python3-runtime",)
# The indexes each choice's list was resolved against, searched in this order
# (PyPI after them); none for PyPI alone.
CHOICE_INDEXES = {
    "pypi-cuda": (),
    "pypi-cpu": (),
    "cpu": (DEFAULT_CPU_INDEX_URL,),
    "cu126": (DEFAULT_CU126_INDEX_URL, DEFAULT_ORT_CUDA12_INDEX_URL),
}


def log(message: str) -> None:
    print(f"[ai-worker requirements] {message}", flush=True)


def parse_compute_capability(raw_value: str) -> tuple[int, int] | None:
    match = re.fullmatch(r"(\d+)(?:\.(\d+))?", raw_value.strip())
    if not match:
        return None
    return int(match.group(1)), int(match.group(2) or 0)


def query_nvidia_gpus() -> list[tuple[str, tuple[int, int]]]:
    cmd = [
        "nvidia-smi",
        "--query-gpu=name,compute_cap",
        "--format=csv,noheader,nounits",
    ]
    try:
        result = subprocess.run(
            cmd,
            check=True,
            capture_output=True,
            text=True,
        )
    except (FileNotFoundError, subprocess.CalledProcessError):
        return []

    gpus: list[tuple[str, tuple[int, int]]] = []
    for row in csv.reader(result.stdout.splitlines()):
        if len(row) < 2:
            continue
        name = row[0].strip()
        capability = parse_compute_capability(row[-1])
        if capability is None:
            continue
        gpus.append((name, capability))
    return gpus


def sysfs_class_has_intel_device(class_dir: str) -> bool:
    try:
        entries = list(Path(class_dir).iterdir())
    except OSError:
        return False
    for entry in entries:
        try:
            vendor = (entry / "device" / "vendor").read_text().strip()
        except OSError:
            continue
        if vendor.lower() == "0x8086":
            return True
    return False


def intel_accelerator_available() -> bool:
    """OpenVINO is only worth installing when an Intel GPU or NPU is present."""
    try:
        render_nodes = any(
            entry.name.startswith("renderD") for entry in Path("/dev/dri").iterdir()
        )
    except OSError:
        render_nodes = False
    if render_nodes and sysfs_class_has_intel_device("/sys/class/drm"):
        return True
    return Path("/dev/accel").exists() and sysfs_class_has_intel_device("/sys/class/accel")


def choose_onnxruntime_package(
    package_override: str | None,
    gpus: Sequence[tuple[str, tuple[int, int]]],
) -> tuple[str, str]:
    """Pick the onnxruntime build whose execution providers fit this machine.

    Only one onnxruntime distribution can be installed at a time, so the
    execution-provider fallback in face_worker.py (CUDA -> ROCm/MIGraphX ->
    OpenVINO -> CPU) is bounded by this choice.
    """
    token = (package_override or "").strip().lower()
    if token and token not in {"auto", "default"}:
        if token in {"cpu", "cpuonly"}:
            return "onnxruntime", "using explicit AI_WORKER_ONNXRUNTIME_PACKAGE=cpu"
        if token in {"cuda", "gpu"}:
            return "onnxruntime-gpu", "using explicit AI_WORKER_ONNXRUNTIME_PACKAGE=cuda"
        if token == "openvino":
            return (
                "onnxruntime-openvino",
                "using explicit AI_WORKER_ONNXRUNTIME_PACKAGE=openvino",
            )
        if token in ONNXRUNTIME_NAMES:
            return token, f"using explicit AI_WORKER_ONNXRUNTIME_PACKAGE={token}"
        raise SystemExit(
            "AI_WORKER_ONNXRUNTIME_PACKAGE must be one of auto/cpu/cuda/gpu/openvino "
            "or an explicit onnxruntime package name"
        )

    if gpus:
        gpu_summary = ", ".join(name for name, _ in gpus)
        return (
            "onnxruntime-gpu",
            f"detected NVIDIA GPU(s): {gpu_summary}; installing onnxruntime-gpu",
        )
    if intel_accelerator_available():
        # onnxruntime-openvino has no wheel for the venv's Python (3.14), so
        # it has no hashed list (scripts/hashed-locks.sh).
        return (
            "onnxruntime",
            "detected Intel accelerator, but onnxruntime-openvino has no wheel for this Python; "
            "installing CPU onnxruntime",
        )
    return "onnxruntime", "no supported accelerator detected; installing CPU onnxruntime"


def normalize_index_override(value: str | None) -> str | None:
    if value is None:
        return None

    token = value.strip()
    if not token:
        return None

    lowered = token.lower()
    if lowered in {"auto", "default", "none", "pypi"}:
        return None
    if lowered in {"cpu", "cpuonly"}:
        return DEFAULT_CPU_INDEX_URL
    if lowered in {"cu126", "cuda126"}:
        return DEFAULT_CU126_INDEX_URL
    if token.startswith(("http://", "https://")):
        return token

    raise SystemExit(
        "AI_WORKER_TORCH_INDEX_URL must be one of auto/default/none/pypi/cpu/cu126 or a full URL"
    )


def choose_torch_index_url(
    index_override: str | None,
    gpus: Sequence[tuple[str, tuple[int, int]]],
) -> tuple[str | None, str]:
    explicit = normalize_index_override(index_override)
    if explicit is not None:
        return explicit, f"using explicit AI_WORKER_TORCH_INDEX_URL={index_override!r}"

    if not gpus:
        return None, "no NVIDIA GPUs were detected, using the default PyPI wheel"

    minimum_capability = min(capability for _, capability in gpus)
    gpu_summary = ", ".join(
        f"{name} (sm_{capability[0]}{capability[1]})" for name, capability in gpus
    )
    if minimum_capability < (7, 5):
        return (
            DEFAULT_CU126_INDEX_URL,
            f"detected legacy NVIDIA GPU(s): {gpu_summary}; selecting the cu126 wheel",
        )

    return None, (
        f"detected NVIDIA GPU(s): {gpu_summary}; "
        "using the default PyPI wheel"
    )


def choose_onnxruntime_index_url(
    index_override: str | None,
    package: str,
    torch_index_url: str | None,
) -> tuple[str | None, str]:
    """Pick the wheel index for onnxruntime.

    onnxruntime-gpu on PyPI is a CUDA 13 build; pair it with the CUDA 12 feed
    whenever torch itself had to fall back to the cu126 index (legacy GPUs
    that CUDA 13 no longer supports).
    """
    token = (index_override or "").strip()
    lowered = token.lower()
    if lowered and lowered not in {"auto", "default"}:
        if lowered in {"none", "pypi"}:
            return None, "using PyPI onnxruntime wheels (explicit AI_WORKER_ONNXRUNTIME_INDEX_URL)"
        if lowered == "cuda12":
            return (
                DEFAULT_ORT_CUDA12_INDEX_URL,
                "using the CUDA 12 onnxruntime feed (explicit AI_WORKER_ONNXRUNTIME_INDEX_URL)",
            )
        if token.startswith(("http://", "https://")):
            return token, f"using explicit AI_WORKER_ONNXRUNTIME_INDEX_URL={token!r}"
        raise SystemExit(
            "AI_WORKER_ONNXRUNTIME_INDEX_URL must be one of auto/default/none/pypi/cuda12 "
            "or a full URL"
        )

    if package == "onnxruntime-gpu" and torch_index_url == DEFAULT_CU126_INDEX_URL:
        return (
            DEFAULT_ORT_CUDA12_INDEX_URL,
            "torch uses the cu126 index; installing onnxruntime-gpu from the CUDA 12 feed",
        )
    return None, "using PyPI onnxruntime wheels"


def run_pip(python_bin: str, command: str, args: Sequence[str]) -> None:
    """Run a pip subcommand, retrying once with the HTTP cache disabled.

    A big wheel (the torch wheel is >500 MB) sometimes ends up in pip's HTTP
    cache with bytes that do not match the hash the index advertises, and every
    later run then dies with "THESE PACKAGES DO NOT MATCH THE HASHES FROM THE
    REQUIREMENTS FILE" until that entry is evicted by hand. The retry bypasses
    the cache entirely so a corrupt entry costs one re-download, not a wedged
    setup.
    """
    base = [python_bin, "-m", "pip", command]
    if subprocess.run([*base, *args]).returncode == 0:
        return
    log(f"pip {command} failed; retrying once with --no-cache-dir")
    retry = subprocess.run([*base, "--no-cache-dir", *args])
    if retry.returncode != 0:
        raise SystemExit(f"pip {command} failed (exit status {retry.returncode})")


def choose_lock(
    index_url: str | None,
    onnxruntime_package: str,
    onnxruntime_index_url: str | None,
) -> str:
    """The hashed list for a torch index and an onnxruntime build and index."""
    if onnxruntime_package == "onnxruntime-gpu":
        if index_url is None and onnxruntime_index_url is None:
            return "pypi-cuda"
        if index_url == DEFAULT_CU126_INDEX_URL and onnxruntime_index_url == DEFAULT_ORT_CUDA12_INDEX_URL:
            return "cu126"
    if onnxruntime_package == "onnxruntime" and onnxruntime_index_url is None:
        if index_url is None:
            return "pypi-cpu"
        if index_url == DEFAULT_CPU_INDEX_URL:
            return "cpu"
    raise SystemExit(
        f"no hashed list for torch from {index_url or 'PyPI'} with {onnxruntime_package} "
        f"from {onnxruntime_index_url or 'PyPI'}: the lists are pypi-cuda, cu126, pypi-cpu and cpu "
        "(scripts/hashed-locks.sh). onnxruntime-openvino has no wheel for the venv's Python."
    )


def machine_name(raw: str | None = None) -> str:
    """The machine part of a list's name."""
    value = (raw or platform.machine()).lower()
    if value in {"x86_64", "amd64"}:
        return "x86_64"
    if value in {"aarch64", "arm64"}:
        return "aarch64"
    raise SystemExit(f"no hashed lists for this machine: {value}")


def lock_python_version(lock_path: Path) -> str:
    """The Python version a list was resolved for, from its header."""
    for line in lock_path.read_text(encoding="utf-8").splitlines()[:5]:
        match = re.search(r"\bPython (\d+\.\d+)\b", line)
        if match:
            return match.group(1)
    raise SystemExit(f"{lock_path}: no Python version in its header")


def venv_python_version(python_bin: str) -> str:
    result = subprocess.run(
        [python_bin, "-c", "import sys; print('%d.%d' % sys.version_info[:2])"],
        check=True,
        capture_output=True,
        text=True,
    )
    return result.stdout.strip()


def locked_install_args(lock_path: Path, indexes: Sequence[str]) -> list[str]:
    """pip's arguments for one hashed list: wheels only but SDIST_PACKAGES,
    built with the venv's own setuptools, no dependency of its own choosing
    (the list has them all), and the list's indexes in its order."""
    args = ["--require-hashes", "--only-binary", ":all:"]
    for name in SDIST_PACKAGES:
        args.extend(["--no-binary", name])
    args.extend(["--no-build-isolation", "--no-deps"])
    if indexes:
        args.extend(["--index-url", indexes[0]])
        for index in [*indexes[1:], PYPI_INDEX_URL]:
            args.extend(["--extra-index-url", index])
    args.extend(["-r", str(lock_path)])
    return args


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Install the ai-worker requirements from the hashed list that fits the GPU."
    )
    parser.add_argument("--python", required=True, help="Python interpreter to run pip through")
    parser.add_argument(
        "--requirements",
        required=True,
        help=f"Path to the ai-worker requirements.txt; the lists are in {LOCKS_DIRNAME}/ beside it",
    )
    parser.add_argument(
        "--torch-index-url",
        default=os.getenv("AI_WORKER_TORCH_INDEX_URL", "auto"),
        help="Optional override for the torch index: auto/default/none/pypi, cpu or cu126.",
    )
    parser.add_argument(
        "--onnxruntime-package",
        default=os.getenv("AI_WORKER_ONNXRUNTIME_PACKAGE", "auto"),
        help="Optional override for the onnxruntime distribution: auto/cpu/cuda/gpu.",
    )
    parser.add_argument(
        "--onnxruntime-index-url",
        default=os.getenv("AI_WORKER_ONNXRUNTIME_INDEX_URL", "auto"),
        help="Optional override for the onnxruntime wheel index: auto/default/none/pypi or cuda12.",
    )
    args = parser.parse_args(argv)

    requirements_path = Path(args.requirements)
    if not requirements_path.is_file():
        raise SystemExit(f"requirements file not found: {requirements_path}")

    gpus = query_nvidia_gpus()
    index_url, reason = choose_torch_index_url(args.torch_index_url, gpus)
    log(reason)
    onnxruntime_package, onnxruntime_reason = choose_onnxruntime_package(
        args.onnxruntime_package, gpus
    )
    log(onnxruntime_reason)
    onnxruntime_index_url, onnxruntime_index_reason = choose_onnxruntime_index_url(
        args.onnxruntime_index_url, onnxruntime_package, index_url
    )
    log(onnxruntime_index_reason)

    choice = choose_lock(index_url, onnxruntime_package, onnxruntime_index_url)
    lock_path = requirements_path.parent / LOCKS_DIRNAME / f"{choice}-{machine_name()}.txt"
    if not lock_path.is_file():
        raise SystemExit(f"no hashed list for this machine: {lock_path}")
    want, have = lock_python_version(lock_path), venv_python_version(args.python)
    if want != have:
        raise SystemExit(
            f"{lock_path.name} was resolved for Python {want}, the venv's is {have} "
            "(scripts/hashed-locks.sh writes the lists)"
        )
    log(f"Installing {lock_path.name} (hashes required, wheels only)")
    run_pip(args.python, "install", locked_install_args(lock_path, CHOICE_INDEXES[choice]))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
