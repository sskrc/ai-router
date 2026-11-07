#!/usr/bin/env python3
"""The screen packages this repository takes from another repository's Release
(today @sskrc/ui-kit, from sskrc/ui-kit), as the package.json files name them:
from the `files` rows of the manifests at the root (ui-kit-assets.manifest.json)
whose asset is a package's tarball (`sskrc-<name>-<version>.tgz`), the one table
(docs/setup.md says how a new version is taken).

An app of a workspace that uses one names it by its version
(`"@sskrc/ui-kit": "0.2.0"`), which is also what a package of this repository
says of it in the tarball `pnpm pack` writes (chat-ui's, to the apps that take
chat-ui). The package.json at the root of each workspace (this one's, and
`chat/`'s, a workspace of its own: chat-product-split-2026-11-07.md C0) has a
`pnpm.overrides` that points the name at the tarball scripts/assets-dist.py puts
under vendor/ (from `chat/`, `file:../vendor/...`). A version raised in the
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
# The workspaces: (the directory of its package.json, how a path from the root of
# this repository reads from there). `chat/` is a tree of a repository of its own
# in the making (D1), which reads vendor/ from the one above it until then.
WORKSPACES = [(ROOT, ""), (ROOT / "chat", "../")]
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


def apps(workspace):
    return sorted(workspace.glob("apps/*/package.json"))


def main():
    mode = sys.argv[1] if len(sys.argv) == 2 else ""
    if mode not in ("write", "check"):
        raise SystemExit(__doc__)
    packages = table()
    if not packages:
        raise SystemExit("no manifest at the root has a package's tarball")
    wrong = []
    tops = {}
    changed = {}
    for workspace, back in WORKSPACES:
        top_path = workspace / "package.json"
        top = json.loads(top_path.read_text())
        tops[top_path] = top
        overrides = top.setdefault("pnpm", {}).setdefault("overrides", {})
        where = top_path.relative_to(ROOT)
        used = [json.loads(path.read_text()) for path in apps(workspace)]
        for name, (_, path) in packages.items():
            # A workspace that has no app of this package does not name it.
            if not any(name in app.get(section, {}) for app in used for section in SECTIONS):
                continue
            if overrides.get(name) != "file:" + back + path:
                wrong.append(f"{where} pnpm.overrides {name}: {overrides.get(name)!r}, not 'file:{back}{path}'")
                overrides[name] = "file:" + back + path
        # An override of the vendor/ directory that no manifest has a tarball for.
        for name in [n for n, v in overrides.items() if isinstance(v, str) and v.startswith(("file:vendor/", "file:../vendor/")) and n not in packages]:
            wrong.append(f"{where} pnpm.overrides {name}: no manifest has its tarball")
            del overrides[name]
        for path in apps(workspace):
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
    for top_path, top in tops.items():
        top_path.write_text(json.dumps(top, indent=2, ensure_ascii=False) + "\n")
    for path, app in changed.items():
        path.write_text(json.dumps(app, indent=2, ensure_ascii=False) + "\n")
    print("\n".join(wrong) or "nothing to write")


if __name__ == "__main__":
    main()
