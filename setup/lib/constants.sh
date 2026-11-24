# shellcheck shell=bash
# What the setup and the backend both hold, from setup/constants.json: the
# converter broker's user, workspaces, socket and its clients' group, the
# Caddy port the LXD proxy device connects to (CADDY_PROXY_PORT_AI) and the
# file of the GPUs the setup found. The backend reads the same file
# (`ai-router-core`'s setup_constants); the container's installer gets the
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
