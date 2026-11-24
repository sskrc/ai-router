#!/usr/bin/env python3
"""TOML 設定ファイルを settings_table の一覧と照合し、bash が eval できる KEY=値 の行を出力する。
使い方: python3 scripts/setup/load_toml_config.py <config.toml> <settings_table を書き出したファイル>

ai-router-setup.sh から呼ばれる (元は同スクリプト内のヒアドキュメント)。

[env] の名前は表に無いものを運用者が足すので、名前そのものを確かめる: 出力は
ホストのセットアップが eval し、コンテナのインストーラが source する。シェルの
変数名でない名前 (コマンドになる)、表の設定・インストーラ自身の変数・シェルの
特別な変数と同じ名前 (上書きになる) は止める (issue-audit-fixes-2026-11-24.md)。
"""
import difflib
import json
import pathlib
import re
import shlex
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[2]
NAME = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
# シェルが持つ・シェルの動きを変える変数 (BASH_* は接頭辞で止める)。
SHELL_SPECIALS = {
    "PATH", "HOME", "IFS", "ENV", "CDPATH", "SHELL", "SHELLOPTS", "BASHOPTS", "GLOBIGNORE",
    "POSIXLY_CORRECT", "PS1", "PS2", "PS3", "PS4", "PROMPT_COMMAND", "UID", "EUID", "PPID",
    "PWD", "OLDPWD", "RANDOM", "SRANDOM", "SECONDS", "LINENO", "OPTIND", "OPTARG", "OPTERR",
    "HOSTNAME", "HOSTTYPE", "MACHTYPE", "OSTYPE", "FUNCNAME", "FUNCNEST", "GROUPS", "PIPESTATUS",
    "REPLY", "EPOCHSECONDS", "EPOCHREALTIME", "HISTFILE", "TMOUT",
}
# インストーラの変数のうち、下の走査では見つからないもの: 設定の env ファイルに
# printf で書くもの・コンテナのインストーラの頭に書くもの・外から渡して ${名前:-既定} で
# 読むもの、eval と ${!名前} が動く関数の局所変数 (load_config_file・run_timed_step・
# write_settings_env)。
INSTALLER_NAMES = {
    "EXTRA_ENV_VARS", "AI_ENV_FILE_VARS", "WHISPER_ENV_FILE_VARS", "EMBEDDING_ENV_FILE_VARS",
    "LOG_PREFIX", "AI_ROUTER_TREE", "AI_ROUTER_SETTINGS_ENV", "AI_SERVICES_MANIFEST",
    "AI_ROUTER_ASSETS_CACHE", "ASYNC_SETUP_TMUX", "TMUX", "TMPDIR", "BASE_CONFIG_FILE",
    "DEV_LXD_CONTAINER_NAME", "DEV_PUBLIC_BIND_ADDRESS", "DEV_AI_ROUTER_PORT", "DEV_AI_ROUTER_PUBLIC_URL",
    "DEV_RECREATE_CONTAINER", "DEV_AI_DATA_DIR",
    "parsed", "table_file", "label", "started_ns", "ended_ns", "elapsed_ns", "rc",
    "setting_name", "value",
}
# セットアップのシェルが値を入れる大文字の変数 (NAME=・export/readonly/declare/local NAME=)。
ASSIGNED = re.compile(r"^\s*(?:export\s+|readonly\s+|declare\s+(?:-\w+\s+)*|local\s+(?:-\w+\s+)*)?([A-Z_][A-Z0-9_]*)(?:\[[^]]*\])?\+?=", re.M)


def installer_variables():
    names = set(SHELL_SPECIALS | INSTALLER_NAMES)
    for path in [ROOT / "ai-router-setup.sh", *sorted((ROOT / "setup").rglob("*.sh"))]:
        names.update(ASSIGNED.findall(path.read_text(encoding="utf-8")))
    # setup/constants.json の名前 (両方のインストーラの頭に書かれる)
    names.update(json.loads((ROOT / "setup" / "constants.json").read_text(encoding="utf-8")))
    return names


def reserved(key, reserved_names):
    return key in reserved_names or key.startswith("BASH_")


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
installer = installer_variables()
for prefix, key, value in flatten(data):
    if isinstance(value, bool):
        value = 'true' if value else 'false'
    elif isinstance(value, (int, float)):
        value = str(value)
    elif not isinstance(value, str):
        errors.append(f"{key}: 配列/複合値は使えません (文字列で指定してください)")
        continue
    if prefix and prefix[0] == 'env':
        if not NAME.fullmatch(key):
            errors.append(f"[env] {key!r}: 環境変数の名前は英字か _ で始まり、英数字と _ だけです")
            continue
        if key in known:
            errors.append(f"[env] {key}: 表にある設定です。[env] でなく、設定として書いてください")
            continue
        if key in generated:
            errors.append(f"[env] {key}: 自動生成される値なので設定できません")
            continue
        if reserved(key, installer):
            errors.append(f"[env] {key}: セットアップやシェル自身が使う変数なので、[env] には書けません")
            continue
        extra.append(key)
        exports.append(f"{key}={shlex.quote(value)}")
        continue
    if key == 'DEV_MODE':
        errors.append("DEV_MODE: --dev で決まる値なので設定できません (./ai-router-setup.sh --dev で流してください)")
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
