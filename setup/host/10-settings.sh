# shellcheck shell=bash
# The settings' table (every setting's name, where it goes, its default and its
# description), what follows from it, and `./ai-router-setup.sh settings`.

# =============================================================================
# 設定レジストリ (Single Source of Truth)
#
# 全設定を 1 行 1 設定で定義する: NAME|書き込み先|デフォルト|説明
#   書き込み先: h=ホストのみ / c=コンテナへ伝搬 (/root/ai-router-settings.env)
#               a=ai-worker.env にも書く (ai-yomitoku / ai-face / ai-clip / ai-kokoro / ai-separator)
#               w=whisper.env にも書く (ai-whisper)
#               l=embedding.env にも書く (ai-embedding)
#               x=特殊 (専用ロジックで生成される。文書化のための行)
#               a / w / l は、そのプロセスが読む名前にだけ付ける。各ユニットは
#               自分の env ファイルしか読まないので、付けなければ値は届かず、付けすぎれば
#               要らない値 (鍵を含む) が届く
#   デフォルト: 文字列。$VAR 参照は解決時に展開される。特殊値:
#     !secret:N = 未設定なら rand_b64 N で自動生成し設定ファイル側へ永続化
#                 (resolve_setup_secrets。コンテナにも写しを置き、ホストに無ければ読み戻す)
#     !code     = source_config 内の専用ロジックで導出 (行は文書化と伝搬用)
#     !required = 既定値が無く、運用者が書く。無ければ source_config が止める
#
# 設定一覧を見るには: ./ai-router-setup.sh settings
# TOML リファレンスを出すには: ./ai-router-setup.sh settings --toml
# =============================================================================
settings_table() {
  cat <<'TABLE'
DEV_MODE|c|!code|--dev フラグで設定される (直接編集しない)
CONTAINER_TIMEZONE|c||コンテナのタイムゾーン (未設定=UTC)
LXD_CONTAINER_NAME|h|!code|LXD コンテナ名 (既定: 本番=ai-router / dev=ai-router-dev)
LXD_IMAGE|h|ubuntu:26.04|LXD コンテナのベースイメージ (ubuntu:X.Y。systemd 257 以上。docs/setup.md の「対応する環境」)
RECREATE_CONTAINER|h|false|true で既存コンテナを破棄して再作成
PUBLIC_BIND_ADDRESS|h|!required|LXD proxy がホスト側で LISTEN するアドレス (既定値は無い)
ENABLE_GPU|h|auto|GPU パススルー (auto/none/1/GPU UUID/JSON 指定)
DEV_SOURCE_DIR|h|$SCRIPT_DIR|dev モードでコンテナにマウントするリポジトリのパス
AI_DATA_DIR|h||ホスト側データディレクトリ (空=LXD のストレージに保存)。AI-Router のデータベース (router.db・トークン)・Ollama のモデル・ログが入る
ALLOW_DATA_MOUNT_CHANGE|h|false|true のときだけ、コンテナの既存のデータのマウント (ai-data) を外す・別のディレクトリに差し替える。AI_DATA_DIR が空になった・変わったのに false なら止まる (設定の取り違えで、空のデータディレクトリのまま全サービスが作り直されるのを防ぐ)
AI_CONTAINER_DATA_DIR|c|/srv/ai-data|コンテナ内のデータディレクトリ
AI_ROUTER_PORT|c|28090|AI-Router のホスト公開ポート (Caddy が 1 ポートで開く。呼ぶアプリはここを AI-Router の URL にする)
AI_ROUTER_PUBLIC_URL|c|http://$PUBLIC_BIND_ADDRESS:$AI_ROUTER_PORT|AI-Router の公開 URL (呼び手が使う URL。https:// なら Caddy が HSTS を付ける。capabilities の public_url になる。TLS はこのホストの前に置くプロキシで終端する)
AI_ROUTER_ADMIN_PUBLIC|c|false|管理画面 (/ui/) と管理の API (/admin/) も外に出すか。既定の false では外からは 404 (管理は、コンテナの中の 127.0.0.1 から)。外から管理するなら true。どちらも管理のトークンが要る
AI_ROUTER_LISTEN_PORT|c|8700|AI-Router がコンテナの 127.0.0.1 で待ち受けるポート (Caddy と、コンテナの中の管理コマンドが使う。ループバックの番が root と Caddy だけに絞る)
AI_ROUTER_DATA_DIR|c|$AI_CONTAINER_DATA_DIR/router|AI-Router のデータの場所 (router.db とファイルの仮置き。絶対パス。変換用の子からは見えなくする)
AI_ROUTER_SEARXNG_URL|c||運用者が自分で用意した SearXNG の URL (http・https。JSON の答え search.formats の json が要る)。書くと、この機械に Docker と SearXNG を入れず (INSTALL_SEARXNG の既定が false になる)、AI-Router の Web 検索 (search・サーバー側の web_search・ターンの web_search) がこれを使う。空なら INSTALL_SEARXNG が入れる SearXNG
AI_ROUTER_YT_DLP|c|false|AI-Router のターンに yt-dlp のツール (yt_dlp_info / yt_dlp_search / yt_dlp_download) を出すか。yt-dlp は変換用の利用者・空の環境で、公開アドレスの 80/443 だけを通す中継を通して動く
AI_ROUTER_EXTRA_TOML|c||ai-router.toml の末尾にそのまま足す TOML ([groups.gpu1] の vram_mb、[harness] の mcp_servers・mcp_roots・mcp_timeout_seconds、[turns] の code_sandbox・http_request、[arbiter] など。docs/ai-router.md)
AI_ROUTER_APP_TOKENS|c||セットアップが作るアプリのトークン。<名前>:<型> をカンマで区切る (名前は運用者が付ける。型は app = アプリが自分の仕事で呼ぶ、index = アプリの背景のワーカーが呼ぶ短い範囲。例 my-app:app,my-app-index:index)。作ったトークンはコンテナの /etc/ai-router/tokens/ に (root の 0600)、アプリへは ./ai-router-setup.sh tokens <名前> で渡す (docs/connect-apps.md)
INSTALL_AI_WORKER|c|true|AI サービス個別スイッチ (INSTALL_AI_*) の一括既定値
INSTALL_AI_YOMITOKU|c|$INSTALL_AI_WORKER|OCR サービス ai-yomitoku を有効化 (ポートは deploy/ai-services.json)
INSTALL_AI_FACE|c|$INSTALL_AI_WORKER|顔認識サービス ai-face を有効化 (ポートは deploy/ai-services.json)
INSTALL_AI_CLIP|c|$INSTALL_AI_WORKER|CLIP 埋め込みサービス ai-clip を有効化 (ポートは deploy/ai-services.json)
INSTALL_AI_KOKORO|c|$INSTALL_AI_WORKER|読み上げサービス ai-kokoro (Kokoro TTS。ポートは deploy/ai-services.json。重み・声・UniDic の約 1.1GB を sha256 を確かめて取る)
INSTALL_AI_SEPARATOR|c|$INSTALL_AI_WORKER|音源の分離サービス ai-separator (UVR-MDX-NET。ポートは deploy/ai-services.json。重みは上流から取って sha256 を確かめる)
INSTALL_AI_WHISPER|c|$INSTALL_AI_WORKER|文字起こしサービス ai-whisper (ポートは deploy/ai-services.json。whisper_service と変換の仲介 ai_convert_run を単体ビルドする)
INSTALL_OLLAMA|c|true|Ollama (チャット/キャプション LLM) をインストールするか
INSTALL_SEARXNG|c|!code|Web 検索の SearXNG を、この機械に Docker (公式の apt のリポジトリ) の compose で入れ、AI-Router の Web 検索 (search) に使うか (既定は、AI_ROUTER_SEARXNG_URL が空なら true)。false なら Web 検索なし (capabilities の search は unavailable)。POST /v1/search とサーバー側の web_search を使えるのは、方針の services に search があるトークン (型 app のトークンにはある)。ターン API の web_search (A1 まで) は、トークンの tools の builtin:web で決まる。docs/setup.md の「Web 検索 (SearXNG)」
SEARXNG_PORT|c|8790|SearXNG がコンテナの 127.0.0.1 で待ち受けるポート (Docker が公開する。ループバックの番が root (AI-Router) だけに絞る)
AI_WORKER_LOCK|c|auto|AI ワーカーの venv に入れる一覧 (apps/ai-worker/locks)。auto は GPU から: NVIDIA の compute capability 7.5 以上は cuda、未満は cu126 (x86_64 だけ)、NVIDIA が無ければ cpu (AMD・Intel 向けの torch と onnxruntime も cpu の一覧)。cuda / cu126 / cpu で固定もできる
AI_WORKER_MAX_INFERENCE_BATCH|ca|16|AI サービスが 1 回の推論でまとめる最大件数
AI_WORKER_IDLE_RESTART_SECONDS|ca|600|完全アイドルがこの秒数続いたら自己再起動してメモリを OS へ返す (0 以下=無効)
AI_WORKER_MODEL_IDLE_TIMEOUT|ca|120|読み込んだモデルをこの秒数使わなかったら外して (V)RAM を返す (0 以下=外さない)
AI_WORKER_MAX_IDLE_RSS_MB|ca|2048|アンロード後の RSS がこの MB を超えていたら自己再起動 (0=無効)
AI_WORKER_DROP_FILE_CACHE|ca|true|アンロード後にモデルファイルのページキャッシュを落とす
AI_WORKER_MODEL_CACHE_DIRS|ca||モデルキャッシュのディレクトリ (os.pathsep 区切り。空=~/.cache 配下の既定)
PHOTO_AI_DEVICE_POLICY|ca|auto|画像系サービス (face/clip) のデバイス選択ポリシー
PHOTO_IMAGE_EMBEDDING_MODEL|ca|google/siglip2-base-patch16-256|画像埋め込みモデル (ai-clip が読み込むモデル。多言語。呼ぶアプリは AI-Router の答え (`/v1/engines` の clip) でこのモデル名を知る)
PHOTO_IMAGE_EMBEDDING_TRUST_REMOTE_CODE|ca|false|画像埋め込みモデルの読み込みで trust_remote_code を許すか
PHOTO_FACE_DET_SIZE|ca|640|顔検出の入力解像度
AI_ROUTER_NATIVE_STACK_ROOT|cwl|/var/lib/ai-router-state/native-stack|native-stack (プレビルドバイナリ+モデル) のルート。コンテナの木の外で、セットアップは要る束だけを置く (木は毎回入れ替わる)
AI_ROUTER_NATIVE_SOURCE_ROOT|cwl|$AI_ROUTER_NATIVE_STACK_ROOT/native|native ソースツリーの場所
AI_ROUTER_NATIVE_BINARY_ROOT|cwl|$AI_ROUTER_NATIVE_STACK_ROOT/prebuilt-binaries|プレビルドバイナリのルート
AI_ROUTER_NATIVE_BACKEND|cwl|auto|native バイナリ (whisper.cpp / llama.cpp) の計算バックエンド既定 (auto/cuda/hip/vulkan/openvino/cpu。WHISPER_CPP_BACKEND / LLAMA_CPP_BACKEND が優先)
AI_ROUTER_NATIVE_PROBE|cwl|true|native バイナリを起動前に実プローブして使えるバックエンドを選ぶ (false で候補順のまま使う)
WHISPER_CPP_BIN|cwl|$AI_ROUTER_NATIVE_BINARY_ROOT|whisper-cli の探索ルートまたはバイナリパス
WHISPER_CPP_MODEL|cw|$AI_ROUTER_NATIVE_SOURCE_ROOT/whisper.cpp/models/ggml-large-v3-turbo.bin|Whisper モデルファイル
WHISPER_CPP_THREADS|cw|4|Whisper のスレッド数
WHISPER_CPP_MAX_LEN|cw|0|セグメント最大長 (0=無制限)
WHISPER_CPP_NO_GPU|cwl|false|true で Whisper を CPU 強制
WHISPER_CPP_BEAM_SIZE|cw|5|Whisper のビーム幅 (1=グリーディ。小さくすると出力が崩れやすい)
WHISPER_CPP_BACKEND|cwl|auto|whisper.cpp の計算バックエンド固定 (auto/cuda/hip/vulkan/openvino/cpu)
AI_IMAGE_UPSCALE_BINARY|c|/usr/local/lib/realesrgan-ncnn-vulkan/realesrgan-ncnn-vulkan|realesrgan バイナリのパス (root だけが書ける場所。データディレクトリの中は不可)
AI_IMAGE_UPSCALE_MODEL_DIR|c|/usr/local/lib/realesrgan-ncnn-vulkan/models|realesrgan モデルディレクトリ (root だけが書ける場所。データディレクトリの中は不可)
AI_IMAGE_UPSCALE_TILE_SIZES|c|128,96,64|アップスケールのタイルサイズ候補
LLAMA_CPP_BIN|cwl|$AI_ROUTER_NATIVE_BINARY_ROOT|llama.cpp バイナリの探索ルート
LLAMA_CPP_BACKEND|cwl|auto|llama.cpp の計算バックエンド固定 (auto/cuda/hip/vulkan/openvino/cpu)
AI_EMBEDDING_NATIVE_BIN|cwl||llama-embedding バイナリの明示パス (空=自動探索)
LLAMA_CPP_LIBRARY_PATH|cwl||llama.cpp 共有ライブラリの明示パス (空=自動)
LLAMA_CPP_EMBEDDING_SERVER_HOST|c|127.0.0.1|埋め込みサーバのバインドアドレス
LLAMA_CPP_EMBEDDING_SERVER_PORT|c|$(ai_service_port embedding)|埋め込みサーバのポート (既定は deploy/ai-services.json の embedding)
LLAMA_CPP_EMBEDDING_SERVER_API_KEY|c|!secret:36|埋め込みサーバ (llama-server) の API キー (自動生成。埋め込みサーバには embedding.env の LLAMA_API_KEY で渡し、AI-Router の行の鍵に入れる。/health と /v1/models だけはキー無しで通る)
AI_EMBEDDING_NATIVE_MODEL|c|$AI_ROUTER_NATIVE_SOURCE_ROOT/llama.cpp/models/bge-m3-q8_0.gguf|埋め込みモデル (native-stack の llama の束と一緒に置く bge-m3)
AI_EMBEDDING_NATIVE_THREADS|c|4|埋め込みサーバのスレッド数
AI_EMBEDDING_NATIVE_CONTEXT|c|8192|埋め込みのコンテキスト長
AI_EMBEDDING_NATIVE_BATCH|c|8192|埋め込みのバッチサイズ
AI_EMBEDDING_NATIVE_UBATCH|c|8192|埋め込みのマイクロバッチサイズ
AI_EMBEDDING_NATIVE_GPU_LAYERS|c|999|GPU に載せるレイヤ数 (999=全部)
OLLAMA_VERSION|c||Ollama の版 (空=ai-router-setup.sh に sha256 ごと固定した版。ほかの版を書くと止まる: 版を変えるときは PINNED_OLLAMA_VERSION と PINNED_OLLAMA_SHA256 を更新する)
OLLAMA_HOST|c|127.0.0.1:11434|Ollama サーバのバインド (host:port)。最初のエンドポイント表の Ollama の行をここに向ける
OLLAMA_MODELS|c|$AI_CONTAINER_DATA_DIR/cache/ollama/models|Ollama モデルの保存先
OLLAMA_NO_CLOUD|c|1|Ollama のクラウド機能を無効化

# --- 以下は生成ファイル内で専用ロジックが書き込む項目 (文書化のみ) ---
MALLOC_ARENA_MAX|x|2|ai-worker.env / ai-router.env 固定値: glibc malloc アリーナ数制限 (解放済みメモリを OS へ返すため)
AI_EMBEDDING_NATIVE_BACKEND_STATE_DIR|x|/run/ai-router/native-backends/llama|embedding.env 固定値: llama バックエンド状態ディレクトリ
GGML_BACKEND_STATE_DIR|x|/run/ai-router/native-backends/llama|embedding.env / whisper.env 固定値: ggml バックエンド状態ディレクトリ
WHISPER_CPP_BACKEND_STATE_DIR|x|/run/ai-router/native-backends/whisper|whisper.env 固定値: whisper バックエンド状態ディレクトリ
TABLE
}

