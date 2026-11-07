#!/usr/bin/env python3
"""The GPUs a machine was given, found once and written to one file
(AI_ROUTER_GPU_FILE in setup/constants.json) that everything picking a build or a
device by GPU reads: the native bundles the host sends (native_selection),
the ai-worker installer (the torch wheel and the onnxruntime build),
Ollama's ROCm runner, the native binaries' candidates (CUDA by compute
capability, ROCm by gfx target, OpenVINO beside an Intel accelerator) and
ffmpeg's VAAPI device (architecture-review-gpu-probe-2026-10-19.md).

    gpu_probe.py                 the inventory, as JSON, on stdout
    gpu_probe.py write <file>    into <file> (0644, replaced whole)
    gpu_probe.py kinds <file>    the kinds it lists (nvidia, amd, intel), one per line

The setup runs it in the container, piped in, right after the container
starts with its GPUs (probe_container_gpus).

What counts is what reached this machine: the GPUs nvidia-smi lists (in an
LXD container, the ones it was given) and the device nodes in /dev. sysfs
shows every device of the host, so a node's vendor is looked up by the
node's name, never by walking sysfs alone.

    {
      "nvidia": [{"name": "NVIDIA GeForce RTX 2060", "compute_capability": [7, 5]}],
      "amd": [{"render_node": "/dev/dri/renderD129", "gfx": "gfx1100"}],
      "intel": [{"render_node": "/dev/dri/renderD130"}],
      "intel_npu": ["/dev/accel/accel0"]
    }

An AMD GPU's gfx is null when the kernel's KFD (what ROCm runs on) does not
list it.
"""

from __future__ import annotations

import csv
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

NVIDIA_VENDOR = "0x10de"
AMD_VENDOR = "0x1002"
INTEL_VENDOR = "0x8086"
KINDS = ("nvidia", "amd", "intel")


def nvidia_gpus() -> list[dict]:
    """The NVIDIA GPUs nvidia-smi lists, with their compute capability."""
    try:
        output = subprocess.run(
            ["nvidia-smi", "--query-gpu=name,compute_cap", "--format=csv,noheader,nounits"],
            capture_output=True,
            text=True,
            timeout=60,
            check=True,
        ).stdout
    except (OSError, subprocess.SubprocessError):
        return []
    gpus = []
    for row in csv.reader(output.splitlines()):
        if len(row) < 2:
            continue
        major, _, minor = row[-1].strip().partition(".")
        if not major.isdigit() or not (minor or "0").isdigit():
            continue
        gpus.append({"name": row[0].strip(), "compute_capability": [int(major), int(minor or 0)]})
    return gpus


def nodes(root: Path, directory: str, prefix: str, sysfs_class: str) -> list[tuple[str, str]]:
    """(node, vendor) of the nodes in /dev/<directory> named <prefix>N, in the
    order of N, the vendor read from /sys/class/<sysfs_class>/<name>."""
    try:
        names = [entry.name for entry in os.scandir(root / "dev" / directory) if entry.name.startswith(prefix)]
    except OSError:
        return []
    found = []
    for name in sorted(names, key=lambda value: (len(value), value)):
        try:
            vendor = (root / "sys/class" / sysfs_class / name / "device/vendor").read_text().strip().lower()
        except OSError:
            continue
        found.append((f"/dev/{directory}/{name}", vendor))
    return found


def gfx_name(version: int) -> str:
    """KFD's gfx_target_version (major*10000 + minor*100 + stepping) as the
    gfx name ROCm builds are made for: 110000 is gfx1100, 90010 gfx90a."""
    return f"gfx{version // 10000}{(version // 100) % 100:x}{version % 100:x}"


def kfd_gfx_by_render_minor(root: Path) -> dict[int, str]:
    """The gfx of each GPU KFD lists, by the minor number of its render node."""
    targets: dict[int, str] = {}
    try:
        topology = list((root / "sys/class/kfd/kfd/topology/nodes").iterdir())
    except OSError:
        return targets
    for node in topology:
        try:
            properties = dict(
                line.split(None, 1) for line in (node / "properties").read_text().splitlines() if " " in line
            )
            version = int(properties.get("gfx_target_version", "0"))
            minor = int(properties.get("drm_render_minor", "0"))
        except (OSError, ValueError):
            continue
        if version and minor:
            targets[minor] = gfx_name(version)
    return targets


def probe(root: Path = Path("/"), nvidia: list[dict] | None = None) -> dict:
    """The inventory of the machine whose / is <root>."""
    render = nodes(root, "dri", "renderD", "drm")
    gfx = kfd_gfx_by_render_minor(root)
    return {
        "nvidia": nvidia_gpus() if nvidia is None else nvidia,
        "amd": [
            {"render_node": node, "gfx": gfx.get(int(node.rsplit("renderD", 1)[1]))}
            for node, vendor in render
            if vendor == AMD_VENDOR
        ],
        "intel": [{"render_node": node} for node, vendor in render if vendor == INTEL_VENDOR],
        "intel_npu": [node for node, vendor in nodes(root, "accel", "accel", "accel") if vendor == INTEL_VENDOR],
    }


def kinds(inventory: dict) -> list[str]:
    """The kinds of GPU the inventory lists; an Intel NPU counts as intel."""
    present = {kind for kind in KINDS if inventory.get(kind)}
    if inventory.get("intel_npu"):
        present.add("intel")
    return [kind for kind in KINDS if kind in present]


def write(inventory: dict, path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile("w", dir=path.parent, prefix=f".{path.name}.", delete=False) as file:
        json.dump(inventory, file, indent=2, sort_keys=True)
        file.write("\n")
    os.chmod(file.name, 0o644)
    os.replace(file.name, path)


def main(argv: list[str]) -> int:
    if not argv:
        json.dump(probe(), sys.stdout, indent=2, sort_keys=True)
        print()
        return 0
    if argv[0] == "write" and len(argv) == 2:
        write(probe(), Path(argv[1]))
        return 0
    if argv[0] == "kinds" and len(argv) == 2:
        for kind in kinds(json.loads(Path(argv[1]).read_text())):
            print(kind)
        return 0
    print(__doc__.split("\n\n")[1], file=sys.stderr)
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
