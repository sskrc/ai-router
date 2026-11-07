#!/usr/bin/env bash
# Packs the crates (scripts/pack-crates.sh), unpacks them under a workspace that
# is not theirs and builds a crate that depends on the three by path, as
# an app that takes them does: the tarball has to stand on its own (its own workspace root,
# no `workspace = true`, deploy/ai-services.json beside the crates).
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
"$root/scripts/pack-crates.sh" "$work" >/dev/null
mkdir -p "$work/app/vendor" "$work/app/consumer/src"
tar -xzf "$work"/ai-router-crates-v*.tar.gz -C "$work/app/vendor"
printf '[workspace]\nmembers = ["consumer"]\nresolver = "2"\n' >"$work/app/Cargo.toml"
cat >"$work/app/consumer/Cargo.toml" <<'EOF'
[package]
name = "consumer"
version = "0.1.0"
edition = "2021"

[dependencies]
ai-contract = { path = "../vendor/ai-router/apps/backend-rs/contract" }
ai-host-contract = { path = "../vendor/ai-router/apps/backend-rs/host-contract" }
ai-router-client = { path = "../vendor/ai-router/apps/backend-rs/router/client" }
EOF
echo 'fn main() { let _ = ai_contract::ai_services::services(); }' >"$work/app/consumer/src/main.rs"
if grep -rn 'workspace = true\|\.workspace' "$work"/app/vendor/ai-router/apps/backend-rs/*/Cargo.toml "$work"/app/vendor/ai-router/apps/backend-rs/router/client/Cargo.toml; then
  echo "a crate of the tarball still inherits from a workspace" >&2
  exit 1
fi
(cd "$work/app" && CARGO_TARGET_DIR="$work/target" cargo build --quiet)
echo "OK crates: the tarball builds under another workspace"
