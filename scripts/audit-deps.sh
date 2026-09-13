#!/usr/bin/env bash
# 依存の脆弱性監査をローカルで回す (.github/workflows/ci.yml の audit ジョブと同じコマンド)。
#   scripts/audit-deps.sh [cargo|pnpm]   引数なしで両方
# cargo-audit が無ければ: cargo install cargo-audit --locked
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

exit "$rc"
