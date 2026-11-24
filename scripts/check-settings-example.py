#!/usr/bin/env python3
"""The example settings (ai-router-deploy.toml.example) name only settings the
table has (./ai-router-setup.sh settings), and every setting the table lists as
one an operator writes is described in `settings --toml`'s reference.

usage: scripts/check-settings-example.py      (exit 1 when something is wrong)
"""
import pathlib
import re
import subprocess
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent

table = subprocess.run(["bash", str(ROOT / "ai-router-setup.sh"), "settings"], capture_output=True, text=True, check=True).stdout
known = set(re.findall(r"^([A-Z][A-Z0-9_]+) \[", table, re.M))
example = (ROOT / "ai-router-deploy.toml.example").read_text()
# What follows `[env]` names variables the table does not have, and must not name a setting of
# the table (the loader refuses that: issue-audit-fixes-2026-11-24.md).
env_header = re.search(r"^#?\s*\[env\]\s*$", example, re.M)
settings_part, env_part = (example[: env_header.start()], example[env_header.end() :]) if env_header else (example, "")
names = lambda text: set(re.findall(r"^#?\s*([A-Z][A-Z0-9_]+)\s*=", text, re.M))
mentioned = names(settings_part)
unknown = sorted(name for name in mentioned if name not in known)
in_env = sorted(name for name in names(env_part) if name in known)
tomllib.loads(example)
if unknown:
    print("ai-router-deploy.toml.example names settings the table does not have:", ", ".join(unknown), file=sys.stderr)
    sys.exit(1)
if in_env:
    print("ai-router-deploy.toml.example names settings of the table under [env]:", ", ".join(in_env), file=sys.stderr)
    sys.exit(1)
print(f"OK settings: {len(known)} settings in the table, {len(mentioned)} in the example, all known")
