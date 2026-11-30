#!/usr/bin/env python3
"""Whether an LXD container already has the GPU devices the setup would give it.

    lxc query /1.0/instances/<name> | python3 scripts/setup/lxd_gpu_devices.py same [<id> ...]

Exits 0 when the container's own devices named `gpu`, `gpu1` … `gpu127`
(the names `sync_lxd_gpu_devices` in setup/host/40-lxd.sh writes and
`cleanup_lxd_gpu_devices_from` removes) are exactly what it would write for the
ids, in order (the ids `gpu_attach_plan.py` prints): `gpu` for the first, `gpuN`
for the next, each a physical GPU with that id and mode 0666. Exits 1 when
anything differs, so the setup stops the container and writes them again only
then (lxd-keep-running-2026-11-30.md). With no id, it is the same when there is no such
device.
"""
import json
import re
import sys

NAME = re.compile(r"gpu(?:[1-9]\d?|1[01]\d|12[0-7])?")


def wanted(ids):
    devices = {}
    for index, device_id in enumerate(ids):
        device = {"type": "gpu", "gputype": "physical", "mode": "0666"}
        if device_id:
            device["id"] = device_id
        devices["gpu" if index == 0 else f"gpu{index}"] = device
    return devices


def present(instance):
    devices = instance.get("devices") or {}
    return {name: dict(device) for name, device in devices.items() if NAME.fullmatch(name)}


def same(instance, ids):
    return present(instance) == wanted(ids)


def main(argv):
    if len(argv) < 2 or argv[1] != "same":
        raise SystemExit(__doc__)
    instance = json.load(sys.stdin)
    return 0 if same(instance, argv[2:]) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
