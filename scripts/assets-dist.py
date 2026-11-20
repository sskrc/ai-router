#!/usr/bin/env python3
"""The assets that are not in git, from GitHub Releases (and Hugging Face for
the models): the native stack (llama.cpp / whisper.cpp builds, their sources,
the models; native-stack.manifest.json, whose release is this repository's
own), in one manifest format (architecture-review-assets-dist-2026-10-18.md has
the design this tool came from).

A manifest lists bundles (a directory, archived on its own, tagged with the
component, machine and backend it is for) and files (one file, fetched from
its URL, or one asset of a release as it is: an npm package's tarball that pnpm
reads as `file:`). A node takes only the bundles its selection names: an x86_64
machine without a GPU takes the CPU builds, not the CUDA, ROCm and arm64 ones.

  assets-dist.py fetch  <manifest> [--select key=v1,v2 ...] --cache DIR
      download the selected bundles and files into DIR (named by sha256)
  assets-dist.py unpack <manifest> [--select ...] --cache DIR --into ROOT
      put them under ROOT (a bundle whose marker has its sha256 is left)
  assets-dist.py ensure <manifest> [--select ...] [--into ROOT]
      fetch + unpack, for a working tree (ROOT: the manifest's own `root`)
  assets-dist.py verify <manifest> [--select ...] [--into ROOT]
  assets-dist.py pack   <manifest> --tag TAG     archive the bundles' dirs
  assets-dist.py upload <manifest>               the packed archives, to the tag
  assets-dist.py pin    <manifest> NAME --tag TAG
      a bundle another repository releases (its own `repo`): point it at that
      repository's release TAG, with the asset's size and sha256

A bundle with its own `repo` and `release_tag` comes from that repository's
release, not the manifest's: a component built and released by another
project. A file with an `asset` is one asset of a release (the manifest's
`repo` and `release_tag`, or its own). `pack` and `upload` leave both alone;
`pin` moves either to another of its releases.

A private repository is read with `gh` when it is signed in, else with
GITHUB_TOKEN / GH_TOKEN, which goes to curl in a 0600 header file, never on
the command line (/proc/<pid>/cmdline; security-review-2026-10-06.md SR-81).
"""
import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
# A GitHub release asset may be 2 GiB at most.
PART_SIZE = 1900 * 1024 * 1024
MARKER = ".bundle-sha256"


def log(message):
    print(f"[assets-dist] {message}", file=sys.stderr, flush=True)


def die(message):
    log(f"ERROR: {message}")
    raise SystemExit(1)


