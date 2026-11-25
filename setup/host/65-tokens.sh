# shellcheck shell=bash
# AI-Router's first tokens, made once the container is installed. The router's
# own database is the container's; these go through its command line there
# (`ai_router`, the link the installer makes), not through the network.

# The admin's token, the one thing the summary shows once. It lives in this
# variable only: no file, no log (the container's installer does not make it).
FIRST_AI_ROUTER_ADMIN_TOKEN=""

# Where the tokens the setup made for the apps stay in the container
# (root's, 0600). The admin's is shown once and kept nowhere.
AI_ROUTER_TOKENS_DIR=/etc/ai-router/tokens

ai_router_in_container() {
  lxc exec -T "$LXD_CONTAINER_NAME" -- ai_router "$@"
}

# Whether a live token of this name is in the router's database: not revoked.
# One the admin turned off for a time (`disabled`, disable-switches-2026-11-25.md)
# is live too: it keeps its name and secret, and is not made again.
ai_router_token_live() {  # <name>
  ai_router_in_container token list 2>/dev/null |
    awk -v name="$1" 'NR > 1 && $2 == name && ($3 == "live" || $3 == "disabled") { found = 1 } END { exit !found }'
}

# The token's name, made with the policy on stdin; the token alone on stdout.
ai_router_make_token() {  # <name>
  local token
  token="$(ai_router_in_container token create --name "$1" --policy - 2>/dev/null)" || return 1
  [[ "$token" == air_* ]] || return 1
  printf '%s' "$token"
}

# The apps' tokens (AI_ROUTER_APP_TOKENS, docs/connect-apps.md): "name:type"
# pairs, one per line on stdout. The name is the operator's; the type picks the
# policy (app_token_policy). The setting is checked by validate_app_tokens.
app_token_pairs() {
  local pair
  for pair in ${AI_ROUTER_APP_TOKENS//,/ }; do
    printf '%s\n' "$pair"
  done
}

# The policy of an app token, by its type: `app` is an app that calls the
# router for its own work, `index` an app's background workers (a short range).
app_token_policy() {  # <type>
  case "$1" in
    app) ai_router_app_policy ;;
    index) ai_router_index_policy ;;
    *) return 1 ;;
  esac
}

# Whether the setting is a list of name:type, the names plain and not the
# admin's, the types known, no name twice.
validate_app_tokens() {
  local pair name type seen=" "
  for pair in $(app_token_pairs); do
    name="${pair%%:*}"
    type="${pair#*:}"
    [[ "$pair" == *:* && "$name" =~ ^[a-z0-9][a-z0-9-]*$ && "$name" != admin ]] ||
      die "AI_ROUTER_APP_TOKENS の '$pair' は <名前>:<型> の形ではありません (名前は小文字・数字・- で、admin は使えません。例: my-app:app,my-app-index:index)"
    app_token_policy "$type" >/dev/null || die "AI_ROUTER_APP_TOKENS の '$pair' の型 '$type' を知りません (app か index)"
    [[ "$seen" != *" $name "* ]] || die "AI_ROUTER_APP_TOKENS に '$name' が 2 回あります"
    seen+="$name "
  done
}

# The tokens the setup made for the apps, each given again the policy this
# setup says for its type (a field added to it since is not left off the token
# of an earlier install). The token and its secret stay.
apply_app_token_policies() {
  local pair name
  for pair in $(app_token_pairs); do
    name="${pair%%:*}"
    ai_router_token_live "$name" || continue
    app_token_policy "${pair#*:}" | ai_router_in_container token set-policy "$name" --policy - >/dev/null 2>&1 ||
      die "$name のトークンの方針を当て直せません (lxc exec $LXD_CONTAINER_NAME -- ai_router token set-policy $name --policy <file>。AI-Router が古いと、このコマンドがありません)"
  done
}

