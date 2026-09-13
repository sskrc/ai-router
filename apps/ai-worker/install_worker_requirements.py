#!/usr/bin/env python3
"""Install ai-worker requirements while choosing a torch wheel that fits the GPU.

The ai-worker requirements file intentionally keeps ``torch`` generic so the
installer can decide which wheel index to use at install time.

Version pinning (docs/problem/remaining.md 32) lives in sibling files, all
optional -- when absent the install is unpinned exactly as before:

* ``requirements.lock``: ``pip freeze`` of a working venv minus the
  index-specific packages; passed to pip as a constraints file (``-c``) so the
  direct dependencies from requirements.txt resolve to those exact versions
  while new packages that are not in the lock still resolve freely.
  Regenerate with ``scripts/ai-worker-freeze-lock.sh``.
* ``requirements-torch-{pypi,cpu,cu126}.txt``: pins for torch / torchvision /
  onnxruntime per wheel index (the version sets differ between indexes, e.g.
  the CUDA 12 onnxruntime feed lags PyPI). The file matching the chosen torch
  index replaces the unpinned lines from requirements.txt.
"""

from __future__ import annotations

import argparse
import csv
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Iterable, Sequence

TORCH_FAMILY_NAMES = {"torch", "torchvision", "torchaudio"}
ONNXRUNTIME_NAMES = {"onnxruntime", "onnxruntime-gpu", "onnxruntime-openvino"}
DEFAULT_CU126_INDEX_URL = "https://download.pytorch.org/whl/cu126"
DEFAULT_CPU_INDEX_URL = "https://download.pytorch.org/whl/cpu"
# PyPI onnxruntime-gpu is a CUDA 13 build, and CUDA 13 dropped Pascal/Volta
# (sm < 7.5). Machines that get the cu126 torch wheel need the CUDA 12 build
# of onnxruntime-gpu, published on this Azure Artifacts feed (it proxies PyPI
# for transitive dependencies).
DEFAULT_ORT_CUDA12_INDEX_URL = (
    "https://aiinfra.pkgs.visualstudio.com/PublicPackages/_packaging/"
    "onnxruntime-cuda-12/pypi/simple/"
)
# The cu126 torch wheels pin the NVIDIA runtime packages at 12.6, but the
# CUDA 12 onnxruntime-gpu wheels are built against a newer 12.x toolkit and
# need symbols that first shipped after 12.6 (e.g. cudaLibraryGetKernel).
# CUDA guarantees minor-version compatibility, so raising these next to a
# cu126 torch is safe.
NVIDIA_RUNTIME_BUMPS = (
    "nvidia-cuda-runtime-cu12>=12.9,<13",
    "nvidia-cublas-cu12>=12.9,<13",
)
LOCK_FILENAME = "requirements.lock"
# Per-index pin files for the torch family and onnxruntime, keyed by the torch
# index URL that choose_torch_index_url() returns (None = default PyPI).
TORCH_PIN_FILENAMES = {
    None: "requirements-torch-pypi.txt",
    DEFAULT_CPU_INDEX_URL: "requirements-torch-cpu.txt",
    DEFAULT_CU126_INDEX_URL: "requirements-torch-cu126.txt",
}


def log(message: str) -> None:
    print(f"[ai-worker requirements] {message}", flush=True)


def normalize_requirement_name(line: str) -> str | None:
    stripped = line.strip()
    if not stripped or stripped.startswith("#"):
        return None
    if stripped.startswith(("-", ".", "/")):
        return None

    candidate = stripped.split(";", 1)[0].strip()
    if " @ " in candidate:
        candidate = candidate.split(" @ ", 1)[0].strip()
    if "://" in candidate:
        return None
    candidate = candidate.split("[", 1)[0]
    match = re.match(r"^([A-Za-z0-9_.-]+)", candidate)
    if not match:
        return None
    return match.group(1).lower()


