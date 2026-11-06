#!/usr/bin/env python3
"""TOML 設定ファイルのキーを値にする。あれば行を書き換え、無ければ [dev] テーブルに足す。
使い方: python3 scripts/setup/set_toml_keys.py <config.toml> KEY=VALUE ...

ai-router-setup.sh --dev が ai-router-dev.toml を作るときに呼ぶ (.env の upsert_env の TOML 版)。
セクションは整理用で意味を持たない (load_toml_config.py) ので、キーはどこに置いてもよい。
ただし [env] は表に無い環境変数の逃げ道なので、足すキーは必ず別のテーブルに置く。
書いた後に tomllib で読み直し、どのキーも渡した値になっていなければ失敗する。
"""
import json
import re
import sys
import tomllib


def flatten(mapping):
    for key, value in mapping.items():
        if isinstance(value, dict):
            yield from flatten(value)
        else:
            yield key, value


path = sys.argv[1]
pairs = [arg.split('=', 1) for arg in sys.argv[2:]]
with open(path, encoding='utf-8') as f:
    lines = f.read().split('\n')

added = []
for key, value in pairs:
    # JSON の文字列は TOML の basic string としてもそのまま読める
    literal = f'{key} = {json.dumps(value, ensure_ascii=False)}'
    pattern = re.compile(r'^\s*' + re.escape(key) + r'\s*=')
    hits = [i for i, line in enumerate(lines) if pattern.match(line)]
    for i in hits:
        lines[i] = literal
    if not hits:
        added.append(literal)

if added:
    headers = [i for i, line in enumerate(lines) if line.strip() == '[dev]']
    if headers:
        lines[headers[0] + 1:headers[0] + 1] = added
    else:
        while lines and lines[-1] == '':
            lines.pop()
        lines += ['', '[dev]', *added, '']

text = '\n'.join(lines)
values = dict(flatten(tomllib.loads(text)))
wrong = [key for key, value in pairs if values.get(key) != value]
if wrong:
    raise SystemExit(f'{path}: could not set {", ".join(wrong)} (a multi-line value?)')
with open(path, 'w', encoding='utf-8') as f:
    f.write(text)
