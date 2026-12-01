# shellcheck shell=bash
# The configuration: the TOML file, its defaults and checks, and the dev config.

validate_port() {
  local name="$1" value="$2"
  [[ "$value" =~ ^[0-9]+$ ]] || die "$name must be a numeric TCP port: $value"
  (( value >= 1 && value <= 65535 )) || die "$name must be between 1 and 65535: $value"
}

# 案内に書くセットアップのコマンドの --dev (dev のときだけ)。DEV_MODE は
# true / false のどちらかで空にならないので、${DEV_MODE:+ --dev} ではいつも付いた
# (issue-audit-fixes-2026-11-24.md)。
dev_flag() {
  [[ "$DEV_MODE" == "true" ]] && printf ' --dev'
  return 0
}

validate_public_url() {
  local name="$1" value="$2"
  [[ "$value" == http://* || "$value" == https://* ]] || die "$name must start with http:// or https://: $value"
}

validate_bool() {
  local name="$1" value="${!1:-}"
  case "${value,,}" in
    true | false) printf -v "$name" '%s' "${value,,}" ;;
    *) die "$name は true か false です (現在: $value)" ;;
  esac
}

# dev の TOML 設定を作る: 本番の ai-router-deploy.toml (無ければテンプレート) を写し、
# dev 用の値を set_toml_keys.py で書く。待ち受けのアドレスは本番の設定か
# DEV_PUBLIC_BIND_ADDRESS から取り、どちらにも無ければ止める (既定のアドレスは無い)。
create_dev_toml_config() {
  local base_config base_bind dev_container dev_bind dev_port
  local -a keys=()
  base_config="${BASE_CONFIG_FILE:-ai-router-deploy.toml}"
  [[ -f "$base_config" ]] || base_config="$SCRIPT_DIR/ai-router-deploy.toml.example"
  [[ -f "$base_config" ]] || die "Config file not found: $CONFIG_FILE (テンプレート ai-router-deploy.toml.example もありません)"
  command -v python3 >/dev/null 2>&1 || die "TOML 設定には python3 が必要です"
  cp "$base_config" "$CONFIG_FILE"
  chmod 600 "$CONFIG_FILE" 2>/dev/null || true
  base_bind="$(python3 -c 'import sys, tomllib
def flat(m):
    for k, v in m.items():
        yield from (flat(v) if isinstance(v, dict) else [(k, v)])
print(dict(flat(tomllib.load(open(sys.argv[1], "rb")))).get("PUBLIC_BIND_ADDRESS", ""))' "$CONFIG_FILE")" ||
    die "$base_config を TOML として読めません"
  dev_container="${DEV_LXD_CONTAINER_NAME:-ai-router-dev}"
  dev_bind="${DEV_PUBLIC_BIND_ADDRESS:-$base_bind}"
  if [[ -z "$dev_bind" ]]; then
    rm -f "$CONFIG_FILE"
    die "dev の待ち受けのアドレスがありません。ai-router-deploy.toml に PUBLIC_BIND_ADDRESS を書くか、DEV_PUBLIC_BIND_ADDRESS を渡してください"
  fi
  dev_port="${DEV_AI_ROUTER_PORT:-28190}"
  keys=(
    "LXD_CONTAINER_NAME=$dev_container"
    "PUBLIC_BIND_ADDRESS=$dev_bind"
    "CONTAINER_TIMEZONE=Asia/Tokyo"
    "AI_ROUTER_PORT=$dev_port"
    "AI_ROUTER_PUBLIC_URL=${DEV_AI_ROUTER_PUBLIC_URL:-http://${dev_bind}:${dev_port}}"
    "RECREATE_CONTAINER=${DEV_RECREATE_CONTAINER:-false}"
  )
  [[ -n "${DEV_AI_DATA_DIR:-}" ]] && keys+=("AI_DATA_DIR=$DEV_AI_DATA_DIR")
  python3 "$SCRIPT_DIR/scripts/setup/set_toml_keys.py" "$CONFIG_FILE" "${keys[@]}" ||
    die "$CONFIG_FILE に dev 用の値を書けませんでした"
  log "Created dev config $CONFIG_FILE from $base_config"
}

