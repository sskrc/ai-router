#!/usr/bin/env python3
"""Fetch a set of models.json into the model directory, each file checked
against its pinned size and sha256 (chat-features-2026-10-22.md F1).

    fetch_models.py --set kokoro [--set separator ...] --dest /var/lib/rag-system/ai-models

The setup runs it as root before the AI units start; the services read the
files from the directory (AI_MODEL_DIR) and fetch nothing themselves. A file
already in place and of its sha256 is kept. A download goes to a temporary
name beside its place and is renamed only once it is whole and checked, so an
interrupted run leaves nothing a service would take for the model. An
archive is unpacked into its path only after its own check, and no member
may lead outside it.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import sys
import tempfile
import urllib.request
import zipfile
from pathlib import Path

MANIFEST = Path(__file__).resolve().with_name("models.json")
CHUNK = 1024 * 1024
# The marker an unpacked archive leaves: the sha256 it was unpacked from.
UNPACKED_MARKER = ".fetched-sha256"


def log(message: str) -> None:
    print(f"[ai-worker models] {message}", flush=True)


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(CHUNK), b""):
            digest.update(chunk)
    return digest.hexdigest()


def load_set(name: str, manifest: Path = MANIFEST) -> list[dict]:
    sets = json.loads(manifest.read_text(encoding="utf-8"))["sets"]
    if name not in sets:
        raise SystemExit(f"no set {name!r} in {manifest.name} (sets: {', '.join(sorted(sets))})")
    files = sets[name]["files"]
    for entry in files:
        path = Path(entry["path"])
        if path.is_absolute() or ".." in path.parts:
            raise SystemExit(f"{manifest.name}: {entry['path']} is not a path inside the model directory")
        if not entry["url"].startswith("https://"):
            raise SystemExit(f"{manifest.name}: {entry['path']} is not fetched over https")
    return files


def download(url: str, target: Path, size: int, sha256: str) -> None:
    """`url` to `target` when it is `size` bytes of `sha256`; nothing at
    `target` otherwise."""
    target.parent.mkdir(parents=True, exist_ok=True)
    handle, partial = tempfile.mkstemp(prefix=f".{target.name}.", dir=target.parent)
    try:
        digest, received = hashlib.sha256(), 0
        with os.fdopen(handle, "wb") as out, urllib.request.urlopen(url, timeout=60) as response:
            while chunk := response.read(CHUNK):
                received += len(chunk)
                if received > size:
                    raise SystemExit(f"{url}: more than the {size} bytes pinned")
                digest.update(chunk)
                out.write(chunk)
        if received != size or digest.hexdigest() != sha256:
            raise SystemExit(f"{url}: {received} bytes of sha256 {digest.hexdigest()}, not the pinned {size} bytes of {sha256}")
        os.chmod(partial, 0o644)
        os.replace(partial, target)
    finally:
        if os.path.exists(partial):
            os.unlink(partial)


def unpack(archive: Path, member_root: str, dest: Path, sha256: str, empty_files: list[str]) -> None:
    """The members under `member_root/` of `archive` into `dest`, which is
    replaced whole."""
    staging = Path(tempfile.mkdtemp(prefix=f".{dest.name}.", dir=dest.parent))
    try:
        with zipfile.ZipFile(archive) as zipped:
            for member in zipped.infolist():
                parts = Path(member.filename).parts
                if not parts or parts[0] != member_root or len(parts) == 1:
                    continue
                relative = Path(*parts[1:])
                if relative.is_absolute() or ".." in relative.parts:
                    raise SystemExit(f"{archive.name}: {member.filename} leads outside the archive's directory")
                out = staging / relative
                if member.is_dir():
                    out.mkdir(parents=True, exist_ok=True)
                    continue
                out.parent.mkdir(parents=True, exist_ok=True)
                with zipped.open(member) as source, out.open("wb") as target:
                    shutil.copyfileobj(source, target, CHUNK)
        for name in empty_files:
            (staging / name).touch()
        (staging / UNPACKED_MARKER).write_text(sha256 + "\n", encoding="utf-8")
        for path in [staging, *staging.rglob("*")]:
            os.chmod(path, 0o755 if path.is_dir() else 0o644)
        if dest.exists():
            shutil.rmtree(dest)
        os.replace(staging, dest)
    finally:
        if staging.exists():
            shutil.rmtree(staging)


def fetch(files: list[dict], dest: Path, cache: Path) -> None:
    for entry in files:
        target = dest / entry["path"]
        if "unzip" in entry:
            marker = target / UNPACKED_MARKER
            if marker.is_file() and marker.read_text(encoding="utf-8").strip() == entry["sha256"]:
                log(f"{entry['path']}: in place")
                continue
            # The archive is needed only until it is unpacked (UniDic's is half
            # a gigabyte).
            archive = cache / Path(entry["url"]).name
            log(f"{entry['path']}: fetching {entry['url']} ({entry['bytes']} bytes)")
            download(entry["url"], archive, entry["bytes"], entry["sha256"])
            try:
                log(f"{entry['path']}: unpacking")
                target.parent.mkdir(parents=True, exist_ok=True)
                unpack(archive, entry["unzip"], target, entry["sha256"], entry.get("empty_files", []))
            finally:
                archive.unlink(missing_ok=True)
            continue
        if target.is_file() and target.stat().st_size == entry["bytes"] and sha256_of(target) == entry["sha256"]:
            log(f"{entry['path']}: in place")
            continue
        log(f"{entry['path']}: fetching {entry['url']} ({entry['bytes']} bytes)")
        download(entry["url"], target, entry["bytes"], entry["sha256"])


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--set", required=True, action="append", help="a set of models.json to fetch (more than one: each in turn)")
    parser.add_argument("--dest", required=True, type=Path, help="the model directory (AI_MODEL_DIR)")
    args = parser.parse_args(argv)
    # Where an archive is downloaded to before it is unpacked.
    cache = args.dest / ".cache"
    cache.mkdir(parents=True, exist_ok=True)
    for name in args.set:
        files = load_set(name)
        fetch(files, args.dest, cache)
        log(f"{name}: {len(files)} file(s) in place under {args.dest}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