# The tokens a node starts with:
#  - admin: for the admin screen and admin work (policy {"admin": true} and
#    nothing else). Made when no live one is there; shown once, by the summary.
#    Lost, it is made again by hand (docs/setup.md): the router keeps only its
#    hash.
#  - the apps' (AI_ROUTER_APP_TOKENS, docs/connect-apps.md): kept in
#    AI_ROUTER_TOKENS_DIR (root's, 0600). `./ai-router-setup.sh tokens <name>`
#    prints one. One that is live and has no file (the file was lost) is
#    revoked and made again; one that is live and has its file keeps its secret
#    and is given the policy of this setup again (`token set-policy`) on each
#    run.
make_first_ai_router_tokens() {
  if ! ai_router_token_live admin; then
    FIRST_AI_ROUTER_ADMIN_TOKEN="$(printf '%s' '{"admin": true}' | ai_router_make_token admin)" ||
      die "AI-Router の最初の管理トークンを作れません (lxc exec $LXD_CONTAINER_NAME -- ai_router token list で、データベースを開けるか確かめてください。形の違う router.db は消して作り直します: docs/ai-router.md)"
  fi
  ensure_app_tokens
}

# The apps' tokens: made when one is not there (or is live with no file, lost),
# and given the policy this setup says. Run by the setup and by apply-config.
ensure_app_tokens() {
  local pair name file token
  for pair in $(app_token_pairs); do
    name="${pair%%:*}"
    file="$AI_ROUTER_TOKENS_DIR/$name"
    if ai_router_token_live "$name" && lxc exec -T "$LXD_CONTAINER_NAME" -- test -s "$file"; then
      continue
    fi
    if ai_router_token_live "$name"; then
      ai_router_in_container token revoke "$name" >/dev/null 2>&1 || die "$name のトークンを取り消せません"
    fi
    token="$(app_token_policy "${pair#*:}" | ai_router_make_token "$name")" || die "$name のトークンを作れません"
    printf '%s\n' "$token" |
      lxc exec -T "$LXD_CONTAINER_NAME" -- sh -c 'umask 077 && install -d -m 0700 "$1" && cat >"$1/$2"' sh "$AI_ROUTER_TOKENS_DIR" "$name" ||
      die "$name のトークンをコンテナに置けません"
  done
  apply_app_token_policies
}

# `./ai-router-setup.sh tokens [name]`: the token of that name (made from
# AI_ROUTER_APP_TOKENS) on stdout, from the container; with no name, the names
# and types. The token is a secret: this is the one way it leaves the
# container, to a terminal or a file the operator chooses.
cmd_tokens() {  # [<name>]
  local name="${1:-}" pair
  [[ -n "${AI_ROUTER_APP_TOKENS:-}" ]] ||
    die "AI_ROUTER_APP_TOKENS が空で、セットアップが作ったアプリのトークンはありません (docs/connect-apps.md)"
  if [[ -z "$name" ]]; then
    for pair in $(app_token_pairs); do
      printf '%s (%s)\n' "${pair%%:*}" "${pair#*:}"
    done
    return 0
  fi
  lxc info "$LXD_CONTAINER_NAME" >/dev/null 2>&1 ||
    die "コンテナ $LXD_CONTAINER_NAME がありません。先に ./ai-router-setup.sh$(dev_flag) で入れてください"
  [[ " $(app_token_pairs | sed 's/:.*//' | tr '\n' ' ')" == *" $name "* ]] ||
    die "AI_ROUTER_APP_TOKENS に '$name' がありません。名前は ./ai-router-setup.sh tokens で見られます"
  read_app_token "$name"
  printf '\n'
}

read_app_token() {  # <name>
  local token
  token="$(lxc exec -T "$LXD_CONTAINER_NAME" -- cat "$AI_ROUTER_TOKENS_DIR/$1" 2>/dev/null | tr -d '\n')" || true
  [[ "$token" == air_* ]] || die "$1 のトークンがコンテナにありません ($AI_ROUTER_TOKENS_DIR/$1)。./ai-router-setup.sh を流し直すと作ります"
  printf '%s' "$token"
}
