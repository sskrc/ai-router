# shellcheck shell=bash
# The installer's start: the settings the host wrote (/root/ai-router-settings.env), the
# phase to run, and how the configuration files are written.
#
# Phases:
#   bootstrap / workers / all  install (the host runs bootstrap, then workers)
#   dev                        a dev setup's builds and units, from the
#                              host's tree the host mounted after workers
#   config                     write the configuration again from the settings
#                              and restart what reads a file that changed
#                              (./ai-router-setup.sh apply-config)
#   render --root DIR          write the configuration under DIR and nothing
#                              else: no container, no service touched
#                              (./ai-router-setup.sh render, and the tests)

  export DEBIAN_FRONTEND=noninteractive
  set -a
  # shellcheck source=/dev/null # written by the host's setup
  source "${AI_ROUTER_SETTINGS_ENV:-/root/ai-router-settings.env}"
  set +a

INSTALL_PHASE="all"
RENDER_ROOT=""
if [[ $# -gt 0 ]]; then
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --phase)
        [[ $# -ge 2 ]] || die "--phase requires a value"
        INSTALL_PHASE="$2"
        shift 2
        ;;
      --phase=*)
        INSTALL_PHASE="${1#*=}"
        shift
        ;;
      --root)
        [[ $# -ge 2 ]] || die "--root requires a directory"
        RENDER_ROOT="$2"
        shift 2
        ;;
      -h|--help)
        cat <<'EOF'
Usage: ai-router-install.sh [--phase bootstrap|workers|all|dev|config]
       ai-router-install.sh --phase render --root DIR
EOF
        exit 0
        ;;
      *)
        die "Unknown argument: $1"
        ;;
    esac
  done
fi

case "$INSTALL_PHASE" in
  bootstrap|workers|all|config) [[ -z "$RENDER_ROOT" ]] || die "--root is for --phase render" ;;
  dev) [[ "${DEV_MODE:-false}" == "true" ]] || die "--phase dev is for a dev setup (./ai-router-setup.sh --dev)" ;;
  render) [[ "$RENDER_ROOT" == /* ]] || die "--phase render needs --root <absolute directory>" ;;
  *) die "Unsupported install phase: $INSTALL_PHASE" ;;
esac

  : "${CONTAINER_TIMEZONE:=UTC}"

# Rendering: the files go under RENDER_ROOT, and what the container would
# answer (a user's uid, a Docker network, Caddy's modules) comes from
# rendered_* below, since there is no container.
rendering() {
  [[ "$INSTALL_PHASE" == render ]]
}

# Writes stdin to <path> (under RENDER_ROOT when rendering), whole: a temporary
# file beside it, then a rename. Its mode is set before anything is in it, and
# its owner when there is a container to own it. A file that is already so
# (the same bytes, mode and owner) is left as it is: a unit or a drop-in
# replaced by an equal one still has systemd ask for a daemon-reload.
emit_file() {  # <path> <mode> [owner] [group]
  local path="$1" mode="$2" owner="${3:-root}" group="${4:-root}" dest tmp
  dest="${RENDER_ROOT}${path}"
  mkdir -p "$(dirname "$dest")"
  tmp="$(mktemp "$dest.XXXXXX")"
  chmod "$mode" "$tmp"
  rendering || chown "$owner:$group" "$tmp"
  cat >"$tmp"
  if [[ -f "$dest" && ! -L "$dest" ]] && cmp -s "$tmp" "$dest" &&
    [[ "$(stat -c '%a %u %g' "$tmp")" == "$(stat -c '%a %u %g' "$dest")" ]]; then
    rm -f "$tmp"
    return 0
  fi
  mv -f "$tmp" "$dest"
}

# Removes a file the configuration no longer has (under RENDER_ROOT when
# rendering, where it was never written).
drop_file() {  # <path>...
  local path
  for path in "$@"; do
    rm -f "${RENDER_ROOT}${path}"
  done
}

# What a rendered configuration says where the container would answer. The
# uids are stand-ins: the rendered files are read for their shape (the tests,
# a look before applying), never loaded.
rendered_uid() {  # <user>
  case "$1" in
    caddy) printf '9001' ;;
    ollama) printf '9002' ;;
    *) printf '%s' "$(( 9100 + $(printf '%s' "$1" | cksum | cut -d' ' -f1) % 800 ))" ;;
  esac
}
