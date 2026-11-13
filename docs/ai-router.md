# AI-Router

AI-Router は、AI の機能 (LLM と AI サービスの振り分け・GPU の割り振り・チャット・ジョブ・Web 検索) を、アプリケーションから分けて出すサーバーです。
もとは別のアプリケーションの一部で、2026-11-02 にこのリポジトリへ分けました (経緯は [repo-split-2026-11-02.md](AI/prs/repo-split-2026-11-02.md))。呼ぶ側は URL とアクセストークンだけを持ち、どのアプリケーションも同じトークンの仕組みで使えます。チャット (ターン API・ハーネス) は、別のチャットサーバー (`chat/`。`sskrc/ai-chat` に分ける途中) へ移しています ([chat/README.md](../chat/README.md))。
全体の設計と段は [方針](AI/plan/done/ai-router-2026-11-01.md) にあります。

この文書に書くのは、**いま動くものだけ** (段 R1〜R7 と、管理画面の F7、呼び手のクライアントと「使える機能」の段 C1、ファイルのジョブの段 C4、エンジン情報の段 R8、ほかのアプリへの組み込みの段 D1、Web 検索の段 W1、互換 API のサーバー側の `web_search` の段 W2、エージェントの CLI を向ける手順の段 W6、Anthropic の形の途中の `system` のメッセージの段 W7、それを Anthropic の行に位置のまま送る段 W8、Web 検索の答え・情報の箱・候補の段 W9) です。ほかは [予定](#予定) に、方針へのリンクだけを置きます。

## いま動くもの

- アクセストークンの作成・一覧・取り消し (管理の CLI と、管理の API・[管理画面](#管理画面))
- エンドポイントの表と束の取り込み (管理の CLI と、管理の API・管理画面)
- 管理画面: `/ui/` (トークン・エンドポイントの表・束・順番待ち。ビルドしたファイルを AI-Router が配る)
- 表の死活の巡回 (15 秒ごと)
- `GET /healthz` と `GET /v1/capabilities`・`GET /v1/engines` (エンジンが何をできるか、R8)
- 互換のチャット API: `GET /v1/models`・`POST /v1/chat/completions` (OpenAI)・`POST /v1/messages` (Anthropic)。束と行の選び方・トークンの間で、その中では利用者の間で順に回る行の枠・クラスとトークンごとの同時実行数・429
- サーバー側の `web_search` (W2): Anthropic の形の要求が標準の形で宣言した Web 検索を、AI-Router が動かす。エージェントの CLI を向けたときの WebSearch も受ける。Claude Code 2.1.319 を向けて、WebSearch まで通ることを確かめた (W7。最初の要求の途中の `role: "system"` を受ける) ([サーバー側の `web_search`](#サーバー側の-web_search)・[エージェントの CLI を向ける](#エージェントの-cli-を向ける))
- GPU の順番待ち: グループごとのモデルの表 (載せる・下ろす・同じグループに予算に入るだけ一緒に載せる)。LLM の呼び出しはその間だけモデルの使用を取る
- 窓 (`POST /v1/windows`・`/renew`・`DELETE`): 裏の処理 (`batch`) を受ける許可。`batch` の要求は窓の外では 429
- `GET /admin/arbiter`: 順番待ちの様子 (管理のトークンだけ)
- 埋め込み: `POST /v1/embeddings` (OpenAI 互換)。クラスの順の待ち列を埋め込みサーバーの手前に置き、サーバーへは 16 件ずつ送る。モデルは常駐
- ファイルの仮置き: `POST /v1/files`・`GET`・`DELETE`。トークンごとの容量と期限・同じ中身は 1 つ・期限切れの掃除・全体の上限
- AI サービスの API (R5): 文字起こし `POST /v1/audio/transcriptions`・読み上げ `POST /v1/audio/speech`・画像の生成 `POST /v1/images/generations` (OpenAI 互換)・`POST /v1/ocr`・`/v1/faces`・`/v1/clip/image`・`/v1/clip/text` (独自)。どれもトークンの方針・クラス・窓・同時実行数・行の順番を通る
- ターン API (R6): `POST /v1/turns` (ハーネスのループを呼び手のために動かし、出来事を SSE で流す)・`/v1/turns/{id}/stream?after=`・`/stop`・`/host-results`・`/decisions`。呼び手のツールは、呼び手が開いた流れで受け、結果は POST で返る。会話は保存しない ([ターン API](#ターン-api))
- 短いトークン (R6): `POST /v1/session-tokens`。利用者 1 人・期限つき・方針を狭めたトークン。署名だけで、保存しない ([短いトークン](#短いトークン))
- ジョブ (R5): `POST /v1/jobs` (`separation`・`music`・`cover`・`upscale`)・`GET /v1/jobs`・`GET`/`DELETE /v1/jobs/{id}`。`POST /v1/jobs` の `upscale` (高解像度化) は、表の行ではなく、この機械の realesrgan-ncnn-vulkan を AI-Router が動かす。進み具合・取り消し・出力は仮置きのファイル
- Web 検索 (W1): `POST /v1/search` (独自)。この機械の SearXNG に語を渡し、結果を返す。SearXNG が言えば、その答え・情報の箱・候補も返す (W9)。結果の URL には取りに行かない。語と結果はログに残さない ([Web 検索](#web-検索-post-v1search))

- 組み込み (D1): ほかのアプリのサーバー用の SDK `@rag-system/ai-router-sdk` (TypeScript・Node 18 以上) と、チャットの部品の 1 ファイルの束 (`@sskrc/chat-ui/bundle`)、最小の例 `chat/apps/example-minimal-chat/` ([組み込み](#組み込み-ほかのアプリに置く))
- クライアント (C1): クレート `ai-router-client` (型つきのクライアント)。呼び手のアプリは `GET /v1/capabilities` を読み、AI の機能を答えのとおりに出す ([アプリからつなぐ](#アプリからつなぐ-ai-router-client))
- セットアップ: `ai-router-setup.sh` が、AI-Router の専用の LXD コンテナを作って AI-Router と AI サービスを入れる (ユニット `ai-router`・Caddy で 1 ポートを開く・最初の表と管理トークン・アプリ用のトークン)。呼び手のアプリとは別のコンテナ ([setup.md](setup.md)、アプリからの使い方は [connect-apps.md](connect-apps.md))

## 組む・動かす

`apps/backend-rs` の Cargo の workspace のクレート `ai-router` (`apps/backend-rs/router/`) で、バイナリは `ai_router` です。頼るのは `ai-router-core` と LLM の API の口 `llm-wire` (ほかに、クライアントとハーネス) です。ハーネス (`ai-harness`) と `ai-host-contract` の生きた木は `chat/apps/backend-rs` (チャットの Cargo の workspace) にあります ([chat/README.md](../chat/README.md))。`ai-router` が読むのは、ターン API (`router/src/turns`) のための凍結の写し `router/turns-frozen/` (パッケージの名前は同じ。直さない。[README](../apps/backend-rs/router/turns-frozen/README.md)) で、ターン API と一緒に A1 で消えます。

```bash
cd apps/backend-rs
cargo build --release -p ai-router            # target/release/ai_router
ai_router --config /etc/ai-router/ai-router.toml serve
```

### Release の crate

アプリやチャットサーバーが取る Rust の crate は、Release の `ai-router-crates-vX.Y.Z.tar.gz` にまとめて入っています。`scripts/pack-crates.sh` が作り、`scripts/check-pack-crates.sh` が、別の workspace の下で組めることと、`llm-wire` の試験が tarball の中だけで通ることを確かめます。展開すると `ai-router/apps/backend-rs/…` で、独自の workspace の根を持ちます。取る側は path 依存で読みます (`vendor/` に置く)。

| crate | 場所 | 中身 |
| --- | --- | --- |
| `ai-contract` | `contract/` | AI-Router の答えと問いの型。サービスとジョブ・思考の深さ・モデルの道具の呼び出しと 1 歩で読んだ量 (`call`) |
| `ai-router-client` | `router/client/` | AI-Router の API の型つきのクライアント ([下](#アプリからつなぐ-ai-router-client)) |
| `llm-wire` | `llm-wire/` | LLM の API の口。行を 1 つ呼ぶ `LlmClient` (Ollama・OpenAI 互換・Anthropic の 3 系統はこの中だけで見分ける)・呼び出しの欄 `CallOptions`・返事と流れの読み方・AI-Router の互換 API (`POST /v1/messages`) を 1 回呼んで読む `anthropic_compat::send_message` (見出しを足す口・答えの頭を返す口・知らない出来事を渡す口。見出しの綴りは持たず、呼び手が `ai_router_client::extensions` から渡す)・行ができること (`LlmClient::abilities`: 窓・画像・思考・ツールを、サーバーの答えと行から欄ごとの決まりで)。順番待ち (行の枠・束・GPU のグループ) を知らない。HTTP のクライアント (`LlmHttp`)・行 (`LlmRow`)・Ollama に頼む窓の範囲 (`OllamaWindow`) は呼び手が渡し、環境変数は読まない |

チャットの `ai-host-contract` (ターンを呼ぶアプリが読み書くもの) は、`v0.3.0` からこの tarball に入りません。チャットのリポジトリ `sskrc/ai-chat` の Release が配ります (`v0.2.0` までは `host-contract/` に入っていた)。`scripts/check-pack-crates.sh` は、tarball に上の 3 つのほかの crate が無いことも見ます。

`llm-wire` が頼るのは、この workspace では `ai-contract` だけです (`llm-wire/src/guards.rs`)。AI-Router は、表の行 (`LlmModel`) のうち呼び出しが読む分を `LlmModel::wire` で渡し、行の枠と GPU のグループのモデルの使用は、その手前で取ります。

セットアップは、ユニット・設定ファイル・最初の表・管理トークン・Caddy での公開 (TLS は前に置くプロキシで終端) まで入れます ([setup.md](setup.md))。手で動かす `serve` は、**同じ機械か信頼できる閉じた経路だけ**に向けてください。待ち受けは平文の HTTP です。

## 設定ファイル (TOML)

機械に属するものだけを書きます。`--config` で指さなければ `/etc/ai-router/ai-router.toml` を読みます。知らないキーはエラーです。セットアップは、このファイルを設定 (`AI_ROUTER_*`・`AI_IMAGE_UPSCALE_*`、`[search]` は `INSTALL_SEARXNG`・`SEARXNG_PORT`・`AI_ROUTER_SEARXNG_URL`) から書きます。書かない表 (`[arbiter]`・`[groups.*]`・`[files]`・`[turns]` の `code_sandbox` など、`[harness]` の `mcp_servers` など) は、設定 `AI_ROUTER_EXTRA_TOML` にそのまま書きます。

```toml
listen     = "127.0.0.1:8700"          # 必須。待ち受けのアドレス (既定は置かない)
data_dir   = "/var/lib/ai-router"      # 必須。絶対パス。router.db を置く
public_url = "https://ai.example.com"  # 任意。プロキシの後ろで呼び手が使う URL。capabilities に出す
admin_ui_dir = "/opt/ai-router/apps/ai-router-admin/dist"  # 任意。絶対パス。管理画面のビルドを /ui/ で配る。無ければ画面は出さない
hide_paths = ["/srv/app-data", "/mnt"]       # 任意。絶対パスの配列。変換用の子と MCP サーバーに見せない場所 (同じ機械の隣のアプリのデータ・マウント・保管場所など。セットアップは書かない。`AI_ROUTER_EXTRA_TOML` に書く)

# 仮置きのファイル (任意。書いた数が既定です)。
[files]
total_mb    = 20480   # 仮置き全体。超えると古いファイルから消える
max_file_mb = 1024    # 1 回に預けられる 1 ファイル (ジョブが作る 1 ファイルも)
memo_mb     = 64      # 中身から作ったものの覚え書き全体。超えると古いものから消える
files_per_owner = 10000 # 1 人の持ち主 (トークン、短いトークンなら利用者) が持てるファイルの数 (預けたものとジョブの出力を合わせて。超えると 507 `files_full`)
uploads_per_token = 4 # 1 つのトークンが同時に受け取り中にできるファイルの数 (超えると 429 `uploads_busy`)
spool_mb    = 4096    # 受け取り中で、まだ預かっていないファイルの一時の領域の合計 (既定は max_file_mb の 4 倍。超えると 429 `uploads_busy`)。1 つのトークンの預ける途中のものは、合わせてそのトークンの files_bytes まで
spool_mb_per_token = 1024 # そのうち 1 つのトークンの要求が合わせて持てる分 (預ける途中のものと、文字起こしなどの要求が運ぶファイルの両方。既定は spool_mb の 1/4、ただし max_file_mb 以上。超えると 429 `uploads_busy`)
upload_idle_seconds = 60 # ファイルを受ける要求 (預ける・文字起こし・OCR・顔・CLIP の画像) が、この秒数なにも送らないと終える (408 `upload_idle`。席と一時の領域を返す)

# 高解像度化 (任意)。realesrgan-ncnn-vulkan はこの機械のプログラムで、表の行ではない。
# プログラムと、画像を読む子 (ai_router_image) の両方があるときだけ、`upscale` が使える。
[upscale]
binary         = "/usr/local/lib/realesrgan-ncnn-vulkan/realesrgan-ncnn-vulkan"   # 既定。セットアップが置く場所
model_dir      = "/usr/local/lib/realesrgan-ncnn-vulkan/models"                   # 既定は binary の隣の models/
helper         = "/opt/ai-router/bin/ai_router_image"                             # 既定は ai_router の隣
tile_sizes     = [128, 96, 64]   # 大きい順。メモリ不足で失敗したら、次の小さいタイルでやり直す
max_megapixels = 24              # 受ける画像の画素数の上限 (百万画素)。出力は 1 辺が最大 4 倍
vram_mb        = 1536            # 動いている間に GPU から取る量 (MiB)。サーバーが言わないので、ここに書いた見積もり (測った値ではない) をアービターが使う

# Web 検索 (任意)。SearXNG は表の行ではなく、この機械のもの。無ければ `search` は使えない (`not_configured`)。
# セットアップは、入れた SearXNG (127.0.0.1 の SEARXNG_PORT) か、運用者の SearXNG (AI_ROUTER_SEARXNG_URL) を書く。
[search]
searxng_url     = "http://127.0.0.1:8790"   # http か https。パスは付けてよい (前置きの下の SearXNG)。クエリは付けない
timeout_seconds = 20                        # 1 回の検索 (読むページ全部) にかけてよい長さ (1〜120)

# ターン API (任意。書いた値が既定です)。
[turns]
code_sandbox      = false   # run_code: モデルが書いた Python をコンテナで動かす (この機械に docker が要る)
http_request      = false   # http_request: モデル自身の、公開サイトへの要求
yt_dlp            = false   # yt_dlp_info / yt_dlp_search / yt_dlp_download (変換用の利用者・公開アドレスだけを通す中継で動く)
yt_dlp_program    = "/usr/local/bin/yt-dlp"   # 既定は yt-dlp、無ければ python3 -m yt_dlp
http_allow_hosts  = ""      # 何かを読んだ後でも確認なしで読め、リダイレクトでたどれる host。名前と、`*.` + 2 ラベル以上 (`*.example.com`)。`*.com` や `*` は起動で断る
host_call_seconds = 600     # 呼び手のツールの答えを待つ長さ
card_ttl_seconds  = 21600   # 確認待ちのカードが押されるのを待つ長さ
max_running       = 16      # 同時に動くターンの数 (全トークンの合計)

# チャットのハーネスが使う、この機械のもの (任意)。環境変数ではここに書く。
[harness]
searxng_url             = "http://127.0.0.1:8790"   # Web 検索 (SearXNG)。無ければ web_search は出ない。セットアップは [search] と同じ URL を書く (A1 まで)
web_search              = true                      # false なら URL があっても出ない
searxng_user_agent      = "ai-router-search/1"
searxng_timeout_seconds = 20
mcp_idle_seconds        = 300                       # 使われない MCP サーバーへのつなぎを閉じるまで
mcp_roots               = ["/srv/shared"]           # MCP サーバーに伝える root (絶対パス)
mcp_timeout_seconds     = 20                        # MCP サーバーへの 1 要求
mcp_cache_seconds       = 60                        # サーバーのツールの一覧を覚えておく長さ
agent_max_steps         = 40                        # ターンの段の上限 (0 は無し)
subagent_max_steps      = 12
direct_image_input      = true                      # ツールが作った画像を、そのままモデルに見せる
direct_image_max_bytes  = 20971520                  # (これ以下のもの)

[harness.sandbox]                                   # run_code (`[turns] code_sandbox` を入れたとき)
image = "rag-code-sandbox:1"
timeout_seconds = 30
memory_mb = 1024
concurrent = 2
concurrent_per_token = 1                         # 1 つのトークンが同時に動かせる数 (end_user を変え続けても、この数を超えられない)

[harness.trace]                                     # ターンの全部の出来事の記録 (既定は無し)
enabled = false
path = "/var/lib/ai-router/chat-trace.log"

[harness.mcp_servers.docs]                          # 外部 MCP サーバー。MCP クライアントの mcpServers の 1 つと同じ形
command = "/usr/local/bin/docs-mcp"
args    = ["--stdio"]

# GPU の順番待ち。どれも任意で、書いた数が既定です。
[arbiter]
margin_mb        = 512    # どのグループの VRAM からも引く余白 (同じ機械のほかのアプリの NVENC など)
min_hold_seconds = 180    # 載せた窓は、この間はほかのモデルに替えられない
max_hold_seconds = 1200   # ほかのモデルが待っているとき、窓はこの時間で終わる
lease_seconds    = 60     # 更新が無いまま、窓がこの時間たつと消える (5〜3600)
embedding_mb     = 1024   # 埋め込みサーバーが、そのグループの VRAM から取る量 (CPU で動かすなら 0)

# グループの VRAM の量。nvidia-smi で分からないとき (別の機械のグループ、GPU が複数ある機械) に書く。
# どちらも無いグループは、モデルを 1 つずつ載せる。
[groups.gpu1]
vram_mb   = 12288         # 量そのもの。gpu_index より先
gpu_index = 0             # nvidia-smi の番号。その GPU の memory.total を読む
```

トークン・エンドポイントの表・束・方針は、設定ファイルではなく SQLite の `<data_dir>/router.db` に置きます。管理の CLI が同じファイルを書くので、サーバーを動かしたまま変えられます (取り消したトークンは次の要求から断ります)。

- ディレクトリは 0700、`router.db` は 0600 で作ります。表の行の API キーが入っているためです。
- スキーマは `router/src/schema.sql` の 1 本です。別のスキーマで作った `router.db` は、開くときに止まります。移行はしません。メッセージの指示に従って、ファイル (と `-wal`・`-shm`) を消してください。
- ルーター自身は、環境変数を読みません。`ai-router-core` の HTTP のクライアント (`http::Clients`) も、環境の proxy (`HTTP_PROXY`・`HTTPS_PROXY`・`ALL_PROXY`・`NO_PROXY`) を読みません (2026-11-08 まで、HTTP のライブラリが自分で読んでいました。[ai-router-no-proxy-2026-11-08.md](AI/prs/ai-router-no-proxy-2026-11-08.md))。proxy を通すのは、モデルが選んだ URL を取りに行く要求だけで、それは要求ごとに立てる検査する中継です。例外は、ターン API のハーネスが HTTP の MCP サーバーへつなぐ口で、MCP のライブラリ (`rust-mcp-transport`) が自分のクライアントを作り、環境の proxy を読みます (同じ記録の「残したこと」)。ルーターのユニットに proxy の変数を置かないでください。チャットのハーネスが使う Web 検索と外部 MCP は `[harness]` に書き、ハーネスに引数で渡します ([チャットのハーネスの設定](#チャットのハーネスの設定))。変換用の子 (ffmpeg・yt-dlp・画像の子・高解像度化) と stdio の MCP サーバーから隠す場所も、この `data_dir` と `hide_paths` (絶対パスの配列。同じ機械の隣のアプリのデータ・マウント・保管場所など。セットアップは書かず、`AI_ROUTER_EXTRA_TOML` に書く。子が要る場所は隠さず、ログに出す) を `ai_router_core::converter_sandbox::hide_data_dir_from_converters` に渡します (環境変数 `AI_ROUTER_DATA_DIR` の別の値と食い違うことはありません。ユニットの `AI_ROUTER_DATA_DIR` は、`ai-router-core` の作業用ファイルの場所 (`scratch::work_dir`) だけに使います)。

## チャットのハーネスの設定

ターン API が動かすハーネス (`ai-harness`) が、この機械について決めてもらうものです。ハーネスは環境変数を読みません (番人 `harness/src/guards.rs` が見張る)。ハーネスを組み込むサーバーは自分の設定から読んだ値を、AI-Router は設定ファイルの `[harness]` から読んだ値を、同じ口 (`Deployment`) に渡します。

| キー | 中身 | 既定 |
| --- | --- | --- |
| `searxng_url`・`web_search` | Web 検索 (`web_search`) の SearXNG。URL が無い、または `web_search = false` なら、ツールは出ません | 無し |
| `searxng_user_agent`・`searxng_timeout_seconds` | 検索の要求の名乗りと待つ長さ | `ai-router-search/1`・20 |
| `mcp_servers.<名前>` | 外部 MCP サーバー。`command`・`args`・`env` (stdio)、`url` (HTTP) ほか、MCP クライアントの `mcpServers` の 1 つと同じ。1 つも書かなければ MCP は無い | 無し |
| `mcp_roots`・`mcp_idle_seconds` | MCP サーバーに伝える root (絶対パス)・使われないつなぎを閉じるまで | 無し・300 |
| `mcp_timeout_seconds`・`mcp_cache_seconds` | MCP サーバーへの 1 要求の長さ・ツールの一覧を覚えておく長さ | 20・60 |
| `agent_max_steps`・`subagent_max_steps` | ターンの段の上限 (0 は無し)・サブエージェントの段の上限 | 40・12 |
| `direct_image_input`・`direct_image_max_bytes` | ツールが作った画像をそのままモデルに見せるか・その大きさの上限 | `true`・20 MiB |
| `sandbox.*` | `run_code` の入れ物: `image`・`timeout_seconds` (最大 600)・`memory_mb`・`cpus`・`pids`・`tmpfs_mb`・`workspace_mb`・`max_output_files`・`max_output_bytes`・`max_input_bytes`・`concurrent`・`concurrent_per_user`。成果物をフォルダへ保存する道は、ルーターには無い | ハーネスの既定 |
| `trace.*` | ターンの全部の出来事を書く記録: `enabled`・`include_text`・`preview_chars`・`path` (絶対パス。書かなければ `data_dir` の `chat-trace.log`。リンクは辿らない)・`max_bytes` (超えたら 1 世代だけ残して回す) | 書かない |

- カードを押されるまで待つ長さは `[turns] card_ttl_seconds` です。
- トークンが使える MCP サーバーは、方針の `mcp_servers` に挙げたものです。
- stdio の MCP サーバーは、root のルーターから専用の利用者 (`rag-mcp`) になって起こされ、サーバーごとに mount・IPC・**PID の名前空間**と自分の `/proc` を持ちます (別のサーバーのプロセスと環境は見えません)。`data_dir` と `hide_paths` の場所は空に見えます。ただし**利用者 (uid) とネットワークは全部のサーバーで共有**で、ホーム (`/var/lib/rag-mcp`) も 1 つです。`env` に別々の秘密を置いたサーバーを並べても、1 つが乗っ取られれば、同じ uid で読める範囲 (ホームのファイル) は、ほかにも及びます。信頼の違うサーバーは、別の AI-Router (別のトークンの口) に分けてください。
- 足りないモデルは取りに行きません。ターンが Ollama の行で使うモデルがサーバーに無ければ、取りに行かずに、理由つきで失敗します (互換 API と同じ)。
- ルーターは環境変数を読みません。ハーネスの調整は、すべてこの節の項目です。

## CORS

別のオリジンのページが、短いトークンで AI-Router を直接呼ぶための決まりです。**何も書かなければ、何も返しません** (今までどおり、ブラウザはページに答えを読ませません)。

- 許す出どころは、トークンの方針の `cors_origins` (`https://host[:port]`。パスなし・`*` なし・`null` は不可) だけです。短いトークンは、元のトークンのものを引き継ぎ、`narrow.cors_origins` で一部に絞れます (元に無いものは `narrowing_widens`)。
- **事前確認 (`OPTIONS` と `Access-Control-Request-Method`)** は、ブラウザがトークンを付けないので、トークンの前に答えます。どれかの生きたトークンが挙げている出どころなら、`204` と `Access-Control-Allow-Origin` (その出どころそのもの。`*` は返しません)・`Allow-Methods`・`Allow-Headers` (`authorization`・`content-type`・`x-api-key`・`anthropic-version`・`last-event-id`・`idempotency-key`)・`Max-Age` を返します。ルーターが読まない見出しを求める、または誰も挙げていない出どころなら 403 `origin_not_allowed` です。
- **本物の要求**は、トークンを読んだあとで、要求の `Origin` をそのトークン (短いトークンならその狭めた一覧) と照らし、挙げていなければ 403 `origin_not_allowed` (実行しません)。挙げていれば、答えに `Access-Control-Allow-Origin` (その出どころ)・`Access-Control-Expose-Headers` (`x-turn-id`・`retry-after`・`content-disposition`) を付けます。`Origin` の無い要求 (サーバーから) は、今までどおりです。
  - **AI-Router 自身の出どころは別の出どころではありません**。AI-Router が配る管理画面は、自分の出どころ (`Origin` が要求の `Host` と同じ。スキームは見ない) から書き込むので、挙げていなくても通ります (このとき `Access-Control-Allow-Origin` は付けません)。`Host` を書き換えて中継するプロキシの後ろでは、画面の出どころが `Host` と合わないので、その出どころをトークンの `cors_origins` に挙げます。
- どの答えにも `Vary: Origin` を付けます。`Access-Control-Allow-Credentials` は付けません (cookie を使わず、トークンは `Authorization` です)。

## 管理の CLI

```
ai_router [--config <file>] serve
ai_router [--config <file>] token create --name <名前> --policy <JSON のファイル>
ai_router [--config <file>] token set-policy <id|名前> --policy <JSON のファイル>
ai_router [--config <file>] token rotate-session-key
ai_router [--config <file>] token list
ai_router [--config <file>] token revoke <id|名前>
ai_router [--config <file>] endpoints import [--if-empty] <JSON のファイル>
ai_router [--config <file>] bundles set <JSON のファイル>
```

ファイルの代わりに `-` を書くと、標準入力から読みます。トークンの作成・取り消し・表と束の取り込みは、[管理の API](#管理の-api) と同じ関数で行います。どちらで変えても、もう一方の次の要求から見えます。

### token set-policy

生きているトークンに別の方針を当てます。秘密は変わりません (新しいトークンは作りません)。サーバーは、そのトークンの次の要求から新しい方針を読みます。セットアップは、`AI_ROUTER_APP_TOKENS` のトークンにこれを毎回使い、セットアップの書いた方針に当て直します。

### token rotate-session-key

短いトークンの署名の鍵を新しくし、世代を 1 つ進めます。これまでの短いトークンは、サーバーの次の要求から全部断られます。鍵が漏れたとき・全部の画面を一度にログアウトさせたいときに使います。

### token create

`air_` で始まる 256 ビットの乱数を作り、**標準出力にだけ**、1 回だけ出します。保存するのは SHA-256 だけで、あとから見ることはできません。`id` と案内は標準エラーに出るので、`TOKEN=$(ai_router token create …)` には、トークンだけが入ります。

```bash
cat > policy.json <<'EOF'
{ "models": ["*"], "services": ["llm", "ocr"], "max_class": "user_job" }
EOF
TOKEN=$(ai_router token create --name my-app --policy policy.json)
```

名前は、取り消していないトークンの中で 1 つだけです。方針が正しくなければ、トークンを作らず、問題を全部まとめて言います。

### 方針 (policy)

方針ファイルは、書かなかった欄を「与えない」にします (数だけは既定の値)。知らないキーはエラーです。

| 欄 | 中身 | 既定 |
| --- | --- | --- |
| `models` | 使える行の id と束の名前。`"*"` で全部 | なし |
| `services` | 使えるサービスの系統: `llm`・`embedding`・`whisper`・`ocr`・`faces`・`clip`・`tts`・`separation`・`upscale`・`image-gen`・`music`・`search` | なし |
| `external_providers` | 公開 API の行 (OpenAI・Anthropic・公開のホスト) を使ってよいか。利用者のデータが外へ出る | `false` |
| `default_class` | 要求が指定しないときのクラス: `interactive`・`user_job`・`batch` | `max_class` (書かなければ `interactive`) |
| `max_class` | 指定してよい一番急なクラス。`default_class` は、これより急にはできない | `interactive` |
| `concurrency` | クラスごとの同時実行数 `{interactive, user_job, batch}` | 4・2・2 |
| `tools` | 組み込みツールの方針。`providers` (`builtin:web`・`mcp:<サーバー>` の on/off) と `tools` (ツール名の on/off)。名前のない提供元は off、ツールは提供元に従う。提供元が off のツールを `true` にしても on にはならない | すべて off |
| `mcp_servers` | 使ってよい外部 MCP のサーバー名 | なし |
| `files_bytes`・`files_ttl_seconds` | 仮置きの容量 (バイト、0 は無し) と期限 | 0・3600 |
| `rate_per_minute` | 1 分あたりの要求の回数 | 600 |
| `cors_origins` | 別のオリジンのページから直接つなぐときに許す出どころ (`https://host[:port]`、パスなし。`*` は書けない)。短いトークンは、これを引き継ぐか、一部に絞る | なし |
| `admin` | 管理の API (`/admin/...`) を読んでよいか。アプリには付けない | `false` |
| `session_tokens_per_user` | 利用者 1 人が持てる、期限の来ていない短いトークンの数 | 32 |
| `skip_confirmation` | 呼び手が、確認のカードを待たずに実行させてよいか (`approval_mode: full`・`always_allow`)。信頼できる呼び手 (自分のサーバー) のトークンにだけ付ける | `false` |

`builtin:` の提供元は `files`・`photos`・`media`・`web`・`generate`・`code`・`agent` です。

**今の段で効く欄**:

- `models`・`services`・`external_providers`: `capabilities`・`GET /v1/models`・チャットの `model` の解決。
- `default_class`・`max_class`・`concurrency`・`rate_per_minute`: 互換のチャット API・埋め込み・AI サービスの API・ジョブ・Web 検索の要求 ([クラスと上限](#クラスと上限))と、窓 (`concurrency.batch` が窓の同時件数の上限。窓を開く要求は `rate_per_minute` にも数える)。
- `admin`: `GET /admin/arbiter`。
- `skip_confirmation`: ターン API の `approval_mode: full` と `always_allow`。`false` のトークンがどちらかを書くと、ターンを始めず 403 `approval_mode_not_allowed` で断ります (黙って `ask` にはしません。呼び手が知らないまま、確認が要る動作になるのを避けるため)。`approval_mode: ask` は、どのトークンも使えます。
- `files_bytes`・`files_ttl_seconds`: 仮置きのファイル ([仮置きのファイル](#仮置きのファイル))。`files_bytes` が 0 のトークンは、ファイルを預けられない。
- `tools`・`mcp_servers`: ターン API で使える組み込みツールと外部 MCP ([ターン API](#ターン-api))。
- `cors_origins`: ブラウザの別のオリジンからの呼び出し ([CORS](#cors))。

### endpoints import

行の表と同じ形の JSON (行の配列) で、表を**まるごと置き換えます**。行の形・欄・サービス名は (`apps/backend-rs/core/src/config.rs` の `AiEndpoint`、サービスは [deploy/ai-services.json](../deploy/ai-services.json))。

- 取り込みは厳密です: 形の違う行・知らないサービス・URL のない行・同じ id の行が 1 つでもあれば、行の番号を挙げて断り、表は変わりません。空の表も断ります。
- id の無い行には、`service`・`url`・`model` から決まる id を付けます (同じ入力なら同じ id)。
- 埋め込みサーバーの行は、サービス `embedding` です。URL はサーバーの根 (`http://127.0.0.1:6900`。呼び出しは `/v1/embeddings`)、持てる欄は `model` (応答に出すモデルの名前)・`max_parallel`・鍵 (サーバーを `--api-key` で動かすなら) です。
  ```json
  {"service": "embedding", "url": "http://127.0.0.1:6900", "id": "bge", "group": "gpu1", "model": "bge-m3", "api_key": "…"}
  ```
  既定のポート 6900 は、`deploy/ai-services.json` の `embedding` の行 (セットアップの `LLAMA_CPP_EMBEDDING_SERVER_PORT` の既定もここから) です。
- `--if-empty` を付けると、表に行が 1 つでもあるときは何もしません (セットアップが最初の表を 1 回だけ入れるため。ファイルは読み、形が違えば断ります)。
- 行の API キーは `router.db` に平文で入ります (AI-Router が行を呼ぶときに使う)。`capabilities` を含めて、API の答えには出しません。

### bundles set

同じモデルとして束ねる行の組を、**まるごと置き換えます**。形は `ai_router_core::llm_bundles::ModelBundle` です。**束を持つのは AI-Router だけ**で (`router.db` の `bundles`)、ここと管理画面が編集の入口です。呼び手は束を編集せず、名前で「選ぶ」だけです (呼び手の用途の割り当ての値は、束の名前でも書けます)。

```json
[ { "id": "gemma4", "label": "Gemma 4", "members": ["local-gemma", "cloud-gemma"] } ]
```

`label` は省けます (メニューに出す名前。省くと `id`)。`id` は、行の id や別の束の id と重ならないこと (方針の `models` は行と束を同じ名前の空間で数えるため)。`members` は、表にある、`model` を持つ LLM の行です。同じ行を 2 回書くと 1 回にします。`[]` で束をなくします。表を取り込み直して束の行が消えたときは、取り込みのときに警告を出し、`capabilities` ではその行を数えません。

`ai_router bundles set` は R1 では `{"name", "rows"}` の形でした。R2 で型を替えたので、スキーマ (`bundles` の表) も替わっています。R1 で作った `router.db` は開くときに止まります。消して作り直してください。

## 死活

表のサーバー (サービスと URL の組。LLM は 1 モデル 1 行なので、同じサーバーは 1 回だけ) を、裏の巡回が 15 秒ごとに、まとめて 2 秒の待ちで調べます。要求の中では調べません。表は巡回のたびに読み直すので、取り込んだ行は次の巡回で `up` か `down` になります (それまでは `unknown`)。LLM は Ollama の `/api/version`・OpenAI 互換と Anthropic は `GET /models`、埋め込みサーバーは llama-server の `/health` (鍵を要らない。モデルを読んでいる間は 503 で、`down`)・公開 API の行は `GET /models`、そのほかの AI サービスは `/api/ai/status`、YuE2-Turbo は `/internal/load` です。Web 検索の SearXNG (`[search] searxng_url`) は、表の行ではありませんが、同じ巡回で `/healthz` を調べます (`OK` なら `up`)。

## API

トークンは `Authorization: Bearer air_…` で送ります。Anthropic の SDK のために `x-api-key: air_…` も受けます (両方あれば `Authorization`)。

| 道 | 認証 | 中身 |
| --- | --- | --- |
| `GET /healthz` | 不要 | `{"status": "ok", "version": …}` |
| `GET /v1/capabilities` | 必要 | そのトークンで使えるもの |
| `GET /v1/models`・`GET /v1/models/{id}` | 必要 | トークンが使える束と行 |
| `POST /v1/chat/completions` | 必要 | OpenAI 互換のチャット (ストリームあり・なし) |
| `POST /v1/messages` | 必要 | Anthropic 互換のチャット (ストリームあり・なし。宣言したサーバー側の `web_search` を動かす) |
| `POST /v1/embeddings` | 必要 | OpenAI 互換の埋め込み ([埋め込み](#post-v1embeddings)) |
| `POST /v1/audio/transcriptions`・`POST /v1/audio/speech` | 必要 | OpenAI 互換の文字起こしと読み上げ ([AI サービスの API](#ai-サービスの-api)) |
| `POST /v1/images/generations` | 必要 | OpenAI 互換の画像の生成 |
| `POST /v1/ocr`・`POST /v1/faces`・`POST /v1/clip/image`・`POST /v1/clip/text` | 必要 | AI ワーカーの読み取り (独自) |
| `POST /v1/search` | 必要 | Web 検索 (独自。[Web 検索](#web-検索-post-v1search)) |
| `POST /v1/jobs`・`GET /v1/jobs`・`GET`/`DELETE /v1/jobs/{id}` | 必要 | 長い仕事 ([ジョブ](#ジョブ)) |
| `POST /v1/files`・`GET /v1/files`・`GET`/`DELETE /v1/files/{id}`・`GET /v1/files/{id}/content` | 必要 | ファイルの仮置き ([仮置きのファイル](#仮置きのファイル)) |
| `POST /v1/session-tokens` | 必要 | 短いトークンを作る ([短いトークン](#短いトークン)) |
| `POST /v1/turns`・`GET /v1/turns/{id}/stream`・`POST /v1/turns/{id}/stop`・`…/host-results`・`…/decisions` | 必要 | ターン ([ターン API](#ターン-api)) |
| `POST /v1/windows`・`POST /v1/windows/{id}/renew`・`DELETE /v1/windows/{id}` | 必要 | 裏の処理の窓 ([窓](#窓)) |
| `GET /admin/arbiter` | 必要 (`admin`) | 順番待ちの様子 ([順番待ち](#順番待ち-gpu)) |

トークンが無い・違う・取り消し済みは、どれも `401 invalid_token` です (`WWW-Authenticate: Bearer` つき)。ルーターに無い道も、トークンが無ければ 401 を返します (道を問い合わせて探せないように)。トークンがあって道が無ければ `404 not_found`。

**断られたトークンの数え**: トークンを断られた要求を、アドレスごとに数えます (繋いだアドレス。それが同じ機械のプロキシなら、プロキシが `X-Forwarded-For` に足した最後のクライアント)。1 分に 30 回を超えたアドレスは、その分の残りは、トークンの表を読まずに `429 auth_throttled` で断ります (ほかのアドレスと、静かなアドレスの正しいトークンは止まりません)。断ったことは、アドレス・理由の種類 (`no_token`・`refused_token`)・回数だけをログに出します (トークンも見出しも本文も出しません。洪水のときは最初の数件と、止まり始めた 1 件だけ)。認証の結果を覚えておく表は置きません: 取り消し・方針の変更が、次の要求から効くことを優先するためです。前に置く Caddy は、本文の大きさに 2 GB の上限を付けます。

### エラー

誤りは文でなくコードで返します。形は、OpenAI の SDK と Anthropic の SDK のどちらも自分の欄を読めるようにしてあります。

```json
{"type": "error", "error": {"type": "rate_limit_error", "code": "too_many_running", "message": "too_many_running"}}
```

`code` が判断に使う値で、`message` は `code` と同じです。`type` は状態から決めます (400 `invalid_request_error`・401 `authentication_error`・403 `permission_error`・404 `not_found_error`・429 `rate_limit_error`・503 `overloaded_error`・それ以外 `api_error`)。429 と 503 の一部は `Retry-After` (秒) を付けます。管理の API だけは、方針・表・束が使えないとき、その理由を英語の文で `error.detail` に足します (`code` は `invalid_policy`・`invalid_token_request`・`invalid_endpoints`・`invalid_bundles`)。

| 状態 | `code` | いつ |
| --- | --- | --- |
| 400 | `window_is_batch`・`window_model_mismatch` | 窓の下の要求が `batch` でないクラスを言った・窓の行と違うモデルを呼んだ |
| 400 | `invalid_json`・`model_missing`・`messages_missing`・`invalid_message`・`invalid_tool`・`invalid_tool_call`・`invalid_priority` | 要求の形が違う |
| 400 | `invalid_end_user`・`invalid_prefer_row`・`invalid_wait_events` | チャットの拡張の見出しの値が使えない (`X-AI-End-User` の名が空・257 文字以上・制御文字を含む・ASCII でない、`X-AI-Prefer-Row` が空・文字として読めない、`X-AI-Wait-Events` が `0`・`1` でない。[拡張の見出し](#拡張の見出し))。本文の `user`・`metadata.user_id` は断らない。ターン API と短いトークンの `invalid_end_user` は下の行 |
| 400 | `unsupported_content`・`unsupported_image_url`・`unsupported_tool`・`unsupported_n` | ルーターが扱わないもの (音声・文書のブロック、`data:` でない画像の URL、`web_search` のほかの Anthropic が動かすツールとそのブロック、途中の `system` のメッセージの文でないブロック、`n` が 2 以上) |
| 400 | `unsupported_tool_version`・`invalid_web_search_tool`・`invalid_user_location`・`invalid_domains`・`conflicting_domains` | サーバー側の `web_search` の宣言が使えない: 知らない版・名前が `web_search` でない・2 つある・呼び手のツールと名前が重なる・`max_uses` が 1 以上の整数でない、`user_location` の形、ドメイン ([サーバー側の `web_search`](#サーバー側の-web_search)) |
| 400 | `invalid_web_search_block`・`invalid_encrypted_content`・`web_search_not_declared` | 送り返したサーバー側の `web_search` のブロックが合わない: 呼び出しと結果の組・順が合わない (Anthropic の API が断る順。[サーバー側の `web_search`](#サーバー側の-web_search) の「送り返し」)、`encrypted_content` が欠けている・書き換えられた・ほかのトークンのもの、結果の無い呼び出しを送ったのに宣言が無い。コードの実行から呼ばれた (`caller` が `direct` でない) ブロックは `unsupported_content` |
| 400 | `web_search_not_allowed`・`web_search_not_supported` | サーバー側の `web_search` を宣言したトークンが `search` を使えない・行のモデルがツールを呼べない (`/v1/models` の `tools` が `false`) |
| 400 | `images_not_supported` | 画像を、画像を読めない行に送った |
| 400 | `invalid_max_tokens`・`invalid_temperature`・`invalid_top_p`・`invalid_stop` | 呼び出しの欄の値が読めない (`max_tokens` は 1 以上の整数、`temperature` は 0 から 2 (Anthropic の形は 1)、`top_p` は 0 から 1、`stop` は空でない文字列の 16 個まで) |
| 400 | `unsupported_response_format`・`unsupported_tool_choice` | 読めない `response_format` (`text`・`json_object`・`json_schema` のほか。Anthropic の形は `json_schema` だけ)・`tool_choice` (`none`・`auto`・`required`・名指しのほか) |
| 400 | `tool_choice_needs_tools`・`unknown_tool_choice` | 道具を強いる `tool_choice` に道具が無い・名指した道具が `tools` に無い |
| 400 | `max_tokens_not_supported`・`temperature_not_supported`・`top_p_not_supported`・`stop_not_supported`・`response_format_not_supported`・`tool_choice_not_supported` | 選んだ行の系統が、その形の欄を持たない (下の表) |
| 400 | `invalid_model`・`invalid_input`・`unsupported_input`・`empty_input`・`too_many_inputs`・`unsupported_encoding_format`・`dimensions_not_supported`・`input_rejected` | 埋め込みの要求の形が違う・サーバーが文そのものを断った ([埋め込み](#post-v1embeddings)) |
| 403 | `service_not_allowed` | トークンの方針に、その系統 (`llm`・`embedding`・`whisper`・`tts`・`image-gen`・`ocr`・`faces`・`clip`・`search` ほか) がない |
| 404 | `model_not_found` | 名前が表に無い・方針が挙げていない・公開 API の行でトークンが許されていない (どれかは言わない) |
| 400 | `invalid_turn`・`too_many_messages`・`too_many_files`・`input_too_long`・`too_many_tools`・`invalid_end_user`・`invalid_approval_mode`・`invalid_message`・`invalid_builtin`・`batch_not_supported`・`decision_missing`・`invalid_decision` | ターンの要求の形が違う ([ターン API](#ターン-api)) |
| 400 | `host_tool_name_taken`・`host_tool_duplicate`・`host_tool_invalid_name`・`host_tool_invalid_schema`・`host_duplicate` | 呼び手のツールの定義が使えない (組み込みと名前が重なる、など) |
| 404 | `turn_not_found`・`call_not_waiting`・`operation_not_found`・`file_not_found` | ターンが無い (ほかのトークンのものを含む)・答えを待つ呼び出しが無い・カードが無い (期限切れ、別の `end_user` のものを含む)・仮置きのファイルが無い |
| 400 | `invalid_session_token_request`・`invalid_ttl`・`narrowing_widens` | 短いトークンの要求が使えない (形・期限・元のトークンより広い) |
| 403 | `session_token_not_allowed` | 短いトークンで、短いトークンを作ろうとした |
| 429 | `busy` | 動いているターンが `max_running` に達した |
| 429 | `too_many_running`・`rate_limited`・`queue_full` | [クラスと上限](#クラスと上限) |
| 429 | `window_required`・`window_closing`・`window_full` | `batch` の要求が窓の外・窓が `yield` と言われた後・窓の同時件数がいっぱい ([窓](#窓)) |
| 502 | `upstream_error` | 行のサーバーが失敗した (中身はログにも答えにも出さない。行の id だけログに出る) |
| 503 | `model_down` | 行が死活の巡回で落ちていた (束なら、全部落ちていた) |
| 503 | `rows_busy` | 行の枠を、待つ上限 (600 秒) まで待っても取れなかった (待ちを知らせたストリームでは、200 のあとの誤りの出来事。[拡張の見出し](#拡張の見出し)) |
| 503 | `model_busy` | 行のモデルを、同じグループのほかのモデルが使っていて、待つ上限 (600 秒) まで待っても載せられなかった。埋め込みでは、サーバーの枠を 1 バッチ分、待つ上限 (600 秒) まで待っても取れなかった |
| 400 | `invalid_multipart`・`file_missing`・`file_twice`・`too_many_parts`・`field_too_large`・`invalid_field` | ファイルを受ける要求の形が違う (multipart でない・`file` が無い・2 つある・部分が 16 を超える・文字の欄が 64 KiB を超える・UTF-8 でない・部分の見出しが 1 MiB を超えても終わらない) |
| 408 | `upload_idle` | ファイルを受ける要求 (`POST /v1/files`・`/v1/audio/transcriptions`・`/v1/ocr`・`/v1/faces`・`/v1/clip/image`) が、`[files] upload_idle_seconds` (既定 60 秒) の間なにも送らない (見出しを待つ・次の部分を待つ・部分の続きを待つ、のどれでも)。席と一時の領域は返る |
| 400 | `input_twice`・`file_twice`・`too_many_files`・`unknown_voice`・`invalid_speed`・`input_too_long`・`invalid_device`・`invalid_prompt`・`invalid_n`・`invalid_size`・`n_over_limit`・`size_over_limit`・`invalid_negative_prompt`・`invalid_seed`・`invalid_steps`・`unsupported_response_format` | AI サービスの API の要求の形が違う・行の上限を超える ([AI サービスの API](#ai-サービスの-api)) |
| 400 | `invalid_kind`・`input_missing`・`input_not_expected`・`invalid_params`・`unknown_separation_model`・`invalid_stems` | ジョブの要求の形が違う ([ジョブ](#ジョブ)) |
| 400 | `unknown_upscale_model`・`unreadable_image`・`image_too_large`・`batch_not_supported`・`window_not_supported` | 高解像度化の要求が合わない: モデルを知らない・画像として読めない・`max_megapixels` を超える・`batch` か窓の下で頼んだ ([高解像度化](#高解像度化-upscale)) |
| 400 | `invalid_query`・`query_too_long`・`invalid_count`・`invalid_language`・`invalid_categories`・`invalid_time_range`・`invalid_domains`・`conflicting_domains`・`window_not_supported` | Web 検索の要求が使えない ([Web 検索](#web-検索-post-v1search)) |
| 503 | `not_configured`・`unavailable` | Web 検索: この機械に SearXNG が無い (`Retry-After` なし)・SearXNG が答えない (`Retry-After: 5`) |
| 400 | `invalid_tags`・`invalid_lyrics`・`lyrics_required`・`invalid_plan`・`plan_not_supported`・`invalid_score`・`score_not_supported`・`only_score_not_supported`・`invalid_candidates`・`candidates_not_supported`・`duration_required`・`duration_not_accepted`・`invalid_duration` | 音楽・カバーの欄が、行のエンジンの取れないもの |
| 403 | `files_not_allowed` | トークンの `files_bytes` が 0 (ファイルを預けられず、ジョブも頼めない) |
| 404 | `job_not_found` | ジョブが無い・期限が切れた・ほかのトークンのもの |
| 404 | `file_not_found` | ファイルが無い・期限が切れた・ほかのトークンのもの (どれかは言わない) |
| 413 | `file_too_large` | 1 ファイルが、1 回に預けられる大きさ (`[files] max_file_mb`) を超えた |
| 415 | `unsupported_media` | 中身が、ルーターが扱う音声・動画・画像ではない (名前や `Content-Type` は見ない) |
| 403 | `origin_not_allowed` | `Origin` を付けた要求 (ブラウザ) の出どころを、トークンが `cors_origins` に挙げていない・事前確認 (`OPTIONS`) の出どころをどの生きたトークンも挙げていない |
| 429 | `auth_throttled` | 同じアドレスから、トークンを断られた要求が 1 分に 30 回を超えた (その分の残りは、トークンを見ずに断る。`Retry-After` は分の終わりまで) |
| 429 | `too_many_session_tokens` | 同じ利用者が、期限の来ていない短いトークンを `session_tokens_per_user` 持っている |
| 429 | `uploads_busy` | 受け取り中のファイルが、トークンごとの数 (`[files] uploads_per_token`)・一時の領域の合計 (`spool_mb`)・トークンの要求が持つ分の合計 (`spool_mb_per_token`)・トークンの預ける途中のものの合計 (`files_bytes`) の上限に達している (`Retry-After` 5 秒) |
| 507 | `files_full` | トークンの容量 (`files_bytes`)・持ち主のファイルの数 (`[files] files_per_owner`)・仮置き全体の上限に収まらない |
| 403 | `class_not_allowed`・`admin_required`・`approval_mode_not_allowed` | トークンの `concurrency.batch` が 0 (窓を出さない)・`admin` でないトークンが `/admin/...` を読んだ・`skip_confirmation` でないトークンが `approval_mode: full` か `always_allow` を書いた |
| 400 | `invalid_policy`・`invalid_token_request`・`invalid_endpoints`・`invalid_bundles` | 管理の API: 方針・名前・表・束が使えない。理由は `error.detail` ([管理の API](#管理の-api)) |
| 404 | `not_found` | 管理の API: 名指しした取り消していないトークンが無い |
| 409 | `own_token` | 管理の API: 呼んでいるトークン自身を取り消す・自身から `admin` を外そうとした |

### GET /v1/models

トークンが使える LLM の行 (方針の `models` が id を挙げ、公開 API の行なら `external_providers` が `true`) と束 (名前を挙げたもの) を、行・束の順に返します。OpenAI の一覧と Anthropic の一覧の欄を 1 つにしてあるので、どちらの SDK でも読めます。

```json
{"object": "list", "has_more": false, "first_id": "local", "last_id": "gemma",
 "data": [{"id": "gemma", "object": "model", "type": "model", "created": 0, "created_at": "1970-01-01T00:00:00Z",
           "owned_by": "ai-router", "display_name": "Gemma 4", "kind": "bundle", "state": "up", "external": false,
           "context_length": 8192, "images": false, "thinking": "toggle", "thinking_levels": ["low", "high"], "tools": true,
           "capabilities": {"server_tools": {"supported": true, "web_search": {"supported": true}, "code_execution": {"supported": false}}}}]}
```

`kind` は `row` か `bundle`。`state` は `up`・`down`・`unknown`・`unavailable`。`external` は、公開 API の行か (束なら、使える行のどれかが公開 API か。送ったものが運用者のネットワークの外に出うる)。URL・グループ・鍵は出しません。

行の能力 (`context_length`・`images`・`thinking`・`thinking_levels`・`tools`) は、**その行の呼び出しが従うものと同じ**です。死活の巡回が、上と答えた LLM の行のサーバーに、モデルについて尋ねたもの (Ollama の `/api/show`・llama-server の `/props`・Anthropic の `GET /v1/models/{model}`。モデルを引き込まず、読み込みもさせない) を、表の行と、欄ごとの決まりで合わせます。決まりは `llm-wire` の `LlmClient::abilities_of` の 1 か所で、互換 API の呼び出し (送る思考と深さ・使用量の窓) も同じ決まりで読みます。画像の付いた要求をその行 (束なら、受けた行) が断るか (`400 images_not_supported`) も、ここの `images` で決めます: `false` なら断り、無ければ試します。

| 欄 | 決まり |
| --- | --- |
| `context_length` (窓) | Ollama: 表の値、無ければモデルの窓を `AI_OLLAMA_NUM_CTX_MIN`〜`MAX` (既定 8192〜32768) に収めたもの (モデルが言わなければ上限。呼び出しが `num_ctx` に送るもの)。llama-server: `/props` の `n_ctx`、無ければ表の値。Anthropic: 表の値、無ければモデルの `max_input_tokens`。ほかの OpenAI 互換: 表の値 |
| `images` | サーバーの答え (Ollama の能力・llama-server の `modalities.vision`・Anthropic の `image_input`)、無ければ表の値 |
| `thinking` | 表の値、無ければサーバーの答え (Ollama の能力 `thinking`・llama-server の雛形が `enable_thinking` を取るか・Anthropic は `always`) |
| `thinking_levels` | 表が出す深さのうち、モデルが考えて (`thinking` が `toggle` か `always`)、呼び出しが運べる (llama-server の雛形の切り替えは深さを運ばない) もの。このプロセスでサーバーが断った深さは除く |
| `tools` | サーバーの答えだけ (表に欄は無い)。Ollama: `/api/show` の `capabilities` に `tools` があるか。llama-server: `/props` の `chat_template_caps` の `supports_tools` (雛形がツールを並べる) と `supports_tool_calls` (呼び出しを書き戻す) が両方 `true` なら `true`、両方 `false` なら `false`、片方だけなら無し (LFM2・LFM2.5 の雛形はツールを並べて呼び出しを書かないが、llama-server が専用の読み方で呼び出しを返すので、この組だけでは決まらない)。OpenAI・Anthropic などの公開 API は何も言わないので無し |

- **無い欄は「分からない」です** (偽ではありません)。たとえば `tools` が無い行は、試してみるまで分かりません。ただし `thinking_levels` が無いのは「選べる深さが無い」です。
- **モデルの無い LLM の行**は、能力の欄を出しません (呼べない行で、`/v1/models` にも出ません。`capabilities` の `rows` には出ます)。
- **巡回で更新されます。** 値は最後の巡回で聞いたもので、次の巡回 (15 秒ごと) が終わると替わります。サーバーの答えは 1 分持つので、古くて 1 分あまり。要求の中ではサーバーに尋ねません (答えが遅いサーバーに待たされず、落ちたサーバーにも答えます)。
- **巡回が聞けなかった行は、表の値だけ**です: 巡回の前・サーバーが落ちている・Ollama にモデルが無い・5 秒で答えない。前の巡回の答えは持ち越しません。サーバーが上なのに答えなかった行 (モデルが無い・答えない) は、1 分は尋ね直しません。表の行のサーバー・鍵・モデル・窓を書き換えた後も、次の巡回が聞くまでは表の値だけです (温度・思考の書き換えは、すぐに表の値で読みます)。
- **尋ねる先は行の URL の相手だけ**です。OpenAI 互換の行には、行の鍵を付けて `GET <行の URL から /v1 を除いた根>/props` を尋ねます。公開 API (OpenAI など) の行も、使われていなくても 1 分に 1 回尋ね、404 が返ります。リダイレクトはたどりません。
- **束の能力は、中の使える行の最小**です: 画像とツールは全部ができるときだけ (どれかが「分からない」なら分からない)・思考の切り替えは全部が持つときだけ・深さは共通のもの・窓は一番短いもの。

`capabilities` は、AI-Router が動かすサーバー側の道具を、Anthropic の Models API の形 (`capabilities.server_tools.web_search.supported`) で言います。`web_search` は、トークンの方針の `services` に `search` があり、この機械に SearXNG があり (`[search] searxng_url`)、行 (束なら中の行の最小) の `tools` が `false` でないとき `true` です (`tools` が分からない行は試すので `true`)。SearXNG の死活は見ません (落ちていれば、検索の結果が `unavailable` の失敗のブロックになります)。`server_tools.supported` は `web_search` と同じで、`code_execution` はいつも `false` です (AI-Router はコードを動かさない)。ほかの Anthropic の能力の欄 (`image_input` など) は出しません (上の `images` などが同じことを言います)。

`capabilities` の `rows` (LLM の行) と `bundles` にも、同じ欄が同じ値で出ます (同じ関数から取ります。サーバー側の道具は `web_search` の真偽)。

サブエージェントを走らせる呼び手 (チャットサーバー) は、子に渡す行と束を、ここと `capabilities` から選びます: 死活 (`state`)・画像・思考と深さ・窓・ツール・公開 API か (`external`)。ルーターはどの行にも要求の `tools` を渡します。`tools` が `false` の行に渡すと、Ollama は断り (`502 upstream_error`)、llama-server は受けますが、雛形がツールを扱わないので呼び出しは期待できません。

### POST /v1/chat/completions・POST /v1/messages

`model` に行の id か束の名前を書きます。受けた形をルーターの中の形 (`LlmClient` が取る形) に読み、選んだ行の API (Ollama・OpenAI 互換・Anthropic) で送り、返事を、受けた形に書き直します。OpenAI で受けて Anthropic の行へ、Anthropic で受けて Ollama の行へ、どの組み合わせも通ります。

- **ツール**: `tools` の定義はそのままモデルに渡し、モデルの呼び出し (`tool_calls`・`tool_use`) はそのまま返します。ルーターは呼び手のツールを動かしません。結果は呼び手が次の要求で返します。動かすのは、Anthropic の形の要求が宣言したサーバー側の `web_search` だけです ([サーバー側の `web_search`](#サーバー側の-web_search))。
- **画像**: `data:` の URL (OpenAI の `image_url`)・base64 (Anthropic の `image` ブロック)。ルーターは、呼び手が指した別の URL を取りに行きません。
- **ストリーム**: OpenAI は `chat.completion.chunk` と `data: [DONE]` (`stream_options.include_usage` を付けると、最後に使用量)。Anthropic は `message_start` から `message_stop`。道具の呼び出しは、引数が全部そろってから、本文のあとに 1 つずつ出ます (引数の途中は流れません。Ollama の行は呼び出しを丸ごと 1 回で渡すので流しようがなく、OpenAI 互換・Anthropic の行の引数の断片は `LlmClient` が溜めて 1 つにしてから渡します。見送った理由は [llm-call-options-2026-11-01.md](AI/prs/llm-call-options-2026-11-01.md))。呼び手が切れると、行への呼び出しも止まり、枠と同時実行の数は返ります。
- **思考**: OpenAI で受けたときは `reasoning_content` に出します。`reasoning_effort` は `none` で切り、ほかは深さにします。Anthropic では `thinking` が `enabled`・`adaptive` のときだけ思考を頼み (`disabled` と無指定は切る。ただし切れない行は考える)、`output_config.effort` を深さにします。
  - Anthropic の行の思考は、署名ごと、来たとおりに返します。呼び手がそれを次の要求に付けて返すと、同じ行に署名のまま届きます。ストリームでは、署名が全体のあとに分かるので、思考のあとの本文は署名まで待たせて出します (思考の本文は流れます)。
  - 思考を作った行と別の行が要求を受けるときは、前の思考を外して送ります (行ごとに結び付く署名なので)。作った行は、呼び手が `X-AI-Prefer-Row` で言った行です。言わないときは、束の前の行で、ルーターがトークンの利用者 (`X-AI-End-User`。無ければトークン) と束ごとに、行が答えたあとで覚えています (再起動で忘れます。件数でも忘れます: トークンごとに 1024 件までで、超えるとそのトークンの中で一番長く使われていないものから。ほかのトークンの分は消えません。忘れたときは思考を送ります)。行を名前で呼んで `X-AI-Prefer-Row` に別の行を書くと、思考は外れます。
  - 署名のない思考 (Ollama などの行のもの) は、`thinking` を頼んだ呼び手にだけ、署名が空の `thinking` ブロックとして出します。呼び手が返してきても、署名のない思考は送りません。
- **途中の `system`** (段 W7): Anthropic の形の `messages` は、`role: "system"` のメッセージを持てます (Anthropic の [Mid-conversation system messages](https://platform.claude.com/docs/en/build-with-claude/mid-conversation-system-messages))。中身は文字列か `text` のブロックの並びで、ブロックの `cache_control` は読みません。そこから先に言われたこととして、行に送ります。OpenAI の形 (`/v1/chat/completions`) は、前から `system`・`developer` をどこでも受けます。
  - OpenAI 互換・Ollama の行には、同じ位置の `system` のメッセージとして送ります。
  - **途中の `system` を受ける Anthropic の行** (段 W8): 本家の API (行の URL が `https://api.anthropic.com`。末尾の `/v1` は付いても付かなくてもよい) で、モデルが Anthropic の文書の挙げるもの (`claude-fable-5-1`・`claude-mythos-5-1`・`claude-fable-5`・`claude-mythos-5`・`claude-mythos-preview`・`claude-opus-5-5`・`claude-opus-5`・`claude-sonnet-5-5`・`claude-haiku-5-5`・`claude-opus-4-8`) の行です。ほかの行 (互換のサーバー・前に置いたゲートウェイ・ほかのモデル。Sonnet 5 は途中の `system` を持たない) は、下の「ほかの Anthropic の行」です。どちらになるかは行の URL とモデルだけで決まり、行の設定や `/v1/models`・`/v1/capabilities` には出ません。
    - `system` のメッセージを、`role: "system"` のメッセージとして同じ位置に送ります。中身は文字列です (`text` のブロックは文字列にしてから送るので、1 回目がブロックで 2 回目から文字列でも、行には同じに届きます)。
    - turn-scoped (`clear_at: "next_user_message"`) のものは、`clear_at` を付けたまま、後ろに `user` のメッセージが来て言わなくなった後も同じ位置に送ります (言うかどうかは API が決める)。このときは beta の見出し `anthropic-beta: mid-conversation-system-clear-at-2026-08-21` を付けます。
    - Anthropic の API が受けない位置にあるものは、次に受ける位置へ動かして送ります。会話の最初のメッセージより前のものは、最上位の `system` に足します。`assistant` の直後や `user` の直前のものは、後ろに続く `user` のメッセージの後 (次の `assistant` の前か末尾) に送ります。そのとき turn-scoped のものは、その `user` のメッセージで言わなくなるので送りません。どれも後ろのメッセージによって前の並びが変わらない動かし方なので、思考の前の会話は作られたときのままです。
    - 前のメッセージを書き換えないので、思考は外しません (行が替わったときと、ツールの一覧が変わったときを除く)。最上位の `system` も要求ごとに変わりません。
    - OpenAI の形 (`/v1/chat/completions`) で受けた `system`・`developer` のメッセージも、この行には同じ決まりで位置のまま送ります。
  - **ほかの Anthropic の行**: 要求の `system` の後ろに、言うものを順に足して (`\n\n` でつなぐ)、最上位の `system` として送ります。位置は伝わりません。途中の `system` を受けないモデル (Anthropic の文書では Sonnet 5) や、Anthropic の形の互換のサーバーも受ける形にするためです。
  - **思考の署名** (ほかの Anthropic の行): 思考は、作られたときの `system` と前のメッセージに結び付きます。その思考より後に `system` のメッセージが言われると (行に送る `system` が変わると)、その発言の思考を外して送ります。本文と道具の呼び出しは送ります。ツールの一覧が変わったときと同じです。Anthropic が勧める「ツールの結果ごとに turn-scoped の念押しを足す」形では、要求のたびに最上位の `system` が変わるので、思考は毎回外れます (400 にはなりません)。
  - `clear_at`: `"next_user_message"` のメッセージは、後ろに `user` のメッセージ (ツールの結果だけのものも) が来たら、もう言いません。`"never"` と無しは、いつも言います。ほかの値は `400 invalid_message`。
  - `output_config.effort`: 直前 (`system` のメッセージを除く) が新しい入力のある `user` のメッセージなら、その返事から、ほかの位置なら次の新しい入力のある `user` のメッセージから、その深さにします。ツールの結果だけの `user` のメッセージは、新しい入力ではありません。深さは次に変えるまで続き、要求の `output_config.effort` より先です。知らない深さは、要求の `output_config.effort` と同じく読み飛ばします。
  - 何も言わないメッセージ (空・空白だけ・空の並び) は、どこにあっても受け、行に送りません。
  - **断るもの** (どれも、言うことのあるメッセージ):
    - 呼び手のツールの呼び出し (`tool_use`) と、その結果の間に置いたもの (`400 invalid_message`)。Anthropic も断り、行にその順の会話を送れないためです。
    - サーバー側の `web_search` の呼び出しが結果の無いまま残っている間 (`pause_turn` で止まった返事の後・呼び手のツールと同時に呼ばれた返事の後。呼び手のツールの結果の後も) に置いたもの (`400 invalid_message`)。その結果は次の返事の最初に来るので、`system` のメッセージが呼び出しと結果の間に入り、それを送り返す後の要求でも、行に呼び出しのすぐ後に結果を送れなくなるためです。止まった返事は、結果ではなく呼び出しで終わります。
    - 画像や `tool_addition`・`tool_removal` などの、文でないブロック (`400 unsupported_content`。Anthropic の `SystemMessageParam` の中身も、文字列か `text` のブロックだけ)。
    - `system` のメッセージしかない `messages` (`400 messages_missing`)。
  - **Anthropic と違うところ** (AI-Router は、行にとって同じ意味になるものを寛く受けます):
    - Anthropic は、言うことのあるメッセージを、`user` のメッセージ (か、サーバー側のツールの結果で終わる `assistant`) の直後で、`assistant` の前か末尾にだけ受けます。AI-Router は、先頭・`assistant` の直後・`user` の前にも受けます。
    - Anthropic は、turn-scoped (`clear_at: "next_user_message"`) のメッセージに `output_config` や `cache_control` を付けたものと、その直後が `user` のメッセージのものを 400 で断ります。AI-Router は受けます (`output_config.effort` も上のとおり読み、`cache_control` は読まず、直後が `user` なら何も言わない)。
    - 呼び手のツールの結果の後に置いたものを、サーバー側の呼び出しが結果を待つ間は断ります (上の「断るもの」)。Anthropic の置き場所の決まりでは、`user` の直後なので受けます。
    - 途中で道具を変える `tool_addition`・`tool_removal` (beta) は受けません。
    - 途中の `system` を受ける Anthropic の行では、AI-Router のサーバー側の `web_search` の結果は、行には呼び手のツールの結果 (`user` の `tool_result`) として届きます。そのため、検索の後の歩と、`pause_turn` の続きでは、それより前の turn-scoped のメッセージを行は言いません (Anthropic の API では、サーバー側のツールのループと止まった返事の続きでは言い続けます)。ほかの行 (最上位の `system` に足す形) では、言い続けます。
- **呼び出しの欄**: `max_tokens` (OpenAI の `max_completion_tokens` も)・`temperature`・`top_p`・`stop` (Anthropic は `stop_sequences`)・`response_format` (Anthropic は `output_config.format`)・`tool_choice` は、`llm_wire::llm_call::CallOptions` に読み、選んだ行の系統の形で送ります (段 B2b)。要求が欄を持たなければ、行の設定だけが使われます (行の `temperature`・Anthropic の行の既定の `max_tokens` 16384)。要求の `temperature` は、行の `temperature` より先です。`null` は無いのと同じです。`tool_choice: "none"` (Anthropic は `{"type": "none"}`) は欄でなく、道具を渡しません。`auto` も欄ではありません。`metadata` は `user_id` (利用者の名。[拡張の見出し](#拡張の見出し)) だけを読み、`n` は 2 以上を断ります。ほかの欄は読みません。
  - 行の系統ごとの場所と、取れない欄は次のとおりです。取れない形の欄は、答え方を変えずに、要求を**コードで断ります** (400、上の表)。Anthropic の現在のモデルは `temperature`・`top_p` を 400 で断るので、Anthropic の行には**送らず**、応答のヘッダ `X-AI-Ignored` (`temperature,top_p` のように、読んだが送らなかった欄) で知らせます。

    | 欄 | OpenAI 互換の行 | Ollama の行 | Anthropic の行 |
    | --- | --- | --- | --- |
    | `max_tokens` | `max_tokens` | `options.num_predict` | `max_tokens` |
    | `temperature`・`top_p` | そのまま | `options.temperature`・`options.top_p` | 送らない (`X-AI-Ignored`) |
    | `stop` | `stop` | `options.stop` | `stop_sequences` |
    | `response_format` | `response_format` (`json_object`・`json_schema`) | `format` (`"json"` か、スキーマ) | `output_config.format` (`json_schema` だけ。`json_object` は断る) |
    | `tool_choice` の `required`・名指し | `tool_choice` | 断る | `tool_choice` の `any`・`tool` |

  - OpenAI の本物のサーバーの一部 (推論モデル) は `max_tokens` を断り `max_completion_tokens` を求めます。ルーターは `max_tokens` で送ります (llama-server・Ollama の互換口・古い形はこれで通る)。
  - Anthropic の新しいモデルの一部は、強いる `tool_choice` (`any`・`tool`) を 400 で断ります。ルーターは断らずに送り、行のサーバーの 400 は `502 upstream_error` になります。
- **答えた行**: 応答のヘッダ `X-AI-Row` (行の id) と `X-AI-Class` (どのクラスで受けたか)。ストリームでも、最初のバイトの前のヘッダに付きます。応答の `model` は、呼び手が書いた名前 (束なら束の名前)。`X-AI-Row` は、束しか許されていないトークンにも、答えた中の行の id を見せます (次の要求で `X-AI-Prefer-Row` に書くため)。行の id に、見せたくない名前を付けないでください。
- **利用者の名**: `metadata.user_id` (Anthropic)・`user` (OpenAI) は、`X-AI-End-User` と同じ名として読みます ([拡張の見出し](#拡張の見出し))。名として使えない値は、断らずに読み飛ばします。行のサーバーには送りません。`metadata` のほかの欄は読みません。
- **終わり方** (`finish_reason`・`stop_reason`) は、行が言ったとおりです。長さで切れたら `length`・`max_tokens`、止め文字に当たったら `stop`・`stop_sequence`、断ったら `content_filter`・`refusal`。そうでなく道具の呼び出しがあれば `tool_calls`・`tool_use`、なければ `stop`・`end_turn`。行が何も言わなかった (呼び手が止めた) ときも、この最後の 2 通りです。

#### 束と行の選び方

- 行を名前で呼ぶと、その行。束を呼ぶと、落ちていない行のうち、**`X-AI-Prefer-Row` の行 (無ければ、前にそのトークンの同じ利用者が同じ束で使った行) の枠が空いていればそれ**、空いていなければ、枠が空いていて、グループの仕事が少ない行 (同じなら束の中の順)。要求の間は替えません。
- **行の枠** (`max_parallel`) は、`ai_router_core::llm_slots` が配ります。2 段で順に回します。**トークンの間**では、待っているトークンのうち、その行の枠を最後にもらったのが一番前のトークンへ。**トークンの中では利用者** (`X-AI-End-User`) の間で同じように回し、同じ利用者の中は届いた順です。トークン A が 3 件待っているところへ B の 1 件が来ると、B は A の 2 件目より先に走ります。A の利用者 alice が 2 件待っているところへ bob の 1 件が来ると、bob は alice の 2 件目より先に走ります。利用者を何人名乗っても、トークンの取り分を分けるだけで、ほかのトークンの順番は変わりません。
- 1 つの行で待てるのは 32 件までで、超えると `429 queue_full`。待つのは最長 600 秒で、過ぎると `503 rows_busy`。

#### 拡張の見出し

多くの利用者の会話を 1 つのトークンで中継する呼び手 (チャットサーバー) のための、3 つの見出しです ([chat-product-split-r-2026-11-07.md](AI/prs/chat-product-split-r-2026-11-07.md))。どれも任意で、無い要求は今までどおりに扱います。標準の SDK は、見出しを足すだけで使えます (OpenAI は `extra_headers`、Anthropic も `extra_headers`)。Rust の呼び手は、見出しの綴りと組み立てを `ai_router_client::extensions` (綴りの定数・`Extensions { class, prefer_row, wait_events }.headers()`・応答の `answered_row`・待ちの知らせを読む `Wait::of`・クラスの綴り `class_name`/`class_of`) から読み、Anthropic の形の互換 API を呼ぶときは `llm_wire::anthropic_compat::send_message` に `MessageCall` の見出しとして渡します (`llm-wire` は AI-Router の見出しの綴りを持ちません)。AI-Router 自身も、綴りをこの `extensions` から読みます (番人 `the_router_spells_no_extension_of_its_own`)。

| 見出し | 値 | 既定 | 中身 |
| --- | --- | --- | --- |
| `X-AI-End-User` (要求) | 利用者の名。前後の空白を除いて 1〜256 文字、制御文字なし (`/` は使える。短いトークン・ターン API の `end_user` と同じ決まり)。見出しは ASCII だけ (ほかの文字は本文の欄で) | 無し (トークンそのもの) | 行の枠の順番を、トークンの中で利用者ごとに回す。束の前の行も利用者ごとに覚える。OpenAI の `user`・Anthropic の `metadata.user_id` も同じに読み、見出しが先。見出しの名が使えなければ 400 だが、**本文の欄の使えない値 (空・257 文字以上・文字列でない・制御文字) は、名乗り無しとして読み飛ばす** (標準のクライアントが自分の決まりで埋める欄なので)。**短いトークンでは、そのトークンの利用者に決まっていて、要求の名は使いません**。名は権限を変えず、ログにも応答にも出さず、行のサーバーにも送りません |
| `X-AI-Prefer-Row` (要求) | 行の id (前の応答の `X-AI-Row`) | 無し (前の行を覚えたもの) | 束の要求を、その行が落ちておらず枠が空いていればその行へ、そうでなければ束のほかの行へ。思考は、その行が作ったものとして扱い、別の行が受けたら外す。束にない行・トークンが使えない行 (公開 API で `external_providers` が無いなど)・表に無い名前を書くと、覚えた前の行も見ずに束が選び (最初の要求と同じ)、**思考は必ず外れます**。断らず、応答にも名前を出しません。行がある場合と使えない場合が同じ道を通るので、どちらかは分かりません。行を名前で呼んだ要求では、行は替わらず、別の行を書くと思考が外れるだけ |
| `X-AI-Wait-Events` (要求) | `1` か `0` | `0` | `1` のストリームの要求は、行の枠を 2 秒待つと、いま前に何件あるかを知らされ、件数が変わるたびにまた知らされます。待ちを知らせたときは、枠を得たときに終わりも知らされます。どれも返事の最初の中身より前です。ストリームでない要求では何もしません |
| `X-AI-Row` (応答) | 答えた行の id | 受けた要求に付く (誤りの応答には付かない) | ストリームでも最初のバイトの前 |

待ちの知らせの中身は、両方の形で同じ JSON です。`ahead` は先に枠を得る呼び出しの数 (`0` は次)、`done` は枠を得たか。

```json
{"type": "ai_router_wait", "ahead": 2, "done": false}
{"type": "ai_router_wait", "ahead": 0, "done": true}
```

書き方は、各形のストリームの文法を壊さないものにしてあります。

- **OpenAI** (`/v1/chat/completions`): SSE の**コメント行** `: ai_router_wait {…}`。OpenAI のストリームは `data:` の 1 つ 1 つが chunk で、OpenAI の SDK は名前の付いた出来事も chunk として呼び手に渡してしまうため、コメントにしました。SSE の読み手はどれもコメント行を読み飛ばします。
- **Anthropic** (`/v1/messages`): 出来事 `event: ai_router_wait` と `data: {…}`。Anthropic の API は出来事の種類を足すことがあり、SDK は知らない名前を読み飛ばします。

公式の Python の SDK (`openai` 2.48・`anthropic` 0.125) が、どちらの知らせも読み飛ばし、返事を同じに読むことを手で確かめました (2026-11-07。OpenAI の形に名前の付いた出来事を置くと、SDK が壊れた chunk を渡すことも)。試験 (`apps/backend-rs/router/src/completion/tests/extensions.rs`) は、SDK の読み方をまねて同じことを見ます。

**失敗の形**: 知らせを 1 つでも出したあとは、状態 200 とヘッダ (`X-AI-Row` を含む) はもう送ってあります。そのあと枠を待ちきれなかった (`rows_busy`)・モデルを載せられなかった (`model_busy`)・行が失敗した (`upstream_error`) ときは、その形のストリームの誤りの出来事で言います (OpenAI は `data: {"error": {…}}` と `data: [DONE]`、Anthropic は `event: error`)。知らせを出していなければ、今までどおり HTTP の 503・502 です。見出しの値が使えないときは、待つ前に 400 (`invalid_end_user`・`invalid_prefer_row`・`invalid_wait_events`) で断ります。どの誤りも名や行の名前を言いません。

#### クラスと上限

- 要求のクラスは、ヘッダ `X-AI-Priority` (`interactive`・`user_job`・`batch`)、OpenAI 互換の `service_tier: "flex"` (`batch`)・`"priority"` (`interactive`) の順に読みます。無ければ、トークンの `default_class`。トークンの `max_class` より急なものは、`max_class` に下げて受けます (断らない。受けたクラスは `X-AI-Class`)。
- トークンごと・クラスごとの**同時に走る要求の数** (`concurrency`) を超えると `429 too_many_running` (`Retry-After: 1`)。数えるのは、行の枠を待っている間も含みます。
- トークンごとの**1 分あたりの要求の数** (`rate_per_minute`) を超えると `429 rate_limited` (`Retry-After` は次の 1 分までの秒)。数えるのは、互換のチャット API・埋め込み・AI サービスの API (文字起こし・読み上げ・画像の生成・OCR・顔・CLIP)・ジョブの作成 (`POST /v1/jobs`)・`POST /v1/search`・窓を開く要求 (`POST /v1/windows`) の 1 回ずつです。窓の更新と返却・ファイルの仮置きは数えません。サーバー側の `web_search` の検索も 1 回ずつ数えます (超えた検索は `too_many_requests` の失敗のブロックで、その次の歩がその要求の最後)。
- サーバー側の `web_search` を宣言した要求は、**1 つでモデルを最大 10 回呼びます** (検索の間の歩)。1 分の回数は、要求の始めの 1 回と検索の回数だけを数え、歩の数は数えません。`max_uses` を超えた呼び出しと入力の悪い呼び出しは、検索をせず 1 分の回数も使わないので、この 10 歩の上限だけで縛ります。
- 数はプロセスの中にあり、再起動で 0 に戻ります。
- `batch` の要求は、窓の外では受けません (`429 window_required`、`Retry-After: 5`)。窓の下では、同時実行の数の上限と、窓の同時件数の両方に収まる分だけ受けます。

#### サーバー側の web_search

Anthropic の形の要求 (`POST /v1/messages`) が `tools` に Anthropic の Web 検索のツールを標準の形で宣言すると、AI-Router が検索を動かします (段 W2。方針は [ai-router-web-search-2026-11-07.md](AI/plan/open/ai-router-web-search-2026-11-07.md) の §2、記録は [ai-router-web-search-w2-2026-11-07.md](AI/prs/ai-router-web-search-w2-2026-11-07.md))。Claude Code などのエージェントの CLI は、この宣言を出します ([エージェントの CLI を向ける](#エージェントの-cli-を向ける))。宣言しない要求は今までどおりです。OpenAI の形 (`/v1/chat/completions`) には、標準のサーバー側の検索の道具が無いので、ありません。

```json
"tools": [{"type": "web_search_20250305", "name": "web_search", "max_uses": 5}]
```

宣言の欄 (`null` は書かないのと同じ):

| 欄 | 読み方 |
| --- | --- |
| `type` | `web_search_20250305`・`web_search_20260209`・`web_search_20260318`。どれも同じに動く。ほかの `web_search_…` (`web_search_20990101` など) と `web_search` は `400 unsupported_tool_version` |
| `name` | `web_search` だけ。ほかは `400 invalid_web_search_tool`。宣言を 2 つ書く・呼び手のツールに同じ名前を付けるのも同じ |
| `max_uses` | 1 つのターンの検索の数の上限。1 以上の整数。書かなければ 10 |
| `allowed_domains`・`blocked_domains` | 結果をドメインで絞る。読み方は [Web 検索](#web-検索-post-v1search) と同じ。両方は `400 conflicting_domains`、ドメインでないもの (スキーム・ポート・`*` を含む) は `400 invalid_domains` |
| `user_location` | `type: "approximate"` と、`city`・`region`・`country`・`timezone` の 1 つ以上 (文字列)。使うのは `country` (2 字) だけで、SearXNG の言語と地域にする (`JP` は `ja-JP`、`US` は `en-US`、`CH` は `de-CH`。SearXNG に地域の無い国は SearXNG の既定)。形が違えば `400 invalid_user_location` |
| `allowed_callers` | 読んで、どの値でも `["direct"]` として扱う。文字列の配列でなければ `400 invalid_web_search_tool` |
| `response_inclusion` | `full`・`excluded` を読み、効く相手は無い。ほかの値は `400 invalid_web_search_tool` |
| `cache_control`・`defer_loading`・`strict`・`citations` ほか | 読まない |

**動き**

- モデル (行) には、`web_search` を、`query` を 1 つ取る普通のツールとして、宣言の場所に見せます。モデルが呼ぶと、AI-Router がこの機械の SearXNG で検索し (`POST /v1/search` と同じ検索。結果は 10 件まで)、結果をその呼び出しの結果としてモデルに渡し、続きを作らせます。行は要求の間で替えません。行の枠とモデルは、モデルを呼ぶ 1 歩ごとに取り、検索の間は放します。
- 呼び手には、Anthropic の形のブロックで、起きた順に返します: モデルの文と思考、呼び出しは `server_tool_use` (`id` は `srvtoolu_…`、`input.query`)、結果は `web_search_tool_result` (`tool_use_id`、`content` は `web_search_result` (`url`・`title`・`page_age`・`encrypted_content`) の並び)、次の歩の文…。
- `usage.server_tool_use.web_search_requests` は、この要求で SearXNG が答えた検索の数です (失敗は数えない)。`input_tokens`・`output_tokens` は、この要求の全部の歩の和です。
- **1 つの要求は、モデルを 10 回まで呼びます。** 10 回目の歩がまだ検索を頼んだら、その検索を動かさずに `stop_reason: "pause_turn"` で返します (最後のブロックが、結果の無い `server_tool_use`)。返事をそのまま、同じ `tools` で送り返すと、その検索から続きます。
- **トークンの 1 分の回数が尽きたとき**: 検索が `too_many_requests` で断られたら、モデルにそれを伝え (「検索せずに答える」よう添えます)、次の歩をその要求の最後にします。その歩がまた検索を頼んだら、動かさずに `pause_turn` で返します。送り返した続きの要求は、それ自身が 1 分の回数に数えられるので、回数が戻るまでは、モデルを呼ぶ前に `429 rate_limited` で断られます。回数が尽きたあとに、1 つの要求が行を呼び続けることはありません。検索の道具をその歩だけ外すことはしません: Anthropic の行の思考の署名は送った `tools` に結び付くので、外すと前の歩の思考を送れなくなります。
- **呼び手のツールと同時に呼ばれたとき**は、検索を動かさずに `stop_reason: "tool_use"` で返します (結果の無い `server_tool_use` と、呼び手の `tool_use`)。呼び手のツールの結果だけのメッセージを付けて送り返すと、その要求の最初に検索を動かし、返事の最初のブロックがその結果です (Anthropic と同じ)。
- **`max_uses`** は、1 つのターンの検索を数えます。ターンは、呼び手の最後のメッセージ (ツールの結果だけのものを除く) から始まり、`pause_turn` の続きと、呼び手のツールの結果の要求は、送り返された前の要求の `server_tool_use` も数えます。超えた呼び出しは検索せず、`max_uses_exceeded` の失敗のブロックにします。失敗した検索も 1 回に数えます。
- **`tool_choice`** で `web_search` (か `any`) を強いた要求は、最初の歩だけ強います。検索のあとの歩は自由に答えます (強い続けると、歩のたびに検索するため)。
- **失敗**は、応答は 200 のまま、結果のブロックの `content` を `{"type": "web_search_tool_result_error", "error_code": …}` にし、モデルにも失敗を伝えます。SearXNG が答えない・この機械に SearXNG が無い (`unavailable`)、トークンの 1 分の回数を超えた (`too_many_requests`)、語が 512 字を超える (`query_too_long`)、モデルの入力に `query` が無い・空 (`invalid_tool_input`)、`max_uses` を超えた (`max_uses_exceeded`)。`request_too_large` は返しません。
- **使えないトークン・行**: 方針の `services` に `search` が無いトークンが宣言すると、`400 web_search_not_allowed` で断ります (呼び手が気づかないまま、検索なしで答えるのを避けるため)。行のモデルがツールを呼べない (`/v1/models` の `tools` が `false`) ときは `400 web_search_not_supported`。
- **数え方**: 検索は、トークンの 1 分の回数 (`rate_per_minute`) に 1 回ずつ数えます。同時実行の数は、チャットの要求の分だけで、検索を別に数えません (同時に 1 件のトークンでも検索できるように)。クラスと窓はチャットの要求のもので、窓 (`X-AI-Window`) の下の要求も検索できます。
- **ストリーム**: `server_tool_use` は、`content_block_start` (`input: {}`)・`input_json_delta` (引数を 1 つにまとめて)・`content_block_stop`。検索の間は止まり、結果は `content_block_start` に丸ごと入れて `content_block_stop`。`index` は通しの番号です。`message_delta` の `usage` (要求の全部の歩の和) に `server_tool_use` が入ります。`message_start` の `input_tokens` は、行が返事の前に読んだ量を言ったときだけ 1 歩目のその値で (Anthropic の行)、ほかは 0 です。残った検索の結果がモデルより先に出る続きの要求でも 0 です。正しい値は `message_delta` のほうです。待ちの知らせ (`X-AI-Wait-Events`) は最初の中身より前だけで、検索のあとの歩の枠の待ちは知らせません。呼び手が切れると、検索もモデルの呼び出しも止め、同時実行の数と枠を返します。
- **思考**: Anthropic の行の思考は、歩をまたいでも、署名ごと来たとおりに行へ渡します。モデルに見せるツールは宣言の中身によらず同じで、要求をまたいでも並びが変わらないので、思考の署名が結び付く `tools` は変わりません。送り返された返事は、検索の結果ごとに、モデルが作った歩に分けて読み戻します (思考も、その歩に付けて返します)。
- **検索の語は外へ出ます。** モデルが作る検索の語は、この機械の SearXNG を通って、外の検索エンジンに送られます。会話の中の秘密 (ファイルの中身・鍵) が、会話に入れられた指示 (読ませたページ・文書) によって検索の語に入ることもありえます。運用者は、トークンの方針の `services` に `search` を足すかを、この点も含めて決めてください。検索が動くのは、方針が `search` を許し、さらに呼び手が要求ごとに道具を宣言したときだけです (2 段の同意)。

**送り返し (`encrypted_content`)**

続きの会話では、呼び手は受け取ったブロックを、`encrypted_content` を含めてそのまま送り返します (Anthropic と同じ)。AI-Router はそれを読み戻し、モデルが検索したときに読んだのと同じ文 (題・URL・公開日・抜粋) を、その呼び出しの結果としてモデルに戻します。平文の `url`・`title`・`page_age` は読みません。

- `encrypted_content` が欠けている・書き換えられている・ほかのトークンのもの・別の呼び出しの結果に移したものは、モデルを呼ぶ前に `400 invalid_encrypted_content` で断ります。結果の無い `server_tool_use` を送ったのに宣言が無いと `400 web_search_not_declared`。失敗のブロック (`web_search_tool_result_error`) は封じていないので、宣言の無い要求でも読み戻します。
- **ブロックの順** (Anthropic の API が守る順。違えば、モデルを呼ぶ前に `400 invalid_web_search_block`):
  - 呼び出しと結果は id で組になります。結果は、呼び出しと同じ返事の中にあるか、結果の無いまま残った呼び出し (呼び手のツールと同時・`pause_turn`) なら、次の返事の最初のブロックです。
  - 結果の無いまま残る呼び出しは、その返事の最後の呼び出しの並びの中にあります (後ろに文や結果が無い)。そのあとに来てよいのは、呼び手のツールの結果だけの user のメッセージ 1 つだけです (文を足すと、呼び出しが答えられないままターンが終わったことになる)。呼び手のツールと同時に残った呼び出しで、要求が終わってはいけません (呼び手のツールに答えが無い)。
  - 1 つの id は 1 つの呼び出しです。同じ id の呼び出しが 2 つあれば断ります。結果の無い呼び出し・同じ呼び出しの 2 つ目の結果も断ります。
  - 同じ返事の中では、呼び出しとその結果の間に文があっても受けます (id で組にするため)。
- コードの実行から呼ばれたブロック (`caller` が `{"type": "direct"}` でないもの) は、AI-Router にコードの実行が無いので `400 unsupported_content` で断ります。
- 形: URL に使える base64 (詰め物なし) で、版の 1 バイト (`1`)・12 バイトの乱数 (nonce)・ChaCha20-Poly1305 で封じた結果 (タグ 16 バイトを含む)。鍵は `router.db` の秘密 `content_key` (はじめて要るときに作る 32 バイト) から、この用途だけのために HKDF-SHA256 で作ります (短いトークンの署名の鍵とは別)。トークンの id と `server_tool_use` の id は、暗号文に書かずにタグが守る値 (AAD) に入れます。短いトークンは、元のトークンの id で封じます。
- 鍵は `router.db` と同じだけ生きます。回す手段はありません。データベースを作り直すと、前の結果は読めなくなり、その会話は 400 になります (トークンも作り直しです)。

**Anthropic と違うところ**

- どの版も**直に**呼びます。AI-Router はコードを動かさないので、動的な絞り込み (検索をコードの実行の中から呼ぶ) はありません。`allowed_callers` は `["direct"]` として扱い、`response_inclusion` は効く相手がありません。
- **引用 (`citations`) を付けません。** 行のモデルは Anthropic の引用のブロックを作れないためです。文のブロックに `citations` は無く、宣言の `citations` も読みません。
- `encrypted_content` は AI-Router の鍵で封じたもので、Anthropic の API との間で持ち運べません。
- `max_uses` の既定は 10 (Anthropic は無し)。1 つの要求のモデルの呼び出しは 10 回まで (超えると `pause_turn`)。
- ドメインの `*` (Anthropic はパスの中に許す) は断ります。`user_location` は国だけを使います。

`/v1/models` の `capabilities.server_tools.web_search.supported` と、`capabilities` の行と束の `web_search` が、そのトークンでこの道具が動くかを言います ([GET /v1/models](#get-v1models))。

#### エージェントの CLI を向ける

Claude Code などのエージェントの CLI は、`ANTHROPIC_BASE_URL` の先を Anthropic の API として扱います。AI-Router の URL に向けると、モデルの呼び出しも、WebSearch (Anthropic のサーバー側の `web_search`) も AI-Router が受けます。次は 2026-11-08 に dev (`ai-router-dev`、Claude Code 2.1.319、モデルは Ollama の `qwen3:1.7b`) で確かめたことと、確かめていないことです (記録は [ai-router-web-search-w5-2026-11-08.md](AI/prs/ai-router-web-search-w5-2026-11-08.md) と [ai-router-web-search-w7-2026-11-08.md](AI/prs/ai-router-web-search-w7-2026-11-08.md))。

**いまの状態: Claude Code 2.1.319 は、中継なしで AI-Router に通ります** (段 W7 から)。確かめたのは、ファイルを読む道具を 1 回使う会話 (3 回の行き来)・WebSearch を何度か使う会話 (6 回の行き来) が、最後まで `API Error` なしに答えまで続くことです。要求の形は次のとおりです。

- 要求は `POST /v1/messages?beta=true` (ストリーム)。本文に `thinking`・`output_config`・`metadata`・`context_management`・`tools` (12 から 21 個) があり、`messages` は `user` のあとに `role: "system"` のメッセージが続く (Anthropic の途中の `system`。中身は 1 回目は `cache_control` つきの `text` のブロック、2 回目からは同じ文の文字列)。会話が進んでも、その `system` のメッセージは 2 番目に残り、後ろに `assistant` と道具の結果が積まれます。`anthropic-beta` に `claude-code-20250219`・`interleaved-thinking-2025-05-14`・`context-management-2025-06-27`・`mid-conversation-tool-changes-2026-07-01` ほかが入る。
- AI-Router は、この `system` のメッセージを [途中の `system`](#post-v1chatcompletionspost-v1messages) の取り決めで受けます。W7 の前 (2026-11-08 の W5) は、`400 invalid_message` で断っていました。途中の `system` を受ける Anthropic の行 (本家の API の対応モデル) には、同じ位置のまま送ります (W8)。ほかの Anthropic の行には最上位の `system` に足して送り、この形 (`system` は 2 番目のまま動かない) では思考は外れません。W8 は模擬の Anthropic のサーバーでだけ確かめ、本家の API への実機の接続では確かめていません。
- `CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS=1` を付けると、`anthropic-beta` と `context_management` は減ります。`role: "system"` のメッセージは残ります。どちらでも通ります。

**向け方** (確かめた形)

```bash
export ANTHROPIC_BASE_URL=http://<AI-Router の URL>        # 末尾に /v1 を付けない
export ANTHROPIC_AUTH_TOKEN=<アプリのトークン>               # Authorization: Bearer で送られ、AI-Router が受ける
export ANTHROPIC_MODEL=<行の id か束の名前>                  # GET /v1/models の id
export ANTHROPIC_SMALL_FAST_MODEL=<同じ名前でよい>           # 小さい要求 (題の生成など) に使われる
claude
```

- トークンは、方針の `models` で、その行 (束) が許されたものです。モデルの名前は `GET /v1/models` の `id` を、そのまま書きます。Claude Code は、知らないモデルの名前に「窓を 200k と見なす」という 1 行を最初に出します (動作は変わりません)。行の窓が小さいときは、Claude Code の側で窓を直します (Claude Code の文書の「gateway or custom model」)。
- `ANTHROPIC_AUTH_TOKEN` (Bearer) で確かめました。`ANTHROPIC_API_KEY` (`x-api-key`) は CLI では確かめていません (標準の SDK の `api_key` は `x-api-key` で通ります)。
- Claude Code の指示は長いので、窓の小さい行や、ツールをうまく呼べない小さなモデルでは、動かないことがあります (下の「WebSearch」)。

**WebSearch** (中継なしで確かめた)

- Claude Code の WebSearch は、本体の会話とは別の 1 つの要求を出します。`tools` は `{"type": "web_search_20250305", "name": "web_search"}` の 1 つだけ (`tool_choice` は `auto`、`thinking` なし、`messages` は `user` の 1 つ)。AI-Router はこれを受けて、サーバー側の `web_search` を動かし (`server_tool_use` と `web_search_tool_result` を返す)、その結果で Claude Code の本体の会話が続きました。`400 unsupported_tool_version` などの断りは出ませんでした。
- 動く条件は、[サーバー側の `web_search`](#サーバー側の-web_search) と同じです: トークンの方針の `services` に `search`、行がツールを呼べる (`/v1/models` の `tools` が `true`)、`[search] searxng_url` があって SearXNG が上。
- `CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS=1` を付けて流すと、WebSearch が動いて答えが返りました (W5 で 3 回、W7 で 2 回。W7 の 1 回は WebSearch が 5 回動き、要求は 10 回とも 200)。付けずに流すと、WebSearch の要求は出ず (本体の要求の `tools` が 12 個)、モデルは検索せずに答えたか、許していない道具を呼ぼうとしました (W5 で 2 回、W7 で 1 回)。モデルの力か、`advanced-tool-use` で道具が遅れて出る形のせいかは、切り分けていません。
- 小さなモデル (`qwen3:1.7b`) の答えは正確でない (版の数字や日付を作る) ことがあります。AI-Router の検索の結果が、モデルに届いていることとは別の話です。

Anthropic の WebSearch と違うところは、前の節の「Anthropic と違うところ」のとおりです: どの版も直に呼ぶ (`allowed_callers` は `direct` として扱う)・`response_inclusion` は読んで捨てる・引用 (`citations`) は付けない・`encrypted_content` は AI-Router の鍵で封じたもので Anthropic と持ち運べない。

**Open Design** は、手元のコーディングエージェントの CLI (Claude Code・Codex・Cursor Agent・Gemini CLI・OpenCode・Qwen Code・GitHub Copilot CLI) を見つけて、生成のエンジンとして動かします。CLI が無ければ、利用者の鍵で Anthropic の API に落ちます ([調査](AI/research/open/web-search-for-callers-2026-11-07.md)の §1)。自前のエージェントを持つので、AI-Router の組み込み先 ([組み込み](#組み込み-ほかのアプリに置く)) ではありません。AI-Router を使うなら、Open Design が動かす CLI を、上の形で AI-Router に向けます。Claude Code なら `ANTHROPIC_BASE_URL` と `ANTHROPIC_AUTH_TOKEN` です。**Open Design の側で、その環境変数をどう渡すかは確かめていません** (Open Design を動かしていないため。設定の名前は書きません)。Codex など OpenAI の Responses API を使う CLI は、AI-Router がその API を持たないので、つなげません ([方針](AI/plan/open/ai-router-web-search-2026-11-07.md)の §2 の「OpenAI 互換」)。

### POST /v1/embeddings

OpenAI の埋め込み API です。系統 `embedding` の行 (`llama-server --embedding` の `ai-embedding`、BGE-M3) を呼びます。方針の `services` に `embedding` が要ります。

```json
POST /v1/embeddings
{"model": "bge", "input": ["文 1", "文 2"], "encoding_format": "float"}
→ {"object": "list", "model": "bge-m3", "usage": {"prompt_tokens": 920, "total_tokens": 920},
   "data": [{"object": "embedding", "index": 0, "embedding": [0.01, …]}, …]}
```

- **`model`** (必須): 行の id。行の id でなければ、行の `model` の名前 (`bge-m3`) で探し、落ちていない行を先にします。方針の `models` が挙げ、系統が `embedding` の行だけが対象です。無い・許されていないときは、どちらも `404 model_not_found`。
- **`input`**: 文字列か、文字列の配列 (2048 件まで、本文は 16 MiB まで)。空の文字列・トークンの配列 (`[[1, 2]]`) は断ります。
- **`encoding_format`**: `float` (既定) か `base64` (リトルエンディアンの `f32` を base64 にしたもの。OpenAI の SDK は既定でこれを頼んで自分で戻す)。
- **`dimensions`** は断ります (`dimensions_not_supported`)。モデルの次元は 1 つで、短くした写しは別のモデルのベクトルとして扱えないためです。
- **応答の `model`** は、行の `model`。行に無ければ、サーバーが言ったモデル、それも無ければ行の id です。呼び手 (インデックスを作るアプリ) はこれをベクトルと一緒に記録し、AI-Router が答えるモデルが記録と違ったら、検索のベクトルを止めて再インデックスを求めます ([インデックスと検索](#インデックスと検索-段-c2))。**行には `model` を書いてください** (サーバーが言う名前は、読み込んだファイルの名前になることがある)。
- ベクトルは、サーバーに L2 正規化 (`embd_normalize: 2`) を頼みます。検索のアプリが cosine のしきい値を決めるときは、この正規化を前提にできます。公開 API の行 (OpenAI の本物) には、その欄を含まない素の呼び出しをします。
- 応答のヘッダ `X-AI-Row`・`X-AI-Class` は、チャットと同じです。

**順番**: llama-server は `--parallel 1` で、届いた順にしか処理しません。1 回に何千件も送ると、検索の 1 件の問い合わせが全部の後ろに並びます。AI-Router は手前に、サーバーごとの待ち列を置きます (行の URL ごと。同じサーバーを指す行は 1 つの列を分けます)。

- 件数の多い要求は、**16 件ずつ**に切ってサーバーへ送り、1 バッチごとに列の枠を取り直します。枠は、急なクラス (`interactive` → `user_job` → `batch`) が先で、同じクラスの中はトークンが順に回ります (`ai_router_core::llm_slots`、チャットの行の枠と同じ列です)。そのため、`batch` の大きな要求の途中に来た `interactive` の問い合わせは、いま走っているバッチの終わりに走り、大きな要求の残りはその後に続きます。
- 同時に走る呼び出しの数は、行の `max_parallel` (既定 1。サーバーを `--parallel` で動かすなら、同じ数)。
- 1 バッチの枠を待つのは最長 600 秒で、過ぎると `503 model_busy`。
- `batch` は、チャットと同じく窓の下だけです (`X-AI-Window`)。窓は `{"work": {"row": "<行の id>"}}` で頼みます。モデルは常駐なので、窓はすぐ出ます。

**常駐**: 埋め込みのモデルは、順番待ちに常駐として載ります。下ろされず、グループの予算から**引かれます** (方針 §3 の規則 5)。サイズは、サーバーが言わないので、設定の `[arbiter] embedding_mb` (既定 1024) です。このホストで BGE-M3 (Q8_0・`-c 8192 -b 8192 -ub 8192`・全層 GPU) の llama-server が使った量は約 740 MiB でした。CPU で動かすなら 0 にします。同じグループに埋め込みの行は 1 つ (2 つあっても 1 つとして数えます)。行を表から外せば、次の巡回 (10 秒) で順番待ちからも外れます。使用 (呼び出しの間) は、画面 (`/admin/arbiter`) の使っている数に出ますが、常駐のモデルは待たされません。

### ターン API

ほかのアプリに組み込むための中心です ([方針](AI/plan/done/ai-router-2026-11-01.md) の §7)。アプリは、チャットのハーネス (ループ・サブエージェント・確認待ち・`ask_user`・`tool_search`・外部 MCP) を AI-Router に動かさせ、自分のツールだけを自分で動かします。

- つなぐ向きは「呼び手 → AI-Router」だけです。呼び手のツールの呼び出しは、呼び手が開いた流れの出来事 `host_tool_call` で届き、結果は呼び手が POST で返します。NAT の後ろのアプリでも動きます。
- **AI-Router は会話を保存しません。** ターンの終わり (`turn_end`) の `transcript_append` (ユーザーのメッセージ・モデルの呼び出しと思考 (署名つき)・ツールの結果・答え) を呼び手が保存し、次のターンの `messages` に足して送り返します。

| 道 | 中身 |
| --- | --- |
| `POST /v1/turns` | ターンを動かし、出来事を流す (`text/event-stream`。ヘッダ `X-Turn-Id`) |
| `GET /v1/turns/{id}/stream?after=<番号>` | 動いている (または終わって 10 分以内の) ターンの出来事を、番号 `after` の次から流す。`after` が無ければ最初から |
| `POST /v1/turns/{id}/host-results` | 呼び手のツールの答え `{"call_id", "outcome"}`。待っていない呼び出しは 404 `call_not_waiting` |
| `POST /v1/turns/{id}/decisions` | 確認待ちのカードへの答えを送り、続きのターンを流す (新しいターン。本文は下) |
| `POST /v1/turns/{id}/stop` | ターンを止める |

ターンは、流れを読む人がいなくても最後まで動きます (呼び手の答えを待つのは `host_call_seconds` まで)。ほかのトークンのターンは見えません (404 `turn_not_found`)。

#### 要求

知らない欄はエラーです (`invalid_turn`)。

| 欄 | 中身 |
| --- | --- |
| `model` | 行の id か束の名前 (必須)。トークンが使えないものは 404 `model_not_found` |
| `messages` | 前のターンまでの `transcript_append` を、順に足したもの |
| `input` | `{"text", "files": [仮置きのファイルの id]}`。API の欄 (`input.files`・`files` の出来事) はファイルの id そのまま。モデルには `chat:<id>` で伝わり、ツールに渡す名前も `chat:<id>` (`file:<id>` も受ける) |
| `tools` | 呼び手のツール。`name`・`description`・`input_schema`・`approval` (`none`・`always`・`after_read`)・`reads`・`preview`・`defer`・`display`・`target_args`・`family`。`target_args` (変えるものを指す引数の名前、先に有るもの) を書いたツールは、呼びが失敗したまま同じ場所で成功していない (同じ `family` のツールの成功でも済む) 間、ターンが答えで終わるのを一度だけ差し戻される |
| `builtin` | 使う組み込みツール。提供元 (`builtin:web`・`mcp:<server>`) とツール名の一覧で、トークンの方針の内側でだけ狭める。無ければトークンが許す全部、`[]` なら無し |
| `approval_mode`・`always_allow` | `ask` (既定) か `full`。「常に許可」の鍵 (カードの `approval_key`)。`full` と `always_allow` は、トークンの方針の `skip_confirmation` が `true` のときだけ。そうでなければ 403 `approval_mode_not_allowed` |
| `app_prompt` | アプリの規則 `{identity, rules, cautions, child_rules}` (誰か・ツールの使い方・信頼できないデータへの注意)。ターンの規則の中、利用者の指示より上に入る。トークンの方針も `instructions` も、これを消せない。1 種類につき 32 行まで、1 行 2,000 文字まで (越えると 400 `invalid_app_prompt`) |
| `instructions`・`language`・`thinking`・`thinking_level` | 利用者の指示 (規則より下の枠に入る)・答える言葉 (`ja`・`en`)・思考 |
| `end_user` | 利用者を表す呼び手の文字列。確認待ちのカード・公平な順番・**ターンが作る、そして読めるファイル**・`run_code` の同時数 (トークンごとの上限も別にある) を利用者ごとに分ける。アプリがトークンで預けたファイルは、どの利用者のターンにも渡せる |
| `priority` | `interactive` (既定)・`user_job`。`batch` は 400 `batch_not_supported` |

呼び手のツールの名前が組み込みのツールと重なれば、ターンを始めず 400 (`host_tool_name_taken`・`host_tool_duplicate`・`host_tool_invalid_name`・`host_tool_invalid_schema`) で断ります。

**「何かを読んだ後はカード」は、呼び手が送るものに頼ります。** `web_search`・`http_request`・yt-dlp のツールは、会話が何かを読んだ後はカードになります。ルーターが「読んだ」と知るのは、(1) 前のターンの `transcript_append` に入っている `tool` のメッセージ (`messages` に**そのまま返す**こと。落とすと、読んだことが消えます) と、(2) 呼び手のツールの宣言の `reads: true` (ユーザーのデータや外部の内容を返すツールには**必ず書く**こと。書かないと、そのツールの結果を読んだ後でもカードになりません) からです。

#### 出来事

`id:` (番号 `seq`) と `event:` (型) と `data:` (JSON。`type` と `seq` を持つ)。

**型 (TypeScript)**: 要求・答え・出来事の型は、サーバーの Rust から試験が書き出します (`apps/ai-types/src/turn.generated.ts`、`@sskrc/ai-router-types/turn`)。チャットサーバー (`chat/`) の側の同じ形の型は、`chat/apps/chat-types/src/turn.generated.ts` (`@sskrc/chat-types/turn`) で、`chat/` の試験が書きます。AI-Router のターン API は A1 で消え、そのあとはこちらだけが残ります。流れの出来事は `TurnStreamEvent` (`type` で絞れる。`seq` つき)、要求は `TurnBody` (`/decisions` は `decision` つき)、`host-results` の本文は `HostResult`、短いトークンは `SessionTokenRequest`・`SessionTokenResponse` です。Rust の側は `router/src/turns/wire.rs` (ルーターの出来事) と `harness/src/wire.rs` (ループの出来事 `LoopEvent`・ツールの結果 `ToolResult`) で、ハンドラはその型を JSON にして送ります。SDK と画面は、この型から読みます。

| 型 | 欄 |
| --- | --- |
| `turn_started` | `turn_id`・`model`・`row` (答える行)・`class` |
| `content` | `content`・`step`。答えの文字。ツールを呼んだ段の文字は、あとで `assistant_text` が「答えではなかった」と言う |
| `thinking`・`tool_draft`・`context`・`todo` | モデルの思考・書きかけの引数の進み・文脈の量・作業リスト |
| `assistant_text` | `step`・`content`: その段の `content` は答えではなかった |
| `tool_start`・`tool_end` | `tool`・`call_id`・`step`。`tool_end` は `ok`・`summary`・`error` |
| `host_tool_call` | `call_id`・`name`・`arguments`・`phase` (`preview`・`execute`)・`operation_ref`。呼び手は `host-results` で答える |
| `approval_required` | `operation_id`・`kind`・`approval_key`・`card` (`title`・`summary`・`preview` (`format`: `diff`・`markdown`・`json`・`text`)・`approval_key`・`kind`) |
| `ask_user` | `operation_id`・`questions`・`card`。質問は、どの方針でも利用者が答える |
| `operation_done` | `operation_id`・`status` (`executed`・`failed`)・`error`。`decisions` で承認されたカードの実行の結果 |
| `files` | `files` (ツールが作り、仮置きに置いたファイル)・`not_kept` |
| `status` | 順番待ちの様子 (`stage`: `slot_wait`・`inference`) |
| `subagent_start`・`subagent_done` | サブエージェントの始まりと終わり |
| `error` | `code`・`message` (ターンが失敗したとき) |
| `turn_end` | `status` (`done`・`stopped`・`waiting_approval`・`waiting_answer`・`failed`)・`answer`・`thinking`・`transcript_append`・`operations` (答えを待つカード)・`sources`・`presented_files`・`todos`・`context_usage`・`row` |

`transcript_append` の、結果の返っていない呼び出し (カードの呼び出し・止めて捨てた呼び出し) は、取り除いてあります。モデルの server は結果の無い呼び出しを断るためです。

#### 確認待ち

1. 確認の要る呼び手のツールが呼ばれると、`host_tool_call` が `phase: preview` で出ます。呼び手は `{"status": "preview", "card": …, "operation_ref": …}` を返します (`preview: false` のツールは、引数を JSON で見せるカードを AI-Router が作ります)。
2. カードが `approval_required` で出て、ターンは `waiting_approval` で終わります。カードは `router.db` に、トークンと `end_user` を付けて `card_ttl_seconds` のあいだ残ります。
3. 利用者の判断は `POST /v1/turns/{id}/decisions` で届きます。本文はターンの要求と同じで、`messages` に止まったターンまでを入れ、`decision` を足します。

   ```json
   {"model": "row", "tools": [ … ], "messages": [ … ], "decision": {"operation_id": "…", "outcome": "approved"}}
   ```

   `outcome` は `approved`・`rejected`・質問には `answered` (`answers`)・`skipped`。承認なら、保存してあるカードを実行し (呼び手のツールには `phase: execute` と `operation_ref`)、続きのターンが結果を踏まえて答えます。流れは新しいターンのものです。カードが無い・期限切れ・別のトークンか `end_user` のものは 404 `operation_not_found` です。実行に失敗したカードは戻り、もう一度答えられます。
4. 組み込みのツールのカード (`web_search`・`http_request`・外部 MCP・サブエージェントへの委任) も同じ道です。「常に許可」の鍵は `approval_key` です。`approval_mode: full` では、確認を待たずに実行します (質問は除く)。

#### 組み込みツールと方針

組み込みのツールは、ハーネスのもの (`web_search`・`http_request`・`run_code`・`todo_write`・`ask_user`・`task`・`tool_search`・`create_simulation`) と外部 MCP です。ファイルのツール (アプリのファイルを読み書くもの) は AI-Router にありません。呼び手が自分のツールとして渡します。

**`http_request` の読み取りの許可 (`[turns] http_allow_hosts`)**: 名前の完全一致か、明示した `*.name` (ラベルの境目。`*.example.com` は `a.example.com` を許し、`example.com` と `badexample.com` は許さない) だけです。公開サフィックスの一覧は持たないので、多くの人が共有する接尾辞 (`*.github.io` など) を書けば、その全部を許すことになります。**書かないでください**。読み取りのリダイレクトは、最初のサイト・その `www.` の兄弟・許可したホストにだけたどり、ほかへは、たどらずに理由を返します (モデルがその URL を直接指定すれば、後で読むカードの規則に入ります)。

AI-Router 自身のメディアのツールは、仮置きのファイル (`chat:<id>`。`input.files` で渡したファイルと、ツールが作ったファイル) を受けます。AI サービスの API (R5) と同じ道を通り、トークンの方針・クラス・同時実行数・容量・GPU の順番はそのままです。定義は `tool_search` で読み込まれます。

| ツール | 提供元 | トークンに要るサービス | 中身 |
| --- | --- | --- | --- |
| `media_transcript` | `builtin:media` | `whisper` | 音声・動画の文字起こし (時刻つき。同じ中身は覚えていて作り直さない) |
| `view_image` | `builtin:media` | `llm` | 画像をモデルに見せる。画像を読む子 (`ai_router_image`) が、読み直して JPEG の写し (長辺 1536 以下・向きを直す・透明は落とす) を作る。モデルに渡るのは写しで、受けたバイト列ではない |
| `video_frames` | `builtin:media` | (無し) | 動画の指定した時刻 (最大 6) のフレームを JPEG に切り出し、ファイルにして、モデルにも見せる (ffmpeg) |
| `ffmpeg_convert` | `builtin:media` | (無し) | 音声・動画・画像の形式の変換 (mp4・webm・mkv・gif・webp・jpg・png・mp3・m4a・opus・wav・flac)。ffmpeg は変換用の利用者・ネットワークなしで動く |
| `yt_dlp_info`・`yt_dlp_search`・`yt_dlp_download` | `builtin:web` | (無し。`[turns] yt_dlp = true` のときだけ) | 動画のページを調べる・動画サイトを検索する・動画か音声をダウンロードしてトークンのファイルにする。**調べる・検索するは、会話が何かを読んだ後は確認のカード、ダウンロードは常に確認のカード** (`http_request`・`web_search` と同じ規則。「常に許可」の鍵は `yt_dlp_info:<host>`・`yt_dlp_search:<検索元>`・`yt_dlp_download:<host>`)。yt-dlp は変換用の利用者・空の環境で、公開アドレスの 80/443 だけを通す中継を通して動く。URL は先に公開の http/https かを検査する。ファイル 1 つの大きさは `[files] max_file_mb` まで |
| `generate_image` | `builtin:generate` | `image-gen` | 画像の生成 (`POST /v1/images/generations`)。作った画像はトークンのファイル |
| `image_upscale` | `builtin:media` | `upscale` | 画像の高解像度化 (`POST /v1/jobs` の `upscale`) |
| `separate_audio` | `builtin:media` | `separation` | 音源の分離 (`separation`)。取り出す音源は `stems` |
| `cover_music` | `builtin:media` | `music` | 歌詞を替えたカバー (`cover`) |
| `generate_music` | `builtin:generate` | `music` | 曲の生成 (`music`) |

メディアのツール (ffmpeg の変換・文字起こし・画像・高解像度化・音源の分離・曲) は、確認のカードを出しません。AI-Router では、トークンの方針 (提供元・サービス)・同時実行数・ファイルの容量で縛ります。外のサイトへ、モデルの選んだ URL や検索語を送る yt-dlp の 3 つだけは別で、上の表のとおりカードを通ります。利用者の確認が要る呼び手は、そのツールを自分のツール (`approval: always`) で包みます。

ジョブのツールが作ったファイルは、トークンのファイルとして残り、モデルに `chat:<id>` で伝わり、`files` の出来事で呼び手に伝わります。ターンを止めると、待っていたジョブも取り消します。ファイルの容量 (`files_bytes`) が 0 のトークンには、ファイルを作るツールは出ません。

**制約**: `run_code` など、ターンの途中で一時のファイルとして作られるものは、ターンが終わるまで仮置きに入りません。同じターンの中の `ffmpeg_convert`・`video_frames`・`media_transcript` などには渡せません (次のターンから使えます)。ジョブやダウンロードが作ったファイルは、作られた時点で仮置きにあるので、続けて使えます。

- 使えるのは、トークンの方針の `tools` が提供元を on にしたものだけです (名前のない提供元は off)。`false` にしたツールは使えません。要求の `builtin` は、その内側でさらに狭めます。
- 外部 MCP のサーバーは、`mcp_servers` に挙げたものが使えます (`tools.providers` の `mcp:<server>` を `false` にすると止まる)。サーバーは設定ファイルの `[harness.mcp_servers]` に書きます ([チャットのハーネスの設定](#チャットのハーネスの設定))。
- `run_code` と `http_request` は、設定 `[turns]` で入れるまで出ません。`web_search` は `[harness]` に SearXNG の URL があるとき。
- トークンが使えない行 (方針の `models`・`external_providers`) は、ターンの中の `task` などでも使えません。

### 短いトークン

アプリのサーバーが、画面に渡すためのトークンを作ります。アプリ自身のトークン (`air_…`) が画面に出ずに済みます。作れるのは管理者が作ったトークンだけで、短いトークンは短いトークンを作れません (403 `session_token_not_allowed`)。

```bash
curl -s -X POST $ROUTER/v1/session-tokens -H "Authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"end_user": "alice", "ttl_seconds": 1800, "narrow": {"models": ["gemma4"], "tools": ["builtin:agent"], "files_bytes": 1048576}}'
# {"token": "airs_…", "end_user": "alice", "expires_at": 1793506425, "ttl_seconds": 1800}
```

- `end_user` (必須): 利用者を表すアプリの文字列 (前後の空白を除いて 1〜256 文字、制御文字は不可。`/` は使えます。ターン API・互換 API の `X-AI-End-User` と同じ決まり)。仮置きのファイル・ターンの確認待ちのカードは、この利用者のものになります。同じアプリのほかの利用者と、アプリ自身のトークンからは見えません。
- `ttl_seconds`: 1 から 86400 (既定 3600)。
- `narrow`: 作ったトークンが、元のトークンより狭いところ。書かなかった欄は元のトークンのまま。元のトークンより広いものを書くと 400 `narrowing_widens` です。
  | 欄 | 狭め方 |
  | --- | --- |
  | `models`・`services`・`mcp_servers` | 元のトークンが持つ名前のうちの一部 |
  | `external_providers` | `false` にだけできる |
  | `cors_origins` | 元のトークンが持つ出どころのうちの一部 (書かなければ全部。`[]` で無し) |
  | `skip_confirmation` | 書かなければ元のトークンのまま。`false` にだけ狭められる (`true` と書けるのは、元のトークンが `true` のときだけ)。画面に渡す短いトークンには `false` を書く (下の「2. 短いトークンで利用者ごとに分ける」)。チャットサーバーの短いトークンは、これと違い、書かなければ `false` |
  | `max_class` | 元と同じか、急がない方 |
  | `concurrency` | 欄ごとの小さい方 |
  | `tools` | 元が on にしている `builtin:<提供元>` のうちの一部 (それ以外は off) |
  | `files_bytes`・`files_ttl_seconds`・`rate_per_minute` | 元の値以下 |
- 短いトークンは、AI-Router の秘密の鍵 (`router.db` の `secrets`) で署名した、主張 (元のトークンの id・利用者・期限・狭め方) です。AI-Router は保存せず、使われるたびに、署名・期限・元のトークンが取り消されていないことを確かめ、**そのときの**元のトークンの方針を狭め直します。元のトークンを取り消せば、短いトークンも使えなくなります。
- 同時実行数と要求の回数は、元のトークンと分け合います。`GET /v1/capabilities` は、狭めた方針を返します。
- **1 人あたりの数**: 同じ利用者 (`end_user`) が、期限の来ていない短いトークンを、元のトークンの方針の `session_tokens_per_user` (既定 32) より多くは作れません (429 `too_many_session_tokens`。数えるのはメモリの中で、AI-Router を起こし直すと数え直します)。
- **鍵の入れ替え**: 短いトークンの署名の鍵には世代があります。`ai_router token rotate-session-key` か `POST /admin/session-key/rotate` で鍵を替えると、それより前に作った**短いトークンは全部**、次の要求から断られます (元のトークンは変わりません)。1 つだけ止めたいときは、元のトークンを取り消します (そのトークンの短いトークンが全部止まります)。

### 順番待ち (GPU)

LLM の呼び出しは、行の枠を取ったあと、**その行のモデルの使用**を `ai_router_core` の順番待ち (`arbiter`) から取り、呼び出しの間だけ持ちます (ストリームが終わるまで)。規則は方針 §3 のとおりです。

- 載っているモデルはすぐ使えます。別のグループのモデルとは待ち合いません。
- 使っている呼び出しがあるモデルは、ほかのために下ろしません。同じグループの別のモデルが要るときは、空くまで、クラスの順 (同じクラスは到着順) で待ちます。待つのは最長 600 秒で、過ぎると `503 model_busy` です。
- 公開 API の行 (OpenAI・Anthropic など) は GPU を使わないので、使用を取りません。
- 下ろすのは、順番待ちが持ち主として渡された操作 (`ai_router_core::gpu_group::EndpointEvictor`): Ollama はそのモデルだけ `keep_alive: 0`、AI サービスは `/api/ai/unload`。
- **VRAM の予算**: グループの量が分かり、載せるモデルの大きさも分かるときは、予算 (量 − 余白) に入るだけ同じグループに一緒に載せます。入らなければ、使っていないモデルを、最後に使ったのが古い順に、入るまで下ろします。分からないとき (量が分からない・大きさを一度も見ていない) は、今までどおり 1 つずつです。
  - 量: `[groups.<名前>]` の `vram_mb`、または `gpu_index` を `nvidia-smi --query-gpu=index,memory.total` で読む。どちらも無く、グループが AI-Router と同じ機械の (127.0.0.1 の) サービスのもので、GPU が 1 枚なら、その GPU。ほかのグループは、書かなければ分からないままです。
  - 大きさ: 10 秒ごとの巡回が、Ollama の `/api/ps` の `size_vram`、AI サービスの `/api/ai/status` の `vram_bytes` (モデルを載せているときだけ。ai-worker と whisper が返す。そのプロセスが使っている量) を読みます。見た大きさは、モデルを下ろしたあとも、次に載せるときの大きさとして覚えます。
  - **サービスが自分で言う**: ai-worker と whisper は、`PrivatePIDs` のユニットや LXD のコンテナの中でも、自分のモデルの大きさを `vram_bytes` で言います。ドライバがプロセスを呼ぶ番号は、中のプロセスには分からないので、モデルを載せる要求の前後で `nvidia-smi --query-compute-apps` の一覧を比べ、**そのあいだに増えた 1 つのプロセス**を自分 (separator はモデルを子で動かすので、その子) として覚え、その量を答えます (whisper は子を起こす前後、ai-worker は `/api/ai/load` かモデルを載せる要求の前後)。同じ瞬間に 2 つ増えたとき (別のサービスが同時に載せた) は番号を決めず、`null` のままです。**言えないサービス (`nvidia-smi` が無い・番号が決まらない) のモデルは、大きさ不明として 1 つずつ載ります** (止まりはしません)。AI-Router は、ユニットの cgroup を覗くなど、外から測ることはしません (LXD の中では番号が合わないため)。
  - **高解像度化の大きさ**: 高解像度化は表の行ではなく、プログラムを 1 枚ごとに起動するので、サーバーが大きさを言いません。`[upscale] vram_mb` (既定 1536、見積もり) を、表の「`upscaler`」の大きさとして渡します。表に、この機械の行が 1 つも無くても、高解像度化が使えるなら、この機械の GPU のグループ (`local`) の予算 (量 − 余白) を付けます。
  - 余白 (`margin_mb`、既定 512) は、どのグループの量からも引きます。
  - **予算より大きいモデル**は、締め出さず、1 つずつ載せます。
  - 埋め込みのモデルは**常駐**で、下ろしません。その大きさ (`embedding_mb`) は予算から引き、ほかのモデルが載るのを待たせません ([埋め込み](#post-v1embeddings))。

### 窓

裏の処理 (インデックス・定期実行) の呼び手は、やることの一覧を自分で持ち、AI-Router には「今この分だけ送ってよい」という許可 (窓) を求めます。データは窓をもらってから送ります。AI-Router に乗る裏の処理は、窓の数 × 同時件数に収まります。

```
POST /v1/windows
{"work": {"model": "gemma4"}, "pending": 12034, "oldest_age_seconds": 10800, "wait_seconds": 20}
→ 200 {"window_id": "win_…", "row": "local-gemma", "class": "batch", "max_in_flight": 3, "lease_seconds": 60}
→ 204 (wait_seconds のうちに順番が来なかった。すぐもう一度頼む)
```

- `work` は `{"model": 行の id か束の名前}` (LLM。束なら、前に使った行が空いていればそれ) か `{"row": 行の id}` (どのサービスの行でも)。方針の `models`・`services`・`external_providers` で見えるものだけです。`class` は書いても `batch` だけ。`wait_seconds` は最長 20 秒。
- `pending` (まだ送っていない件数) と `oldest_age_seconds` (一番古い 1 件の待った秒) が**需要**です。呼び手はやることの一覧の中身を送りません。
- `max_in_flight` は、トークンの `concurrency.batch` と行の `max_parallel` の小さい方です。

```
POST /v1/windows/{id}/renew        {"pending": 11000, "oldest_age_seconds": 10900}   (本文は省ける)
→ 200 {"state": "ok" | "yield", "reason": null | "urgent" | "drained" | "other_model", "max_in_flight": 3, "expires_in_seconds": 60}
→ 404 window_not_found   (窓が無い。期限切れ・返し済み。`yield` と同じに止める)
DELETE /v1/windows/{id}            → 204   (無い窓を返しても 204)
```

- 窓の下で送る要求には、ヘッダ `X-AI-Window: <window_id>` を付けます。窓が、その要求のモデルを載せたまま持つので、要求ごとにモデルの使用は取りません。窓の行と違うモデルは `400 window_model_mismatch`。窓が無い・ほかのトークンの窓は `429 window_required`。
- 更新は 20 秒ごとに。**`lease_seconds` (既定 60) 更新が無ければ窓は消え**、モデルの使用も戻ります。AI-Router が再起動しても同じです (窓は覚えていません。呼び手は 404 で知り、取り直します)。
- `yield` を受けたら、走っている要求を終えて、窓を返します (`DELETE`)。`yield` の後は新しい要求を `429 window_closing` で断り、30 秒たっても返されなければ AI-Router が窓を取り上げます。`reason`:
  - `urgent`: チャット・利用者が待つジョブが、同じグループの別のモデルを待っている (割り込み)。
  - `drained`: `pending` が 0 になった (最低の時間 `min_hold_seconds` のあと)。
  - `other_model`: 上限の時間 `max_hold_seconds` を過ぎ、別のモデルの需要が待っている。

**次に載せるモデルの選び方** (予算に入らず、同じグループに一緒に載せられないとき):

1. 載っているモデルの窓は、すぐ出ます。予算に入る (下ろさずに載る) モデルも、すぐ出ます。
2. 載せ替えが要るモデルは、ほかのモデルの窓が守られているあいだは待ちます。窓が守られるのは、最低の時間 (3 分) のあいだと、そのあとも呼び手に仕事が残っている (`pending` > 0) あいだで、上限の時間 (20 分) に達したら、ほかのモデルが待っているときに限り終わります。
3. 載せ替えを待つ需要の中では、**窓をもらったのが一番古いトークン**から (トークンが順に回る)。同じトークンの中では、件数と古さの得点 (`ln(1+件数) + ln(1+古さ(分))`) の大きい方。

需要は、呼び手が最後に言ってから 60 秒覚えます (窓を頼んだあと、204 でもう一度頼むまでの間も順番に数えるため)。

### 仮置きのファイル

ルーターに仕事を頼むとき、ファイルは先に預けて id で指せます。ルーターが持つのは「今、処理している分」だけなので、容量も期限も小さく、預けたものは期限で消えます。残したいファイルは、呼び手が自分で保存してください。

```
POST /v1/files            multipart/form-data の `file`  →  200 {"id": "file_…", "object": "file", "bytes": 52428800,
                                                               "created_at": 1730000000, "expires_at": 1730003600, "filename": "talk.wav",
                                                               "purpose": "input", "mime_type": "audio/wav", "kind": "audio", "sha256": "…"}
GET    /v1/files                 →  {"object": "list", "data": [ファイル, …], "has_more": false}   (新しい順、200 件まで。それより多ければ "has_more": true)
GET    /v1/files/{id}            →  ファイル
GET    /v1/files/{id}/content    →  中身 (attachment、`nosniff`。種類は、預けたファイルは中身から決めたもの、ツールが作った出力は**ツールの言う種類のまま**)
DELETE /v1/files/{id}            →  {"id": "file_…", "object": "file", "deleted": true}
```

- **読めるのは作ったトークンだけ**。ほかのトークンからは、`id` を知っていても、無い id と同じ `404 file_not_found` です (一覧にも出ない)。短いトークンでは、その `end_user` に絞ります。持ち主を決めるのは `files::owner_of` の 1 か所です。
- **種類は中身で決めます**。先頭のバイトを見て、音声 (WAV・FLAC・MP3・Ogg・AAC・AIFF・MP4/M4A・WebM)・動画 (MP4・QuickTime・WebM)・画像 (PNG・JPEG・GIF・WebP・BMP・TIFF) だけを受けます。ほかは `415`。ファイル名と `Content-Type` は信じません (名前は表示のために、パスと制御文字を除いて 128 字までに整えます)。`purpose` などほかの欄は読みません。
- **ツールが作った出力 (`run_code` の図など) の種類は、ツールの言うままです** (拡張子から決めます。SVG は `image/svg+xml`)。中身で確かめるのは、預けた (アップロードの) ファイルだけです。代わりに、ダウンロードの応答には、どのファイルにも `X-Content-Type-Options: nosniff`・`Content-Disposition: attachment`・`Content-Security-Policy: sandbox` を付けます (ページとして開かれても、起源の無い、何も動かさず何にも届かないページになります)。**自分のオリジンから再配信するアプリは、記録の `mime` をそのまま `Content-Type` にせず、自分で決めて**、同じ 3 つを付けてください。
- **容量と期限**はトークンの方針 (`files_bytes`・`files_ttl_seconds`) です。期限は預けた時刻から数え、同じ中身をもう一度預けると期限が延びます。容量を超えるとき (中身が分かってから、持っている分を数えて) は `507 files_full`。1 回に預けられる大きさ (`max_file_mb`) を超えるときは、受けている途中で `413 file_too_large` を返します。1 人の持ち主が持てるファイルの数は `[files] files_per_owner` (既定 10,000。預けたものとジョブの出力を合わせて、期限の切れたものは数えない) までで、超えると `507 files_full` です (小さなファイルなら容量の中でいくらでも積めて、持っている分を数えるのが重くなるため。チャットの置き場の `files_per_token` に当たります)。
- **受けている途中**: 要求の席 (`uploads_per_token`) は、本文を読む前に取ります (`files_bytes` が 0 なら、本文を読まずに `403 files_not_allowed`)。1 つのトークンの預ける途中のものは、合わせてそのトークンの `files_bytes` までです。それとは別に、1 つのトークンの要求が一時の領域に持つ分は、預ける途中のものと、AI サービスの API の要求が運ぶファイル (下の文字起こし・画像) を合わせて `spool_mb_per_token` (既定は `spool_mb` の 1/4、ただし `max_file_mb` 以上) までです (`files_bytes` が 0 のトークンも。1 つのトークンが一時の領域を全部取って、ほかのトークンを止めることはありません)。全体の `spool_mb` も別に見ます。どれかを超えると `429 uploads_busy`。`upload_idle_seconds` (既定 60 秒) の間なにも送らない要求は `408 upload_idle` で終え、席と一時の領域を返します。multipart の部分は、`file` 以外も受けるそばから読んで捨てます。部分の見出しは 1 MiB までしか持たず、それを超えても終わらない本文は `400 invalid_multipart` です (本文の上限まで、メモリに積みません)。ファイルを運ぶ AI サービスの API (下) も、同じ決まりで読みます。
- **同じ中身は持ち主の中で 1 つ**。同じ持ち主が同じ中身を預けると、同じ `id` が返り、容量は 1 回分です (ジョブの出力が同じ中身なら、別の `id` で同じ実体を持ちます)。**持ち主が違えば、同じ中身でも実体は別**で、仮置き全体の量にもそれぞれ数えます。ほかの持ち主が同じ中身を持っているかは、容量・全体の上限・かかる時間のどれからも分かりません。実体は `SHA-256("ai-router file\0" + 持ち主 + "\0" + 中身の SHA-256)` の名前で `<data_dir>/files/blobs/` に置き、その持ち主の行が 1 つも無くなれば消えます。
- **掃除**: 1 分ごとに、期限の切れたファイルと覚え書きを消します。仮置き全体 (`total_mb`) を超えるときは、新しいファイルを入れる前に、**入れる持ち主自身の**古いものから消します (ほかの持ち主のファイルは、期限が来るまで消しません。自分の分を消しても足りなければ `507 files_full` で、そのときは何も消しません)。1 つのトークンが全体を埋めて、ほかのトークンのファイルを追い出すことはありません。セットアップが作る型 `app` のトークンの `files_bytes` は、全体 (既定 20 GiB) の半分の 10 GiB です。全体の量は、実体の表 (`router.db` の `blobs`) と合計の 1 行 (`files_held`) に、行を変えるのと同じトランザクションで足し引きします (書くたびに全部の行を数え直しません)。実体のファイルを消すのは、そのトランザクションが確定した後です。再起動のとき、受け取りの途中で残った一時ファイル・行の無い実体・実体の無い行を消し、全体の量を行から数え直します。
- **`router.db` の形** (2026-11-08、[chat-product-split-v1a-2026-11-08.md](AI/prs/chat-product-split-v1a-2026-11-08.md)): `files` に `blob` の列が増え、`blobs`・`files_held` の表が増えたので、スキーマが替わっています。前の形の `router.db` は開くときに止まります。ファイル (と `-wal`・`-shm`) を消して作り直してください (移すコードはありません。トークン・表・束も作り直しになります)。前の `<data_dir>/files/blobs/` の実体は、次に起動したとき、行が無いので消えます。
- **中身から作ったものの覚え書き** (段 R5 の文字起こしなど) は、中身のハッシュで引き、同じファイルでは作り直しません。持ち主ごとに別で、期限はトークンのファイルの期限、全体は `memo_mb`。`files_bytes` が 0 のトークンは覚えません。
- ジョブ ([ジョブ](#ジョブ)) が作るファイルも同じ仮置きに置き、同じ容量に数えます。
- 中身はログに出しません。

### AI サービスの API

どれも、行の選び方・クラス・窓・同時実行数・順番待ちは、チャットや埋め込みと同じです。

- **行**: 要求の `model` (文字起こしと読み上げは欄、画像の読み取りは欄 `model`) は、行の `id`、なければ行の `model` の名前。書かなければ、トークンが使える、その系統の行のうち、死活が `up`、まだ見ていない、`down` の順で先の 1 つ。名前が表に無い・方針が挙げていない行は `404 model_not_found` (OpenAI の SDK で `model: "whisper-1"` と書くなら、行の `id` を `whisper-1` にする)。
- **クラス**: 独自の欄 `priority` (本文・multipart の欄)、なければ `X-AI-Priority`。`batch` は窓の下 (`X-AI-Window`) だけ。
- **順番**: 行の枠 (`max_parallel`、既定 1) をクラスの順・トークンが順に回る順で待ち、そのあと行のモデルの使用を取ります。AI サービスは 1 つずつしか受けないので、2 件目は、サービスに 409 で断られず、ここで待ちます (最長 600 秒、過ぎると `503 model_busy`)。
- **失敗**: AI サービスが失敗したら `502 upstream_error` (サービスの言葉は答えに出さず、ログに行の id とともに残す)。呼び手が切れると、サービスへの呼び出しも、画像の生成の job も止めます。
- 欄で受けて使わないもの (OpenAI の欄でサービスが取れないもの) は、`X-AI-Ignored` に名前を並べます。

#### POST /v1/audio/transcriptions

OpenAI の文字起こし。multipart で、録音は `file` か、預けたファイル `file_id` (両方は `input_twice`)。音声か動画なら何でも受けます (音声の取り出しと窓への区切りは whisper のサービスの中で、録音の長さによりません)。

| 欄 | 中身 |
| --- | --- |
| `model` | 行 (上) |
| `response_format` | `json` (既定・`{"text"}`)・`text`・`verbose_json` (`task`・`language`・`duration`・`text`・`segments[]` = `id`・`start`・`end`・`text`、秒)・`srt`・`vtt`。ほかは `unsupported_response_format` |
| `language`・`prompt`・`temperature`・`timestamp_granularities[]=word` | 読んで使いません (whisper のサービスに渡す口が無い)。`X-AI-Ignored` で知らせます |
| `priority` | クラス |

- 同じ録音 (中身のハッシュ) を、同じトークンが、同じ行で頼むと、サービスを呼ばずに前の結果で答えます。トークンごとに別で、`files_bytes` が 0 のトークンは覚えません (仮置きの[覚え書き](#仮置きのファイル))。
- 録音は、受けながら仮置きの一時ファイルに書き、サービスへ送ったら消します。1 回に受けるのは `[files] max_file_mb` まで。multipart の読み方 (見出しを 1 MiB までしか持たない・文字の欄は 64 KiB まで・`upload_idle_seconds` の間なにも来なければ `408 upload_idle`) と一時の領域の上限 (`uploads_per_token`・`spool_mb_per_token`・`spool_mb`) は、[仮置きのファイル](#仮置きのファイル)の「受けている途中」と同じです (`files_bytes` が 0 のトークンも)。

#### POST /v1/audio/speech

OpenAI の読み上げ。JSON `{"model", "input", "voice", "speed", "response_format", "priority"}`。`input` は 4,096 字まで (`input_too_long`)。エンジンが 1 回に取る 1,000 字を超える分は、文の終わりで切って順に読み、1 つの WAV に繋ぎます。`voice` はエンジンの声の `id` (無ければ先頭の声。ほかは `unknown_voice`)。`speed` は 0.5 から 2.0 (`invalid_speed`)。`response_format` は `wav` だけ (ほかの形は `unsupported_response_format`)。答えは `audio/wav` (PCM 16 bit・モノラル)。声の言語は、エンジンの声の一覧から付けます。

#### POST /v1/images/generations

OpenAI の画像の生成。JSON `{"model", "prompt", "n", "size", "response_format", "priority"}` と、エンジンの欄 `negative_prompt`・`seed`・`steps`。

- `prompt` は 4,000 字まで。`n` は 1 から 8 で、行の `max_images` (既定 4) まで。`size` は `"幅x高さ"` で、各辺は 64 から 4096 の 16 の倍数、行の `max_image_side` (既定 1024) まで。書かなければ 1024 (行の上限が小さければそれ)。行の上限を超えると `n_over_limit`・`size_over_limit`。
- 答えは `{"created", "data": [{"b64_json"}]}`。`response_format: "url"` なら `{"url", "file_id"}`: 画像をトークンの仮置きに出力として置き、`url` は `GET /v1/files/{id}/content` の道 (同じトークンが要る。`public_url` を設定していればその前置き付き)。`files_bytes` が 0 のトークンは `files_not_allowed`。
- 画像は PNG で、中身を見て確かめます。エンジンが言った大きさと違う・PNG でない・失敗したときは `502`。
- `quality`・`style`・`background`・`output_format`・`output_compression`・`moderation`・`user` は読んで使いません (`X-AI-Ignored`)。

#### POST /v1/ocr・/v1/faces・/v1/clip/image・/v1/clip/text

AI ワーカーの API (`/api/ai/ocr`・`faces`・`embed`・`encode-text`) を、トークンと順番待ちの下に置いたものです。応答はワーカーの JSON のまま (座標は、送った画像に対する 0〜1 の比率: 画像を縮めて送るなら、呼び手は縮めた画像に対するものとして読む)。

| 道 | 要求 | 答え |
| --- | --- | --- |
| `POST /v1/ocr` | multipart: `image` か `file_id`。`device` (`auto`・`cpu`・`cuda:<n>`、既定 `auto`)・`model`・`priority` | `{text, layout, coordinate_space, image_size, provider, device, warnings}` |
| `POST /v1/faces` | multipart: `images` (繰り返し)・`file_id` (繰り返し)。32 枚まで・合計 128 MiB まで。`frame_ms` (任意): 動画から切った 1 枚ごとの時刻 (ミリ秒、静止画は `null`) の JSON の配列を、枚数ぶん、`images` の次に `file_id` の順で。顔の `frame_ms` と `detector_face_id` の時刻になる (合わなければ `400 invalid_frame_ms`) | `{"results": [{"faces": [...]} \| {"error"}, …]}` (入れた順) |
| `POST /v1/clip/image` | 同じ (`frame_ms` も)。`include_perceptual_hash` (`true`・`false`) | `{"results": [{"embedding", …}, …]}` |
| `POST /v1/clip/text` | JSON `{"texts": [...]}` 256 件まで・各 1,000 字まで | `{"model", "vectors": [[…] \| null, …]}` |

- 画像は PNG・JPEG・GIF・WebP・BMP・TIFF で、中身を見て確かめます (ほかは `415`)。1 枚 64 MiB まで。multipart の読み方と一時の領域の上限は、文字起こしと同じです ([仮置きのファイル](#仮置きのファイル)の「受けている途中」)。
- OCR は、同じ画像・行・`device` を同じトークンが頼むと、前の結果で答えます。

### Web 検索 (POST /v1/search)

この機械の SearXNG (`[search] searxng_url`) で Web を検索します (段 W1。方針は [ai-router-web-search-2026-11-07.md](AI/plan/open/ai-router-web-search-2026-11-07.md) の §1)。独自の API です。SearXNG は表の行ではなく、GPU も使わないので、順番待ちを通りません。トークンの方針の `services` に `search` があるトークンだけが使えます。

```
POST /v1/search {"query": "rust async runtime", "count": 5, "language": "ja",
                 "categories": ["general"], "time_range": "year", "allowed_domains": ["docs.rs"]}
→ 200 {"results": [{"title": "…", "url": "https://docs.rs/…", "snippet": "…", "engine": "google, bing",
                    "published": "2026-10-01T00:00:00"}, …]}

POST /v1/search {"query": "rust programming language"}
→ 200 {"results": [{"title": "…", "url": "https://…", "snippet": "…", "engine": "…"}, …],
       "answers": [{"text": "…", "url": "https://…"}],
       "infoboxes": [{"title": "Rust (programming language)", "content": "…", "url": "https://en.wikipedia.org/wiki/Rust_(programming_language)"}],
       "suggestions": ["rust programming language book", …]}
```

| 欄 | 中身 | 断るとき |
| --- | --- | --- |
| `query` | 必須。検索の語。空白は 1 つにまとめて送る。512 字まで | 空・制御文字を含む `invalid_query`。512 字を超える `query_too_long` |
| `count` | 結果の数。1〜20、既定 10 | `invalid_count` |
| `language` | SearXNG の言語。`all`・`auto`・`ja`・`en-US` の形 (2〜3 字と、2 字の地域) | `invalid_language` |
| `categories` | SearXNG の分類の配列: `general`・`images`・`videos`・`news`・`map`・`music`・`it`・`science`・`files`・`social media`。書かなければ SearXNG の既定 | `invalid_categories` |
| `time_range` | `day`・`month`・`year`。書かなければ期間なし | `invalid_time_range` |
| `allowed_domains` | このドメインの結果だけを返す。`example.com` はそのサブドメインも含む。`example.com/blog` は、そのパスの下のページ (`/blogger` は含まない)。64 個まで。スキーム・ポート・`*` は書かない。空の配列は書かないのと同じ | `invalid_domains` |
| `blocked_domains` | このドメインの結果を返さない (読み方は同じ) | `invalid_domains`。`allowed_domains` と両方あれば `conflicting_domains` |
| `priority` | クラス (無ければ `X-AI-Priority`、トークンの既定) | `invalid_priority` |

- **応答**: `results` は見つかった順です。`title`・`url` (`http` か `https` の絶対 URL)・`snippet`・`engine` (見つけたエンジン。`, ` でつなぐ)。あれば `published` (SearXNG が言う公開日。ISO 8601)・`thumbnail_url`・`image_url` (分類 `images` の結果、ほかに動画やニュースの一部)。文の HTML のタグは除き、実体参照は読み戻し、制御文字は空白にします。題は 160 字、抜粋は 360 字まで。URL の無い結果、2,048 字を超える URL は返しません。見つからなければ `{"results": []}`。受けたクラスは `X-AI-Class` で返します。
- **結果のほかに SearXNG が言うこと** (段 W9): SearXNG が語そのものに答えたもの (`answers`。計算・定義・エンジンの即答。`text` と、あれば出どころの `url`)・百科事典の情報の箱 (`infoboxes`。Wikipedia・Wikidata など。`title`・`content`・あれば `url`)・ほかの検索の語の候補 (`suggestions`。文字列) を、結果と同じく整えて返します (タグ・制御文字を除く。`url` は結果と同じ決まりの URL だけ)。答えは 3 つ・240 字、情報の箱は 3 つ・題 120 字・本文 220 字、候補は 5 つ・160 字まで。SearXNG が何も言わなければ、その欄は書きません (応答は前と同じ `{"results": [...]}`)。読むのは 1 ページ目だけです (これを言うエンジンは 2 ページ目に答えない)。訂正 (`corrections`) と答えなかったエンジンは返しません。
  - **ドメイン**: `allowed_domains`・`blocked_domains` は、答えと情報の箱にも、その `url` で効きます。`allowed_domains` のときは、`url` の無いもの (SearXNG が自分で計算した答えなど) も返しません (そのドメインのものと言えないため)。候補は語なので絞りません。
  - **見つかったもの**: 結果が 0 件でも、答えか情報の箱があれば、エンジンの一部が答えていなくても `unavailable` にせず返します。候補だけのときは、見つかったものに数えません。
- **足りない分**: SearXNG の 1 ページで `count` に足りないとき (ドメインで絞ったあとも含む) は、次のページを読んで埋めます。読むのは 3 ページまでで、同じ URL は 1 回だけ返します。2 ページ目以降が失敗したら、それまでに見つかった分を返します。
- **結果の URL には取りに行きません。** AI-Router がつなぐのは SearXNG だけで、ページもサムネイルも取りに行きません。サムネイルを見せる呼び手は、自分で取ります。
- **語と結果はログに残しません。** 失敗は種類 (届かない・時間切れ・状態の番号・読めない) だけをログに書きます。SearXNG の答えの本文も書きません。死活の記録・応答・エラーにも、SearXNG の URL を出しません。インストーラが入れる SearXNG も、コンテナのログを残しません (運用者の SearXNG のログは、その運用者の設定しだいです)。
- **語は外へ出ます。** AI-Router はログに残しませんが、語はこの機械の SearXNG を通って外の検索エンジンに送られます。サーバー側の `web_search` では、語を作るのはモデルで、会話の中の秘密が、会話に入れられた指示によって語に入ることもありえます。トークンに `search` を許すかは、この点も含めて決めてください ([サーバー側の `web_search`](#サーバー側の-web_search))。
- **上限**: トークンの 1 分あたりの回数 (`rate_per_minute`、`429 rate_limited`) と、クラスごとの同時実行数 (`concurrency`、`429 too_many_running`) に数えます。順番待ちが無いので、`batch` も窓なしで受けます。窓 (`X-AI-Window`) は表の行のためのもので、書くと `400 window_not_supported`。
- **失敗**: この機械に SearXNG が無い (`[search] searxng_url` が無い) ときは `503 not_configured` (`Retry-After` なし)。SearXNG に届かない・時間切れ (`timeout_seconds`)・誤りの状態を返した・答えが JSON でない・何も見つからず、エンジンの一部が答えていない (`unresponsive_engines`) ときは `503 unavailable` (`Retry-After: 5`)。死活の巡回が SearXNG を `down` と見ていれば、問い合わせずに `unavailable` です。SearXNG が `403` を返すのは、たいてい設定 `settings.yml` の `search.formats` に `json` が無いときで、ログにそう書きます。
- **使えるか**: `GET /v1/capabilities` の `services` の `search` が、`[search] searxng_url` があれば `rows: 1` で、巡回の結果 (`up`・`down`・`unknown`)、無ければ `unavailable` です。

Anthropic 互換 API のサーバー側の `web_search` (段 W2) は、同じ検索を使います ([サーバー側の `web_search`](#サーバー側の-web_search))。チャットの要求の中の検索なので、`priority`・`X-AI-Priority`・窓は読まず、同時実行の数にも別に数えません (1 分の回数には数えます)。

**SearXNG はインストーラが入れます** (段 W3。[docs/setup.md の「Web 検索 (SearXNG)」](setup.md#web-検索-searxng))。既定では、コンテナの中に Docker の compose で SearXNG を起こし (127.0.0.1 の `SEARXNG_PORT`、既定 8790)、`[search] searxng_url` をそこに向けます。設定 `INSTALL_SEARXNG = false` で入れず (Web 検索なし)、`AI_ROUTER_SEARXNG_URL` に運用者の SearXNG を書けば、それを使います (Docker も SearXNG も入れない)。型 `app` のトークンの方針には `search` が入ります (`index` には入りません)。入れた SearXNG は、コンテナのログを残しません (エンジンが失敗したときの行に、検索の語が入るため)。ターン API のハーネスの `web_search` は、これとは別に `[harness] searxng_url` を読みます。セットアップは同じ URL をそこにも書くので、このツールも既定で出ます。使えるのはトークンの `tools` の `builtin:web` で許されたトークンで (`services` の `search` ではない)、画像の結果のサムネイルを取りに行きます (公開アドレスだけ。`/v1/search` は取りに行かない)。ターン API とともに段 A1 で消えます。

### ジョブ

エンジンの長い仕事 (数分かかる分離・曲の生成) は、ジョブで頼みます。頼む・様子を聞く・取り消すの 3 つで、出力は仮置きのファイルです ([仮置きのファイル](#仮置きのファイル))。

```
POST /v1/jobs {"kind": "separation", "input": {"file_id": "file_…"}, "model": "<行の id>",
               "params": {"separation_model": "two-stems", "stems": ["vocals"]}, "priority": "user_job"}
→ 202 {"id": "job_…", "object": "job", "kind": "separation", "state": "queued", "progress": null, "stage": "queued",
       "error": null, "outputs": [], "warnings": [], "created_at": 1730000000, "expires_at": 1730003600}
GET    /v1/jobs/{id}   → 同じ形。`state` は queued・running・done・failed。`progress` は 0〜1 か null。
                         done なら `outputs`: [{"file_id", "name": "vocals.wav", "mime_type": "audio/wav", "bytes"}]
GET    /v1/jobs        → {"object": "list", "data": [ジョブ, …], "has_more": false}   (新しい順、100 件まで)
DELETE /v1/jobs/{id}   → {"id": "job_…", "object": "job", "deleted": true}
```

| `kind` | 入力 | `params` | 出力 |
| --- | --- | --- | --- |
| `separation` | `input.file_id`: 音声か動画。先頭の 20 分を、ffmpeg で 16 bit・ステレオ・44.1 kHz の WAV にしてエンジンへ渡す (超えるなら `warnings` に `truncated`) | `separation_model` (行の管理者が許し、エンジンが持つモデル。書かなければ先頭)・`stems` (そのモデルの stem から) | stem ごとに 1 ファイル `<stem>.wav` (か `.flac`) |
| `music` | なし | `tags` (必須・2,000 字まで)・`lyrics` (16,000 字まで。歌の無い曲を作れないエンジンには必須)・`duration` (秒。長さを歌詞で決めるエンジンには書かない・秒で決めるエンジンには必須。5 から行の上限 `max_duration` まで)・`seed`・`plan` (`full`・`melody`・`off`)・`score` (64,000 字まで)・`only_score`・`candidates` (YuE2-Turbo だけ 2 まで) | 曲ごとに `music-<n>.<ext>` と、楽譜があれば `score-<n>.abc` (`text/vnd.abc`) |
| `cover` | `input.file_id`: 音声か動画。先頭の 10 分を 24 kHz・モノラルの FLAC にして YuE2-Turbo へ渡す (40 MiB まで) | `tags`・`lyrics` (どちらも必須)・`seed` | `music-1.flac` と楽譜 |
| `upscale` | `input.file_id`: 画像 (PNG・JPEG・GIF・WebP・BMP・TIFF)。[高解像度化](#高解像度化-upscale) | `upscale_model` (書かなければ先頭の 2 倍のモデル) | `<元の名前>-x<倍率>.png` の 1 ファイル。アルファがあれば付けて返す |

- **欄**: `model` は行の id か `model` の名前 (カバーは YuE2-Turbo の行だけ)。書かなければ、AI-Router が系統の行を選びます ([行の選び方](#get-v1engines))。`engine` は曲 (`music`) の系統 (`music-gen`・`yue2-turbo`。カバーは `yue2-turbo` だけ。ほかは `400 invalid_engine`) で、行を名指ししない呼び手が、どちらのエンジンで作るかを言います。`priority` は書かなければ `user_job` (トークンの `max_class` まで下げる。`batch` は窓の下だけ、`X-AI-Window`)。知らない欄は `invalid_params` (`params`)・`invalid_json` (外側)。
- **頼むときに確かめること**: 入力の種類と持ち主 (ほかのトークンのファイルは `file_not_found`)・欄の範囲・エンジンが言う能力 (モデルの一覧・`GET /api/ai/music`)。合わなければ、順番を待たずに `400` を返します。
- **順番**: ジョブはトークンとクラスごとの同時実行数に数え (待っている間も。超えると `429 too_many_running`)、そのあと行の枠をクラスの順で待ちます。エンジンは 1 つずつしか受けないので、同じエンジンへの 2 件目は、エンジンに 409 で断られずに、ここで `queued` のまま待ち、1 件目が終わると進みます。待つのは最長 30 分で、過ぎると `failed` (`model_busy`)。
- **取り消し**: `DELETE` は、走っているジョブを止め (エンジンのジョブも消すので、エンジンは GPU を使い続けない)、記録と、作ったファイルを消します。順番を待っているジョブも消せて、エンジンには届きません。完了したジョブの `DELETE` は、記録と出力のファイルを消します。
- **失敗**: `failed` のとき、`error.code` は `engine_failed` (エンジンの失敗・形や大きさがエンジンの言ったものと違う。エンジンの言葉は答えに出さずログに残す。高解像度化ではプログラムの失敗・出力が PNG でない・大きさが違う)・`conversion_failed` (ffmpeg が入力を読めなかった。高解像度化では、画像を読む子が動かなかった)・`unreadable_image`・`image_too_large` (高解像度化。ふつうは頼むときに 400 で断る)・`audio_too_long` (カバーの FLAC が 40 MiB を超える)・`model_busy`・`files_full`・`file_too_large` (出力がトークンの容量・1 ファイルの上限に収まらない)・`restarted` (ルーターが止まったとき走っていた)・`internal`。出力は 1 つも残りません。
- **期限**: ジョブの記録も、トークンの `files_ttl_seconds` で消えます。ルーターを再起動すると、走っていたジョブは `failed` (`restarted`) になります。覚えているのはファイルだけです (方針 §4)。
- **ほかのトークンには見えません**: 一覧にも出ず、`GET`・`DELETE` は `job_not_found`。ジョブの id は 96 ビットの乱数です。
- **出力のファイル**は、アップロードと同じ容量に数え、同じ期限で消えます。`GET /v1/files/{file_id}/content` で取り、残したいものは呼び手が保存します。

#### 高解像度化 (upscale)

エンドポイントの表の行ではなく、AI-Router が動かすこの機械のプログラム (realesrgan-ncnn-vulkan) です。`model` は書かないか `upscale` だけ (ほかは `404 model_not_found`)。

- **モデル**: `params.upscale_model` は、`GET /v1/engines` の `upscale.models` の `id` です。2 倍は `caidas/swin2SR-lightweight-x2-64` (先頭・既定)・`caidas/swin2SR-classical-sr-x2-64`、4 倍は `caidas/swin2SR-classical-sr-x4-64`・`caidas/swin2SR-compressed-sr-x4-48`・`caidas/swin2SR-realworld-sr-x4-64-bsrgan-psnr`・`xinntao/RealESRGAN_x4plus_anime_6B`。知らない id は `400 unknown_upscale_model`。
- **画像は子が読む**: AI-Router の本体は、他人の画像を読みません。変換用の子 `ai_router_image` (変換用の利用者・空の環境・ネットワークなし・専用の作業場所で動く) が、頼むときに画像の大きさを見て、動かすときに向きを直した 8 ビット RGB の PNG とアルファに分け、モデルのあとでアルファを戻します。モデルが作った PNG は、ヘッダ (署名と大きさ) を見て、元の 1〜4 倍に収まらなければ `engine_failed` にします。
- **頼むときに確かめること**: 画像として読めるか (`400 unreadable_image`)・画素数が `max_megapixels` (既定 24 百万画素) 以下か (`400 image_too_large`)・プログラムと子が入っているか (入っていなければ `503 model_down`。`GET /v1/capabilities` の `services` の `upscale` は `unavailable`)。
- **クラス**: `interactive` か `user_job` (既定)。`batch` と窓 (`X-AI-Window`) は受けません (窓は表の行のためのもの): `400 batch_not_supported`・`400 window_not_supported`。
- **順番**: GPU の順番待ちには、この機械のグループ (ループバックの AI サービスの行のグループ、無ければ `local`) の、サービス `upscaler`・モデル名なしの 1 つのモデルとして載ります 。モデルの枠は 1 つで、2 件目は `queued` のまま待ちます。同じグループのほかのモデル (分離・読み上げなど) は、高解像度化が使っている間は載らず、終われば進みます。
- **やり直し**: メモリ不足らしい失敗 (`out of memory`・`vk`・`tile` を含む言葉) のときは、`tile_sizes` の次の小さいタイルでやり直します。ほかの失敗はそこで終わります。CPU への切り替えはありません。
- **進み具合**: `stage` は `reading`・`upscaling`・`retrying with smaller tiles`・`finishing` (アルファを戻す)・`saving`。`progress` は、モデルが出す百分率を 0.15〜0.93 に写したものです。

### 管理の API

方針の `admin` が `true` のトークンだけが呼べます。ほかのトークンは `403 admin_required`、トークンなしは `401` です。管理のトークンは `token create` で、方針に `"admin": true` を書いて作ります。アプリには付けません。

| 道 | 中身 |
| --- | --- |
| `GET /admin/tokens` | 取り消したものも含む全部のトークン: `{tokens: [{id, name, created_at, revoked_at, policy}]}`。秘密もハッシュも出さない |
| `POST /admin/tokens` | `{name, policy}` で作る。`201` で `{token, secret}`。**`secret` が出るのはこの答えだけ**で、ルーターはハッシュしか持たない |
| `POST /admin/session-key/rotate` | 短いトークンの署名の鍵を新しくする (`{"generation"}` を返す)。前の短いトークンは全部断られる |
| `PUT /admin/tokens/{id}/policy` | `{policy}` で、取り消していないトークンの方針を取り替える。トークンと秘密はそのまま。次の要求から新しい方針 |
| `DELETE /admin/tokens/{id}` | 取り消す。次の要求から断る |
| `GET /admin/endpoints` | `{rows, status, checked_at}`。`rows` は表そのままで、**鍵は出さない** (鍵のある行は `api_key: ""`)。`status` は行ごとの `id`・`service`・`reach`・`liveness`・`latency_ms`・`error`・`busy`・`loaded` |
| `PUT /admin/endpoints` | `{rows}` で表を丸ごと取り替える (`endpoints import` と同じ検査)。答えは `GET` と同じ形に `imported` と `bundles_losing_rows` (表から消えた行を、まだ名指ししている束) を足したもの |
| `GET /admin/bundles`・`PUT /admin/bundles` | `{bundles: [{id, label, members}]}` を読む・取り替える (`bundles set` と同じ検査) |
| `GET /admin/arbiter` | 下 |

- **方針は CLI の `--policy` のファイルと同じ読み方**です。`policy` は [方針 (policy)](#方針-policy) の JSON で、`max_class` だけを書けば `default_class` も同じになります。知らない欄・使えない値は `400 invalid_policy` で、理由は `error.detail` に英語で出ます (`error.code` は画面が言葉にするほう)。
- **鍵の扱い**: `PUT /admin/endpoints` で、行の `api_key` が `""` なら、同じ id・同じ URL の今の行の鍵を残します。欄が無ければ鍵を消します。文字があれば、それが新しい鍵です。URL を変えた行は、`""` でも鍵を引き継ぎません (鍵はもらった URL にだけ送るため)。表示のまま送れば、鍵は変わりません。
- **自分のトークン**: 呼んでいるトークン自身は、この API では取り消せず、`admin` も外せません (`409 own_token`)。閉め出されたときの道は、CLI だけです。
- **状態の `error`**: 鍵のある行では、サーバーの答えのうち `": "` より前だけを返します (`HTTP 401 Unauthorized`)。OpenAI は、鍵を伏せ字にして答えに書くことがあるためです。
- 検査に落ちたときは何も変えません。

`GET /admin/arbiter` は、`gpu` (グループごとの保持者・載っているモデルとその使用の数・大きさ・予算・待っている数。`apps/ai-types` の `arbiter.generated.ts` の `GpuGroupSnapshot` と同じ形)・`windows` (窓ごとに、トークン・行・年齢・`pending`・実行中の件数・`yield` の理由)・`demands` (待っている需要と得点) を返します。

## 管理画面

`apps/ai-router-admin/` の Vite のアプリ (React) です。トークンの作成・方針の編集・取り消し、エンドポイントの表、束、順番待ちの様子を、[管理の API](#管理の-api) で扱います。日本語と英語があります。

```bash
pnpm install --frozen-lockfile                 # LXD の dev コンテナの中で、リポジトリ直下から (pnpm の workspace 全体。frontend-web と同じ決まり)
cd apps/ai-router-admin
node_modules/.bin/vite build --configLoader runner    # dist/ ができる
```

設定ファイルの `admin_ui_dir` に `dist/` を指すと、AI-Router が **`/ui/`** で配ります (`/` は `/ui/` へ移す)。`admin_ui_dir` が無ければ、画面は出ません。AI-Router を外に開いていても、`/ui/` と `/admin/` は、セットアップでは既定で外に出しません (`AI_ROUTER_ADMIN_PUBLIC = false`。コンテナの中の 127.0.0.1 からだけ。外から使うなら `true`。[セットアップ](setup.md))。 `admin_ui_dir` がリンクなら、要求ごとにその先を見るので、新しいビルドへリンクを付け替えれば、再起動なしで次の要求から新しい画面になります (セットアップはそうして置きます)。

- ファイルにトークンは要りません。画面が管理トークンを聞き、**そのタブの `sessionStorage` にだけ**置きます (タブを閉じるとサインアウト)。`/admin/...` の呼び出しがトークンの検査を通ります。`401` が返ると、画面はサインアウトします。
- 配るときの方針は `script-src 'self'` です (`default-src 'none'`・`connect-src 'self'`・`frame-ancestors 'none'`。値は `router/src/admin_ui.rs`)。ビルドはインラインのスクリプトを書きません。
- 画面の共通の部品 (ドロップダウン・ダイアログの層・ショートカット・テーマ・スタイルシート・共通の訳) は、別のリポジトリ [sskrc/ui-kit](https://github.com/sskrc/ui-kit) の Release の tarball (`@sskrc/ui-kit`。`vendor/ui-kit/` に置く。[setup.md](setup.md#共通の部品-ui-kit)) から読みます。エンドポイントの表の行の編集の部品 (`apps/ai-router-admin/src/screens/endpoints/editor/`) とその訳 (`src/locales/*.json` の `rowEditor`) は管理画面のものです。管理画面は、ほかのリポジトリの画面のコードを読みません。型は Rust の試験が書く `apps/ai-types` から読みます。
- 作り方・確かめ方: `apps/ai-router-admin/e2e/README.md` (本物の AI-Router を起動して、ブラウザで一通り動かす)。

### GET /v1/capabilities

そのトークンの方針で絞った答えです。呼び手のアプリは、これを見て自分の動作を変えます。URL・グループ・API キーは出しません。

| 欄 | 中身 |
| --- | --- |
| `router` | `version`・`public_url` (設定したとき)・`checked_at` (最後の巡回が終わった時刻、ミリ秒) |
| `token` | `id`・`name`・`default_class`・`max_class`・`classes` (指定できるクラス、急な順)・`concurrency`・`rate_per_minute`・`external_providers`・`files_bytes`・`files_ttl_seconds` |
| `services` | 方針の `services` の系統ごとに (呼び手が知らない系統は読み飛ばす: [呼び手が守ること](#呼び手が守ること-知らない種類は読み飛ばす)) `state` (`up`・`down`・`unknown`・`unavailable`)・`rows`・`up`。`unavailable` は、使える行が無い。`upscale` だけは行ではなく、プログラムと画像を読む子が入っているとき `up` (`rows` と `up` は 1)、入っていなければ `unavailable`。`search` も行ではなく、`[search] searxng_url` があれば `rows` は 1 で、`state` は死活の巡回が SearXNG に見たもの。無ければ `unavailable` |
| `rows` | 使える行: `id`・`service`・`kind`・`state` (`up`・`down`・`unknown`)・`external` (公開 API か)・`latency_ms`。LLM の行は `model`・`label`・`context_length`・`images`・`thinking`・`thinking_levels`・`tools`・`web_search`・`max_parallel` (能力は `GET /v1/models` と同じ値。巡回が聞いたサーバーの答えと表を合わせたもの、無い欄は分からない。`web_search` は互換 API がサーバー側の `web_search` を動かすか)。埋め込みの行は `model` |
| `bundles` | 使える束: `name`・`label`・`state`・`rows`・`up` (使える行の数と、答えている数)・`external` (使える行のどれかが公開 API か)・`context_length`・`images`・`thinking`・`thinking_levels`・`tools` (中の使える行の最小)・`web_search` (行と同じ決まり) |
| `tools` | `providers` (`builtin:` の 7 つの on/off)・`off` (切ったツール名)・`names` (このトークンのターンが今出す組み込みのツール名。ハーネスのもの (`run_code`・`http_request`・`web_search`・`task`・`todo_write` など) と AI-Router 自身のもの (メディア・生成・yt-dlp) を、`[turns]`・`[harness]` の on/off・トークンの方針・使えるサービス・行の数で絞ったもの。呼び手のツールは含まない) |
| `mcp_servers` | 方針のとおり |

行が見えるのは、系統が `services` にあり、id (または `*`) が `models` にあり、公開 API の行なら `external_providers` が `true` のときです。束は名前が `models` にあり、中に使える行が 1 つ以上あるときに見えます (束の中の行は、公開 API かどうかだけを調べ、行の id では数えません)。

### GET /v1/engines

エンジンが何をできるかの答えです (段 R8)。呼び手は「系統」を頼み、表の行は指しません。そのために、利用者に出す選択肢 (分離のモデル・読み上げの声) と、頼みを切る上限 (曲の長さ・絵の大きさ) を、ここから読みます。トークンの方針で絞り、URL・グループ・API キーは出しません。

AI-Router は、死活の巡回 (15 秒ごと) で、**答えた行の実エンジンに尋ねて**持っています (`engine_info`)。要求のたびにエンジンへは尋ねません。答えない行 (落ちている行・尋ねても答えない行) は載せません。まだ尋ねていない (起動の直後) ときと、どの行も答えないときは、トークンの系統の項目はあって、中は空です (`checked_at` は最初の巡回まで無い)。呼び手は何も出さず、ジョブは AI-Router が断ります。

| 欄 | 中身 |
| --- | --- |
| `checked_at` | エンジンに最後に尋ねた時刻 (ミリ秒) |
| `separation` | `models`: 使える行のエンジンが持ち、行の `allowed_models` が許すモデル (許す一覧が無い行は、エンジンの先頭だけ)。`id`・`label`・`stems`。全部の行の和で、同じ id は 1 つ。stem が 16 を超えるモデルは載せない |
| `tts` | `voices` (`id`・`name`・`lang`。全部の行の和) と、答えた最初のエンジンが自分を言う `about` (`engine`・`version`・`model`・`license`・`credits`) |
| `music` | `engines`: 系統 (`family`: `music-gen`・`yue2-turbo`) ごとに 1 つ。`capabilities` (エンジンが言う: `length`・`max_seconds`・`score`・`plans`・`instrumental`) と `limit_seconds` (行の上限で切った一番長い曲。系統の行の最大) |
| `image-gen` | `max_side` (長い辺。16 の倍数)・`max_count` (1 回の枚数)。答えた行の、それぞれの最大 |
| `clip` | `model` (画像の埋め込み (CLIP) が作るベクトルのモデル名。clip のサービスの状態の `image_embedding.model`)。答えた最初の行のもの。写真のベクトルを持つアプリが、これと記録を突き合わせる (変わると写真を索引し直し、まだ聞けていない間は写真のベクトルを古いとは見ない・検索は字句だけで答える、といった作りにできる) |
| `upscale` | `models` (`id`・`scale`・`label`・`description`)・`max_megapixels`。この機械にプログラムが無いと、`models` は空 |

方針が系統を挙げていなければ、その系統の項目はありません (行の id を `models` で絞ると、見える行も絞られます)。

**行の選び方**: ジョブや呼び出しが行を名指ししないとき、AI-Router は「頼みに応えられる行」を選びます。分離は、頼んだ `separation_model` を持つ行。読み上げは、`voice` を持つ行。画像は、`size` と `n` が行の上限に収まる行。曲は、`duration` が行の上限に収まる行。尋ねた結果が無い行 (まだ尋ねていない) は外しません。落ちていて答えない行は、それしか無くても選びません。どの行も応えられなければ、いつもの選び方になり、その行のエンジンが断ります (`unknown_separation_model`・`unknown_voice`・`size_over_limit` ほか)。行の id か `model` を書けば、その行です。

## アプリからつなぐ (ai-router-client)

アプリ (AI-Router の API を呼ぶサーバー) は、AI-Router の URL とトークンだけを持ち、AI-Router の答えで動作を変えます (段 C1)。ここには、ファイルやデータを持つアプリのサーバーが AI サービスを呼ぶ側の使い方を、Rust のクライアント `ai-router-client` を中心に書きます。チャットを置く手順は [組み込み](#組み込み-ほかのアプリに置く)、トークンの作り方と、つなぐアプリの例は [connect-apps.md](connect-apps.md) です。

### クライアント

クレート `ai-router-client` (`apps/backend-rs/router/client/`) は、AI-Router の API の型つきのクライアントです。`ai-router-core` だけに頼り、HTTP のクライアントは自分で作らずに、呼び手の `Clients` の `ai` を使います (リダイレクトを辿らないので、トークンは 3xx の先へ行きません)。`ai-router` が答えの型を共有するため (`GET /v1/capabilities` の `Capabilities`・`Reach`・`Concurrency`・`ServiceKind`)、`ai-router` もこのクレートに頼ります (向きは `ai-router` → `ai-router-client` → `ai-router-core`)。

```rust
let router = RouterClient::of(&clients, "http://127.0.0.1:8700", "air_…");   // どちらかが空なら None (AI-Router を使わない)
let answer = router.capabilities().await?;                                     // answer.offers(ServiceKind::Ocr) ほか
```

| 呼び出し | 道 |
| --- | --- |
| `capabilities()` | `GET /v1/capabilities` |
| `engines()` | `GET /v1/engines` (`Engines`: `separation`・`tts`・`music`・`image-gen`・`upscale`・`clip`) |
| `embed(model, inputs, &CallOptions)` | `POST /v1/embeddings` (base64 で受け、`Embedded {model, vectors, prompt_tokens}`) |
| `open_window`・`renew_window`・`close_window` | 窓 (`Demand {pending, oldest_age_seconds}`。更新で窓が無いのは `None`) |
| `upload_file`・`file`・`files`・`file_content`・`delete_file` | ファイルの仮置き |
| `create_job`・`job`・`jobs`・`delete_job` | ジョブ (`JobKind`・`JobState`) |
| `transcribe`・`speech`・`generate_images` | 文字起こし・読み上げ・画像の生成 |
| `ocr`・`faces`・`clip_images`・`clip_text` | `/v1/ocr`・`/v1/faces`・`/v1/clip/image`・`/v1/clip/text` |
| `start_turn`・`follow_turn`・`answer_host_call`・`decide`・`stop_turn` | ターン (流れは `TurnStream`。出来事は `TurnEvent {seq, kind, data}`) |
| `create_session_token` | `POST /v1/session-tokens` |

- 呼び出しごとの指定は `CallOptions`: `class` (`X-AI-Priority`) と `window` (`X-AI-Window`)。裏の処理は `CallOptions::in_window(id)`。
- 失敗は `Error`: `Unreachable` (届かない)・`Status {status, code, retry_after_seconds}` (AI-Router が断った。`code` は上の表のコード)・`Unreadable` (答えが読めない)。`is_temporary()` は待てば通るもの (届かない・429・502・503)、`is_invalid_token()` はトークンを AI-Router が知らないとき。接続の失敗の文に、AI-Router の URL は入りません。
- ターンの本文と出来事は、ハーネスの JSON のまま渡します (`impl Serialize` と `serde_json::Value`)。型に読むのは、ハーネスを使う側です。
- 拡張の見出しの綴りと組み立て (`Extensions`・`answered_row`・`Wait::of`) は、`ai_router_client::extensions` にあります ([拡張の見出し](#拡張の見出し))。
- クライアントが答えを読めることは、本物の `ai_router` に対する試験 (`router/src/client_tests.rs`) が確かめます。

### 呼び手の設定

呼び手のアプリが AI-Router のために持つ設定は、2 つです。

| 設定 | 中身 |
| --- | --- |
| AI-Router の URL | 空なら AI の機能は出しません (`RouterClient::of` が `None`) |
| AI-Router のトークン (秘密) | AI-Router に出すトークン。画面とログには出さず、設定の画面は空欄で保存すると設定済みのものを残すようにします |

AI-Router のセットアップは、`AI_ROUTER_APP_TOKENS` に書いた名前と型のトークンを作り、`./ai-router-setup.sh tokens <名前>` で取り出せます ([connect-apps.md](connect-apps.md))。

### 使える機能は AI-Router の答え

呼び手は、`GET /v1/capabilities` を一定の間隔で (15 秒ごとなど、要求の中ではなく裏の巡回で) 読んで答えを持ち、AI の機能は 2 つの問いでこの答えから決めます。

1. **出すか** (トークンが系統の行を使ってよいか): 答えの `services` に系統があるか (`offers`)。使えない系統の機能は、呼び手の設定が有効でも出しません (`ocr`・`whisper`・`faces`・`clip` はその系統、キャプションは `llm`)。AI-Router に届かない間は、前の答えのとおりに「出す」ままにして、インデックスの仕事はキューで待たせます。答えに新しく加わった系統があれば、その系統の分を飛ばしたファイルを拾い直します。
2. **今使えるか**: ツールの出し分け・読み上げ・文字起こしのマイク・音源の分離・画像と音楽の生成・チャットのモデルの一覧は、AI-Router が最後の巡回で届き、系統が `up` か `unknown` で、使う行が落ちていない (`rows` の `state`) ときだけ出します。AI-Router に届かない間は、どれも出しません。

どちらも、URL かトークンが無ければ「何も出さない」です。届かない・遅いときも、巡回はほかの対象を待たせず (AI-Router への問い合わせは 2 秒で切るとよい)、ファイルの機能は止めません。トークンを AI-Router が知らない (401) ときは、前の答えを残さず、何も出しません。

### 呼び手が守ること: 知らない種類は読み飛ばす

AI-Router は系統 (`ServiceKind`) を足すことがあります (`search` は 0.3.0 から)。`GET /v1/capabilities` は、トークンの方針に系統があれば、その呼び手が知っているかどうかに関わらず `services` と `rows` に書きます (呼び手の版は分かりません)。**呼び手は、自分が知らない `kind` の項目を読み飛ばし、答えの残りを使ってください。** 知らない系統は、その呼び手に出す機能が無いので、無いのと同じです。答え全体を読めないことにして、AI-Router を落ちていると扱うのは誤りです。

- **`ai-router-client` を使う呼び手**は、何もしなくてよい (0.3.0 の次の Release から)。`Capabilities` の `services` と `rows` は、知らない名前の `kind` の項目を落として読みます (`ai_contract::ai_services::deserialize_known_kinds`)。落とすのは知らない**名前**だけです。既知の系統の項目の欄が壊れているとき・`kind` が文字列でないときは、従来どおり読めない答えです (誤った答えを、新しい版の答えと取り違えないため)。
- **自分で読む呼び手** (HTTP を直接呼ぶ・別の言語): `services[].kind` と `rows[].kind` が知らない名前なら、その項目だけを捨てます。`state`・`rows`・`up` などの欄の意味は系統ごとに同じです。`bundles` と `tools` には系統の名前は出ません。
- 書く側は厳しいままです。トークンの方針 (`services`)・短いトークンの要求・管理の API は、知らない系統の名前を 400 で断ります (綴りの間違いを、黙って「何も許さない」にしないため)。緩いのは読む側だけです。
- **限界**: これを持たない版 (`v0.2.0` の `ai-contract`) の呼び手は、`unknown variant` で `capabilities` 全体を読めません。その呼び手は、`search` を方針に持つトークンの答えを読めないので、`ai-contract` を 0.3.0 以降 (この読み方が入った Release) に上げるか、トークンの方針から `search` を外してください。AI-Router の側からは、呼び手の版が分からないので、答えを古い呼び手に合わせて削ることはしません。

### インデックスと検索 (段 C2)

インデックスを作るアプリは、文書と写真のインデックス・検索の問い合わせの埋め込みを、AI-Router の API で動かせます。AI-Router を設定していなければ、インデックスの仕事はキューで待ち、検索は字句だけで答える作りにできます。

| 仕事 | クラス | 頼み方 |
| --- | --- | --- |
| 画像の説明 (キャプション) | `batch` | 窓 `{"work": {"model": 行の id}}` の下で `RouterClient::chat` (`POST /v1/chat/completions`、`X-AI-Window`)。画像は長辺 1536 に縮めた写し |
| OCR・顔・CLIP の画像 | `batch` | 窓 `{"work": {"row": 行の id}}` の下で `POST /v1/ocr`・`/v1/faces`・`/v1/clip/image` (顔・CLIP は 12 枚か 48 MB ずつ) |
| 文字起こし | `batch` | 窓の下で `POST /v1/audio/transcriptions`。16 kHz の FLAC を 1 つで送る。長い音声を区切るのは文字起こしのサービスで (R5)、クライアントは 1 時間まで待つ |
| 本文・キャプション・OCR の埋め込み | `batch` | 埋め込みの行の窓 (すぐ出る) の下で `POST /v1/embeddings`、16 件ずつ |
| 検索の問い合わせ (BGE-M3・CLIP) | `interactive` | `POST /v1/embeddings`・`/v1/clip/text` |

**窓**: インデックスの段 (キャプション・OCR・文字起こしなど) ごとに、キューの件数と一番古い 1 件の待った秒を添えて窓を頼みます。順番が来なければ (204) 何も取り出さず、3 秒ごとに頼み直します。窓をもらってから 1 バッチ分 (件数は呼び手が決める) を取り出し、窓の下で 1 項目ずつ送ります (1 回に 1 つの要求だけを送るので、窓の同時件数を超えません)。窓は 20 秒ごとに更新して、残りの件数と古さを伝えます。更新が `yield` を返したら、手元の 1 項目を終え、始めていない項目を試行回数を使わずにキューへ返し、窓を返します。窓が無い (404・期限切れ) ときも同じに止まります。キューが空になれば窓を返します。

**AI-Router に届かないとき**: AI-Router が落ちている間は、インデックスの親タスクも段のタスクもキューで待ち (試行回数を使わず、60 秒ごとに見直す)、検索は字句だけで答える作りにします (次の「字句の索引」)。

**字句の索引 (段 C2b)**: ベクトルが得られない間も検索が答えるよう、呼び手は、ベクトルの索引に書いたのと同じ単位 (チャンク・キャプション・OCR・文字起こし・名前の単位) の文字を、自分の字句の索引 (全文検索) にも置けます。字句の索引は AI-Router の仕事ではありません。検索は、ベクトルの候補に字句の候補を足し、両方が見つけた単位は 1 つにして、ベクトルが無いときは字句の重なりの順で答えます。

**埋め込みのモデルの記録**: ベクトルの索引に入るのは、1 つのモデルのベクトルだけです。呼び手は、最初のベクトルを作ったとき、モデルの名前 (行の `model`) と次元を記録します。AI-Router の埋め込みがそれと違うと (`capabilities` の行の `model`、`/v1/embeddings` の `model` と次元)、ベクトルを作らず、検索は問い合わせの埋め込みを頼みません。索引を新しい次元で作り直す操作は、運用者が押す形にします (モデルが読み取った結果のキャプション・OCR・文字起こしは残っているので、文を埋め込み直すだけです)。**行には `model` を書いてください** (書かないと、記録との照合は答えのモデルと次元だけで行います)。

**決めること**: キャプションのモデルは、呼び手が持つ用途の割り当て (値は AI-Router の `/v1/models` の `id`。行でも束でもよい。段 C5a) の最初の、落ちていないと AI-Router が答え、画像を読めるものです。OCR・文字起こし・顔・CLIP は、AI-Router のその系統で落ちていない最初の行です。AI-Router の顔の API は動画のフレームの時刻 (`frame_ms`) を受け取らないので、呼び手が付け直します。

### ファイルのジョブ (段 C4)

アプリが利用者に出すジョブ (エクスプローラやチャットのジョブ) は、ジョブの表・画面の進み具合・一覧・取り消し・フォルダへの保存をアプリが持ち、**エンジンを動かす所**だけを AI-Router に頼めます。AI-Router を設定していなければ、これらのジョブは出ません。動画の変換 (ffmpeg・NVENC) と AI を使わない変換は、AI-Router に頼まず、アプリが自分で行います。

| ジョブ | 呼び手がすること | AI-Router に頼むこと |
| --- | --- | --- |
| 高解像度化 | 元の画像を読んで PNG に直す (HEIC・AVIF など AI-Router が読めない形も、アルファも保つ) | `POST /v1/jobs` の `upscale`。出力の PNG を取る |
| 音源の分離 | ffmpeg で最初の音声トラックを FLAC (44.1 kHz・ステレオ・16 bit) に切り出す。出力の stem を選んだ形式 (flac・wav・mp3) で保存する | `separation` (モデルと stem)。入力は FLAC (WAV の半分ほど) |
| 吹き替え | 動画の音を 1 分ずつ WAV に切る | 1 分ごとに `separation` (stem は伴奏だけ) |
| 音楽・カバー | カバーは録音の指定の範囲を FLAC (24 kHz・モノラル) に切り出す。楽譜に由来を書く。歌のない曲は、楽譜を先に作って伴奏にしてから曲を作る (ジョブ 2 つ) | `music`・`cover` |
| 画像の生成 | 行の上限に合わせて切る。できた画像を作り直して確かめる | `POST /v1/images/generations` (`response_format: "url"`)。呼びかけを切ると、AI-Router がエンジンのジョブを止める |
| 読み上げ | 声と長さの確認 | `POST /v1/audio/speech` (`interactive`)。長い文は AI-Router が切って 1 つの WAV に繋ぐ |
| 字幕の翻訳・吹き替えの訳 | 文の単位への組み立て・番号の読み取り・メモリの写し | `POST /v1/chat/completions` (`user_job`、`reasoning_effort: none`) |

- **入力は仮置きへ、出力はフォルダへ**: 入力は `POST /v1/files` に流して送り (メモリに全部は載せない)、出力は `GET /v1/files/{id}/content` から、大きさと中身の種類を確かめながらジョブの作業場所に取ります。フォルダへの保存は呼び手がします。仕事が終わったら (失敗・取り消しでも)、入力のファイルとジョブ (出力も) を AI-Router から消します。
- **進み具合と取り消し**: ジョブの `progress` と `stage` を 1 秒ごとに読み、画面のジョブに写します。取り消しは AI-Router の `DELETE /v1/jobs/{id}` で、エンジンの仕事が止まります。ジョブを作る要求の途中で取り消されたときは、答え (ジョブの id) を待ってから消します。ジョブの表をメモリに持つ呼び手は、再起動のときに、前の run が頼んだジョブを AI-Router から消します (出力を受け取る者がいないため)。
- **クラス**: 画面の前で待つ吹き替え・読み上げ・チャットが待つジョブは `interactive`、それ以外は `user_job`。呼び手は GPU のグループを持たないので、チャットのターンが同じグループを確保していても、ジョブはその確保に止められません。順番は AI-Router が決めます。
- **エンジンの情報は AI-Router の答えで読みます** (段 R8): 分離のモデルと stem・読み上げの声と自己紹介・音楽の能力と長さの上限・画像の上限は、`GET /v1/engines` の答えです。呼び手は、AI-Router の巡回のたびに (`capabilities` と一緒に) これを読んで持ち、画面の選択肢と、頼みの切り方に使います。ジョブは**行を名指ししません**: 分離はモデル、読み上げは声、曲は `engine` の系統、画像は大きさと枚数を言い、行は AI-Router が選びます。AI-Router がまだ言っていない・どのエンジンも答えないときは、選択肢が空で、その機能は出しません。そのため、AI-Router の表と呼び手の表が同じ id の行を持つ必要は、ファイルのジョブにはありません。
- **失敗の言葉**: AI-Router のコード (`engine_failed`・`model_busy`・`files_full`・`image_too_large` ほか) は、ジョブの失敗の文にします。

### チャット (段 C3)

チャットを持つアプリは、ターン API の呼び手です。

- 画面の要求を受けたアプリのサーバーが、利用者ごとの短いトークン (`end_user` = 利用者の id。公平な順番・ファイル・カードは利用者のもの) で `POST /v1/turns` を頼み、流れを画面の出来事に直して中継します。アプリ自身の規則 (誰か・ファイルのツールの使い方) は `app_prompt` で、利用者の好みだけを `instructions` で送ります。アプリのファイルのツールは呼び手のツール (`tools`) として渡し、`host_tool_call` を受けたらアプリのサーバーの中で走らせて `host-results` に返します。
- 会話はアプリが持ちます。`turn_end` の `transcript_append` を、そのターンのアシスタントの行に保存し、次のターンの `messages` にそのまま足して送ります。
- カードの決定 (`approved`・`rejected`・`answered`・`skipped`) は、カードを作ったターンの `decisions` に送ります。ファイルのカードは、画面のクリックでアプリのサーバーが実行し、その結果を覚えておいて、`decisions` が頼む `phase: execute` に同じ結果を返します (ファイルを 2 回変えない)。
- 画像と先に上げた録音は仮置きに置き (`input.files`)、会話のファイルは自分の id を持ち続けて、AI-Router が付けた id を対応表に残します。モデルには AI-Router の id が `chat:<id>` として伝わり、ファイルのツールはどちらの id でも引きます。同じ中身は AI-Router が 1 つにまとめるので、同じ id が 2 つの会話のファイルに付いても、会話ごとに自分のものを引きます。AI-Router のツールが作ったファイル (`files`) は、自分の新しい id で会話のファイルに取り込み、AI-Router の id を対応表に残します。
- モデルの一覧は、`GET /v1/capabilities` の LLM の行と束です。画像の説明 (カメラの 1 枚・`open_original_file`) は、画像を読める行を選んで、互換のチャット (`/v1/chat/completions`、クラス `interactive`) で作ります。
- 詳しくは [AI_Chat.md](AI_Chat.md) の「AI-Router で動くターン」と、[記録](AI/prs/chat-on-ai-router-2026-11-01.md)。

### 用途の割り当て (段 C5a)

アプリが持つ用途の割り当て (チャット・キャプション・字幕の翻訳など) は、**AI-Router の `GET /v1/models` の `id`** (行の `id` か、束の名前) を持ちます。アプリが自分の行の表を持っていても、その表の `id` は割り当てに使いません。

- 要求は `model` に、保存した `id` をそのまま入れます。行・束の解決は AI-Router (束なら、その `row_choice`) で、呼び手は束の中を知りません。窓 (キャプション) の `work.model` も同じです。
- 選択肢は、呼び手が `capabilities` (巡回で持っている答え) から作ります (行・束の順。落ちている行も載せ、用途を受けられるかを言うとよい)。
- AI-Router に無い `id` (外れた行) を飛ばして既定に戻す、AI-Router に届かない間は保存した値を見せる、といった扱いは、呼び手が決めます。書き換える移行はしません。

## 組み込み: ほかのアプリに置く

ほかのアプリにチャットを置く手順です (段 D1)。例は `chat/apps/example-minimal-chat/` で、そのまま動きます。サーバー用の SDK は `chat/apps/chat-sdk-ts/` (いまのパッケージ名は `@rag-system/ai-router-sdk` で、チャットの側の段 P2 が替えます。API は [README](../chat/apps/chat-sdk-ts/README.md))、画面は `chat/apps/chat-ui/` の `<ai-chat>` ([README](../chat/apps/chat-ui/README.md)) です。

```
利用者のブラウザ             アプリのサーバー (SDK)                AI-Router
 <ai-chat> ─────────▶ ChatBackend: 会話の保存・アプリのツール ─────▶ ハーネス・組み込みツール
 (1 ファイルの束) ◀─────  画面の出来事 (SSE)               ◀───── host_tool_call・カード・turn_end
                        アプリのツールを実行して POST で返す ─────▶
```

- つなぐ向きは「アプリのサーバー → AI-Router」だけです。AI-Router はアプリのツールを、アプリが開いた流れの `host_tool_call` で頼み、アプリは結果を POST で返します。
- 会話はアプリが持ちます。AI-Router が返す `transcript_append` を保存し、次のターンの `messages` に足して送り返します。
- アプリのトークン (`air_…`) はサーバーだけが持ちます。ブラウザには渡しません。

### 1. トークンを作る

アプリごとに 1 つ、管理の CLI で作ります。方針は、アプリが使うものだけを与えます。

```bash
cat > policy.json <<'EOF'
{ "models": ["*"], "services": ["llm"], "max_class": "interactive", "files_bytes": 1048576 }
EOF
TOKEN=$(ai_router token create --name notes-app --policy policy.json)   # air_… は、アプリのサーバーの環境変数にだけ置く
```

- 組み込みツール (`web`・`code` ほか) や外部 MCP を使わせるなら、`tools`・`mcp_servers` を足します。例のアプリは、自分のツールだけを使うので要りません (要求の `builtin: []`)。
- `services` に `llm` があれば、モデルの一覧 (`GET /v1/capabilities`) とチャットが使えます。ファイルを預ける (`POST /v1/files`) なら `files_bytes` が要ります。

### 2. 短いトークンで利用者ごとに分ける

`SessionTokens` が、利用者ごとの短いトークン (`POST /v1/session-tokens`) を作り、期限の前に作り直します。**`narrow` は必須です**: アプリのトークンよりどれだけ狭いかを、アプリが書きます。書かなければ広がる、ではなく、書かなければ作れません (アプリのトークンと同じ広さにするなら `narrow: 'inherit'` と書きます)。`ChatBackend` は、ターンをこの短いトークンで頼むので、仮置きのファイルと確認待ちのカードは**利用者のもの**になります (別の利用者・アプリ自身のトークンからは見えません)。`ChatBackend` に `sessionTokens` を書かなければ、チャットに要る最小の狭さ (`CHAT_NARROWING`: 言語モデルだけで、AI-Router 自身のツールも外部 MCP も確認の省略も無し) になります。アシスタントに組み込みのツールを使わせるアプリは、`sessionTokens: { narrow: { … } }` で広げます。狭いトークンを作れなかったときは、アプリの広いトークンでは動かさず、ターンが失敗します。

ブラウザが AI-Router に直接つなぐページ (アプリ独自のツールを持たないとき) には、`SessionTokens.get(利用者)` の `token` だけを渡します。アプリのトークンは、渡しません。短いトークンの持ち主は、アプリのサーバーを通さず、AI-Router を直接呼べます。渡すのは、アプリのサーバーがログインを確かめた利用者にだけにして、渡す広さを `narrow` で決めます。短いトークンは、アプリのトークンより広いことはできず、短いトークンで別のトークンは作れません (403 `session_token_not_allowed`)。確認の省略 (`approval_mode: full`・`always_allow`) は、元のトークンの `skip_confirmation` が `true` なら短いトークンにも通るので、画面に渡す短いトークンには `narrow.skip_confirmation: false` を書きます ([方針の欄](#方針-policy)。`ChatBackend` の既定の狭め `CHAT_NARROWING` は `false` を書いてあります)。例 (`chat/apps/example-minimal-chat`) の画面は、短いトークンを受け取りません (画面は例のサーバーだけに話します)。例のサーバーの `narrow` は `src/narrowing.ts` です。

### 3. ターンを中継する

```ts
const backend = new ChatBackend({ client, store, tools, model });   // client: アプリのトークンの AiRouterClient
const live = await backend.run(利用者, { sessionId, text });          // 会話が無い・ターンが走っている・カードが無い、は ChatError
return live.response();                                              // 画面が読む出来事 (text/event-stream)
```

- 画面が読む出来事の形に直すのは SDK です (`content` は `draft_token` か `token`、`tool_end` は `tool_result` か `tool_error` でカードはその結果に載る、`session`・`metadata`・`done` は呼び手が作る)。
- 流れが途中で切れたら、最後の番号の次から `GET /v1/turns/{id}/stream?after=` で取り直します。画面が離れても、ターンは最後まで動き、会話に書かれます。戻ってきた画面は `backend.follow()` で最初から読み直せます。
- 止める: `backend.stop(利用者, sessionId)` (AI-Router の `…/stop` を呼ぶ)。AI-Router の誤りは `AiRouterError` で、`code` を保ちます。

### 4. アプリのツールを登録する

```ts
defineHostTool({
  name: 'save_note', description: '…', inputSchema: { … },
  approval: 'always',                                                   // 利用者のクリックを待つ
  preview: (note) => ({ card: { title, summary, preview: { format: 'text', body } }, operationRef: 固定の印 }),
  execute: async (note, { owner, operationRef }) => { /* 印がカードのものと合うか確かめて、書く */ },
});
```

確認の要るツールの流れは、[確認待ち](#確認待ち) のとおりです。

1. モデルが呼ぶと、AI-Router が `host_tool_call` (`phase: preview`) を出し、SDK が `preview` を呼んで、カードと `operation_ref` を返します。
2. カード (`approval_required`) が画面に出て、ターンは `waiting_approval` で終わります。カードは会話の保存先に残ります。
3. 利用者が押すと、画面は先に `executeOperation` で「実行」を頼みます。SDK の `backend.execute(利用者, operationId)` が `POST /v1/turns/{id}/decisions` を送ると、AI-Router は `phase: execute` と `operation_ref` で `execute` を頼み、続きのターンが始まります。`execute` は、AI-Router が「カードが実行された」と言った時 (`operation_done`)、ツールの結果 (または失敗) をすぐ返します。ターンは続けて答えます。画面のカードは、その結果が届くまで「実行中」と描かれ、届いて初めて済みになります。そのあとの画面の次の要求 (同じカードの `decision`) は、その続きのターンを最初から読みます (新しい決定にはなりません)。
4. 実行に失敗したら、画面は失敗を言い (`409 operation_failed` と理由)、カードは残って、あとでもう一度答えられます (再読み込みで待ちに戻ります)。拒否なら、何も実行しません (すぐ済みます)。同じ呼び出しが 2 度届いても (流れを取り直したとき) `execute` は 1 回です。

`operationRef` は、利用者が見たものと実行するものを結ぶ印です (ファイルの版の hash など)。`execute` は、いまの状態が印と合わなければ `HostToolFailure` で断ります。印の値が無いときは、欄ごと送りません。

手元の MCP サーバー (stdio) も、アプリのツールにできます (`@rag-system/ai-router-sdk/mcp` の `mcpHostTools`)。サーバーはアプリが起こし、AI-Router からは届きません。読むだけと宣言したツールは確認なしで動き、ほかは確認待ちになります。

### 5. 会話を保存する

保存先は `ConversationStore` (`list`・`load`・`save`・`remove`) で、アプリが決めます。メモリ版 (`MemoryConversationStore`)・JSON のファイル版 (`JsonFileConversationStore`。会話 1 つが 1 ファイル、書き込みは置き換え) があり、実際のアプリは自分の DB で実装します。会話は持ち主 (アプリの利用者の文字列) ごとで、別の持ち主の会話は見つかりません。`transcript_append` はターンのアシスタントの行に保存し、`messages` として送り返します (SDK がします)。

### 6. チャットの部品を置く

バンドラの無いページには、1 ファイルの束を使います (`pnpm --filter @sskrc/chat-ui build:bundle`)。アプリのサーバーが、パッケージの `exports` (`@sskrc/chat-ui/bundle`・`bundle.css`) から 2 ファイルを返します。

```html
<link rel="stylesheet" href="/chat-ui/ai-chat.bundle.css" />
<script type="module" src="/main.js"></script>      <!-- import './chat-ui/ai-chat.bundle.js'; chat.transport = httpTransport() -->
<ai-chat id="chat" locale="ja" theme="dark"></ai-chat>
```

チャットは、サーバーとの通信を `ChatTransport` (会話の一覧・ターン・止める・設定ほか) としてアプリから受けます。例の `public/chatTransport.js` は、アプリのサーバーの道に合わせた 1 つで、使わない呼び出し (添付の録音・読み上げ) は `unsupportedTransport` に任せます。カードの「実行」(`executeOperation`) は、例では `POST /api/operations/{id}/execute` で、ツールの結果が出るまで答えません。画面はそのあいだ「実行中」と描きます。

- ページの CSP は `script-src 'self'; style-src 'self'; font-src 'self' data:; connect-src 'self'` で足ります (インラインのスクリプト・スタイルは足さない)。例のサーバーがヘッダで送り、確かめが破れていないことを見ています。
- 数式 (KaTeX) の出力は `style` 属性を使うので、`style-src 'unsafe-inline'` を許さないページでは数式の寸法が崩れます ([chat-ui の README](../chat/apps/chat-ui/README.md))。

### 7. 注意

- **アプリのトークンをブラウザに渡さない。** 例の確かめは、ページの 6 つのファイルと API の答えにトークンが無いこと、短いトークンがアプリのものでないこと、短いトークンが別のトークンを作れないことを見ています。
- **HTTPS**: ブラウザとアプリのサーバーの間、アプリのサーバーと AI-Router の間 (同じ機械でなければ) は HTTPS にします。AI-Router の待ち受けは平文なので、前にプロキシを置きます (TLS は前のプロキシで終端)。セッションの cookie には `Secure` を付けます。
- **CORS**: 画面はアプリのサーバーに同じオリジンで話すので、設定は要りません。別のオリジンのページが短いトークンで AI-Router に直接つなぐときは、元のトークンの `cors_origins` にそのオリジンを入れます ([CORS](#cors))。
- **利用者の確かめと、変更を伴う要求の出どころ** (例は `Origin` を見る) はアプリの仕事です。SDK の `owner` には、アプリがログインで確かめた利用者を渡します。
- AI-Router が会話を持たないので、保存先を失うと会話も失います。バックアップはアプリの保存先で行います。

### 8. 確かめる

- `chat/apps/chat-sdk-ts` の `pnpm test`: 偽の AI-Router (R6 の API を話す小さな HTTP サーバー) に対して、ターン・呼び手のツールの往復・カード (承認で 1 回だけ実行・拒否で何も実行しない)・`transcript_append` の送り返し・停止・つなぎ直し・遅れて来た読み手・短いトークン・アップロード・stdio の MCP を確かめます。
- `chat/apps/example-minimal-chat` の `pnpm check:example`: 本物の `ai_router` を使い捨ての DB と別のポートで起こし (モデルだけ台本の偽物)、例のサーバーをつないで、headless Chrome でチャットの往復・読むツール・確認のカードの承認と拒否・再読み込み・利用者の分離を通します (`AI_ROUTER_BIN` か `cargo build -p ai-router` が要ります)。

## 予定

方針の段 ([ai-router-2026-11-01.md](AI/plan/done/ai-router-2026-11-01.md) の §11) のとおりに足します。R7 のあとは、呼び手のつなぎ (段 C。C1・C2・C3・C4 は済み)・リポジトリの分離 (D2)・公開の前のセキュリティの見直し (D3) です。サーバー用の SDK (D1) は [組み込み](#組み込み-ほかのアプリに置く) に書きました。
