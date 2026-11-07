# shellcheck shell=bash
# What the setup prints when it is done.

print_summary() {
  local data_summary router_url="${AI_ROUTER_PUBLIC_URL%/}"
  if [[ -n "${AI_DATA_DIR:-}" ]]; then
    data_summary="Data directory: $AI_DATA_DIR (mounted at $AI_CONTAINER_DATA_DIR)"
  else
    data_summary="Data directory: inside the LXD container at $AI_CONTAINER_DATA_DIR"
  fi

  cat <<EOT

AI-Router is installed in the LXD container $LXD_CONTAINER_NAME$([[ "$DEV_MODE" == "true" ]] && printf ' (dev: the host tree is mounted at /opt/ai-router)').

AI-Router:     $router_url   (upstream $PUBLIC_BIND_ADDRESS:$AI_ROUTER_PORT; GET /healthz is open; everything else needs a token)
Admin screen:  $([[ "${AI_ROUTER_ADMIN_PUBLIC:-false}" == "true" ]] && printf '%s/ui/   (the admin token below)' "$router_url" || printf 'not opened (AI_ROUTER_ADMIN_PUBLIC); reach it from the container (the admin token below)')
Web search:    $(search_summary)
$data_summary

EOT
  print_ai_router_token_notice
  cat <<EOT
Check:
  curl -fsS $router_url/healthz
  curl -fsS -H "Authorization: Bearer <token>" $router_url/v1/capabilities

Useful commands:
  lxc exec $LXD_CONTAINER_NAME -- ai_router token list
  lxc exec $LXD_CONTAINER_NAME -- systemctl status caddy ai-router ollama $(ai_service_units | tr '\n' ' ')$([[ "$INSTALL_SEARXNG" == "true" ]] && printf 'ai-searxng')
  ./ai-router-setup.sh apply-config$([[ "$DEV_MODE" == "true" ]] && printf ' --dev')   # after editing $CONFIG_FILE

EOT
  if [[ -n "${AI_ROUTER_APP_TOKENS:-}" ]]; then
    cat <<EOT
To connect an app (docs/connect-apps.md): its AI-Router URL is $router_url, and
the tokens in AI_ROUTER_APP_TOKENS are made for it. They are secrets, so they
are not printed here. To list their names, and to print one (to a terminal or a
file you choose):
  ./ai-router-setup.sh tokens$([[ "$DEV_MODE" == "true" ]] && printf ' --dev')
  ./ai-router-setup.sh tokens <name>$([[ "$DEV_MODE" == "true" ]] && printf ' --dev')

EOT
  else
    cat <<EOT
To connect an app (docs/connect-apps.md): make it a token, either with
AI_ROUTER_APP_TOKENS in $CONFIG_FILE (name:type, then ./ai-router-setup.sh apply-config) or
by hand in the container (ai_router token create --name <name> --policy <file>).

EOT
  fi
  print_ai_router_plain_http_warning
  cat <<EOT
Generated secrets (the embedding server's key) are in $(host_secrets_file) (host), with a copy at
$(container_secrets_file) in the container.

EOT
}

# Where the Web search goes (INSTALL_SEARXNG, AI_ROUTER_SEARXNG_URL), on one line.
search_summary() {
  if [[ "$INSTALL_SEARXNG" == "true" ]]; then
    printf 'SearXNG in Docker in the container (127.0.0.1:%s; a token needs "search" in its services)' "$SEARXNG_PORT"
  elif [[ -n "${AI_ROUTER_SEARXNG_URL:-}" ]]; then
    printf '%s (your SearXNG)' "$AI_ROUTER_SEARXNG_URL"
  else
    printf 'off (INSTALL_SEARXNG = false)'
  fi
}

# The admin's first token, once: it is not kept anywhere, and the router keeps
# only its hash. Nothing when this run made none (an earlier one did).
print_ai_router_token_notice() {
  if [[ -n "$FIRST_AI_ROUTER_ADMIN_TOKEN" ]]; then
    cat <<EOT
AI-Router's admin token (shown this once; only its hash is kept):

  $FIRST_AI_ROUTER_ADMIN_TOKEN

  Paste it into the admin screen. To make another, or if this is lost, in the container:
  echo '{"admin": true}' | ai_router token create --name <name> --policy -

EOT
  else
    cat <<EOT
AI-Router has an admin token from an earlier setup (not shown again). To make another:
  echo '{"admin": true}' | lxc exec -T $LXD_CONTAINER_NAME -- ai_router token create --name <name> --policy -

EOT
  fi
}

# AI-Router has a token on every path but /healthz and the screen, and a plain-http
# URL sends it in the clear.
print_ai_router_plain_http_warning() {
  [[ "${AI_ROUTER_PUBLIC_URL,,}" == http://* ]] || return 0
  cat <<EOT
WARNING: AI_ROUTER_PUBLIC_URL ($AI_ROUTER_PUBLIC_URL) が平文の http です。
  トークンも、AI に送る内容 (利用者のファイルを含みます) も暗号化されずに流れます。
  インターネットや信頼できない経路に開く前に、TLS を終端するプロキシをこのホストの前に置き
  ($PUBLIC_BIND_ADDRESS:$AI_ROUTER_PORT へ中継)、AI_ROUTER_PUBLIC_URL をその https:// の URL にして
  ./ai-router-setup.sh を流し直してください。詳しくは docs/setup.md の「TLS で公開する」。

EOT
}
