# shellcheck shell=bash
# The setup's other entries:
#   render <dir>   the configuration the container would get, written under
#                  <dir> on this host, with no LXD (to read it, and for tests)
#   apply-config   the settings again onto the container: the configuration is
#                  written again and what reads a changed file is restarted
#   tokens         the tokens made for the apps (65-tokens.sh)

# The container's installer, run here with --phase render.
render_config_under() {  # <directory>
  local root="$1" envfile bundle rc=0
  envfile="$(mktemp)"
  bundle="$(mktemp)"
  write_settings_env "$envfile"
  "$SCRIPT_DIR/setup/bundle-container.sh" >"$bundle"
  AI_ROUTER_SETTINGS_ENV="$envfile" AI_ROUTER_TREE="$SCRIPT_DIR" bash "$bundle" --phase render --root "$root" || rc=$?
  rm -f "$envfile" "$bundle"
  return "$rc"
}

cmd_render() {  # <directory>
  local root="${1:-}"
  [[ -n "$root" ]] || die "使い方: ./ai-router-setup.sh render <ディレクトリ> [--dev] [設定ファイル]"
  [[ -f "$CONFIG_FILE" ]] || die "設定ファイルがありません: $CONFIG_FILE"
  mkdir -p "$root"
  root="$(cd "$root" && pwd)"
  # As main runs them: the steps are written for a caller with errexit off.
  run_timed_step "Loading configuration" source_config || exit 1
  run_timed_step "Rendering the configuration" render_config_under "$root" || die "設定を書き出せませんでした"
  log "Rendered the configuration under $root (the uids are stand-ins)"
}

# The settings that decide what is installed, as the settings env file writes
# them: an install, not a configuration.
install_setting_lines() {  # <settings env file>
  grep -E '^(INSTALL_[A-Z0-9_]+|DEV_MODE)=' "$1" | sort || true
}

cmd_apply_config() {
  local new old changed
  [[ -f "$CONFIG_FILE" ]] || die "設定ファイルがありません: $CONFIG_FILE"
  require_tools
  run_timed_step "Loading configuration" source_config || exit 1
  lxc info "$LXD_CONTAINER_NAME" >/dev/null 2>&1 ||
    die "コンテナ $LXD_CONTAINER_NAME がありません。先に ./ai-router-setup.sh$(dev_flag) で入れてください"
  new="$(mktemp)"
  old="$(mktemp)"
  write_settings_env "$new"
  if ! lxc exec "$LXD_CONTAINER_NAME" -- cat /root/ai-router-settings.env >"$old" 2>/dev/null; then
    rm -f "$new" "$old"
    die "コンテナに前の設定 (/root/ai-router-settings.env) がありません。./ai-router-setup.sh で入れてください"
  fi
  # diff answers 1 when the lists differ, which is the case to tell: under
  # errexit and pipefail it ended the command here, with no message and the
  # files left behind (issue-audit-fixes-2026-11-24.md).
  changed="$({ diff <(install_setting_lines "$old") <(install_setting_lines "$new") || true; } | sed -n 's/^> \([A-Z0-9_]*\)=.*/\1/p' | tr '\n' ' ')"
  rm -f "$new" "$old"
  [[ -z "$changed" ]] ||
    die "入れるものが変わっています (${changed% })。apply-config は設定を当て直すだけなので、./ai-router-setup.sh$(dev_flag) で入れ直してください"
  run_timed_step "Pushing the settings and the installer" push_payload_support_files
  run_timed_step "Applying the configuration in the container" \
    lxc exec -t "$LXD_CONTAINER_NAME" -- bash /root/ai-router-install.sh --phase config
  run_timed_step "Giving the apps' tokens the setup's policy" ensure_app_tokens
  run_timed_step "Configuring the LXD proxy device" configure_lxd_proxies
  log "Applied $CONFIG_FILE to $LXD_CONTAINER_NAME"
}