def sha256_of(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def load(manifest):
    path = Path(manifest)
    data = json.loads(path.read_text())
    if data.get("version") != 2:
        die(f"{path}: version 2 の manifest ではありません")
    return path, data


def parse_selection(items):
    selection = {}
    for item in items or []:
        key, _, values = item.partition("=")
        if not key or not values:
            die(f"--select は key=v1,v2 の形です: {item}")
        selection.setdefault(key, set()).update(v for v in values.split(",") if v)
    return selection


def selected(entries, selection):
    """The entries every selector admits. An entry without the key (a source
    bundle has no backend) is for any value of it."""
    chosen = []
    for entry in entries:
        if all(key not in entry or entry[key] in values for key, values in selection.items()):
            chosen.append(entry)
    return chosen


# ----------------------------------------------------------------- download

def github_token_header():
    token = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")
    if not token:
        return None
    handle, path = tempfile.mkstemp(prefix="github-auth-header.")
    with os.fdopen(handle, "w") as out:
        out.write(f"Authorization: Bearer {token}\n")
    return path


def gh_ready():
    if not shutil.which("gh"):
        return False
    return subprocess.run(["gh", "auth", "status"], capture_output=True).returncode == 0


def download_release_asset(repo, tag, name, out):
    if gh_ready():
        log(f"ダウンロード中 (gh): {name}")
        subprocess.run(["gh", "release", "download", tag, "-R", repo, "-p", name, "-O", str(out), "--clobber"], check=True)
        return
    header = github_token_header()
    auth = ["-H", f"@{header}"] if header else []
    try:
        listing = subprocess.run(
            ["curl", "-fsSL", *auth, f"https://api.github.com/repos/{repo}/releases/tags/{tag}"],
            check=True, capture_output=True, text=True,
        ).stdout
        ids = [asset["id"] for asset in json.loads(listing)["assets"] if asset["name"] == name]
        if not ids:
            die(f"リリース {tag} にアセット {name} がありません")
        log(f"ダウンロード中 (curl): {name}")
        progress = [] if sys.stderr.isatty() else ["--no-progress-meter"]
        subprocess.run(
            ["curl", "-fL", "--retry", "3", *progress, *auth, "-H", "Accept: application/octet-stream",
             "-o", str(out), f"https://api.github.com/repos/{repo}/releases/assets/{ids[0]}"],
            check=True,
        )
    finally:
        if header:
            os.unlink(header)


def download_url(url, out):
    log(f"ダウンロード中: {url}")
    progress = [] if sys.stderr.isatty() else ["--no-progress-meter"]
    subprocess.run(["curl", "-fL", "--retry", "3", *progress, "-o", str(out), url], check=True)


def cached(cache, entry, suffix):
    return Path(cache) / f"{entry['sha256']}{suffix}"


def release_of(data, bundle):
    """The repository and tag a bundle is released under: its own, for one
    another project releases, else the manifest's."""
    return bundle.get("repo", data["repo"]), bundle.get("release_tag", data["release_tag"])


def fetch_bundle(data, bundle, cache):
    target = cached(cache, bundle, ".tar.gz")
    repo, tag = release_of(data, bundle)
    if target.exists():
        return target
    partial = target.with_name(target.name + ".partial")
    parts = bundle.get("parts") or []
    if parts:
        with open(partial, "wb") as joined:
            for part in parts:
                piece = partial.with_name(part["name"])
                download_release_asset(repo, tag, part["name"], piece)
                if sha256_of(piece) != part["sha256"]:
                    die(f"sha256 が合いません: {part['name']}")
                with open(piece, "rb") as handle:
                    shutil.copyfileobj(handle, joined, 1 << 20)
                piece.unlink()
    else:
        download_release_asset(repo, tag, bundle["name"], partial)
    if sha256_of(partial) != bundle["sha256"]:
        partial.unlink()
        die(f"sha256 が合いません: {bundle['name']}")
    partial.rename(target)
    return target


def file_in_cache(cache, entry):
    """Where the cache holds a file: by its sha256, or as the bundle of the same
    sha256 (a file that is the very archive of a bundle, such as the FM
    viewer's source bundle served for download beside the tree it is unpacked
    into, is one download and one cached copy)."""
    for suffix in (".tar.gz", ""):
        path = cached(cache, entry, suffix)
        if path.exists():
            return path
    return cached(cache, entry, "")


def fetch_file(data, entry, cache):
    target = file_in_cache(cache, entry)
    if target.exists():
        return target
    partial = target.with_name(target.name + ".partial")
    if "asset" in entry:
        repo, tag = release_of(data, entry)
        download_release_asset(repo, tag, entry["asset"], partial)
    else:
        download_url(entry["url"], partial)
    if sha256_of(partial) != entry["sha256"]:
        partial.unlink()
        die(f"sha256 が合いません: {entry.get('asset') or entry['url']}")
    partial.rename(target)
    return target


def cmd_fetch(args):
    _, data = load(args.manifest)
    selection = parse_selection(args.select)
    Path(args.cache).mkdir(parents=True, exist_ok=True)
    for bundle in selected(data["bundles"], selection):
        print(fetch_bundle(data, bundle, args.cache))
    for entry in selected(data.get("files", []), selection):
        print(fetch_file(data, entry, args.cache))


# ------------------------------------------------------------------- unpack

def unpack_bundle(bundle, archive, root):
    target = Path(root) / bundle["dir"]
    marker = target / MARKER
    if marker.exists() and marker.read_text().strip() == bundle["sha256"]:
        return False
    staging = target.with_name(target.name + ".unpacking")
    shutil.rmtree(staging, ignore_errors=True)
    staging.mkdir(parents=True)
    unpacked_at = time.time()

    def arrive(member, path):
        # Nothing outside the bundle's directory, no device, no set-uid bit.
        # The files take the time they arrive here, not the archive's: a
        # reproducible release stamps every file with one fixed time (0), and
        # a server's validators (size and time) would call a changed file of
        # the same size unchanged (bundle-zero-mtime-stale-cache-2026-10-29.md).
        return tarfile.data_filter(member, path).replace(mtime=unpacked_at, deep=False)

    with tarfile.open(archive) as tar:
        tar.extractall(staging, filter=arrive)
    (staging / MARKER).write_text(bundle["sha256"] + "\n")
    if target.exists() or target.is_symlink():
        old = target.with_name(target.name + ".old")
        shutil.rmtree(old, ignore_errors=True)
        target.rename(old)
        staging.rename(target)
        shutil.rmtree(old, ignore_errors=True)
    else:
        target.parent.mkdir(parents=True, exist_ok=True)
        staging.rename(target)
    log(f"展開しました: {bundle['dir']}")
    return True


def place_file(entry, source, root):
    target = Path(root) / entry["path"]
    marker = target.with_name(target.name + ".sha256")
    if target.exists() and marker.exists() and marker.read_text().strip() == entry["sha256"]:
        return False
    target.parent.mkdir(parents=True, exist_ok=True)
    tmp = target.with_name(target.name + ".placing")
    tmp.unlink(missing_ok=True)
    try:
        # The same disk as the cache: a link, not a second copy of the model.
        os.link(source, tmp)
    except OSError:
        shutil.copyfile(source, tmp)
    os.replace(tmp, target)
    marker.write_text(entry["sha256"] + "\n")
    log(f"置きました: {entry['path']}")
    return True


def cmd_unpack(args):
    _, data = load(args.manifest)
    selection = parse_selection(args.select)
    root = Path(args.into)
    root.mkdir(parents=True, exist_ok=True)
    for bundle in selected(data["bundles"], selection):
        archive = cached(args.cache, bundle, ".tar.gz")
        if not archive.exists():
            die(f"キャッシュにありません: {bundle['name']} ({archive})")
        unpack_bundle(bundle, archive, root)
    # After the bundles: a source bundle replaced as a whole takes the models in it.
    for entry in selected(data.get("files", []), selection):
        source = file_in_cache(args.cache, entry)
        if not source.exists():
            die(f"キャッシュにありません: {entry['path']} ({source})")
        place_file(entry, source, root)


def default_root(data):
    return REPO_ROOT / data.get("root", ".")


def cmd_ensure(args):
    _, data = load(args.manifest)
    args.into = args.into or str(default_root(data))
    args.cache = args.cache or str(REPO_ROOT / ".assets-cache")
    cmd_fetch(argparse.Namespace(manifest=args.manifest, select=args.select, cache=args.cache))
    cmd_unpack(args)


def cmd_verify(args):
    _, data = load(args.manifest)
    root = Path(args.into or default_root(data))
    selection = parse_selection(args.select)
    stale = []
    for bundle in selected(data["bundles"], selection):
        marker = root / bundle["dir"] / MARKER
        if not marker.exists() or marker.read_text().strip() != bundle["sha256"]:
            stale.append(bundle["dir"])
    for entry in selected(data.get("files", []), selection):
        marker = root / (entry["path"] + ".sha256")
        if not marker.exists() or marker.read_text().strip() != entry["sha256"]:
            stale.append(entry["path"])
    for item in stale:
        print(f"NG {item}")
    if stale:
        raise SystemExit(1)
    print("OK")


# --------------------------------------------------------------- pack/upload

def dist_dir(manifest_path):
    return manifest_path.parent / ".assets-dist" / manifest_path.stem


def cmd_pack(args):
    path, data = load(args.manifest)
    root = default_root(data)
    out = dist_dir(path)
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    for bundle in data["bundles"]:
        if "repo" in bundle:
            # released by its own project: pin moves it
            continue
        source = root / bundle["dir"]
        if not source.is_dir():
            die(f"ありません: {source}")
        archive = out / bundle["name"]
        log(f"固めています: {bundle['dir']}")
        # Not in the bundle: what `exclude` names (the models, which are files
        # of their own) and the markers an earlier unpack left.
        excluded = set(bundle.get("exclude", []))

        def keep(info):
            name = info.name
            if name in excluded or name.removesuffix(".sha256") in excluded or Path(name).name in (MARKER, ".dist-release"):
                return None
            return info

        with tarfile.open(archive, "w:gz", compresslevel=6) as tar:
            for entry in sorted(source.iterdir()):
                tar.add(entry, arcname=entry.name, filter=keep)
        bundle["size"] = archive.stat().st_size
        bundle["sha256"] = sha256_of(archive)
        bundle["parts"] = []
        if bundle["size"] > PART_SIZE:
            with open(archive, "rb") as handle:
                index = 0
                while chunk := handle.read(PART_SIZE):
                    part = out / f"{bundle['name']}.part{index:02d}"
                    part.write_bytes(chunk)
                    bundle["parts"].append({"name": part.name, "size": len(chunk), "sha256": sha256_of(part)})
                    index += 1
            archive.unlink()
    packed = {bundle["name"]: bundle for bundle in data["bundles"] if "repo" not in bundle}
    for entry in data.get("files", []):
        if "repo" not in entry and entry.get("asset") in packed:
            # a file that is the archive of a bundle of this manifest (the FM
            # viewer's source bundle, served for download): the bundle's bytes
            if packed[entry["asset"]]["parts"]:
                die(f"{entry['asset']} は分割された束で、そのままの 1 ファイルとしては置けません")
            entry["size"] = packed[entry["asset"]]["size"]
            entry["sha256"] = packed[entry["asset"]]["sha256"]
            continue
        if "asset" in entry:
            # released by its own project: pin moves it
            continue
        local = root / entry["path"]
        if local.exists():
            entry["size"] = local.stat().st_size
            entry["sha256"] = sha256_of(local)
    data["release_tag"] = args.tag
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n")
    log(f"{path} を書きました (tag={args.tag})")


def cmd_upload(args):
    path, data = load(args.manifest)
    if not shutil.which("gh"):
        die("upload には gh が要ります")
    out = dist_dir(path)
    assets = sorted(str(p) for p in out.iterdir())
    if not assets:
        die(f"{out} にアーカイブがありません。先に pack を流してください")
    repo, tag = data["repo"], data["release_tag"]
    if subprocess.run(["gh", "release", "view", tag, "-R", repo], capture_output=True).returncode != 0:
        log(f"リリース {tag} を作ります ({repo})")
        subprocess.run(["gh", "release", "create", tag, "-R", repo, "--title", f"{path.stem} {tag}",
                        "--notes", f"{path.name} の束。scripts/assets-dist.py が取ります。", *assets], check=True)
    else:
        log(f"リリース {tag} に {len(assets)} 個を上げます")
        subprocess.run(["gh", "release", "upload", tag, "-R", repo, "--clobber", *assets], check=True)
    log(f"https://github.com/{repo}/releases/tag/{tag}")


def cmd_pin(args):
    path, data = load(args.manifest)
    entry = next((b for b in data["bundles"] if b["name"] == args.name), None)
    if entry is None:
        entry = next((f for f in data.get("files", []) if f.get("asset") == args.name), None)
    if entry is None:
        die(f"{path} に束 {args.name} がありません")
    if "repo" not in entry and "asset" not in entry:
        die(f"{args.name} はこの manifest のリリースの束です (pack で作る)。pin は別のリポジトリの束だけ")
    repo, _ = release_of(data, entry)
    with tempfile.TemporaryDirectory() as tmp:
        archive = Path(tmp) / args.name
        download_release_asset(repo, args.tag, args.name, archive)
        entry["release_tag"] = args.tag
        entry["size"] = archive.stat().st_size
        entry["sha256"] = sha256_of(archive)
        if "parts" in entry:
            entry["parts"] = []
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n")
    log(f"{path}: {args.name} を {repo} の {args.tag} にしました (sha256 {entry['sha256']})")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    for name, handler in [("fetch", cmd_fetch), ("unpack", cmd_unpack), ("ensure", cmd_ensure),
                          ("verify", cmd_verify), ("pack", cmd_pack), ("upload", cmd_upload), ("pin", cmd_pin)]:
        command = commands.add_parser(name)
        command.add_argument("manifest")
        command.set_defaults(handler=handler)
        if name in ("fetch", "unpack", "ensure", "verify"):
            command.add_argument("--select", action="append", default=[], metavar="KEY=V1,V2")
        if name in ("fetch", "unpack", "ensure"):
            command.add_argument("--cache", required=name != "ensure")
        if name in ("unpack", "ensure", "verify"):
            command.add_argument("--into", required=name == "unpack")
        if name == "pin":
            command.add_argument("name")
        if name in ("pack", "pin"):
            command.add_argument("--tag", required=True)
    args = parser.parse_args()
    args.handler(args)


if __name__ == "__main__":
    main()
