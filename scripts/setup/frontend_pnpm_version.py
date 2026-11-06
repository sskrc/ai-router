#!/usr/bin/env python3
"""リポジトリ直下の package.json の packageManager から pnpm のバージョンを出力する。

ai-router-setup.sh から呼ばれる (元は同スクリプト内のヒアドキュメント)。
使い方: python3 scripts/setup/frontend_pnpm_version.py [--sha512] [package.json のパス]
        (省略時はコンテナ内の /opt/ai-router/package.json。pnpm の workspace の根で、pnpm の版はここに 1 つだけ書く)

packageManager は corepack の形 `pnpm@<版>+sha512.<tarball の sha512 の 16 進>` で書く。
--sha512 はその 16 進を出す。セットアップは npm pack で取った tarball をこれと照合してから
入れる (security-review-2026-10-07.md SC-72)。無ければ止まる。
"""
import json
import re
import sys
from pathlib import Path

args = sys.argv[1:]
want_hash = "--sha512" in args
args = [arg for arg in args if arg != "--sha512"]
path = args[0] if args else "/opt/ai-router/package.json"
manager = json.loads(Path(path).read_text()).get("packageManager", "")
match = re.fullmatch(r"pnpm@([0-9][0-9A-Za-z.-]*)(?:\+sha512\.([0-9a-f]{128}))?", manager)
if not match:
    raise SystemExit(f"{path}: packageManager は pnpm@<版>+sha512.<16 進> の形にしてください ({manager!r})")
if want_hash:
    if not match.group(2):
        raise SystemExit(f"{path}: packageManager に pnpm の tarball の sha512 がありません ({manager!r})")
    print(match.group(2))
else:
    print(match.group(1))
