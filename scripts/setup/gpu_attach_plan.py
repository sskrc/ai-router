#!/usr/bin/env python3
"""ENABLE_GPU の値を LXD の CDI デバイス ID (nvidia.com/gpu=... など) の一覧に正規化して 1 行ずつ出力する。
auto の場合は lxc query /1.0/resources から検出する。
使い方: python3 scripts/setup/gpu_attach_plan.py "<ENABLE_GPU の値>"

ai-router-setup.sh から呼ばれる (元は同スクリプト内のヒアドキュメント)。
"""
import json
import re
import subprocess
import sys

raw = sys.argv[1].strip()
AUTO_SENTINEL = "__auto__"


def vendor_domain_from_card(card):
    vendor_id = str(card.get("vendor_id") or "").strip().lower()
    vendor_name = str(card.get("vendor") or "").strip().lower()

    if vendor_id == "10de" or "nvidia" in vendor_name:
        return "nvidia.com"
    if (
        vendor_id in {"1002", "1022"}
        or "advanced micro devices" in vendor_name
        or re.search(r"\bamd\b", vendor_name)
        or re.search(r"\bati\b", vendor_name)
    ):
        return "amd.com"
    if vendor_id == "8086" or "intel" in vendor_name:
        return "intel.com"
    return None


def auto_cdi_device_ids():
    try:
        resources = json.loads(subprocess.check_output(["lxc", "query", "/1.0/resources"], text=True))
    except Exception:
        raise SystemExit("ENABLE_GPU=auto requires lxc query /1.0/resources")

    gpus = resources.get("gpu")
    cards = gpus.get("cards") if isinstance(gpus, dict) else []
    devices = []
    seen = set()

    for card in cards:
        if not isinstance(card, dict):
            continue
        vendor_domain = vendor_domain_from_card(card)
        if not vendor_domain:
            vendor_label = card.get("vendor") or card.get("vendor_id") or "unknown"
            print(f"warning: skipping unsupported GPU vendor {vendor_label!r}", file=sys.stderr)
            continue

        device_id = f"{vendor_domain}/gpu=all"
        if device_id not in seen:
            seen.add(device_id)
            devices.append(device_id)

    return devices

def normalize_selector(value):
    if value is None:
        return None
    if isinstance(value, bool):
        return AUTO_SENTINEL if value else None
    if isinstance(value, int):
        return f"nvidia.com/gpu={value}"
    if isinstance(value, float):
        if value.is_integer():
            return f"nvidia.com/gpu={int(value)}"
        raise SystemExit("ENABLE_GPU must use whole numbers for GPU indexes")

    selector = str(value).strip()
    if not selector:
        return None

    lowered = selector.lower()
    if lowered in {"auto", "all", "true", "yes", "on"}:
        return AUTO_SENTINEL
    if lowered in {"false", "none", "off", "no"}:
        return None

    if selector.startswith("nvidia.com/gpu=GPU-"):
        return "nvidia.com/gpu=" + selector[len("nvidia.com/gpu=GPU-") :]
    if selector.startswith("GPU-"):
        return "nvidia.com/gpu=" + selector[len("GPU-") :]

    if selector.startswith(("nvidia.com/", "amd.com/", "intel.com/")):
        return selector

    if re.fullmatch(r"\d+", selector):
        return f"nvidia.com/gpu={selector}"

    return f"nvidia.com/gpu={selector}"

def extract_values(parsed):
    if isinstance(parsed, dict):
        if any(bool(parsed.get(key)) for key in ("all", "auto")):
            return [AUTO_SENTINEL]

        values = []
        for key in ("devices", "gpus", "gpu", "ids", "id"):
            value = parsed.get(key)
            if value is None:
                continue
            if isinstance(value, list):
                values.extend(value)
            else:
                values.append(value)

        if not values:
            if any(key in parsed for key in ("devices", "gpus", "gpu", "ids", "id")):
                return []
            raise SystemExit(
                "ENABLE_GPU JSON object must contain one of devices, gpus, gpu, ids, id, all, or auto"
            )
        return values

    if isinstance(parsed, list):
        return parsed

    return [parsed]

if not raw:
    sys.exit(0)

try:
    parsed = json.loads(raw)
except Exception as exc:
    if raw[:1] in "[{\"":
        raise SystemExit(f"ENABLE_GPU contains invalid JSON: {exc}") from exc
    if "," in raw:
        parsed = [part.strip() for part in raw.split(",") if part.strip()]
    else:
        parsed = raw

devices = []
seen = set()
auto_requested = False

for value in extract_values(parsed):
    selector = normalize_selector(value)
    if selector is None:
        continue
    if selector == AUTO_SENTINEL:
        auto_requested = True
        continue
    if selector not in seen:
        seen.add(selector)
        devices.append(selector)

if auto_requested:
    devices = auto_cdi_device_ids()

if not devices:
    sys.exit(0)

for device in devices:
    print(device)