def split_requirement_lines(
    lines: Iterable[str],
) -> tuple[list[str], list[str], list[str]]:
    torch_lines: list[str] = []
    onnxruntime_lines: list[str] = []
    other_lines: list[str] = []

    for line in lines:
        name = normalize_requirement_name(line)
        if name in TORCH_FAMILY_NAMES:
            torch_lines.append(line)
        elif name in ONNXRUNTIME_NAMES:
            onnxruntime_lines.append(line)
        else:
            other_lines.append(line)

    return torch_lines, onnxruntime_lines, other_lines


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
        return (
            "onnxruntime-openvino",
            "detected Intel accelerator; installing onnxruntime-openvino",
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


def onnxruntime_install_lines(
    onnxruntime_lines: Sequence[str],
    package: str,
) -> list[str]:
    if not onnxruntime_lines:
        return []
    if package == "onnxruntime":
        return list(onnxruntime_lines)
    # Swap the distribution while keeping any version pin from the
    # requirements line (e.g. "onnxruntime==1.20" -> "onnxruntime-gpu==1.20").
    swapped: list[str] = []
    for line in onnxruntime_lines:
        name = normalize_requirement_name(line) or "onnxruntime"
        swapped.append(line.strip().replace(name, package, 1))
    return swapped


def torch_pins_path_for_index(requirements_path: Path, index_url: str | None) -> Path | None:
    """Return the per-index torch pin file next to requirements.txt, if present.

    A custom index URL has no pin file (the version set there is unknown), so
    torch stays unpinned for it.
    """
    name = TORCH_PIN_FILENAMES.get(index_url)
    if name is None:
        return None
    candidate = requirements_path.parent / name
    return candidate if candidate.is_file() else None


def pinned_torch_lines(
    pins_path: Path,
    torch_lines: Sequence[str],
    onnxruntime_lines: Sequence[str],
) -> tuple[list[str], list[str]]:
    """Swap the unpinned torch / onnxruntime lines for the pinned ones in pins_path.

    Only packages that requirements.txt actually lists are taken from the pin
    file (dropping torchvision from requirements.txt is still honored), and a
    listed package missing from the pin file keeps its requirements.txt line.
    """
    pinned: dict[str, str] = {}
    for line in pins_path.read_text(encoding="utf-8").splitlines():
        name = normalize_requirement_name(line)
        if name is not None:
            pinned[name] = line.strip()

    def swap(lines: Sequence[str]) -> list[str]:
        return [pinned.get(normalize_requirement_name(line) or "", line) for line in lines]

    return swap(torch_lines), swap(onnxruntime_lines)


def resolve_optional_file(value: str, default: Path, label: str) -> Path | None:
    """Turn an ``auto`` / ``none`` / path CLI value into an existing Path or None."""
    token = value.strip()
    if token.lower() == "none":
        return None
    if token.lower() == "auto":
        return default if default.is_file() else None
    path = Path(token)
    if not path.is_file():
        raise SystemExit(f"{label} file not found: {path}")
    return path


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


def install_requirements(
    python_bin: str,
    requirements_path: Path,
    index_url: str | None,
    onnxruntime_package: str,
    onnxruntime_index_url: str | None = None,
    lock_path: Path | None = None,
    torch_pins_path: Path | None = None,
) -> None:
    all_lines = requirements_path.read_text(encoding="utf-8").splitlines()
    torch_lines, onnxruntime_lines, other_lines = split_requirement_lines(all_lines)

    if torch_pins_path is not None:
        torch_lines, onnxruntime_lines = pinned_torch_lines(
            torch_pins_path, torch_lines, onnxruntime_lines
        )
        log(f"Pinning torch family / onnxruntime from {torch_pins_path.name}")
    else:
        log("No per-index torch pin file; torch family / onnxruntime stay unpinned")

    if torch_lines:
        log(f"Installing torch family requirements: {', '.join(torch_lines)}")
        torch_args: list[str] = []
        if index_url is not None:
            torch_args.extend(["--index-url", index_url])
        torch_args.extend(torch_lines)
        run_pip(python_bin, "install", torch_args)
    else:
        log("No torch family requirements were found in the requirements file")

    onnxruntime_install = onnxruntime_install_lines(onnxruntime_lines, onnxruntime_package)

    install_body = any(line.strip() and not line.strip().startswith("#") for line in other_lines)
    if install_body:
        with tempfile.NamedTemporaryFile("w", delete=False, encoding="utf-8") as tmp:
            tmp.write("\n".join(other_lines))
            if not other_lines or other_lines[-1] != "":
                tmp.write("\n")
            filtered_path = Path(tmp.name)

        try:
            pip_args = ["-r", str(filtered_path)]
            if lock_path is not None:
                # The lock only constrains: packages that requirements.txt no
                # longer lists are not installed, new ones resolve freely.
                pip_args.extend(["-c", str(lock_path)])
                log(f"Installing remaining requirements from {requirements_path} "
                    f"constrained by {lock_path.name}")
            else:
                log(f"Installing remaining requirements from {requirements_path} (unpinned)")
            run_pip(python_bin, "install", pip_args)
        finally:
            try:
                filtered_path.unlink()
            except FileNotFoundError:
                pass
    else:
        log("No additional requirements to install")

    if onnxruntime_install:
        # insightface declares a dependency on the CPU "onnxruntime" package,
        # so the step above may have (re)installed it next to the variant we
        # want. Only one onnxruntime distribution may be present — they all
        # provide the same module and the stale one shadows the GPU build —
        # so drop every variant and install the chosen one last.
        log("Removing previously installed onnxruntime variants")
        subprocess.run(
            [
                python_bin,
                "-m",
                "pip",
                "uninstall",
                "-y",
                "onnxruntime",
                "onnxruntime-gpu",
                "onnxruntime-openvino",
            ],
            check=False,
        )
        log(f"Installing onnxruntime requirements: {', '.join(onnxruntime_install)}")
        onnxruntime_args: list[str] = []
        if onnxruntime_index_url is not None:
            onnxruntime_args.extend(["--index-url", onnxruntime_index_url])
        onnxruntime_args.extend(onnxruntime_install)
        run_pip(python_bin, "install", onnxruntime_args)

    if (
        onnxruntime_index_url == DEFAULT_ORT_CUDA12_INDEX_URL
        and index_url == DEFAULT_CU126_INDEX_URL
    ):
        log(
            "Raising NVIDIA runtime libraries for the CUDA 12 onnxruntime build: "
            + ", ".join(NVIDIA_RUNTIME_BUMPS)
        )
        run_pip(python_bin, "install", ["--upgrade", *NVIDIA_RUNTIME_BUMPS])


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Install ai-worker requirements with a torch wheel chosen for the GPU."
    )
    parser.add_argument("--python", required=True, help="Python interpreter to run pip through")
    parser.add_argument(
        "--requirements",
        required=True,
        help="Path to the ai-worker requirements.txt file",
    )
    parser.add_argument(
        "--lock",
        default="auto",
        help=(
            "Constraints file for the non-torch requirements. auto (default) uses "
            f"{LOCK_FILENAME} next to the requirements file when present, none disables pinning."
        ),
    )
    parser.add_argument(
        "--torch-pins",
        default="auto",
        help=(
            "Pin file for torch / torchvision / onnxruntime. auto (default) picks "
            "requirements-torch-{pypi,cpu,cu126}.txt for the chosen torch index when present, "
            "none keeps them unpinned, or give a path."
        ),
    )
    parser.add_argument(
        "--torch-index-url",
        default=os.getenv("AI_WORKER_TORCH_INDEX_URL", "auto"),
        help=(
            "Optional override for the torch index. Use auto/default/none/pypi, "
            "cpu, cu126, or a full URL."
        ),
    )
    parser.add_argument(
        "--onnxruntime-package",
        default=os.getenv("AI_WORKER_ONNXRUNTIME_PACKAGE", "auto"),
        help=(
            "Optional override for the onnxruntime distribution. Use "
            "auto/cpu/cuda/gpu/openvino or an explicit package name."
        ),
    )
    parser.add_argument(
        "--onnxruntime-index-url",
        default=os.getenv("AI_WORKER_ONNXRUNTIME_INDEX_URL", "auto"),
        help=(
            "Optional override for the onnxruntime wheel index. Use "
            "auto/default/none/pypi, cuda12, or a full URL."
        ),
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
    lock_path = resolve_optional_file(
        args.lock, requirements_path.parent / LOCK_FILENAME, "lock"
    )
    if args.torch_pins.strip().lower() == "auto":
        torch_pins_path = torch_pins_path_for_index(requirements_path, index_url)
    else:
        torch_pins_path = resolve_optional_file(args.torch_pins, Path(), "torch pin")
    install_requirements(
        args.python,
        requirements_path,
        index_url,
        onnxruntime_package,
        onnxruntime_index_url,
        lock_path=lock_path,
        torch_pins_path=torch_pins_path,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