# 表のデフォルトを未設定の変数へ適用する (: "${VAR:=default}" と同じ意味論)。
# 秘密 (!secret) はここでは埋めない。コンテナに残した写しを読み戻せるのは
# コンテナを起こした後なので、resolve_setup_secrets が埋める。
apply_setting_defaults() {
  local name dests default desc
  while IFS='|' read -r name dests default desc; do
    [[ -z "$name" || "$name" == '#'* || "$dests" == *x* ]] && continue
    case "$default" in
      '!code'|'!required'|'!secret:'*) continue ;;
      *)
        if [[ -z "${!name:-}" ]]; then
          eval "printf -v $name '%s' \"$default\""
        fi
        ;;
    esac
  done < <(settings_table)
}

# 指定の書き込み先 (h/c/a/w/l) を持つ設定名を表の順で出力する
settings_for_dest() {
  local key="$1" name dests rest
  while IFS='|' read -r name dests rest; do
    [[ -z "$name" || "$name" == '#'* || "$dests" == *x* ]] && continue
    [[ "$dests" == *"$key"* ]] && printf '%s\n' "$name"
  done < <(settings_table)
  return 0
}

# 自動生成される秘密 (!secret) の設定名一覧
settings_secret_names() {
  local name dests default rest
  while IFS='|' read -r name dests default rest; do
    [[ "$default" == '!secret:'* ]] && printf '%s\n' "$name"
  done < <(settings_table)
  return 0
}

