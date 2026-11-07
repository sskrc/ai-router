#!/usr/bin/env python3
"""The screen packages this repository takes from another repository's Release
(today @sskrc/ui-kit, from sskrc/ui-kit), as the package.json files name them:
from the `files` rows of the manifests at the root (ui-kit-assets.manifest.json)
whose asset is a package's tarball (`sskrc-<name>-<version>.tgz`), the one table
(docs/setup.md says how a new version is taken).

An app of the workspace that uses one names it by its version
(`"@sskrc/ui-kit": "0.2.0"`), which is also what a package of this repository
says of it in the tarball `pnpm pack` writes (chat-ui's, to the apps that take
chat-ui). The root package.json's `pnpm.overrides` points the name at the
tarball scripts/assets-dist.py puts under vendor/. A version raised in the
manifest (its row's `path` and `asset`, then `assets-dist.py pin`) moves both by

  scripts/vendor-packages.py write      write them into the package.json files
  scripts/vendor-packages.py check      exit 1 when they are not what the manifests say

then `corepack pnpm install` (the lock follows, with the tarball's sha512).
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TOP = ROOT / "package.json"
TARBALL = re.compile(r"sskrc-(.+)-(\d+\.\d+\.\d+)\.tgz")
SECTIONS = ("dependencies", "devDependencies", "peerDependencies")


def table():
    """{package name: (version, tarball path from the root)}, from the manifests' files."""
    found = {}
    for manifest in sorted(ROOT.glob("*.manifest.json")):
        for entry in json.loads(manifest.read_text()).get("files", []):
            match = TARBALL.fullmatch(entry.get("asset", ""))
            if match:
                found["@sskrc/" + match.group(1)] = (match.group(2), entry["path"])
    return found


def apps():
    return sorted(ROOT.glob("apps/*/package.json"))


def main():
    mode = sys.argv[1] if len(sys.argv) == 2 else ""
    if mode not in ("write", "check"):
        raise SystemExit(__doc__)
    packages = table()
    if not packages:
        raise SystemExit("no manifest at the root has a package's tarball")
    top = json.loads(TOP.read_text())
    overrides = top.setdefault("pnpm", {}).setdefault("overrides", {})
    wrong = []
    for name, (_, path) in packages.items():
        if overrides.get(name) != "file:" + path:
            wrong.append(f"package.json pnpm.overrides {name}: {overrides.get(name)!r}, not 'file:{path}'")
            overrides[name] = "file:" + path
    # An override of the vendor/ directory that no manifest has a tarball for.
    for name in [n for n, v in overrides.items() if isinstance(v, str) and v.startswith("file:vendor/") and n not in packages]:
        wrong.append(f"package.json pnpm.overrides {name}: no manifest has its tarball")
        del overrides[name]
    changed = {}
    for path in apps():
        app = json.loads(path.read_text())
        for section in SECTIONS:
            for name, spec in app.get(section, {}).items():
                if name in packages and spec != packages[name][0]:
                    wrong.append(f"{path.relative_to(ROOT)} {section} {name}: {spec!r}, not {packages[name][0]!r}")
                    app[section][name] = packages[name][0]
                    changed[path] = app
    if mode == "check":
        if wrong:
            print("\n".join(wrong), file=sys.stderr)
            print("run scripts/vendor-packages.py write", file=sys.stderr)
            raise SystemExit(1)
        print("OK")
        return
    TOP.write_text(json.dumps(top, indent=2, ensure_ascii=False) + "\n")
    for path, app in changed.items():
        path.write_text(json.dumps(app, indent=2, ensure_ascii=False) + "\n")
    print("\n".join(wrong) or "nothing to write")


if __name__ == "__main__":
    main()
