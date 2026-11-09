#!/usr/bin/env bash
# Packs what other repositories take from a Release of this one: AI-Router's
# types (@sskrc/ai-router-types, apps/ai-types) as a tarball, and the crates
# (scripts/pack-crates.sh), and writes SHA256SUMS over all of them. The kit
# (@sskrc/ui-kit) is not one of them: it is released by its own repository
# (sskrc/ui-kit), and this one takes it as the apps do (ui-kit-assets.manifest.json).
# Nor are the chat's packages (chat/: chat-ui, chat-types, the SDK): the chat's
# repository, sskrc/ai-chat, releases them (D1 of chat-product-split-2026-11-07.md).
# v0.2.0 was the last Release of this one with chat-ui and the SDK
# (ai-router-release-v0.3.0-2026-11-09.md).
#
#   scripts/pack-packages.sh [OUT_DIR]       (default: dist-packages/)
#
# A package is the sources themselves (its `exports` name .ts), so the app that
# takes it compiles them with its own bundler, and maps the name to the tarball
# (pnpm.overrides `file:` in its package.json). Run it from a clean checkout of
# the tag after `pnpm install --frozen-lockfile`, into an empty OUT_DIR
# (SHA256SUMS is written over every tarball there). Every tarball is checked to
# hold every file its `exports` name. The tarballs of one tag are the same bytes
# each time, so SHA256SUMS can be checked against a rerun.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="$(mkdir -p "${1:-$root/dist-packages}" && cd "${1:-$root/dist-packages}" && pwd)"
(cd "$root/apps/ai-types" && corepack pnpm pack --pack-destination "$out" >/dev/null)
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