# The Web search's settings: the operator's SearXNG or this machine's, not both,
# and this machine's on a port of its own (docs/setup.md「Web 検索 (SearXNG)」).
validate_searxng_settings() {
  local port
  local -a taken=()
  if [[ -n "$AI_ROUTER_SEARXNG_URL" ]]; then
    validate_public_url AI_ROUTER_SEARXNG_URL "$AI_ROUTER_SEARXNG_URL"
    [[ "$AI_ROUTER_SEARXNG_URL" != *[?#]* ]] ||
      die "AI_ROUTER_SEARXNG_URL にクエリ (?) と # は書けません (前置きのパスまで): $AI_ROUTER_SEARXNG_URL"
    [[ "$INSTALL_SEARXNG" == "false" ]] ||
      die "AI_ROUTER_SEARXNG_URL (自分の SearXNG) と INSTALL_SEARXNG = true は一緒に書けません。自分の SearXNG を使うなら INSTALL_SEARXNG を消すか false に、この機械に入れるなら AI_ROUTER_SEARXNG_URL を消してください"
  fi
  [[ "$INSTALL_SEARXNG" == "true" ]] || return 0
  validate_port SEARXNG_PORT "$SEARXNG_PORT"
  # The other listeners of the container's loopback: the settings' and the
  # list's for the AI services (the embedding service's too), which have no
  # setting of their own.
  taken=("$AI_ROUTER_PORT" "$AI_ROUTER_LISTEN_PORT" "$CADDY_PROXY_PORT_AI" "${OLLAMA_HOST##*:}")
  mapfile -t -O "${#taken[@]}" taken < <(ai_services | awk '($7 == "ai-worker" || $7 == "whisper" || $7 == "llama-server") && $5 != "-" { print $5 }')
  for port in "${taken[@]}"; do
    [[ "$SEARXNG_PORT" != "$port" ]] ||
      die "SEARXNG_PORT ($SEARXNG_PORT) は、ほかの口 (AI-Router・Caddy・Ollama・埋め込みサーバー・AI サービス) と同じです。別の値にしてください"
  done
}

ensure_config() {
  [[ -f "$CONFIG_FILE" ]] && return 0
  if [[ "$DEV_MODE" == "true" ]]; then
    create_dev_toml_config
    return 0
  fi
  [[ -f "$SCRIPT_DIR/ai-router-deploy.toml.example" ]] || die "Config file not found: $CONFIG_FILE"
  cp "$SCRIPT_DIR/ai-router-deploy.toml.example" "$CONFIG_FILE"
  chmod 600 "$CONFIG_FILE" 2>/dev/null || true
  log "Created $CONFIG_FILE from ai-router-deploy.toml.example"
  log "Edit $CONFIG_FILE (PUBLIC_BIND_ADDRESS は必須), then re-run ./ai-router-setup.sh"
  exit 0
}

require_tools() {
  command -v lxc >/dev/null 2>&1 || die "lxc command not found. Install/initialize LXD first."
  command -v tar >/dev/null 2>&1 || die "tar command not found."
  command -v curl >/dev/null 2>&1 || die "curl command not found."
  command -v python3 >/dev/null 2>&1 || die "python3 command not found."
}

# CONFIG_FILE (TOML) を tomllib で読む。TOML のセクションは整理用で、キー名が
# そのまま設定名 (settings_table 参照)。[env] セクションだけは特別で、表に無い
# 環境変数を自由に伝搬させる逃げ道。
load_config_file() {
  command -v python3 >/dev/null 2>&1 || die "TOML 設定には python3 が必要です"
  local parsed table_file
  table_file="$(mktemp)"
  settings_table >"$table_file"
  parsed="$(python3 "$SCRIPT_DIR/scripts/setup/load_toml_config.py" "$CONFIG_FILE" "$table_file")" \
    || { rm -f "$table_file"; die "TOML 設定の読み込みに失敗しました: $CONFIG_FILE"; }
  rm -f "$table_file"
  eval "$parsed"
  : "${EXTRA_ENV_VARS:=}"
}

source_config() {
  load_config_file

  # --- 設定レジストリ表で !code の特殊デフォルト ---
  if [[ "$DEV_MODE" == "true" ]]; then
    : "${LXD_CONTAINER_NAME:=ai-router-dev}"
  else
    : "${LXD_CONTAINER_NAME:=ai-router}"
  fi

  # 待ち受けのアドレスに既定値は無い。書かずに流すと存在しないアドレスで proxy を
  # 立てようとし、公開の URL もそれを基にしていた。公開の URL の既定はこのアドレスから作る。
  [[ -n "${PUBLIC_BIND_ADDRESS:-}" ]] ||
    die "PUBLIC_BIND_ADDRESS がありません。$CONFIG_FILE の [deploy] に、LXD の proxy がホストで待ち受けるアドレス (例: 127.0.0.1、LAN や Tailscale のアドレス) を書いてください"

  # 表のデフォルトを一括適用 (デフォルト値の定義は settings_table に一元化)
  apply_setting_defaults
  # Web 検索の SearXNG は、運用者が自分のもの (AI_ROUTER_SEARXNG_URL) を書かなければ、この機械に入れる
  if [[ -z "${INSTALL_SEARXNG:-}" ]]; then
    if [[ -n "$AI_ROUTER_SEARXNG_URL" ]]; then
      INSTALL_SEARXNG=false
    else
      INSTALL_SEARXNG=true
    fi
  fi

  validate_bool AI_ROUTER_ADMIN_PUBLIC
  validate_app_tokens
  local install
  for install in INSTALL_OLLAMA INSTALL_AI_WORKER INSTALL_AI_YOMITOKU INSTALL_AI_FACE INSTALL_AI_CLIP \
    INSTALL_AI_KOKORO INSTALL_AI_SEPARATOR INSTALL_AI_BIREFNET INSTALL_AI_WHISPER INSTALL_SEARXNG; do
    validate_bool "$install"
  done
  # Ollama のポートは、コンテナの中のループバックの番が読む (読めないとコンテナの中で止まる)。
  # ホストで先に確かめる。
  if [[ "$INSTALL_OLLAMA" == "true" ]]; then
    local ollama_hostport="${OLLAMA_HOST#http://}"
    ollama_hostport="${ollama_hostport#https://}"
    validate_port "The port of OLLAMA_HOST ($OLLAMA_HOST)" "${ollama_hostport##*:}"
  fi
  validate_searxng_settings
  validate_port AI_ROUTER_PORT "$AI_ROUTER_PORT"
  validate_port AI_ROUTER_LISTEN_PORT "$AI_ROUTER_LISTEN_PORT"
  validate_public_url AI_ROUTER_PUBLIC_URL "$AI_ROUTER_PUBLIC_URL"
  local data_dir_problem
  data_dir_problem="$(ai_router_data_dir_problem "$AI_ROUTER_DATA_DIR")"
  [[ -z "$data_dir_problem" ]] || die "AI_ROUTER_DATA_DIR ($AI_ROUTER_DATA_DIR): $data_dir_problem"
  # Caddy の LXD proxy 用の口 (CADDY_PROXY_PORT_AI) は、PROXY ヘッダを受けるのでほかには使えない
  [[ "$AI_ROUTER_PORT" != "$CADDY_PROXY_PORT_AI" && "$AI_ROUTER_LISTEN_PORT" != "$CADDY_PROXY_PORT_AI" ]] ||
    die "ポート $CADDY_PROXY_PORT_AI は、LXD の proxy が Caddy へ PROXY ヘッダを送る口 (CADDY_PROXY_PORT_AI) に使っています。AI_ROUTER_PORT・AI_ROUTER_LISTEN_PORT を変えてください"
  [[ "$AI_ROUTER_PORT" != "$AI_ROUTER_LISTEN_PORT" ]] ||
    die "AI_ROUTER_PORT と AI_ROUTER_LISTEN_PORT は別の値にしてください"

  # --- 表では表現できない導出値 ---
  AI_DATA_DIR_HOST_MOUNT=false
  if [[ -n "$AI_DATA_DIR" ]]; then
    AI_DATA_DIR_HOST_MOUNT=true
  fi
  if [[ -n "$AI_DATA_DIR" && "$AI_DATA_DIR" != /* ]]; then
    die "AI_DATA_DIR must be an absolute host path when set: $AI_DATA_DIR"
  fi
  [[ "$AI_CONTAINER_DATA_DIR" == /* ]] || die "AI_CONTAINER_DATA_DIR must be an absolute container path: $AI_CONTAINER_DATA_DIR"
  [[ "$AI_CONTAINER_DATA_DIR" != *\"* && "$AI_CONTAINER_DATA_DIR" != *\\* && "$AI_CONTAINER_DATA_DIR" != *[[:space:]]* ]] ||
    die "AI_CONTAINER_DATA_DIR must not contain quotes, backslashes or spaces: $AI_CONTAINER_DATA_DIR"
}
