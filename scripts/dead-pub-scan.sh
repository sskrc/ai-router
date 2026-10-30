#!/usr/bin/env bash
# Lists the backend's pub items nothing uses.
#
# The backend is a lib crate whose modules are all `pub mod`, so rustc and
# clippy take every `pub` item for API and never call one dead. This copies
# the crate, narrows `pub` to `pub(crate)`, adds `src/main.rs` and
# `src/bin/*` to the copy as public modules of the lib (so their `main` is a
# root, as in the real binaries), builds the lib, and prints what rustc's
# dead_code finds. Something only tests use shows up too: delete it or put it
# under `#[cfg(test)]`.
#
# Usage: scripts/dead-pub-scan.sh            (exit 1 when something is found)
#   DEAD_PUB_SCAN_TARGET=<dir>  cargo target dir for the copy (default: a temp dir)
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
crate="$repo/apps/backend-rs"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
work="$tmp"
target="${DEAD_PUB_SCAN_TARGET:-$tmp/target}"

# The copy keeps the repository's layout: the crates read files outside the
# backend with include_str! (../../deploy, ../../setup/constants.json,
# ../../scripts/setup/gpu_probe.py), since rag-core moved out (the workspace
# split, architecture-review-workspace-2026-10-19.md).
mkdir -p "$work/apps/backend-rs" "$work/scripts"
(cd "$crate" && tar --exclude=./target -cf - .) | (cd "$work/apps/backend-rs" && tar xf -)
cp -a "$repo/deploy" "$repo/setup" "$work/"
cp -a "$repo/scripts/setup" "$work/scripts/"
work="$work/apps/backend-rs"

python3 - "$work" <<'PY'
import glob, os, re, sys
root = sys.argv[1]
os.chdir(root)
for path in glob.glob("src/**/*.rs", recursive=True):
    if path.startswith("src/bin/") or path == "src/main.rs":
        continue
    text = open(path).read()
    narrowed = re.sub(
        r"^(\s*)pub (async fn|fn|struct|enum|const|static|type|trait|unsafe fn|use)\b",
        r"\1pub(crate) \2",
        text,
        flags=re.M,
    )
    if narrowed != text:
        open(path, "w").write(narrowed)
os.makedirs("src/__roots", exist_ok=True)
roots = {"main": "src/main.rs"}
for name in os.listdir("src/bin"):
    if name.endswith(".rs"):
        roots[re.sub(r"[^a-z0-9_]", "_", name[:-3])] = "src/bin/" + name
for module, path in roots.items():
    text = open(path).read()
    text = re.sub(r"(?<![:\w])fs::", "crate::", text)
    text = re.sub(r"\bfn main\(", "pub fn root_main(", text, count=1)
    open(f"src/__roots/{module}.rs", "w").write("#![allow(unused, dead_code)]\n" + text)
with open("src/lib.rs", "a") as lib:
    lib.write("\npub mod __roots {\n" + "".join(f"    pub mod {m};\n" for m in roots) + "}\n")
PY

findings="$(
  cd "$work" && CARGO_TARGET_DIR="$target" cargo build --lib --quiet 2>&1 \
    | grep -E '^(warning|error)' -A3 \
    | grep -E '^(warning|error)|-->' \
    | paste -d' ' - - \
    | grep -v '__roots\|generated' \
    | sed -E 's/ +--> / @ /' \
    | sort || true
)"
if [[ -n "$findings" ]]; then
  printf '%s\n' "$findings"
  exit 1
fi
echo "no unused pub items"
