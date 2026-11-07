# shellcheck shell=bash
# AI サービスの一覧は deploy/ai-services.json の 1 つ (セットアップ・AI-Router・
# AI ワーカー・画面が読む)。コンテナ側のインストールスクリプトにも、このファイルを
# そのまま入れる (setup/bundle-container.sh。そこでは一覧を展開した木の
# /opt/ai-router から読む)。
AI_SERVICES_MANIFEST="${AI_SERVICES_MANIFEST:-$SCRIPT_DIR/deploy/ai-services.json}"

# 一覧を 1 サービス 1 行で出す: 「name family unit install port model runtime」(無いものは -)。
# family はバックエンドが話す約束、runtime はこのリポジトリが動かすプログラム
# (ollama・ai-worker・whisper)。runtime の無いサービスは別の機械のエンジンで、
# セットアップは何も入れない (unit・install・port も無い。chat-features-2026-10-22.md S)。
ai_services() {
  python3 - "$AI_SERVICES_MANIFEST" <<'PY'
import json, sys
for s in json.load(open(sys.argv[1]))["services"]:
    print(s["name"], s["family"], *(str(s.get(key) or "-") for key in ("unit", "install", "port", "model", "runtime")))
PY
}

# 一覧の install の設定 (INSTALL_AI_* など。引数はその名前) で入れるサービスか。
# 無ければ入れない。
ai_service_installed() {
  [[ "$1" != "-" && "${!1:-true}" == "true" ]]
}

# 入れるサービスの name を空白区切りで出す。最初のエンドポイント表は、この一覧の
# サービスの行だけになる (ai_router_default_endpoints)。入れていないサービスの
# 行が残っていると、その仕事が存在しないサービスへ向かい続ける。
installed_ai_services() {
  local name install names=()
  while read -r name _ _ install _; do
    ai_service_installed "$install" && names+=("$name")
  done < <(ai_services)
  printf '%s' "${names[*]}"
}

# サービス (引数は name) のポート (一覧の port)。
ai_service_port() {
  local name port
  while read -r name _ _ _ port _; do
    [[ "$name" == "$1" ]] && printf '%s' "$port"
  done < <(ai_services)
  return 0
}

# このノードに入れる、このリポジトリが動かす AI サービス (ai-worker のモードと Whisper。
# Ollama は別) のポートを 1 行に 1 つ出す。どれも鍵を確かめないので、つないでよい
# 利用者はループバックの番が決める (write_loopback_guard)。
ai_local_service_ports() {
  local install port runtime
  while read -r _ _ _ install port _ runtime; do
    ai_service_installed "$install" || continue
    if [[ "$runtime" == "ai-worker" || "$runtime" == "whisper" ]]; then
      printf '%s\n' "$port"
    fi
  done < <(ai_services)
  return 0
}

# セットアップが入れうる AI サービスのユニット (Ollama は除く: ai-worker のモードと
# Whisper のサービス)。1 行に 1 つ。
ai_service_units() {
  local unit runtime
  while read -r _ _ unit _ _ _ runtime; do
    if [[ "$runtime" == "ai-worker" || "$runtime" == "whisper" ]]; then
      printf '%s\n' "$unit"
    fi
  done < <(ai_services)
  return 0
}

# The policy of an app token of type `app`, the token an app that calls this AI-Router for its own work uses: every model and
# service (the Web search too: its chat's web_search, ai-router-web-search-2026-11-07.md), the classes from the most urgent down (it asks for windows for its
# background work), a place for the files it hands over. The router's own tools
# of the turn are on but the files' and the photos' (those are the app's, which
# it hands to the turn itself): the app narrows them per turn (`builtin`, from its
# own tool policy). Its room for files is half of the router's whole store (the
# default `[files] total_mb`, 20 GiB), so that it cannot fill the store alone
# (RS-7). It may skip confirmation (`approval_mode: full`, "always
# allow"): the app's chat has that setting and decides who gets it
# (ai_chat_full_access_enabled), and the router refuses it to any token without
# it (ai-router-security-review-2026-11-01.md RS-2). Not the admin's.
ai_router_app_policy() {
  printf '%s' '{"models": ["*"], "services": ["llm", "embedding", "whisper", "ocr", "faces", "clip", "tts", "separation", "upscale", "image-gen", "music", "search"], "tools": {"providers": {"builtin:agent": true, "builtin:media": true, "builtin:web": true, "builtin:generate": true, "builtin:code": true}}, "max_class": "interactive", "concurrency": {"interactive": 8, "user_job": 4, "batch": 4}, "files_bytes": 10737418240, "files_ttl_seconds": 3600, "rate_per_minute": 6000, "skip_confirmation": true}'
}

