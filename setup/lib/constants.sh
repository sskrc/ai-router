# shellcheck shell=bash
# What the setup and the backend both hold, from setup/constants.json: the
# converter broker's user, workspaces, socket and its clients' group, the MCP
# servers' user and home, the tool that hides the storage from the AI units,
# and the Caddy ports the LXD proxy devices connect to. The backend reads the
# same file (common::setup_constants); the container's installer gets the
# values written into it (setup/bundle-container.sh)
# (architecture-review-setup-render-2026-10-18.md).

# One `NAME='value'` line for each constant.
setup_constant_lines() {  # <constants.json>
  python3 - "$1" <<'PY'
import json, shlex, sys
for name, value in json.load(open(sys.argv[1])).items():
    print(f"{name}={shlex.quote(str(value))}")
PY
}
