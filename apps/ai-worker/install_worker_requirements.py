#!/usr/bin/env python3
"""Install the ai-worker's packages from the hashed list that fits the GPU.

The lists are locks/<choice>.txt, written from uv.lock by
scripts/hashed-locks.py (pyproject.toml is what a person edits). Each names
every package with its version and the hashes of its files, the indexes they
come from, and that only wheels go in but the project's few sdists. Which
list fits is decided here, from the NVIDIA GPUs of the GPU inventory the
setup wrote (scripts/setup/gpu_probe.py):

    cuda    NVIDIA, compute capability 7.5 and up: PyPI's torch (CUDA 13)
    cu126   NVIDIA below 7.5, x86_64: CUDA 13 dropped Pascal and Volta
    cpu     no NVIDIA GPU: the CPU torch. AMD and Intel GPUs too: torch has
            no list for ROCm, and onnxruntime's ROCm and OpenVINO builds have
            no wheel for the venv's Python

pip installs the one list with --no-deps (the list has every dependency) and
--no-build-isolation (an sdist builds with the venv's own setuptools, from
its hashed bootstrap list): whatever an index (or the way to it) hands over
must be the file the list names, and no package runs code at install time
but the list's sdists (security-review-2026-10-07.md SC-72,
architecture-review-uv-lock-2026-10-19.md).
"""

from __future__ import annotations

import argparse
import json
import platform
import re
import subprocess
from pathlib import Path
from typing import Sequence

CHOICES = ("cuda", "cu126", "cpu")
# CUDA 13, which PyPI's torch and onnxruntime-gpu are built with, runs on
# compute capability 7.5 and up.
CUDA13_MIN_CAPABILITY = (7, 5)


def log(message: str) -> None:
    print(f"[ai-worker requirements] {message}", flush=True)


def read_nvidia_gpus(gpu_file: Path) -> list[tuple[str, tuple[int, int]]]:
    """The NVIDIA GPUs of the GPU inventory, as (name, compute capability)."""
    try:
        inventory = json.loads(gpu_file.read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        raise SystemExit(
            f"cannot read the GPU inventory {gpu_file}: {error} "
            "(the setup writes it: probe_container_gpus)"
        )
    return [
        (str(gpu["name"]), (int(gpu["compute_capability"][0]), int(gpu["compute_capability"][1])))
        for gpu in inventory.get("nvidia", [])
    ]


def machine_name(raw: str | None = None) -> str:
    value = (raw or platform.machine()).lower()
    if value in {"x86_64", "amd64"}:
        return "x86_64"
    if value in {"aarch64", "arm64"}:
        return "aarch64"
    raise SystemExit(f"no lists for this machine: {value}")


def choose(override: str | None, gpus: Sequence[tuple[str, tuple[int, int]]], machine: str) -> tuple[str, str]:
    """The list for these GPUs on this machine, and why."""
    token = (override or "auto").strip().lower()
    if token not in ("auto", *CHOICES):
        raise SystemExit(f"AI_WORKER_LOCK must be auto or one of {', '.join(CHOICES)}: {override}")
    summary = ", ".join(f"{name} (sm_{major}{minor})" for name, (major, minor) in gpus)
    if token != "auto":
        choice, reason = token, f"using AI_WORKER_LOCK={token}"
    elif not gpus:
        choice, reason = "cpu", "no NVIDIA GPU: the CPU torch"
    elif min(capability for _, capability in gpus) < CUDA13_MIN_CAPABILITY:
        choice, reason = "cu126", f"NVIDIA GPU(s) below compute capability 7.5: {summary}"
    else:
        choice, reason = "cuda", f"NVIDIA GPU(s): {summary}"
    if choice == "cu126" and machine != "x86_64":
        raise SystemExit(f"the cu126 torch has wheels for x86_64 only, not {machine}")
    return choice, reason


def lock_python_version(lock_path: Path) -> str:
    """The Python version a list was written for, from its header."""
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


def install_args(lock_path: Path) -> list[str]:
    """pip's arguments for one list; the list itself says the indexes, the
    hashes and that only wheels go in but its sdists."""
    # --ignore-requires-python: kokoro and misaki say `<3.13` of themselves and
    # run on the venv's 3.14 (the speech's tests and a real synthesis there);
    # uv's lock ignores such an upper bound, pip does not. What goes in is only
    # what the list names, by hash, so the bound is the one check dropped.
    return ["--require-hashes", "--no-deps", "--no-build-isolation", "--ignore-requires-python", "-r", str(lock_path)]


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Install the ai-worker's packages from the hashed list that fits the GPU.")
    parser.add_argument("--python", required=True, help="Python interpreter to run pip through")
    parser.add_argument(
        "--gpu-file",
        required=True,
        help="The GPU inventory the setup wrote (AI_ROUTER_GPU_FILE, scripts/setup/gpu_probe.py)",
    )
    parser.add_argument("--locks", required=True, help="The directory of the lists (apps/ai-worker/locks)")
    parser.add_argument(
        "--lock",
        default="auto",
        help=f"auto (from the GPUs) or one of {', '.join(CHOICES)} (AI_WORKER_LOCK)",
    )
    args = parser.parse_args(argv)

    choice, reason = choose(args.lock, read_nvidia_gpus(Path(args.gpu_file)), machine_name())
    log(reason)
    lock_path = Path(args.locks) / f"{choice}.txt"
    if not lock_path.is_file():
        raise SystemExit(f"no list {lock_path} (scripts/hashed-locks.py writes the lists)")
    want, have = lock_python_version(lock_path), venv_python_version(args.python)
    if want != have:
        raise SystemExit(
            f"{lock_path.name} was written for Python {want}, the venv's is {have} "
            "(requires-python in apps/ai-worker/pyproject.toml)"
        )
    log(f"Installing {lock_path.name} (hashes required, wheels only but its sdists)")
    run_pip(args.python, "install", install_args(lock_path))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
