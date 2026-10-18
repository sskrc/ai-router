#!/usr/bin/env bash
# 依存の脆弱性監査をローカルで回す (.github/workflows/ci.yml の audit ジョブと同じコマンド)。
#   scripts/audit-deps.sh [cargo|pnpm|python]   引数なしで全部
# cargo-audit が無ければ: cargo install cargo-audit --locked
# pip-audit が無ければ: python3 -m venv /tmp/pa && /tmp/pa/bin/pip install pip-audit (PIP_AUDIT で場所を渡す)
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target="${1:-all}"
rc=0

if [[ "$target" == all || "$target" == cargo ]]; then
  echo "== cargo audit (apps/backend-rs)"
  if command -v cargo-audit >/dev/null 2>&1; then
    (cd "$root/apps/backend-rs" && cargo audit) || rc=1
  else
    echo "cargo-audit が見つかりません: cargo install cargo-audit --locked" >&2
    rc=1
  fi
fi

if [[ "$target" == all || "$target" == pnpm ]]; then
  echo "== pnpm audit --prod --audit-level high (apps/frontend-web)"
  (cd "$root/apps/frontend-web" && pnpm audit --prod --audit-level high) || rc=1
fi

if [[ "$target" == all || "$target" == python ]]; then
  # セットアップが入れる Python は全部ハッシュ付きの一覧 (scripts/hashed-locks.sh) なので、
  # 一覧をそのまま監査する (--no-deps: 依存はすべて一覧に書いてある)。PyPI に無い
  # torch の CUDA 版などは、監査できないと表示して飛ばす。
  pip_audit="${PIP_AUDIT:-pip-audit}"
  if command -v "$pip_audit" >/dev/null 2>&1; then
    while read -r list; do
      echo "== pip-audit ($list)"
      "$pip_audit" -r "$root/$list" --no-deps --disable-pip --progress-spinner off || rc=1
    done < <(cd "$root" && git ls-files 'apps/ai-worker/locks/*.txt' 'apps/ai-worker/requirements-bootstrap.txt' \
      'apps/ai-worker/requirements-test.txt' 'deploy/code-sandbox/requirements.txt' 'scripts/setup/yt-dlp-requirements.txt')
  else
    echo "pip-audit が見つかりません: python3 -m venv <dir> && <dir>/bin/pip install pip-audit" >&2
    rc=1
  fi
fi

exit "$rc"