# The policy of an app token of type `index`, the token an app's background workers use: only
# what the indexing calls, the models (the captions), the embeddings, the OCR, the
# faces, CLIP and Whisper (not the Web search), and none of the router's tools or files, and no skipping
# of confirmation. A worker is a process of the least trusted uid that reads the
# files, so it does not hold the chat's token (ai-router-security-review-2026-11-01.md
# RS-12).
ai_router_index_policy() {
  printf '%s' '{"models": ["*"], "services": ["llm", "embedding", "whisper", "ocr", "faces", "clip"], "max_class": "interactive", "concurrency": {"interactive": 8, "user_job": 4, "batch": 4}, "files_bytes": 0, "rate_per_minute": 6000}'
}

# The app's own units on this node (the AI services' are ai_service_units):
# the converter broker's socket (the Whisper service's ffmpeg runs through it),
# the embedding server (AI-Router serves it as a row of its table) and AI-Router.
# The installer starts them (start_app_units); a dev setup's host stops them
# before it mounts the tree again (stop_dev_units).
app_units() {
  printf '%s\n' ai-convert.socket ai-embedding ai-router
}

# The first table of AI-Router's endpoints, as the JSON `ai_router endpoints
# import --if-empty` takes: one row for each service this node installed (the
# list's: its address on this machine, the list's model for an LLM, the group
# gpu1), and the embedding server, which AI-Router serves (the key of its server
# is AI_ROUTER_EMBEDDING_KEY, kept out of the command line). Ollama is where
# OLLAMA_HOST binds (0.0.0.0 is this machine).
ai_router_default_endpoints() {
  local ollama_hostport="${OLLAMA_HOST:-127.0.0.1:11434}"
  ollama_hostport="${ollama_hostport#http://}"
  ollama_hostport="${ollama_hostport#https://}"
  [[ "$ollama_hostport" == 0.0.0.0:* ]] && ollama_hostport="127.0.0.1:${ollama_hostport#0.0.0.0:}"
  python3 - "$AI_SERVICES_MANIFEST" "$(installed_ai_services)" "$ollama_hostport" <<'PY'
import json, os, sys

manifest, installed, ollama = sys.argv[1], set(sys.argv[2].split()), sys.argv[3]
rows = []
for service in json.load(open(manifest))["services"]:
    name, port = service["name"], service.get("port")
    if service.get("runtime") is None or port is None:
        continue
    if name != "embedding" and (service.get("install") is None or name not in installed):
        continue
    url = f"http://{ollama}" if service["runtime"] == "ollama" else f"http://127.0.0.1:{port}"
    row = {"service": name, "url": url, "group": "gpu1"}
    if service.get("model"):
        row["model"] = service["model"]
    if name == "embedding":
        row["model"] = "bge-m3"
        if os.environ.get("AI_ROUTER_EMBEDDING_KEY"):
            row["api_key"] = os.environ["AI_ROUTER_EMBEDDING_KEY"]
    rows.append(row)
print(json.dumps(rows))
PY
}

# Why <dir> cannot be AI-Router's data directory, or nothing: an absolute path with
# no quote, backslash or space (it is written into a TOML file and a unit), that is
# not, and does not hold, a place the converters it is hidden from need (their
# programs, workspaces and devices: hiding it would hide those, so the router leaves it
# visible, and `install -d -m 0700` would change the mode of a directory the system
# uses: `/`, `/var`, `/var/lib` and `/opt` are among them). Both the host's settings
# check and the container's merge of AI_ROUTER_EXTRA_TOML ask it.
ai_router_data_dir_problem() {  # <dir>
  local dir="$1" base needed
  if [[ "$dir" != /* || "$dir" == *\"* || "$dir" == *\\* || "$dir" == *[[:space:]]* ]]; then
    printf '引用符・バックスラッシュ・空白の無い絶対パスで書いてください'
    return 0
  fi
  base="${dir%/}"
  for needed in /opt/ai-router /usr /etc /bin /sbin /lib /lib32 /lib64 /libx32 /proc /sys /dev /run /tmp /var/tmp /var/lib/ai-convert; do
    if [[ "$needed" == "$base" || "$needed/" == "$base"/* || "$base" == "$needed"/* ]]; then
      printf '変換用の子から隠せない場所です (プログラムや作業場所がそこにあるか、その親です: %s)。/srv/ai-data/router のような場所にしてください' "$needed"
      return 0
    fi
  done
  return 0
}
