# shellcheck shell=bash
# AI-Router's first tokens, made once the container is installed. The router's
# own database is the container's; these go through its command line there
# (`ai_router`, the link the installer makes), not through the network.

# The admin's token, the one thing the summary shows once. It lives in this
# variable only: no file, no log (the container's installer does not make it).
FIRST_AI_ROUTER_ADMIN_TOKEN=""

# Where the tokens the setup made for the RAG-System stay in the container
# (root's, 0600). The admin's is shown once and kept nowhere.
AI_ROUTER_TOKENS_DIR=/etc/ai-router/tokens

# The names of the tokens made for the RAG-System (docs/connect-rag-system.md).
RAG_SYSTEM_TOKEN_NAMES=(rag-system rag-index)

ai_router_in_container() {
  lxc exec -T "$LXD_CONTAINER_NAME" -- ai_router "$@"
}

# Whether a live token of this name is in the router's database.
ai_router_token_live() {  # <name>
  ai_router_in_container token list 2>/dev/null |
    awk -v name="$1" 'NR > 1 && $2 == name && $3 == "live" { found = 1 } END { exit !found }'
}

# The token's name, made with the policy on stdin; the token alone on stdout.
ai_router_make_token() {  # <name>
  local token
  token="$(ai_router_in_container token create --name "$1" --policy - 2>/dev/null)" || return 1
  [[ "$token" == air_* ]] || return 1
  printf '%s' "$token"
}

# The policy of a RAG-System token, by its name.
rag_system_token_policy() {  # <name>
  case "$1" in
    rag-system) ai_router_app_policy ;;
    rag-index) ai_router_index_policy ;;
    *) return 1 ;;
  esac
}

# The tokens the setup made for the RAG-System, each given again the policy
# this setup says (a field added to it since, `skip_confirmation`, is not left
# off the token of an earlier install). The token and its secret stay.
apply_rag_system_policy() {
  [[ "${AI_ROUTER_RAG_TOKENS:-true}" == "true" ]] || return 0
  local name
  for name in "${RAG_SYSTEM_TOKEN_NAMES[@]}"; do
    ai_router_token_live "$name" || continue
    rag_system_token_policy "$name" | ai_router_in_container token set-policy "$name" --policy - >/dev/null 2>&1 ||
      die "$name のトークンの方針を当て直せません (lxc exec $LXD_CONTAINER_NAME -- ai_router token set-policy $name --policy <file>。AI-Router が古いと、このコマンドがありません)"
  done
}

# The tokens a node starts with:
#  - admin: for the admin screen and admin work (policy {"admin": true} and
#    nothing else). Made when no live one is there; shown once, by the summary.
#    Lost, it is made again by hand (docs/setup.md): the router keeps only its
#    hash.
#  - rag-system, rag-index (AI_ROUTER_RAG_TOKENS): for the RAG-System that
#    will call this AI-Router, made as docs/connect-rag-system.md says and kept
#    in AI_ROUTER_TOKENS_DIR (root's, 0600). `./ai-router-setup.sh tokens`
#    prints them. One that is live and has no file (the file was lost) is
#    revoked and made again; one that is live and has its file keeps its secret
#    and is given the policy of this setup again (`token set-policy`) on each
#    run.
make_first_ai_router_tokens() {
  if ! ai_router_token_live admin; then
    FIRST_AI_ROUTER_ADMIN_TOKEN="$(printf '%s' '{"admin": true}' | ai_router_make_token admin)" ||
      die "AI-Router の最初の管理トークンを作れません (lxc exec $LXD_CONTAINER_NAME -- ai_router token list で、データベースを開けるか確かめてください。形の違う router.db は消して作り直します: docs/ai-router.md)"
  fi
  ensure_rag_system_tokens
}

# The tokens for the RAG-System: made when one is not there (or is live with
# no file, lost), and given the policy this setup says. Run by the setup and
# by apply-config.
ensure_rag_system_tokens() {
  [[ "${AI_ROUTER_RAG_TOKENS:-true}" == "true" ]] || return 0
  local name file token
  for name in "${RAG_SYSTEM_TOKEN_NAMES[@]}"; do
    file="$AI_ROUTER_TOKENS_DIR/$name"
    if ai_router_token_live "$name" && lxc exec -T "$LXD_CONTAINER_NAME" -- test -s "$file"; then
      continue
    fi
    if ai_router_token_live "$name"; then
      ai_router_in_container token revoke "$name" >/dev/null 2>&1 || die "$name のトークンを取り消せません"
    fi
    token="$(rag_system_token_policy "$name" | ai_router_make_token "$name")" || die "$name のトークンを作れません"
    printf '%s\n' "$token" |
      lxc exec -T "$LXD_CONTAINER_NAME" -- sh -c 'umask 077 && install -d -m 0700 "$1" && cat >"$1/$2"' sh "$AI_ROUTER_TOKENS_DIR" "$name" ||
      die "$name のトークンをコンテナに置けません"
  done
  apply_rag_system_policy
}

# `./ai-router-setup.sh tokens [name]`: the RAG-System's token of that name
# (rag-system by default) on stdout, from the container; with --env, the lines
# a RAG-System's settings take (AI_ROUTER_URL, AI_ROUTER_TOKEN,
# AI_ROUTER_WORKER_TOKEN). The token is a secret: this is the one way it leaves
# the container, to a terminal or a file the operator chooses.
cmd_tokens() {  # [--env | <name>]
  local mode="${1:-rag-system}" name
  [[ "${AI_ROUTER_RAG_TOKENS:-true}" == "true" ]] ||
    die "AI_ROUTER_RAG_TOKENS=false のため、RAG-System 用のトークンは作っていません"
  lxc info "$LXD_CONTAINER_NAME" >/dev/null 2>&1 ||
    die "コンテナ $LXD_CONTAINER_NAME がありません。先に ./ai-router-setup.sh${DEV_MODE:+ --dev} で入れてください"
  case "$mode" in
    --env)
      printf 'AI_ROUTER_URL=%s\n' "${AI_ROUTER_PUBLIC_URL%/}"
      printf 'AI_ROUTER_TOKEN=%s\n' "$(read_rag_system_token rag-system)"
      printf 'AI_ROUTER_WORKER_TOKEN=%s\n' "$(read_rag_system_token rag-index)"
      ;;
    rag-system | rag-index)
      name="$mode"
      read_rag_system_token "$name"
      printf '\n'
      ;;
    *) die "使い方: ./ai-router-setup.sh tokens [rag-system|rag-index|--env] [--dev] [設定ファイル]" ;;
  esac
}

read_rag_system_token() {  # <name>
  local token
  token="$(lxc exec -T "$LXD_CONTAINER_NAME" -- cat "$AI_ROUTER_TOKENS_DIR/$1" 2>/dev/null | tr -d '\n')" || true
  [[ "$token" == air_* ]] || die "$1 のトークンがコンテナにありません ($AI_ROUTER_TOKENS_DIR/$1)。./ai-router-setup.sh を流し直すと作ります"
  printf '%s' "$token"
}