# 秘密のうち、このノードが持つもの。持つのは埋め込みサーバーの鍵
# (LLAMA_CPP_EMBEDDING_SERVER_API_KEY。AI-Router が行の鍵として持つ) だけ。
# AI-Router のトークンは AI-Router 自身が作り (ハッシュしか持たない)、ここに秘密は無い。
role_secret_names() {
  settings_secret_names
}

# 秘密を自動生成するときのバイト数 (表の !secret:N の N)
settings_secret_length() {
  local want="$1" name dests default rest
  while IFS='|' read -r name dests default rest; do
    if [[ "$name" == "$want" && "$default" == '!secret:'* ]]; then
      printf '%s\n' "${default#*:}"
      return 0
    fi
  done < <(settings_table)
  return 1
}

# ============================================================== settings ====
# 設定リファレンス。レジストリ表 (settings_table) から自動生成するので
# 実装と一覧が乖離しない。
#   ./ai-router-setup.sh settings          一覧表示
#   ./ai-router-setup.sh settings --toml   コメント付き TOML リファレンスを出力
cmd_settings() {
  local mode="${1:-list}"
  local name dests default desc

  case "$mode" in
    --toml)
      cat <<'HEADER'
# =============================================================================
# AI-Router 設定リファレンス (./ai-router-setup.sh settings --toml で自動生成)
#
# - キー名がそのまま設定名。TOML のセクションは整理用で意味を持たない
#   (どのセクションに書いてもよい。セクション無しでもよい)。
# - [env] セクションだけは特別で、この表に無い環境変数を自由に定義して
#   コンテナと、各サービスの env ファイル (ai-worker.env・whisper.env・
#   embedding.env) のすべてへ伝搬できる。
# - "自動生成" の秘密は初回セットアップで <設定名>.secrets.env に保存される。
# =============================================================================

