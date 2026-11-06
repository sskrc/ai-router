#!/usr/bin/env python3
"""TOML 設定ファイルを settings_table の一覧と照合し、bash が eval できる KEY=値 の行を出力する。
使い方: python3 scripts/setup/load_toml_config.py <config.toml> <settings_table を書き出したファイル>

ai-router-setup.sh から呼ばれる (元は同スクリプト内のヒアドキュメント)。
"""
import difflib
import shlex
import sys
import tomllib

REMOVED = {}
known = set()
generated = set()
for line in open(sys.argv[2]):
    line = line.strip()
    if not line or line.startswith('#'):
        continue
    name, dests, _rest = line.split('|', 2)
    if 'x' in dests:
        generated.add(name)
    else:
        known.add(name)

with open(sys.argv[1], 'rb') as f:
    data = tomllib.load(f)

def flatten(mapping, prefix=()):
    for key, value in mapping.items():
        if isinstance(value, dict):
            yield from flatten(value, prefix + (key,))
        else:
            yield prefix, key, value

exports = []
extra = []
errors = []
for prefix, key, value in flatten(data):
    if isinstance(value, bool):
        value = 'true' if value else 'false'
    elif isinstance(value, (int, float)):
        value = str(value)
    elif not isinstance(value, str):
        errors.append(f"{key}: 配列/複合値は使えません (文字列で指定してください)")
        continue
    if prefix and prefix[0] == 'env':
        extra.append(key)
        exports.append(f"{key}={shlex.quote(value)}")
        continue
    if key in REMOVED:
        errors.append(f"{key}: 廃止されました -- {REMOVED[key]}")
        continue
    if key in generated:
        errors.append(f"{key}: 自動生成される値なので設定できません")
        continue
    if key not in known:
        hint = difflib.get_close_matches(key, known, n=1)
        suffix = f" (もしかして: {hint[0]} ?)" if hint else ""
        errors.append(f"{key}: 未知の設定です{suffix} -- 一覧は ./ai-router-setup.sh settings")
        continue
    exports.append(f"{key}={shlex.quote(value)}")

if errors:
    for error in errors:
        print(f"CONFIG ERROR {error}", file=sys.stderr)
    raise SystemExit(1)

exports.append("EXTRA_ENV_VARS=" + shlex.quote(' '.join(extra)))
print('\n'.join(exports))
