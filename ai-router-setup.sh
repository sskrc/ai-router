#!/usr/bin/env bash
set -Eeuo pipefail

# サブコマンド (無ければセットアップ):
#   settings [--toml]                       設定リファレンスの表示 (セットアップは実行しない)
#   render <dir> [--dev] [設定ファイル]      コンテナに書く設定を <dir> に書き出す (LXD を使わない)
#   apply-config [--dev] [設定ファイル]      設定だけを当て直す (変わったファイルを読むものだけ再起動)
#   tokens [rag-system|rag-index|--env] [--dev] [設定ファイル]
#                                           RAG-System 用に作ったトークンを表示する (docs/connect-rag-system.md)
COMMAND=setup
SETTINGS_ARGS=()
RENDER_DIR=""
TOKENS_ARG=rag-system
case "${1:-}" in
  settings)
    COMMAND=settings
    shift
    SETTINGS_ARGS=("$@")
    set --
    ;;
  render)
    COMMAND=render
    shift
    RENDER_DIR="${1:-}"
    [[ $# -gt 0 ]] && shift
    ;;
  apply-config)
    COMMAND=apply-config
    shift
    ;;
  tokens)
    COMMAND=tokens
    shift
    if [[ "${1:-}" == rag-system || "${1:-}" == rag-index || "${1:-}" == --env ]]; then
      TOKENS_ARG="$1"
      shift
    fi
    ;;
esac

DEV_MODE=false
if [[ "${1:-}" == "--dev" ]]; then
  DEV_MODE=true
  shift
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# 補助 Python は scripts/setup/*.py に分離してある (ホスト側は $SCRIPT_DIR、
# コンテナ側インストールスクリプトは展開済みの /opt/ai-router 経由で呼ぶ)。
# 設定ファイルは TOML だけ。無ければテンプレートから作る。
if [[ $# -gt 0 ]]; then
  CONFIG_FILE="$1"
elif [[ "$DEV_MODE" == "true" ]]; then
  CONFIG_FILE="ai-router-dev.toml"
else
  CONFIG_FILE="ai-router-deploy.toml"
fi
if [[ "$COMMAND" != settings && "$CONFIG_FILE" != *.toml ]]; then
  printf 'ERROR: 設定ファイルは TOML です (%s)。ai-router-deploy.toml.example を写して書いてください\n' "$CONFIG_FILE" >&2
  exit 1
fi

# The setup is in setup/:
#   lib/        what the host and the container both run: logging and timing,
#               the AI services' list, the parallel jobs
#   host/       the host's steps, in the order main runs them
#   container/  the container's installer; bundle-container.sh puts it in one
#               file with lib/ and the host pushes that (the bootstrap phase
#               runs before the tree reaches the container)
# shellcheck source=setup/lib/common.sh
source "$SCRIPT_DIR/setup/lib/common.sh"
# shellcheck source=setup/lib/constants.sh
source "$SCRIPT_DIR/setup/lib/constants.sh"
eval "$(setup_constant_lines "$SCRIPT_DIR/setup/constants.json")"
# shellcheck source=setup/lib/ai-services.sh
source "$SCRIPT_DIR/setup/lib/ai-services.sh"
# shellcheck source=setup/lib/async-jobs.sh
source "$SCRIPT_DIR/setup/lib/async-jobs.sh"
# shellcheck source=setup/host/10-settings.sh
source "$SCRIPT_DIR/setup/host/10-settings.sh"
# shellcheck source=setup/host/20-config.sh
source "$SCRIPT_DIR/setup/host/20-config.sh"
# shellcheck source=setup/host/30-secrets.sh
source "$SCRIPT_DIR/setup/host/30-secrets.sh"
# shellcheck source=setup/host/40-lxd.sh
source "$SCRIPT_DIR/setup/host/40-lxd.sh"
# shellcheck source=setup/host/50-payload.sh
source "$SCRIPT_DIR/setup/host/50-payload.sh"
# shellcheck source=setup/host/60-dev.sh
source "$SCRIPT_DIR/setup/host/60-dev.sh"
# shellcheck source=setup/host/65-tokens.sh
source "$SCRIPT_DIR/setup/host/65-tokens.sh"
# shellcheck source=setup/host/70-summary.sh
source "$SCRIPT_DIR/setup/host/70-summary.sh"
# shellcheck source=setup/host/80-commands.sh
source "$SCRIPT_DIR/setup/host/80-commands.sh"

main() {
  local setup_started_ns
  setup_started_ns="$(now_ns)"

  run_timed_step "Validating setup inputs" ensure_config
  run_timed_step "Checking required tools" require_tools
  run_timed_step "Loading configuration" source_config
  run_timed_step "Launching or reusing the LXD container" launch_container
  run_timed_step "Probing the container's GPUs" probe_container_gpus
  run_timed_step "Ensuring native-stack assets" ensure_native_stack_assets
  run_timed_step "Configuring the LXD data mount" configure_lxd_data_mount
  run_timed_step "Resolving setup secrets" resolve_setup_secrets
  if [[ "$DEV_MODE" == "true" ]]; then
    run_timed_step "Removing the dev source mount" remove_dev_source_mount_if_present
  fi
  run_timed_step "Configuring the LXD proxy device" configure_lxd_proxies
  run_timed_step "Packing and pushing installer support files" push_payload_support_files
  run_timed_step "Running the archive build and the container install in parallel" run_payload_parallel_phase
  run_timed_step "Running the container worker phase" run_install_workers
  # The container now has a Caddyfile that reads PROXY headers.
  run_timed_step "Configuring the LXD proxy device (client addresses)" configure_lxd_proxies
  if [[ "$DEV_MODE" == "true" ]]; then
    run_timed_step "Mounting the dev source" mount_dev_source
    run_timed_step "Building and starting from the dev source" run_install_dev
  fi
  run_timed_step "Making AI-Router's first tokens" make_first_ai_router_tokens
  print_summary
  log "Setup flow completed in $(format_duration_ns "$(( $(now_ns) - setup_started_ns ))")"
}


if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  case "$COMMAND" in
    settings) cmd_settings "${SETTINGS_ARGS[@]:-}" ;;
    render) cmd_render "$RENDER_DIR" ;;
    apply-config) cmd_apply_config ;;
    tokens)
      run_timed_step "Loading configuration" source_config >&2 || exit 1
      cmd_tokens "$TOKENS_ARG"
      ;;
    setup) main "$@" ;;
  esac
fi