HEADER
      while IFS='|' read -r name dests default desc; do
        [[ -z "$name" || "$name" == '#'* ]] && continue
        case "$default" in
          '!secret:'*) default='(自動生成)' ;;
          '!code')     default='(自動導出)' ;;
          '!required') default='(必須)' ;;
        esac
        if [[ "$dests" == *x* ]]; then
          printf '## %s (生成ファイル内の導出値 -- 設定不可)\n#%s = "%s"\n\n' "$desc" "$name" "$default"
        else
          printf '## %s\n#%s = "%s"\n\n' "$desc" "$name" "$default"
        fi
      done < <(settings_table)
      ;;
    list|*)
      printf '設定一覧 (書き込み先: h=ホストのみ c=コンテナ a=ai-worker.env w=whisper.env l=embedding.env x=自動導出)\n'
      printf 'TOML リファレンス出力: ./ai-router-setup.sh settings --toml\n\n'
      while IFS='|' read -r name dests default desc; do
        [[ -z "$name" || "$name" == '#'* ]] && continue
        case "$default" in
          '!secret:'*) default='(自動生成)' ;;
          '!code')     default='(自動導出)' ;;
          '!required') default='(必須)' ;;
          '')          default='(空)' ;;
        esac
        printf '%s [%s] 既定: %s\n    %s\n' "$name" "$dests" "$default" "$desc"
      done < <(settings_table)
      ;;
  esac
}
