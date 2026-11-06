#!/usr/bin/env bash
# Packs what other repositories take from a Release of this one: the screen
# packages (ui-kit, chat-ui, ai-types, ai-router-sdk) as tarballs, and the crates
# (scripts/pack-crates.sh), and writes SHA256SUMS over all of them.
#
#   scripts/pack-packages.sh [OUT_DIR]       (default: dist-packages/)
#
# The packages are the sources themselves (their `exports` name .ts and .tsx),
# so the app that takes them compiles them with its own bundler. `pnpm pack`
# turns the `workspace:*` between them into the version, so an app that takes
# chat-ui must also map @rag-system/ui-kit and @rag-system/ai-types to their
# tarballs (pnpm.overrides in its package.json). Run it from a clean checkout
# of the tag after `pnpm install --frozen-lockfile` (pnpm pack needs the
# workspace linked to resolve `workspace:*`): it packs what is in the
# directories, including a `dist/` if one was built. The tarballs of one tag
# are the same bytes each time, so SHA256SUMS can be checked against a rerun.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="$(mkdir -p "${1:-$root/dist-packages}" && cd "${1:-$root/dist-packages}" && pwd)"
for package in ui-kit chat-ui ai-types ai-router-sdk-ts; do
  (cd "$root/apps/$package" && corepack pnpm pack --pack-destination "$out" >/dev/null)
done
"$root/scripts/pack-crates.sh" "$out" >/dev/null
(cd "$out" && sha256sum ./*.tgz ./*.tar.gz | sed 's#\./##' > SHA256SUMS && cat SHA256SUMS)
