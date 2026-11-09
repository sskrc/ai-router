#!/usr/bin/env bash
# Packs the crates that an app takes by a path dependency (ai-contract,
# ai-router-client, llm-wire) into one tarball, ai-router-crates-vX.Y.Z.tar.gz.
#
#   scripts/pack-crates.sh [OUT_DIR]       (default: dist-packages/)
#
# The tarball unpacks to ai-router/, laid out as this repository is (ai-contract
# reads deploy/ai-services.json by a relative path), and is its own workspace.
# The chat's crates (chat/: ai-host-contract and the rest) are not in it: they are
# released by the chat's repository, sskrc/ai-chat (D1 of
# chat-product-split-2026-11-07.md). v0.2.0 was the last tarball with
# ai-host-contract (ai-router-release-v0.3.0-2026-11-09.md).
#
#   ai-router/apps/backend-rs/Cargo.toml    workspace root (so a workspace around
#                                           the app does not claim the crates:
#                                           cargo stops looking for a root here)
#   ai-router/apps/backend-rs/Cargo.lock    the versions this tag locks, pruned
#                                           to what the three crates need
#   ai-router/apps/backend-rs/contract/         ai-contract
#   ai-router/apps/backend-rs/router/client/    ai-router-client (path dependency
#                                               on ../../contract)
#   ai-router/apps/backend-rs/llm-wire/         llm-wire, the wire of the LLM APIs
#                                               (path dependency on ../contract)
#   ai-router/deploy/ai-services.json       the table of the AI services
#
# The members' `version.workspace` / `lints.workspace` are written out, so each
# Cargo.toml reads the same alone. The bytes of one tag are the same each time
# (sorted names, mtime 0, no gzip name).
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
crates="$root/apps/backend-rs"
out="$(mkdir -p "${1:-$root/dist-packages}" && cd "${1:-$root/dist-packages}" && pwd)"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$crates/Cargo.toml" | head -1)"
rust_version="$(sed -n 's/^rust-version = "\(.*\)"$/\1/p' "$crates/Cargo.toml" | head -1)"
[ -n "$version" ] && [ -n "$rust_version" ] || { echo "workspace.package の version/rust-version が読めません" >&2; exit 1; }

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
top="$stage/ai-router/apps/backend-rs"
mkdir -p "$top/router" "$stage/ai-router/deploy"
for member in contract router/client llm-wire; do
  mkdir -p "$top/$member"
  cp -r "$crates/$member/Cargo.toml" "$crates/$member/src" "$top/$member/"
done
cp "$root/deploy/ai-services.json" "$stage/ai-router/deploy/"

python3 -I - "$top" "$version" "$rust_version" <<'PY'
import pathlib, re, sys
root, version, rust_version = pathlib.Path(sys.argv[1]), sys.argv[2], sys.argv[3]
for member in ("contract", "router/client", "llm-wire"):
    path = root / member / "Cargo.toml"
    text = path.read_text()
    text = text.replace("rust-version.workspace = true", f'rust-version = "{rust_version}"')
    text = text.replace("\nversion.workspace = true", f'\nversion = "{version}"')
    text = text.replace("[lints]\nworkspace = true\n", "[lints.clippy]\ntoo_many_arguments = \"allow\"\nresult_large_err = \"allow\"\n")
    assert "workspace" not in re.sub(r"#.*", "", text), path
    path.write_text(text)
(root / "Cargo.toml").write_text(
    "# The crates of AI-Router that an app takes by a path dependency. Its own\n"
    "# workspace, so that a workspace around the app does not claim them.\n"
    "[workspace]\n"
    'members = ["contract", "router/client", "llm-wire"]\n'
    'resolver = "2"\n'
)
PY

cp "$crates/Cargo.lock" "$top/Cargo.lock"
# cargo drops what the three crates do not need and keeps the versions of the rest.
(cd "$top" && { cargo metadata --format-version 1 >/dev/null 2>&1 || cargo metadata --format-version 1 --offline >/dev/null; })
(cd "$top" && cargo metadata --format-version 1 --locked >/dev/null)

name="ai-router-crates-v$version.tar.gz"
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner -C "$stage" -cf - ai-router | gzip -n > "$out/$name"
echo "$out/$name"
