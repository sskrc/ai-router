#!/usr/bin/env bash
# Packs what other repositories take from a Release of this one: the screen
# packages (chat-ui, chat-types, ai-types, chat-sdk) as tarballs, and the crates
# (scripts/pack-crates.sh), and writes SHA256SUMS over all of them. The kit
# (@sskrc/ui-kit) is not one of them: it is released by its own repository
# (sskrc/ui-kit), and this one takes it as the apps do (ui-kit-assets.manifest.json).
#
#   scripts/pack-packages.sh [OUT_DIR]       (default: dist-packages/)
#
# The packages are the sources themselves (their `exports` name .ts and .tsx),
# so the app that takes them compiles them with its own bundler. `pnpm pack`
# turns the `workspace:*` between them into the version, and chat-ui names the
# kit by its version, so an app that takes chat-ui or the SDK (@sskrc/chat-sdk)
# must also map @sskrc/ui-kit and @sskrc/chat-types to their tarballs
# (pnpm.overrides in its package.json; the kit's from sskrc/ui-kit's Release). Run it from a clean checkout
# of the tag after `pnpm install --frozen-lockfile` (pnpm pack needs the
# workspace linked to resolve `workspace:*`; chat/ too, for its own). A package packs what
# its `files` list names; what its `exports` name that the repository does not keep (the SDK's
# `dist/`, chat-ui's one-file build) is built by its `prepack` as it is packed, and every
# tarball is checked to hold every file its `exports` name. The tarballs of one tag
# are the same bytes each time, so SHA256SUMS can be checked against a rerun.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="$(mkdir -p "${1:-$root/dist-packages}" && cd "${1:-$root/dist-packages}" && pwd)"
# chat-ui, the chat's types and the SDK are in chat/ (a pnpm workspace of its own:
# chat-product-split-2026-11-07.md C0, P1), AI-Router's types in the one above it; each
# is packed in the workspace that holds it.
for package in chat/apps/chat-ui chat/apps/chat-types apps/ai-types chat/apps/chat-sdk-ts; do
  (cd "$root/$package" && corepack pnpm pack --pack-destination "$out" >/dev/null)
done
# Every file a package's `exports` name is in its tarball (a row that points at nothing is
# an app's import that fails).
python3 -I - "$out"/*.tgz <<'PY'
import fnmatch, json, sys, tarfile
failed = False
for path in sys.argv[1:]:
    with tarfile.open(path) as tar:
        names = set(tar.getnames())
        manifest = json.load(tar.extractfile('package/package.json'))
    def targets(value):
        if isinstance(value, str):
            yield value
        elif isinstance(value, dict):
            for inner in value.values():
                yield from targets(inner)
    for target in targets(manifest.get('exports', {})):
        wanted = 'package/' + target.removeprefix('./')
        if not (wanted in names or ('*' in wanted and fnmatch.filter(names, wanted))):
            print(f'{path.rsplit("/", 1)[-1]}: {target} is not in the tarball', file=sys.stderr)
            failed = True
sys.exit(1 if failed else 0)
PY
"$root/scripts/pack-crates.sh" "$out" >/dev/null
(cd "$out" && sha256sum ./*.tgz ./*.tar.gz | sed 's#\./##' > SHA256SUMS && cat SHA256SUMS)
