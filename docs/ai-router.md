# AI-Router

AI-Router は、AI の機能 (LLM と AI サービスの振り分け・GPU の割り振り・ジョブ・Web 検索) を、アプリケーションから分けて出すサーバーです。
もとは別のアプリケーションの一部で、2026-11-02 にこのリポジトリへ分けました (経緯は [repo-split-2026-11-02.md](AI/prs/repo-split-2026-11-02.md))。呼ぶ側は URL とアクセストークンだけを持ち、どのアプリケーションも同じトークンの仕組みで使えます。**エージェント (チャットのハーネス・ターン API・短いトークン・組み込みツール・MCP) は持ちません**。チャットは RAG-System (`sskrc/RAG-System-2`) のもので、AI-Router を LLM の行き先の 1 つとして互換 API で呼びます (A1 でこのサーバーから外した: [chat-product-split-a1-2026-11-14.md](AI/prs/chat-product-split-a1-2026-11-14.md))。
全体の設計と段は [方針](AI/plan/done/ai-router-2026-11-01.md) にあります。
呼び手 (アプリ・チャットサーバー・AI エージェント) 向けの API 文書は [api/README.md](api/README.md) (クイックスタート・リファレンス・用語集・管理 API) にあります。この文書は実装の決めを書きます。

この文書に書くのは、**いま動くものだけ** (段 R1〜R7 と、管理画面の F7、呼び手のクライアントと「使える機能」の段 C1、ファイルのジョブの段 C4、エンジン情報の段 R8、Web 検索の段 W1、互換 API のサーバー側の `web_search` の段 W2、エージェントの CLI を向ける手順の段 W6、Anthropic の形の途中の `system` のメッセージの段 W7、それを Anthropic の行に位置のまま送る段 W8、Web 検索の答え・情報の箱・候補の段 W9) です。ほかは [予定](#予定) に、方針へのリンクだけを置きます。

## いま動くもの

- アクセストークンの作成・一覧・取り消し (管理の CLI と、管理の API・[管理画面](#管理画面))
- エンドポイントの表と束の取り込み (管理の CLI と、管理の API・管理画面)
- 管理画面: `/ui/` (トークン・エンドポイントの表・束・順番待ち。ビルドしたファイルを AI-Router が配る)
- 表の死活の巡回 (15 秒ごと)
- `GET /healthz` と `GET /v1/capabilities`・`GET /v1/engines` (エンジンが何をできるか、R8)
- 互換のチャット API: `GET /v1/models`・`POST /v1/chat/completions` (OpenAI)・`POST /v1/messages` (Anthropic)。束と行の選び方・トークンの間で、その中では利用者の間で順に回る行の枠・クラスとトークンごとの同時実行数・429。これが、チャット (RAG-System) を含む、LLM の呼び手の入口
- サーバー側の `web_search` (W2): Anthropic の形の要求が標準の形で宣言した Web 検索を、AI-Router が動かす。エージェントの CLI を向けたときの WebSearch も受ける。Claude Code 2.1.319 を向けて、WebSearch まで通ることを確かめた (W7。最初の要求の途中の `role: "system"` を受ける) ([サーバー側の `web_search`](#サーバー側の-web_search)・[エージェントの CLI を向ける](#エージェントの-cli-を向ける))
- GPU の順番待ち: グループごとのモデルの表 (載せる・下ろす・同じグループに予算に入るだけ一緒に載せる)。LLM の呼び出しはその間だけモデルの使用を取る
- 窓 (`POST /v1/windows`・`/renew`・`DELETE`): 裏の処理 (`batch`) を受ける許可。`batch` の要求は窓の外では 429
- `GET /admin/arbiter`: 順番待ちの様子 (管理のトークンだけ)
- 埋め込み: `POST /v1/embeddings` (OpenAI 互換)。クラスの順の待ち列を埋め込みのサービス (`ai-embedding`) の手前に置き、16 件ずつ送る。モデルはほかのモデルと同じ規則 (使うときに載せ、アイドルか別のモデルが部屋を要るときに下ろす。呼び手への影響は [埋め込みを常駐から外したこと](#埋め込みを常駐から外したこと-呼び手への影響))
- **ファイルは預からない** ([作業ディレクトリと結果の記憶](#作業ディレクトリと結果の記憶)): 録音・画像・ジョブの入力は要求の本文で受け、要求が終われば消す。残すのは、結果の文字の記憶 (`memo`) だけ
- AI サービスの API (R5): 文字起こし `POST /v1/audio/transcriptions`・読み上げ `POST /v1/audio/speech`・画像の生成 `POST /v1/images/generations` (OpenAI 互換)・`POST /v1/ocr`・`/v1/faces`・`/v1/clip/image`・`/v1/clip/text`・画像の背景を消す `POST /v1/images/background-removal` (独自)。どれもトークンの方針・クラス・窓・同時実行数・行の順番を通る
- ジョブ: `POST /v1/jobs` の 1 本 (`separation`・`music`・`cover`・`upscale`・`image`・`video`・`mesh`)。入力は本文の multipart、進み具合と出力は同じ接続の `multipart/mixed` の流れで受ける。`upscale` (高解像度化) は、表の行ではなく、この機械の realesrgan-ncnn-vulkan を AI-Router が動かす。呼び手が切れれば取り消す
- 別の機械のエンジン 3 つ (段 P0a〜V1・L1): VOICEVOX・COEIROINK のラッパー `tts-wrapper` (既存の `POST /v1/audio/speech` と声の一覧)・TripoSR `triposr` (ジョブ `mesh`)・HyperFlow `hyperflow` (ジョブ `video`)。エンジンの API をそのまま話し、この機械には何も入れない。ほかに、llama-server の router mode の行 (`router_mode`) を下ろす ([別の機械のエンジン](#別の機械のエンジン-tts-wrappertriposrtrellis2hyperflow))
- Web 検索 (W1): `POST /v1/search` (独自)。この機械の SearXNG に語を渡し、結果を返す。SearXNG が言えば、その答え・情報の箱・候補も返す (W9)。結果の URL には取りに行かない。語と結果はログに残さない ([Web 検索](#web-検索-post-v1search))

- クライアント (C1): クレート `ai-router-client` (型つきのクライアント)。呼び手のアプリは `GET /v1/capabilities` を読み、AI の機能を答えのとおりに出す ([アプリからつなぐ](#アプリからつなぐ-ai-router-client))
- セットアップ: `ai-router-setup.sh` が、AI-Router の専用の LXD コンテナを作って AI-Router と AI サービスを入れる (ユニット `ai-router`・Caddy で 1 ポートを開く・最初の表と管理トークン・アプリ用のトークン)。呼び手のアプリとは別のコンテナ ([setup.md](setup.md)、アプリからの使い方は [connect-apps.md](connect-apps.md))

## 組む・動かす

`apps/backend-rs` の Cargo の workspace のクレート `ai-router` (`apps/backend-rs/router/`) で、バイナリは `ai_router` です。頼るのは `ai-router-core` と LLM の API の口 `llm-wire` (ほかに、クライアント) です。ハーネスとターン API は、A1 でここから外しました (チャットはいま RAG-System (`sskrc/RAG-System-2`) のもの)。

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

チャットの `ai-host-contract` (ターンを呼ぶアプリが読み書くもの) は、`v0.3.0` からこの tarball に入りません。(`v0.2.0` までは `host-contract/` に入っていた)。いまは RAG-System の `apps/backend-rs/chat/contract` にあり、Release では配りません。A1 で、`ai-contract` の `tool_policy` (`ToolProvider`・`ToolPolicy`・`mcp_provider`) と、`ai-router-client` の `turns`・`session_tokens`・`Capabilities` の `tools`・`mcp_servers` を消しました。`scripts/check-pack-crates.sh` は、tarball に上の 3 つのほかの crate が無いことも見ます。

`llm-wire` が頼るのは、この workspace では `ai-contract` だけです (`llm-wire/src/guards.rs`)。AI-Router は、表の行 (`LlmModel`) のうち呼び出しが読む分を `LlmModel::wire` で渡し、行の枠と GPU のグループのモデルの使用は、その手前で取ります。

セットアップは、ユニット・設定ファイル・最初の表・管理トークン・Caddy での公開 (TLS は前に置くプロキシで終端) まで入れます ([setup.md](setup.md))。手で動かす `serve` は、**同じ機械か信頼できる閉じた経路だけ**に向けてください。待ち受けは平文の HTTP です。

## 設定ファイル (TOML)

機械に属するものだけを書きます。`--config` で指さなければ `/etc/ai-router/ai-router.toml` を読みます。知らないキーはエラーです。セットアップは、このファイルを設定 (`AI_ROUTER_*`・`AI_IMAGE_UPSCALE_*`、`[search]` は `INSTALL_SEARXNG`・`SEARXNG_PORT`・`AI_ROUTER_SEARXNG_URL`) から書きます。書かない表 (`[arbiter]`・`[groups.*]`・`[files]`・`[upscale]` の細かい値など) は、設定 `AI_ROUTER_EXTRA_TOML` にそのまま書きます。`[turns]`・`[harness]` は、A1 で無くなりました (チャットサーバーの設定です)。書いてあるファイルは、`unknown field` で起動 (と管理の CLI) を断ります。読み飛ばしません。`AI_ROUTER_EXTRA_TOML` に書いてあれば、セットアップが ai-router.toml を作る段で断ります (どの表か・「チャットは、AI-Router を呼ぶアプリのものです」と言います)。断るときの誤りには、廃止した欄 (`turns`・`harness`・`tools`・`mcp_servers`・`skip_confirmation`・`session_tokens_per_user`・`cors_origins`) なら「チャットの欄は A1 で AI-Router から外れ、チャットは AI-Router を呼ぶアプリのもの」(`the chat is the app's own, the app that calls AI-Router`) と添えます (コードはアプリの名前を書かない決まり。いまのアプリは RAG-System) (ただの綴りの誤りには添えません)。

```toml
listen     = "127.0.0.1:8700"          # 必須。待ち受けのアドレス (既定は置かない)
data_dir   = "/var/lib/ai-router"      # 必須。絶対パス。router.db を置く
public_url = "https://ai.example.com"  # 任意。プロキシの後ろで呼び手が使う URL。capabilities に出す
admin_ui_dir = "/opt/ai-router/apps/ai-router-admin/dist"  # 任意。絶対パス。管理画面のビルドを /ui/ で配る。無ければ画面は出さない
hide_paths = ["/srv/app-data", "/mnt"]       # 任意。絶対パスの配列。変換用の子に見せない場所 (同じ機械の隣のアプリのデータ・マウント・保管場所など。セットアップは書かない。`AI_ROUTER_EXTRA_TOML` に書く)

# 作業ディレクトリと結果の記憶 (任意。書いた数が既定です)。AI-Router は呼び手のファイルを預からない。
[files]
max_file_mb = 1024    # 1 回の要求が運べる 1 ファイル (ジョブが作る 1 ファイルも)
memo_mb     = 64      # 中身から作った結果の記憶 (文字だけ) 全体。超えると古いものから消える
memo_ttl_seconds = 3600 # 結果を覚えておく秒数
uploads_per_token = 4 # 1 つのトークンが同時にファイルを受け取り中にできる要求の数 (超えると 429 `uploads_busy`)
spool_mb    = 4096    # 受け取り中のファイルの一時の領域の合計 (既定は max_file_mb の 4 倍。超えると 429 `uploads_busy`)
spool_mb_per_token = 1024 # そのうち 1 つのトークンの要求が合わせて持てる分 (既定は spool_mb の 1/4、ただし max_file_mb 以上。超えると 429 `uploads_busy`)
upload_idle_seconds = 60 # ファイルを受ける要求 (ジョブ・文字起こし・OCR・顔・CLIP の画像) が、この秒数なにも送らないと終える (408 `upload_idle`。席と一時の領域を返す)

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

# GPU の順番待ち。どれも任意で、書いた数が既定です。
[arbiter]
margin_mb        = 512    # どのグループの VRAM からも引く余白 (同じ機械のほかのアプリの NVENC など)
min_hold_seconds = 180    # 載せた窓は、この間はほかのモデルに替えられない
max_hold_seconds = 1200   # ほかのモデルが待っているとき、窓はこの時間で終わる
lease_seconds    = 60     # 更新が無いまま、窓がこの時間たつと消える (5〜3600)

# グループの VRAM の量。nvidia-smi で分からないとき (別の機械のグループ、GPU が複数ある機械) に書く。
# どちらも無いグループは、モデルを 1 つずつ載せる。
[groups.gpu1]
label     = "Tesla P40"   # 任意。管理画面がこの GPU を呼ぶ名前 (書かなければグループの名前)
vram_mb   = 12288         # 量そのもの。gpu_index より先
gpu_index = 0             # nvidia-smi の番号。その GPU の memory.total を読む
```

`[arbiter] embedding_mb` は消えました (埋め込みのモデルの大きさは、ほかのモデルと同じに `/api/ai/status` の `vram_bytes` の実測です)。**設定ファイルに残っていると、`deny_unknown_fields` のため AI-Router が起動しません**。以前の見本を写した設定は、この行を消してください。

トークン・エンドポイントの表・束・方針は、設定ファイルではなく SQLite の `<data_dir>/router.db` に置きます。管理の CLI が同じファイルを書くので、サーバーを動かしたまま変えられます (取り消したトークンは次の要求から断ります)。

- ディレクトリは 0700、`router.db` は 0600 で作ります。表の行の API キーが入っているためです。
- スキーマは `router/src/schema.sql` の 1 本です。別のスキーマで作った `router.db` は、開くときに止まります。移行はしません。メッセージの指示に従って、ファイル (と `-wal`・`-shm`) を消してください。A1 より前の `router.db` (確認待ちのカードの表 `cards` と、方針に `tools` などの欄を持つトークンが入っている) を、手で表を消して通そうとしないでください。トークンの方針が `unknown field` で読めず、すべての要求が断られます。消して作り直し、トークンも作り直します (アプリの `AI_ROUTER_TOKEN` も差し替えます)。
- **`router.db` の形** (2026-11-16、[benchmarks-2026-11-16.md](AI/prs/benchmarks-2026-11-16.md)): ベンチマークの結果の表 `benchmarks` が増えたので、スキーマが替わっています。前の形の `router.db` は開くときに止まります。ファイル (と `-wal`・`-shm`) を消して作り直してください (移すコードはありません。トークン・表・束も作り直しになります)。
- **`router.db` の形** (2026-11-25、[disable-switches-2026-11-25.md](AI/prs/disable-switches-2026-11-25.md)): トークンの欄 `disabled_at` と、表 `disabled` が増えたので、スキーマが替わっています。前の形の `router.db` は開くときに止まります。作り直すか、トークンと表を残すなら、サーバーを止めて `router.db` を写してから、次の 2 文を流します (試験で、前の形にこれを流したものが今の形として開くことを確かめました。移すコードはありません):

  ```sql
  ALTER TABLE tokens ADD COLUMN disabled_at INTEGER;
  CREATE TABLE disabled (kind TEXT NOT NULL, name TEXT NOT NULL, PRIMARY KEY (kind, name)) WITHOUT ROWID;
  ```
- **`router.db` の形** (2026-11-25、[model-checks-2026-11-25.md](AI/prs/model-checks-2026-11-25.md)): モデルを実際に試した結果の表 `model_checks` が増えたので、スキーマが替わっています。前の形の `router.db` は開くときに止まります。作り直すか、残すなら、サーバーを止めて `router.db` を写してから、次の 1 文を流します (試験で、1 つ前の形にこれを流したものが今の形として開き、流さないものは止まることを確かめました。移すコードはありません):

  ```sql
  CREATE TABLE model_checks (service TEXT NOT NULL, url TEXT NOT NULL, model TEXT NOT NULL, thinking TEXT, thinking_wire TEXT, thinking_tries TEXT, thinking_at INTEGER, images INTEGER, images_answer TEXT, images_at INTEGER, context_length INTEGER, context_at INTEGER, effort_wire TEXT, effort_levels TEXT, effort_tries TEXT, effort_at INTEGER, PRIMARY KEY (service, url, model)) WITHOUT ROWID;
  ```

  同じ日のうちに Effort の欄 (`effort_*`) を足しました。`model_checks` をもう持っている `router.db` (この日の途中の形) は、代わりに次の 4 文を流します:

  ```sql
  ALTER TABLE model_checks ADD COLUMN effort_wire TEXT;
  ALTER TABLE model_checks ADD COLUMN effort_levels TEXT;
  ALTER TABLE model_checks ADD COLUMN effort_tries TEXT;
  ALTER TABLE model_checks ADD COLUMN effort_at INTEGER;
  ```
- ルーター自身は、環境変数を読みません。`ai-router-core` の HTTP のクライアント (`http::Clients`) も、環境の proxy (`HTTP_PROXY`・`HTTPS_PROXY`・`ALL_PROXY`・`NO_PROXY`) を読みません (2026-11-08 まで、HTTP のライブラリが自分で読んでいました。[ai-router-no-proxy-2026-11-08.md](AI/prs/ai-router-no-proxy-2026-11-08.md))。proxy を通すのは、モデルが選んだ URL を取りに行く要求だけで、それは要求ごとに立てる検査する中継です。ルーターのユニットに proxy の変数を置かないでください。変換用の子 (ffmpeg・画像の子・高解像度化) から隠す場所も、この `data_dir` と `hide_paths` (絶対パスの配列。同じ機械の隣のアプリのデータ・マウント・保管場所など。セットアップは書かず、`AI_ROUTER_EXTRA_TOML` に書く。子が要る場所は隠さず、ログに出す) を `ai_router_core::converter_sandbox::hide_data_dir_from_converters` に渡します (環境変数 `AI_ROUTER_DATA_DIR` の別の値と食い違うことはありません。ユニットの `AI_ROUTER_DATA_DIR` は、`ai-router-core` の作業用ファイルの場所 (`scratch::work_dir`) だけに使います)。

## CORS

AI-Router は、別のオリジンのページには何も返しません。方針に出どころを挙げる欄はありません (A1 で `cors_origins` を外しました。ブラウザの別のオリジンから直接つなぐのは、チャットの短いトークンだけで、チャットサーバーが自分の側で決めます)。

- `Origin` を付けた要求 (ブラウザ) は、トークンを読んだあとで、`Origin` が AI-Router 自身の出どころでなければ 403 `origin_not_allowed` で断ります (実行しません)。`Origin` の無い要求 (サーバーから) は、今までどおりです。
- **事前確認 (`OPTIONS` と `Access-Control-Request-Method`)** は、ブラウザがトークンを付けないので、トークンの前に、どの出どころにも 403 `origin_not_allowed` で答えます。
- **AI-Router 自身の出どころは別の出どころではありません**。AI-Router が配る管理画面は、自分の出どころ (`Origin` が要求の `Host` と同じ。スキームは見ない) から書き込むので通ります。`Host` を書き換えて中継するプロキシの後ろでは、画面の出どころが `Host` と合わないので、管理画面は動きません (プロキシが `Host` を変えないようにします)。
- `Vary: Origin` は、トークンの検めを通った要求への答えと、`Origin` を理由にした 403 に付けます。トークンが無い・使えない要求への 401 と、`/healthz` には付きません。`Access-Control-Allow-Origin` と `Access-Control-Allow-Credentials` は、どの答えにも付けません。

## 管理の CLI

```
ai_router [--config <file>] serve
ai_router [--config <file>] token create --name <名前> --policy <JSON のファイル>
ai_router [--config <file>] token set-policy <id|名前> --policy <JSON のファイル>
ai_router [--config <file>] token list
ai_router [--config <file>] token revoke <id|名前>
ai_router [--config <file>] token disable <id|名前>
ai_router [--config <file>] token enable <id|名前>
ai_router [--config <file>] endpoints import [--if-empty] <JSON のファイル>
ai_router [--config <file>] bundles set <JSON のファイル>
ai_router [--config <file>] disable group|row|bundle <名前>
ai_router [--config <file>] enable group|row|bundle <名前>
ai_router [--config <file>] disabled list
```

ファイルの代わりに `-` を書くと、標準入力から読みます。トークンの作成・取り消し・表と束の取り込みは、[管理の API](#管理の-api) と同じ関数で行います。どちらで変えても、もう一方の次の要求から見えます。

### token set-policy

生きているトークンに別の方針を当てます。秘密は変わりません (新しいトークンは作りません)。サーバーは、そのトークンの次の要求から新しい方針を読みます。セットアップは、`AI_ROUTER_APP_TOKENS` のトークンにこれを毎回使い、セットアップの書いた方針に当て直します。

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
| `services` | 使えるサービスの系統: `llm`・`embedding`・`whisper`・`ocr`・`faces`・`clip`・`tts`・`separation`・`background-removal`・`upscale`・`image-gen`・`video-gen`・`mesh-gen`・`dialogue`・`music`・`search` | なし |
| `external_providers` | 公開 API の行 (OpenAI・Anthropic・公開のホスト) を使ってよいか。利用者のデータが外へ出る | `false` |
| `default_class` | 要求が指定しないときのクラス: `interactive`・`user_job`・`batch` | `max_class` (書かなければ `interactive`) |
| `max_class` | 指定してよい一番急なクラス。`default_class` は、これより急にはできない | `interactive` |
| `concurrency` | クラスごとの同時実行数 `{interactive, user_job, batch}` | 4・2・2 |
| `jobs` | ジョブ (`POST /v1/jobs`) を頼めるか。`false` なら `403 jobs_not_allowed` | `false` |
| `memo` | 文字起こし・OCR の結果を、中身のハッシュで覚えてよいか (結果の文字だけ) | `false` |
| `rate_per_minute` | 1 分あたりの要求の回数 | 600 |
| `admin` | 管理の API (`/admin/...`) を読んでよいか。アプリには付けない | `false` |

方針の欄は、AI-Router のものだけです。`tools`・`mcp_servers`・`skip_confirmation`・`session_tokens_per_user`・`cors_origins` は、A1 でチャットサーバーのトークンへ移り、ここでは知らないキー (`invalid_policy`) です。

**今の段で効く欄**:

- `models`・`services`・`external_providers`: `capabilities`・`GET /v1/models`・チャットの `model` の解決。
- `default_class`・`max_class`・`concurrency`・`rate_per_minute`: 互換のチャット API・埋め込み・AI サービスの API・ジョブ・Web 検索の要求 ([クラスと上限](#クラスと上限))と、窓 (`concurrency.batch` が窓の同時件数の上限。窓を開く要求は `rate_per_minute` にも数える)。
- `admin`: `GET /admin/arbiter`。
- `jobs`・`memo`: ジョブと結果の記憶 ([作業ディレクトリと結果の記憶](#作業ディレクトリと結果の記憶))。

### endpoints import

行の表と同じ形の JSON (行の配列) で、表を**まるごと置き換えます**。行の形・欄・サービス名は (`apps/backend-rs/core/src/config.rs` の `AiEndpoint`、サービスは [deploy/ai-services.json](../deploy/ai-services.json))。

- 取り込みは厳密です: 形の違う行・知らないサービス・URL のない行・同じ id の行が 1 つでもあれば、行の番号を挙げて断り、表は変わりません。空の表も断ります。
- id の無い行には、`service`・`url`・`model` から決まる id を付けます (同じ入力なら同じ id)。
- 行の id は、API でのモデルの名前です (`GET /v1/models` の `id`)。読める名前にしてください。管理画面で足した行は、モデルの名前が id になります。あとから替えるのは、管理画面のモデルの「API での名前」か `POST /admin/endpoints/rename` で ([api/admin-api.md](api/admin-api.md))。
- 埋め込みの行は、サービス `embedding` です。URL はサービスの根 (`http://127.0.0.1:6900`。呼び出しは `/v1/embeddings`)、持てる欄は `model` (応答に出すモデルの名前)・`max_parallel` です。この機械の `ai-embedding` の行は鍵を持ちません (書いても取り込みが落とします。守りはループバックの番人だけ。[setup.md](setup.md))。鍵を持てるのは、公開 API の行 (OpenAI の本物のエンドポイントなど) だけです。ほかのローカルの `/v1/embeddings` サーバー (素の `llama-server`・Ollama・TEI) は、`/api/ai/*` を話さず、状態を聞けず下ろせないので、行として使えません (死活が `down` になります)。
  ```json
  {"service": "embedding", "url": "http://127.0.0.1:6900", "id": "bge", "group": "gpu1", "model": "bge-m3"}
  ```
  ポート 6900 は、`deploy/ai-services.json` の `embedding` の行です (`ai-embedding` は 127.0.0.1 のその口で待ち受け、口を替える設定はありません。セットアップの `SEARXNG_PORT` の重なりの検査も、ここから取ります)。
- `--if-empty` を付けると、表に行が 1 つでもあるときは何もしません (セットアップが最初の表を 1 回だけ入れるため。ファイルは読み、形が違えば断ります)。
- 行の API キーは `router.db` に平文で入ります (AI-Router が行を呼ぶときに使う)。`capabilities` を含めて、API の答えには出しません。

### bundles set

同じモデルとして束ねる行の組を、**まるごと置き換えます**。形は `ai_router_core::llm_bundles::ModelBundle` です。**束を持つのは AI-Router だけ**で (`router.db` の `bundles`)、ここと管理画面が編集の入口です。呼び手は束を編集せず、名前で「選ぶ」だけです (呼び手の用途の割り当ての値は、束の名前でも書けます)。

```json
[ { "id": "gemma4", "label": "Gemma 4", "members": ["local-gemma", "cloud-gemma"] } ]
```

`label` は省けます (メニューに出す名前。省くと `id`)。`id` は、行の id や別の束の id と重ならないこと (方針の `models` は行と束を同じ名前の空間で数えるため)。`members` は、表にある、`model` を持つ LLM の行です。同じ行を 2 回書くと 1 回にします。`[]` で束をなくします。表を取り込み直して束の行が消えたときは、取り込みのときに警告を出し、`capabilities` ではその行を数えません。

`ai_router bundles set` は R1 では `{"name", "rows"}` の形でした。R2 で型を替えたので、スキーマ (`bundles` の表) も替わっています。R1 で作った `router.db` は開くときに止まります。消して作り直してください。

## 一時的に無効にする (トークン・GPU グループ・行・束)

取り消したり消したりせずに、一時的に止めるための切り替えです ([disable-switches-2026-11-25.md](AI/prs/disable-switches-2026-11-25.md))。管理画面 (トークンの表と、モデルのツリーのペイン)・[管理の API](api/admin-api.md#41-一時的に無効にする-gpu-グループ行束-実装済み)・CLI のどれからでも切り替えられ、**次の要求から**効きます。動いている呼び出しは止めません。

- **トークン** (`token disable`・`PUT /admin/tokens/{id}/disabled`): 無効の間は、取り消したトークンと同じに `401 invalid_token` で断ります (ログの理由も同じ `refused_token`)。戻すと、同じ秘密がまた使えます。名前・方針は残り、無効の間も方針を変えられ、取り消せます。呼んでいる管理トークン自身は、管理の API からは無効にできません (`409 own_token`)。
- **GPU グループ・行・束** (`disable group|row|bundle`・`PUT /admin/disabled`): **行が無効** = その行の id か、その行の GPU グループが無効。LLM の行だけでなく、どの種類の行にも効きます。
  - **束**は、無効な行を除いた行から、いつもの決め方で選びます (前のターンの行が無効なら、ほかの行へ)。束の行が全部無効、または束自体が無効なら `503 model_disabled`。
  - **束に入っていない LLM の行**を名指しして、その行が無効なら `503 model_disabled` (代わりの行はありません)。
  - **サービスの行** (OCR・文字起こし・埋め込みなど) は、行の id で名指しして無効なら `503 model_disabled`。種類やモデル名で頼む (行を選ぶのはルーター) ときは、無効な行を候補から外し、無効な行しか無ければ `503 model_disabled`。
  - **高解像度化**はこの機械の GPU グループで動くので、そのグループが無効なら `503 model_disabled` (`GET /v1/engines` にも出しません)。
  - `model_disabled` には `Retry-After` を付けません (`model_down` の 5 秒で叩き続けないように)。方針で使えない名前は、無効でも `404 model_not_found` のままです (無効かどうかを漏らさない)。
  - `GET /v1/models`・`GET /v1/capabilities` は、無効なものを**消さずに `state: "down"`** と言います (呼び手のメニューや設定が揺れないように。`state` に値を足すと、古いクライアントが読めなくなるため)。束は、無効でない行があれば、その行の状態です。`GET /v1/engines` は無効な行を出しません。
  - 窓: 無効な行・束には窓を開けません (`503 model_disabled`)。開いている窓の行が無効になると、その窓での要求は `503 model_disabled` です。
  - 無効は `router.db` の表 `disabled` に、行の外で持ちます (グループは行の `group` の文字列でしかなく、表は丸ごと置き換わるため)。行の `rename` は無効を一緒に付け替え、表・束の置き換えで無くなった名前は一覧からも消えます。グループの名前の変更は表の置き換えなので、無効は引き継ぎません (管理画面は、無効のグループの名前を変えさせません)。束を管理画面で名前を変えて保存したときは、画面が新しい名前を無効にし直します。
  - 管理の操作 (ベンチマーク・アンロード・モデル一覧の取得・名前の付け替え) と死活の巡回は、無効な行にも今までどおり働きます。

## 死活

表のサーバー (サービスと URL の組。LLM は 1 モデル 1 行なので、同じサーバーは 1 回だけ) を、裏の巡回が 15 秒ごとに、まとめて 2 秒の待ちで調べます。要求の中では調べません。表は巡回のたびに読み直すので、取り込んだ行は次の巡回で `up` か `down` になります (それまでは `unknown`)。LLM は Ollama の `/api/version`・OpenAI 互換と Anthropic は `GET /models`、埋め込みの行は、この機械のサービス (`ai-embedding`) なら `/api/ai/status` (モデルを載せない。**`up` は「サービスが答える」の意味で、モデルが載っているかとは別です**: 下りていても `up`)・公開 API の行なら `GET /models`、そのほかの AI サービスは `/api/ai/status`、YuE2-Turbo は `/internal/load` です。別の機械のエンジンは、系統ごとに自分の道を読みます: `tts-wrapper` は `GET /health` (鍵が要らず、エンジンを起動しない。`{"ok": true}` なら上がり) と `GET /engines` (動いているエンジンと処理中の数。`busy`・`loaded` に写す。鍵を断られたらここで下がる)、`triposr` は `GET /status` (`model_on_gpu` が `loaded`)、`hyperflow` は `GET /api/status` (`running`・`queue` が `busy`)。どれも行の `api_key` を `X-API-Key` で、その行の URL にだけ送ります。`triposr` の行は、バックエンド自身が要求を開けているあいだ、`/status` が答えなくても down にしません。Web 検索の SearXNG (`[search] searxng_url`) は、表の行ではありませんが、同じ巡回で `/healthz` を調べます (`OK` なら `up`)。

## API

トークンは `Authorization: Bearer air_…` で送ります。Anthropic の SDK のために `x-api-key: air_…` も受けます (両方あれば `Authorization`)。

全ルートの表 (メソッド・道・要る系統・中身) と各ルートの要求・応答・エラー code・上限は [api/reference.md](api/reference.md#2-全ルート)、コピーして貼れる呼び方は [api/quickstart-for-agents.md](api/quickstart-for-agents.md)、管理の API は [api/admin-api.md](api/admin-api.md) にあります。この文書は、その実装の決め (選び方・順番待ち・設定) を書きます。

トークンが無い・違う・取り消し済み・一時的に無効は、どれも `401 invalid_token` です (`WWW-Authenticate: Bearer` つき)。ルーターに無い道も、トークンが無ければ 401 を返します (道を問い合わせて探せないように)。トークンがあって道が無ければ `404 not_found`。

**断られたトークンの数え**: トークンを断られた要求を、アドレスごとに数えます (繋いだアドレス。それが同じ機械のプロキシなら、プロキシが `X-Forwarded-For` に足した最後のクライアント)。1 分に 30 回を超えたアドレスは、その分の残りは、トークンの表を読まずに `429 auth_throttled` で断ります (ほかのアドレスと、静かなアドレスの正しいトークンは止まりません)。断ったことは、アドレス・理由の種類 (`no_token`・`refused_token`)・回数だけをログに出します (トークンも見出しも本文も出しません。洪水のときは最初の数件と、止まり始めた 1 件だけ)。認証の結果を覚えておく表は置きません: 取り消し・方針の変更が、次の要求から効くことを優先するためです。前に置く Caddy は、本文の大きさに 2 GB の上限を付けます。

### エラー

誤りは文でなくコードで返します。形は、OpenAI の SDK と Anthropic の SDK のどちらも自分の欄を読めるようにしてあります。

```json
{"type": "error", "error": {"type": "rate_limit_error", "code": "too_many_running", "message": "too_many_running"}}
```

`code` が判断に使う値で、`message` は `code` と同じです。`type` は状態から決めます (400・413・422 `invalid_request_error`・401 `authentication_error`・403 `permission_error`・404 `not_found_error`・429 `rate_limit_error`・503・529 `overloaded_error`・それ以外 (408・409・415・502・507 など) `api_error`)。429 と 503 の一部は `Retry-After` (秒) を付けます。管理の API だけは、方針・表・束が使えないとき、その理由を英語の文で `error.detail` に足します (`code` は `invalid_policy`・`invalid_token_request`・`invalid_endpoints`・`invalid_bundles`)。

`code` の全部の一覧 (状態・いつ・再試行してよいか) は [api/reference.md の「エラー code 一覧」](api/reference.md#4-エラー-code-一覧) にあります。各 `code` が出る場面の説明は、この文書の該当の節 ([クラスと上限](#クラスと上限)・[窓](#窓)・[作業ディレクトリと結果の記憶](#作業ディレクトリと結果の記憶)・[AI サービスの API](#ai-サービスの-api)・[ジョブ](#ジョブ)・[Web 検索](#web-検索-post-v1search)・[埋め込み](#post-v1embeddings)) にあります。

### GET /v1/models

トークンが使える LLM の行 (方針の `models` が id を挙げ、公開 API の行なら `external_providers` が `true`) と束 (名前を挙げたもの) を、どの束にも持たれていない行、束の順に返します。**束は呼び手には 1 つのモデル**で、項目は行と同じ形です (見分ける欄はありません)。束が持つ行は並びません ([bundle-is-one-model-2026-11-16.md](AI/prs/bundle-is-one-model-2026-11-16.md))。OpenAI の一覧と Anthropic の一覧の欄を 1 つにしてあるので、どちらの SDK でも読めます。

```json
{"object": "list", "has_more": false, "first_id": "local", "last_id": "gemma",
 "data": [{"id": "gemma", "object": "model", "type": "model", "created": 0, "created_at": "1970-01-01T00:00:00Z",
           "owned_by": "ai-router", "display_name": "Gemma 4", "state": "up", "external": false,
           "context_length": 8192, "images": false, "thinking": "toggle", "thinking_levels": ["low", "high"], "tools": true,
           "capabilities": {"server_tools": {"supported": true, "web_search": {"supported": true}, "code_execution": {"supported": false}}}}]}
```

`state` は `up`・`down`・`unknown`・`unavailable`。`external` は、公開 API の行か (束なら、使える行のどれかが公開 API か。送ったものが運用者のネットワークの外に出うる)。URL・グループ・鍵は出しません。

行の能力 (`context_length`・`images`・`thinking`・`thinking_levels`・`tools`) は、**その行の呼び出しが従うものと同じ**です。死活の巡回が、上と答えた LLM の行のサーバーに、モデルについて尋ねたもの (Ollama の `/api/show`・OpenAI 互換と Strata の `GET /v1/models`・llama-server の `/props`・Anthropic の `GET /v1/models/{model}`。モデルを引き込まず、読み込みもさせない。router mode の `/props?model=` は呼び出しの時も `autoload=false`) を、表の行と、欄ごとの決まりで合わせます。**管理者が表に書いた値 (窓・画像・思考) が常に先**で、空の欄だけサーバーの値を使います (sskrc/ai-router#5)。管理画面は空の欄にサーバーの値を「サーバーから取得」として出し、モデルを足すときは一覧が言う窓と画像を並べます。決まりは `llm-wire` の `LlmClient::abilities_of` の 1 か所で、互換 API の呼び出し (送る思考と深さ・使用量の窓) も同じ決まりで読みます。画像の付いた要求をその行 (束なら、受けた行) が断るか (`400 images_not_supported`) も、ここの `images` で決めます: `false` なら断り、無ければ試します。

| 欄 | 決まり |
| --- | --- |
| `context_length` (窓) | 表の値。無ければ: Ollama はモデルの窓を `AI_OLLAMA_NUM_CTX_MIN`〜`MAX` (既定 8192〜32768) に収めたもの (モデルが言わなければ上限。呼び出しが `num_ctx` に送るもの)。OpenAI 互換は一覧の `meta.n_ctx` (無ければ vLLM の `max_model_len`) → `/props` の `n_ctx` (0 は無視) → router mode の一覧の `status.args` (`--ctx-size ÷ --parallel`、`--kv-unified` なら割らない、学習時の長さで頭打ち)。一覧の `context_length` (学習時の長さ) は使わない。Anthropic はモデルの `max_input_tokens`。Strata は一覧の `meta.n_ctx`、無ければ `max_input_tokens` |
| `images` | 表の値。無ければサーバーの答え (Ollama の能力・一覧の `architecture.input_modalities` に `image`・llama-server の `modalities.vision`・Anthropic の `image_input`) |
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

`capabilities` の `rows` (LLM の行。束も 1 行) にも、同じ欄が同じ値で出ます (同じ関数から取ります。サーバー側の道具は `web_search` の真偽)。

サブエージェントを走らせる呼び手 (チャットサーバー) は、子に渡す行と束を、ここと `capabilities` から選びます: 死活 (`state`)・画像・思考と深さ・窓・ツール・公開 API か (`external`)。ルーターはどの行にも要求の `tools` を渡します。`tools` が `false` の行に渡すと、Ollama は断り (`502 upstream_refused`)、llama-server は受けますが、雛形がツールを扱わないので呼び出しは期待できません。

### POST /v1/chat/completions・POST /v1/messages

`model` に行の id か束の名前を書きます。受けた形をルーターの中の形 (`LlmClient` が取る形) に読み、選んだ行の API (Ollama・OpenAI 互換・Anthropic) で送り、返事を、受けた形に書き直します。OpenAI で受けて Anthropic の行へ、Anthropic で受けて Ollama の行へ、どの組み合わせも通ります。

- **ツール**: `tools` の定義はそのままモデルに渡し、モデルの呼び出し (`tool_calls`・`tool_use`) はそのまま返します。ルーターは呼び手のツールを動かしません。結果は呼び手が次の要求で返します。動かすのは、Anthropic の形の要求が宣言したサーバー側の `web_search` だけです ([サーバー側の `web_search`](#サーバー側の-web_search))。
- **画像**: `data:` の URL (OpenAI の `image_url`)・base64 (Anthropic の `image` ブロック)。ルーターは、呼び手が指した別の URL を取りに行きません。
- **ストリーム**: OpenAI は `chat.completion.chunk` と `data: [DONE]` (`stream_options.include_usage` を付けると、最後に使用量)。Anthropic は `message_start` から `message_stop`。道具の呼び出しは、引数が全部そろってから、本文のあとに 1 つずつ出ます (引数の途中は流れません。Ollama の行は呼び出しを丸ごと 1 回で渡すので流しようがなく、OpenAI 互換・Anthropic の行の引数の断片は `LlmClient` が溜めて 1 つにしてから渡します。見送った理由は [llm-call-options-2026-11-01.md](AI/prs/llm-call-options-2026-11-01.md))。呼び手が切れると、行への呼び出しも止まり、枠と同時実行の数は返ります。
- **思考**: OpenAI で受けたときは `reasoning_content` に出します。`reasoning_effort` は `none` で切り、ほかは深さにします。Anthropic では `thinking` が `enabled`・`adaptive` のときだけ思考を頼み (`disabled` と無指定は切る。ただし切れない行は考える)、`output_config.effort` を深さにします。
  - Anthropic の行の思考は、署名ごと、来たとおりに返します。呼び手がそれを次の要求に付けて返すと、同じ行に署名のまま届きます。ストリームでは、署名が全体のあとに分かるので、思考のあとの本文は署名まで待たせて出します (思考の本文は流れます)。
  - 思考を作った行と別の行が要求を受けるときは、前の思考を外して送ります (行ごとに結び付く署名なので)。作った行は、束の前の行で、ルーターがトークンの利用者 (`X-AI-End-User`。無ければトークン) と束ごとに、行が答えたあとで覚えています (再起動で忘れます。件数でも忘れます: トークンごとに 1024 件までで、超えるとそのトークンの中で一番長く使われていないものから。ほかのトークンの分は消えません。忘れたときは思考を送ります)。思考は、覚えている行が要求を受けるとき (何も覚えていないときも) だけ送り、ほかの行が受けるときは前の思考を外します。呼び手はこれを知らされず、行を指定もできません。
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
  - Anthropic の新しいモデルの一部は、強いる `tool_choice` (`any`・`tool`) を 400 で断ります。ルーターは断らずに送り、行のサーバーの 400 は `502 upstream_refused` になります。
- **応答のヘッダ**: `X-AI-Class` (どのクラスで受けたか)。ストリームでも、最初のバイトの前のヘッダに付きます。チャットの応答には `X-AI-Row` は付きません (束も行も、答えた行は言いません)。応答の `model` は、呼び手が書いた名前 (束なら束の名前)。
- **利用者の名**: `metadata.user_id` (Anthropic)・`user` (OpenAI) は、`X-AI-End-User` と同じ名として読みます ([拡張の見出し](#拡張の見出し))。名として使えない値は、断らずに読み飛ばします。行のサーバーには送りません。`metadata` のほかの欄は読みません。
- **終わり方** (`finish_reason`・`stop_reason`) は、行が言ったとおりです。長さで切れたら `length`・`max_tokens`、止め文字に当たったら `stop`・`stop_sequence`、断ったら `content_filter`・`refusal`。そうでなく道具の呼び出しがあれば `tool_calls`・`tool_use`、なければ `stop`・`end_turn`。行が何も言わなかった (呼び手が止めた) ときも、この最後の 2 通りです。

#### 束と行の選び方

- **束は呼び手には 1 つのモデルです。中の行は見えず、名指しもできません。** 束が持つ行の id を `model` に書くと、知らない名前と同じ `404 model_not_found` です ([bundle-is-one-model-2026-11-16.md](AI/prs/bundle-is-one-model-2026-11-16.md))。
- 行を名前で呼ぶと、その行。束を呼ぶと、落ちていない行のうち、**前にそのトークンの同じ利用者 (`X-AI-End-User`。無ければ本文の `user`) が同じ束で使った行の枠が空いていればそれ**、空いていなければ、枠が空いていて、グループの仕事が少ない行 (同じなら束の中の順)。要求の間は替えません。
- **行の枠** (`max_parallel`) は、`ai_router_core::llm_slots` が配ります。2 段で順に回します。**トークンの間**では、待っているトークンのうち、その行の枠を最後にもらったのが一番前のトークンへ。**トークンの中では利用者** (`X-AI-End-User`) の間で同じように回し、同じ利用者の中は届いた順です。トークン A が 3 件待っているところへ B の 1 件が来ると、B は A の 2 件目より先に走ります。A の利用者 alice が 2 件待っているところへ bob の 1 件が来ると、bob は alice の 2 件目より先に走ります。利用者を何人名乗っても、トークンの取り分を分けるだけで、ほかのトークンの順番は変わりません。
- 1 つの行で待てるのは 32 件までで、超えると `429 queue_full`。待つのは最長 600 秒で、過ぎると `503 rows_busy`。
- 行のモデルへの呼び出しは、流れる (stream) なら、モデルのサーバーが 600 秒なにも送らないと切ります (答えの頭の前も、流れの途中も。1 バイトごとに数え直す)。流れ続ける答えは、長くても切りません。流れない呼び出しは全体で 600 秒です。行の失敗は、要求そのものの断り (`408`・`429` を除く 4xx) が `502 upstream_refused`、黙ったのが `502 upstream_silent`、残りが `502 upstream_error` です (v0.11.1)。
- 管理者が一時的に無効にした行 (その GPU グループごとを含む) は選びません。束は残りの行で動き、残りが無ければ `503 model_disabled` です ([一時的に無効にする](#一時的に無効にする-トークンgpu-グループ行束))。

#### 拡張の見出し

多くの利用者の会話を 1 つのトークンで中継する呼び手 (チャットサーバー) のための、要求の 2 つの見出しと応答の見出しです ([chat-product-split-r-2026-11-07.md](AI/prs/chat-product-split-r-2026-11-07.md))。どれも任意で、無い要求は今までどおりに扱います。標準の SDK は、見出しを足すだけで使えます (OpenAI は `extra_headers`、Anthropic も `extra_headers`)。Rust の呼び手は、見出しの綴りと組み立てを `ai_router_client::extensions` (綴りの定数・`Extensions { class, wait_events }.headers()`・応答の `answered_row`・待ちの知らせを読む `Wait::of`・クラスの綴り `class_name`/`class_of`) から読み、Anthropic の形の互換 API を呼ぶときは `llm_wire::anthropic_compat::send_message` に `MessageCall` の見出しとして渡します (`llm-wire` は AI-Router の見出しの綴りを持ちません)。AI-Router 自身も、綴りをこの `extensions` から読みます (番人 `the_router_spells_no_extension_of_its_own`)。

| 見出し | 値 | 既定 | 中身 |
| --- | --- | --- | --- |
| `X-AI-End-User` (要求) | 利用者の名。前後の空白を除いて 1〜256 文字、制御文字なし (`/` は使える)。見出しは ASCII だけ (ほかの文字は本文の欄で) | 無し (トークンそのもの) | 行の枠の順番を、トークンの中で利用者ごとに回す。束の前の行も利用者ごとに覚える。OpenAI の `user`・Anthropic の `metadata.user_id` も同じに読み、見出しが先。見出しの名が使えなければ 400 だが、**本文の欄の使えない値 (空・257 文字以上・文字列でない・制御文字) は、名乗り無しとして読み飛ばす** (標準のクライアントが自分の決まりで埋める欄なので)。名は権限を変えず、ログにも応答にも出さず、行のサーバーにも送りません |
| `X-AI-Wait-Events` (要求) | `1` か `0` | `0` | `1` のストリームの要求は、待つ間の様子を知らされます: 行の枠 (`slot`。2 秒待つと前に何件あるか、件数が変わるたびにまた)・GPU の順番 (`queue`。モデルを切り替える待ち)・モデルの読み込み (`loading`)。各 stage の待ちが終われば `done: true` を 1 回知らされます。検索のあとの段で待つときも知らされます。ストリームでない要求では何もしません。付けない要求の流れは変わりません |
| `X-AI-Row` (応答) | 答えた行の id | 埋め込みと AI サービス (ocr・tts など) の応答だけに付く。チャットの応答には付かない | 誤りの応答には付かない |

待ちの知らせの中身は、両方の形で同じ JSON です。`stage` は待っているもの (`slot`・`queue`・`loading`)、`ahead` は先に進む呼び出しの数 (`0` は次。`loading` には付かない)、`done` はその stage の待ちが終わったか。

```json
{"type": "ai_router_wait", "stage": "slot", "ahead": 2, "done": false}
{"type": "ai_router_wait", "stage": "slot", "ahead": 0, "done": true}
{"type": "ai_router_wait", "stage": "queue", "ahead": 1, "done": false}
{"type": "ai_router_wait", "stage": "queue", "done": true}
{"type": "ai_router_wait", "stage": "loading", "done": false}
{"type": "ai_router_wait", "stage": "loading", "done": true}
```

`queue` と `loading` は GPU グループの表から出します。別のモデルが使っている間は `queue`、その前のモデルを下ろしている間と、表に無かったモデルが読み込まれる間 (最初の言葉まで) は `loading` です。ルーターが再起動した直後に、サーバーが既に載せているモデルを呼ぶと、短い間 `loading` が出ることがあります。音・画像の同期の API には出来事の流れが無いので、これらは出ません。

書き方は、各形のストリームの文法を壊さないものにしてあります。

- **OpenAI** (`/v1/chat/completions`): SSE の**コメント行** `: ai_router_wait {…}`。OpenAI のストリームは `data:` の 1 つ 1 つが chunk で、OpenAI の SDK は名前の付いた出来事も chunk として呼び手に渡してしまうため、コメントにしました。SSE の読み手はどれもコメント行を読み飛ばします。
- **Anthropic** (`/v1/messages`): 出来事 `event: ai_router_wait` と `data: {…}`。Anthropic の API は出来事の種類を足すことがあり、SDK は知らない名前を読み飛ばします。

公式の Python の SDK (`openai` 2.48・`anthropic` 0.125) が、どちらの知らせも読み飛ばし、返事を同じに読むことを手で確かめました (2026-11-07。OpenAI の形に名前の付いた出来事を置くと、SDK が壊れた chunk を渡すことも)。試験 (`apps/backend-rs/router/src/completion/tests/extensions.rs`) は、SDK の読み方をまねて同じことを見ます。

**書いている呼び出しの知らせ** (v0.16.0、[tool-draft-events-2026-12-21.md](AI/prs/tool-draft-events-2026-12-21.md)): Anthropic の形の要求が道具に `eager_input_streaming: true` を付けると、モデルがその道具の呼び出しを書いている間、出来事 `event: ai_router_tool_draft` が流れます。中身は数だけです。

```json
{"type": "ai_router_tool_draft", "index": 0, "tool": "write_file", "target": "/a.md", "lines": 12, "bytes": 340}
```

- `index` は段の中の呼び出しの番号 (行が付けたもの)、`lines` と `bytes` はそれまでに書いた引数の文字列の改行の数とバイト数です。`target` は、引数の `target`・`path`・`file` の値を読み終えてから付きます。
- 引数そのものは流しません。呼び出しは今までどおり、段の終わりに丸ごと出ます (行の答えを読み終えてから、呼び出しの id と引数を決めるため)。
- 1 つの呼び出しにつき 1 秒に 4 回までに間引きます。行が引数を断片で流さないとき (Ollama の形など) は、出ないか、終わりに 1 回だけです。
- Anthropic の行には、同じ道具に `eager_input_streaming` を付けて送ります。OpenAI の形の要求には、付ける標準の欄が無いので出ません。
- Rust の呼び手は `ai_router_client::extensions::Draft::of` で読みます (`llm_wire::anthropic_compat::send_message` は、知らない出来事を `ReplySink::other_event` に渡します)。

**失敗の形**: 知らせを 1 つでも出したあとは、状態 200 とヘッダはもう送ってあります。そのあと枠を待ちきれなかった (`rows_busy`)・モデルを載せられなかった (`model_busy`)・行が失敗した (`upstream_error`) ときは、その形のストリームの誤りの出来事で言います (OpenAI は `data: {"error": {…}}` と `data: [DONE]`、Anthropic は `event: error`)。知らせを出していなければ、今までどおり HTTP の 503・502 です。見出しの値が使えないときは、待つ前に 400 (`invalid_end_user`・`invalid_wait_events`) で断ります。どの誤りも名や行の名前を言いません。

#### クラスと上限

- 要求のクラスは、ヘッダ `X-AI-Priority` (`interactive`・`user_job`・`batch`)、OpenAI 互換の `service_tier: "flex"` (`batch`)・`"priority"` (`interactive`) の順に読みます。無ければ、トークンの `default_class`。トークンの `max_class` より急なものは、`max_class` に下げて受けます (断らない。受けたクラスは `X-AI-Class`)。
- トークンごと・クラスごとの**同時に走る要求の数** (`concurrency`) を超えると `429 too_many_running` (`Retry-After: 1`)。数えるのは、行の枠を待っている間も含みます。
- トークンごとの**1 分あたりの要求の数** (`rate_per_minute`) を超えると `429 rate_limited` (`Retry-After` は次の 1 分までの秒)。数えるのは、互換のチャット API・埋め込み・AI サービスの API (文字起こし・読み上げ・画像の生成・OCR・顔・CLIP)・ジョブの作成 (`POST /v1/jobs`)・`POST /v1/search`・窓を開く要求 (`POST /v1/windows`) の 1 回ずつです。窓の更新と返却は数えません。サーバー側の `web_search` の検索も 1 回ずつ数えます (超えた検索は `too_many_requests` の失敗のブロックで、その次の歩がその要求の最後)。
- サーバー側の `web_search` を宣言した要求は、**1 つでモデルを最大 10 回呼びます** (検索の間の歩)。1 分の回数は、要求の始めの 1 回と検索の回数だけを数え、歩の数は数えません。`max_uses` を超えた呼び出しと入力の悪い呼び出しは、検索をせず 1 分の回数も使わないので、この 10 歩の上限だけで縛ります。
- 数はプロセスの中にあり、再起動で 0 に戻ります。
- `batch` の要求は、窓の外では受けません (`429 window_required`、`Retry-After: 5`)。窓の下では、同時実行の数の上限と、窓の同時件数の両方に収まる分だけ受けます。

#### サーバー側の web_search

Anthropic の形の要求 (`POST /v1/messages`) が `tools` に Anthropic の Web 検索のツールを標準の形で宣言すると、AI-Router が検索を動かします (段 W2。方針は [ai-router-web-search-2026-11-07.md](AI/plan/done/ai-router-web-search-2026-11-07.md) の §2、記録は [ai-router-web-search-w2-2026-11-07.md](AI/prs/ai-router-web-search-w2-2026-11-07.md))。Claude Code などのエージェントの CLI は、この宣言を出します ([エージェントの CLI を向ける](#エージェントの-cli-を向ける))。宣言しない要求は今までどおりです。OpenAI の形 (`/v1/chat/completions`) には、標準のサーバー側の検索の道具が無いので、ありません。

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
- **ストリーム**: `server_tool_use` は、`content_block_start` (`input: {}`)・`input_json_delta` (引数を 1 つにまとめて)・`content_block_stop`。検索の間は止まり、結果は `content_block_start` に丸ごと入れて `content_block_stop`。`index` は通しの番号です。`message_delta` の `usage` (要求の全部の歩の和) に `server_tool_use` が入ります。`message_start` の `input_tokens` は、行が返事の前に読んだ量を言ったときだけ 1 歩目のその値で (Anthropic の行)、ほかは 0 です。残った検索の結果がモデルより先に出る続きの要求でも 0 です。正しい値は `message_delta` のほうです。待ちの知らせ (`X-AI-Wait-Events`) は、検索のあとの歩の待ちも、その歩のモデルの呼び出しの前に知らせます。呼び手が切れると、検索もモデルの呼び出しも止め、同時実行の数と枠を返します。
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
- 形: URL に使える base64 (詰め物なし) で、版の 1 バイト (`1`)・12 バイトの乱数 (nonce)・ChaCha20-Poly1305 で封じた結果 (タグ 16 バイトを含む)。鍵は `router.db` の秘密 `content_key` (はじめて要るときに作る 32 バイト) から、この用途だけのために HKDF-SHA256 で作ります 。トークンの id と `server_tool_use` の id は、暗号文に書かずにタグが守る値 (AAD) に入れます。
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

**Open Design** は、手元のコーディングエージェントの CLI (Claude Code・Codex・Cursor Agent・Gemini CLI・OpenCode・Qwen Code・GitHub Copilot CLI) を見つけて、生成のエンジンとして動かします。CLI が無ければ、利用者の鍵で Anthropic の API に落ちます ([調査](AI/research/done/web-search-for-callers-2026-11-07.md)の §1)。自前のエージェントを持つので、AI-Router のチャットの組み込み先 (RAG-System のチャットの側の話) ではありません。AI-Router を使うなら、Open Design が動かす CLI を、上の形で AI-Router に向けます。Claude Code なら `ANTHROPIC_BASE_URL` と `ANTHROPIC_AUTH_TOKEN` です。**Open Design の側で、その環境変数をどう渡すかは確かめていません** (Open Design を動かしていないため。設定の名前は書きません)。Codex など OpenAI の Responses API を使う CLI は、AI-Router がその API を持たないので、つなげません ([方針](AI/plan/done/ai-router-web-search-2026-11-07.md)の §2 の「OpenAI 互換」)。

### POST /v1/embeddings

OpenAI の埋め込み API です。系統 `embedding` の行を呼びます。行は、この機械の `ai-embedding` (BGE-M3 を、`llama-server --embedding` を子に持つ Rust のサービスで動かす。`/api/ai/{status,load,unload,about}` を話し、ほかの AI サービスと同じ規則で載せ下ろしされる) か、公開 API (OpenAI など) です。方針の `services` に `embedding` が要ります。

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
- 応答のヘッダ `X-AI-Row` (答えた行の id)・`X-AI-Class` が付きます。

**順番**: llama-server は `--parallel 1` で、届いた順にしか処理しません。1 回に何千件も送ると、検索の 1 件の問い合わせが全部の後ろに並びます。AI-Router は手前に、サーバーごとの待ち列を置きます (行の URL ごと。同じサーバーを指す行は 1 つの列を分けます)。

- 件数の多い要求は、**16 件ずつ**に切ってサーバーへ送り、1 バッチごとに列の枠を取り直します。枠は、急なクラス (`interactive` → `user_job` → `batch`) が先で、同じクラスの中はトークンが順に回ります (`ai_router_core::llm_slots`、チャットの行の枠と同じ列です)。そのため、`batch` の大きな要求の途中に来た `interactive` の問い合わせは、いま走っているバッチの終わりに走り、大きな要求の残りはその後に続きます。
- 同時に走る呼び出しの数は、行の `max_parallel` (既定 1)。`ai-embedding` は子を `--parallel 1` で動かすので、1 のままにします (上げても、子の中で順に待つだけです)。
- 1 バッチの枠を待つのは最長 600 秒で、過ぎると `503 model_busy`。
- `batch` は、チャットと同じく窓の下だけです (`X-AI-Window`)。窓は `{"work": {"row": "<行の id>"}}` で頼みます。窓は、同じグループにモデルの部屋があるときに出ます。使用中の別のモデルがあって部屋が無いときは、ほかのモデルの窓と同じに `204` です (呼び手は頼み直します)。窓が出ても、モデルは窓の下の**最初の要求**で載るので、その 1 件は数秒遅れます。

**モデルの載せ下ろし**: 埋め込みのモデルは、ほかのモデルと**同じ規則**で動きます (ai-worker・whisper・Ollama と同じ順番待ちの表に、使うときだけ載ります)。

- **使うときに載せる**: `ai-embedding` が、最初の `/v1/embeddings` (か `/api/ai/load`) で `llama-server` を子として起こします。モデルを載せて答えるまで数秒かかるので (冷たい起動。2〜3 秒の見込みで、本物のユニットでの計測はまだです)、下りたあとの最初の 1 件 (検索の問い合わせなら、その最初の 1 件) が遅れます。2 件目からは載っているので、遅れません。
- **アイドルで下ろす**: サービスが自分の時計で、最後の要求から 600 秒 (`AI_EMBEDDING_MODEL_IDLE_TIMEOUT`、秒。0 以下で下ろさない。30 秒ごとに確かめる) 使われないと子を止めます。進行中の要求があれば下ろしません。
- **別のモデルが部屋を要るとき**: 順番待ちが `POST /api/ai/unload` を送ります。使用 (呼び出しの間・窓) があるあいだは下ろさず、使っていないモデルは、最後に使ったのが古い順に下ろします。`unload` は進行中の要求が終わるのを待ってから子を止めます。
- **大きさは測った値**: 設定の定数はありません。10 秒ごとの巡回が `GET /api/ai/status` の `vram_bytes` (載っているときだけ。子の `llama-server` が使っている量) を読み、予算 (量 − 余白) の中で、ほかのモデルと同じに数えます。下ろしたあとも見た大きさは覚えます。ルーターを再起動したあとも、前の run が見た大きさが見積りとして残ります (下の「見た大きさは再起動をまたぐ」)。このホストで BGE-M3 (Q8_0・`-c 8192 -b 8192 -ub 8192`・全層 GPU) の `llama-server` が使った量は約 740 MiB でした。
- **サービスが自分で下ろしたとき**: 巡回が `loaded: false` と読んだ行は、使用が無ければ表から外します (そのモデルが載っているという数え方が残らない)。状態を読んでいる間に使われた行は外しません。
- **同じ待ち**: 使用の順番待ちは、ほかのモデルと同じ列に並び、待つのは最長 `model_wait` (600 秒) で、過ぎると `503 model_busy` です。使用は、画面 (`/admin/arbiter`) の使っている数に出ます。
- **CPU で動かすとき**: `AI_EMBEDDING_NATIVE_GPU_LAYERS` を 0 にし、行を **GPU のグループとは別の、CPU のための自分だけのグループ** (`group`) に置きます。GPU を使わないので `vram_bytes` は無く、GPU のグループの予算に入らず、GPU のモデルを待たせません。GPU のモデル (チャットなど) と同じグループに置くと、大きさ不明として 1 つずつの扱いになり、検索のたびにチャットのモデルが追い出されます。

### 埋め込みを常駐から外したこと (呼び手への影響)

埋め込みのモデルは、2026-11-15 まで、順番待ちに常駐として載り (下ろされず、予算から先に引かれ)、`llama-server` はユニットの起動から動いていました。今は、ほかのモデルと同じ規則です ([埋め込み](#post-v1embeddings))。呼び手 (RAG-System など) が知っておくことは次のとおりです。**Release は要りません**。

- **呼び方は変わりません**: URL・トークン・`POST /v1/embeddings` の形・`X-AI-Window`・`GET /v1/capabilities` の形 (`ai-router-client`・`ai-contract` の型も同じ) は、そのままです。
- **アイドルのあとの最初の 1 件が遅れます**: 最後の要求から 600 秒たつか、別のモデルに部屋を譲ったあとの最初の `/v1/embeddings` は、子の起動とモデルの読み込みの分 (数秒の見込み) だけ遅れます。検索の問い合わせ (`interactive`) なら、アイドルのあとの最初の 1 件だけです。呼び手の時間切れは、数秒より長く取ってください。先読みの API はありません (遅れを減らすなら `AI_EMBEDDING_MODEL_IDLE_TIMEOUT` を長くします)。
- **窓が、部屋が無いとき出ません**: 埋め込みの行の窓 (`{"work": {"row": …}}`) は、ほかのモデルの窓と同じに、同じグループで別のモデルが使用中で部屋が無いとき `204` です。今までは常駐なので、いつもすぐ出ていました。呼び手は、`204` なら頼み直す作りのはずです (チャットの窓と同じ)。
- **`up` の意味**: `capabilities` の行の `state` の `up` は「サービスが答える」で、モデルが載っているかは言いません。下りていても `up` です (今までも `loaded` は出していません)。
- **型**: 管理の `GET /admin/arbiter` の `ModelSnapshot` (`@sskrc/ai-router-types` の `./arbiter`) から `resident` が消えました。管理画面が読む型で、呼び手のアプリは使いません。
- **設定**: `[arbiter] embedding_mb` は消えました (サイズは実測。`deny_unknown_fields` なので、設定に残っていると AI-Router が起動しません。設定から消してください)。行の `api_key` は、この機械の埋め込みの行からは落ちます。環境の `LLAMA_CPP_EMBEDDING_SERVER_*`・`AI_EMBEDDING_NATIVE_BIN` は読みません。

### 順番待ち (GPU)

LLM の呼び出しは、行の枠を取ったあと、**その行のモデルの使用**を `ai_router_core` の順番待ち (`arbiter`) から取り、呼び出しの間だけ持ちます (ストリームが終わるまで)。規則は方針 §3 のとおりです。

- 載っているモデルはすぐ使えます。別のグループのモデルとは待ち合いません。
- 使っている呼び出しがあるモデルは、ほかのために下ろしません。同じグループの別のモデルが要るときは、空くまで、クラスの順 (同じクラスは到着順) で待ちます。待つのは最長 600 秒で、過ぎると `503 model_busy` です。
- 公開 API の行 (OpenAI・Anthropic など) は GPU を使わないので、使用を取りません。
- 下ろすのは、順番待ちが持ち主として渡された操作 (`ai_router_core::gpu_group::EndpointEvictor`): Ollama はそのモデルだけ `keep_alive: 0`、AI サービスは `/api/ai/unload`、llama-server の router mode の行 (`router_mode` が真の `openai` 行) は `POST /models/unload`、`strata` 行は `POST /v1/unload` (行の URL が llama-swap なら `POST /api/models/unload/<行の model>`。何が載っているかも `/health` でなく `GET /running` で読む。sskrc/ai-router#21)、別の機械のエンジンは系統ごとの道 (`tts-wrapper` は `POST /unload`・`triposr` は `POST /unload`・`hyperflow` は `POST /api/offload`)。`router_mode` が無い `openai` 行は何も送りません ([ai-features.md](ai-features.md))。
- **VRAM の予算**: グループの量が分かり、載せるモデルの大きさも分かるときは、予算 (量 − 余白) に入るだけ同じグループに一緒に載せます。入らなければ、使っていないモデルを、最後に使ったのが古い順に、入るまで下ろします。分からないとき (量が分からない・大きさを一度も見ていない) は、今までどおり 1 つずつです。
  - 量: `[groups.<名前>]` の `vram_mb`、または `gpu_index` を `nvidia-smi --query-gpu=index,memory.total` で読む。どちらも無く、グループが AI-Router と同じ機械の (127.0.0.1 の) サービスのもので、GPU が 1 枚なら、その GPU。ほかのグループは、書かなければ分からないままです。
  - 大きさ: 10 秒ごとの巡回が、Ollama の `/api/ps` の `size_vram`、AI サービスの `/api/ai/status` の `vram_bytes` (モデルを載せているときだけ。ai-worker・whisper・埋め込みのサービスが返す。そのプロセスが使っている量) を読みます。見た大きさは、モデルを下ろしたあとも、次に載せるときの大きさとして覚えます。
  - **見た大きさは再起動をまたぐ (観測が来るまでの見積り)** ([embedding-not-resident-e7-2026-11-15.md](AI/prs/embedding-not-resident-e7-2026-11-15.md)): 巡回が見た大きさは `<data_dir>/model-sizes.json` に書き、起動のときに読み戻して、**まだサーバーが大きさを言っていないモデルの見積り**にします。ルーターはセットアップのたびに再起動するので、これが無いと、再起動の直後の最初の検索の埋め込みは、大きさ不明として、使用中のチャットの呼び出しが終わるまで待ちました (最長 `model_wait`。両方の大きさが分かれば、予算に入るので待たずに一緒に載ります)。読み戻した値は**見積りでしかありません**。サーバーが大きさを言えば必ずそれに替わり、見積りが見た値を上書きすることはありません。`router.db` の表ではなく別のファイルなのは、失っても困らない控えだからです (`router.db` はスキーマが違うと起動を止めます)。形の違うファイル・壊れたファイルは使わず、次の書き込みで作り直します。移すコードはありません。
    - 行は `ModelKey` (グループ・サービス・モデル) ごとに、大きさ・見た時刻・**識別** (サーバーの URL と、サーバーが名乗るモデル。AI サービスは状態の `model`、Ollama は行のモデル名) を持ちます。サーバーが今別のモデルを名乗っている (モデルのファイルを替えた・別の機械へ移した) 見積りは、すぐ取り下げ、そのモデルは大きさ不明 (1 つずつ) に戻ります。
    - 読み戻すのは、大きさが 1 MiB 以上 1 TiB 以下で、見た時刻が 30 日以内の行だけです (0・負・巨大・数でない値・未来の時刻は読み戻しません)。読み戻さなかった行は、次の書き込みでファイルから消えます。表から行が消えたモデルと、30 日見なかったモデルの行も消えます (表を読めなかったときは何も消しません)。
    - 書くのは行が変わったときだけです (大きさ・識別が変わったとき、と、同じ大きさを見続けている行の時刻の更新が 1 日に 1 回)。巡回のたびには書きません。書き込みの失敗は警告で、動作は止めず、次の巡回でやり直します。
  - **サービスが自分で言う**: ai-worker・whisper・埋め込みのサービスは、`PrivatePIDs` のユニットや LXD のコンテナの中でも、自分のモデルの大きさを `vram_bytes` で言います。ドライバがプロセスを呼ぶ番号は、中のプロセスには分からないので、モデルを載せる要求の前後で `nvidia-smi --query-compute-apps` の一覧を比べ、**そのあいだに増えた 1 つのプロセス**を自分 (separator はモデルを子で動かすので、その子) として覚え、その量を答えます (whisper と埋め込みのサービスは子を起こす前後、ai-worker は `/api/ai/load` かモデルを載せる要求の前後)。同じ瞬間に 2 つ増えたとき (別のサービスが同時に載せた) は番号を決めず、`null` のままです。**言えないサービス (`nvidia-smi` が無い・番号が決まらない) のモデルは、大きさ不明として 1 つずつ載ります** (止まりはしません)。AI-Router は、ユニットの cgroup を覗くなど、外から測ることはしません (LXD の中では番号が合わないため)。
  - **高解像度化の大きさ**: 高解像度化は表の行ではなく、プログラムを 1 枚ごとに起動するので、サーバーが大きさを言いません。`[upscale] vram_mb` (既定 1536、見積もり) を、表の「`upscaler`」の大きさとして渡します。表に、この機械の行が 1 つも無くても、高解像度化が使えるなら、この機械の GPU のグループ (`local`) の予算 (量 − 余白) を付けます。
  - 余白 (`margin_mb`、既定 512) は、どのグループの量からも引きます。
  - **予算より大きいモデル**は、締め出さず、1 つずつ載せます。
  - 埋め込みのモデルも、ほかのモデルと同じに数えます (使うときだけ載り、アイドルと予算で下ろされ、大きさは `vram_bytes` です。[埋め込み](#post-v1embeddings))。

### 窓

裏の処理 (インデックス・定期実行) の呼び手は、やることの一覧を自分で持ち、AI-Router には「今この分だけ送ってよい」という許可 (窓) を求めます。データは窓をもらってから送ります。AI-Router に乗る裏の処理は、窓の数 × 同時件数に収まります。

```
POST /v1/windows
{"work": {"model": "gemma4"}, "pending": 12034, "oldest_age_seconds": 10800, "wait_seconds": 20}
→ 200 {"window_id": "win_…", "row": "gemma4", "class": "batch", "max_in_flight": 3, "lease_seconds": 60}
→ 204 (wait_seconds のうちに順番が来なかった。すぐもう一度頼む)
```

- `work` は `{"model": 行の id か束の名前}` (LLM。束なら、束の名前) か `{"row": 行の id}` (どのサービスの行でも)。方針の `models`・`services`・`external_providers` で見えるものだけです。`class` は書いても `batch` だけ。`wait_seconds` は最長 20 秒。応答の `row` は、呼び手が頼んだ名前 (`work.model` に書いた名前、または `work.row`) で、束の中のどの行に割り当てたかは言いません。窓の下で束の名前を呼ぶ要求は、AI-Router が窓の行へ回します。束が持つ行の id は、`work.model`・`work.row` のどちらに書いても `404 model_not_found` です。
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

**急ぎの要求が来たとき** (2026-11-29 から。`batch-preemption-2026-11-29.md`): `interactive` は `batch` の途中でも割り込みます。`user_job` は `batch` より先に並びますが、走っている `batch` の 1 件が終わるのを待ちます。`interactive` も `user_job` も、ほかの呼び出しを止めることはありません。

- **同じ行の枠**: 互換のチャット API (`/v1/chat/completions`・`/v1/messages`) で、枠が埋まっているときに `interactive` が来ると、枠を持っている `batch` の呼び出し (応答をまとめて返すもの) を止めます。止めた呼び出しは、`batch` の列の先頭に並び直して、あとでもう一度走ります。呼び手には知らせず、普通の答えを返します (止まっていた分だけ遅れます)。
- **同じグループの別のモデル**: `interactive` か `user_job` が別のモデルを待ち始めた時点で、窓は閉じ始めます。窓の更新を待ちません。呼び手が `yield` (`urgent`) を聞くのは、いままでどおり次の更新のときです。
  - `interactive` のとき: 窓の下で走っている呼び出しを止め、窓はモデルの使用をすぐに返します。止めた呼び出しは、自分でモデルの使用を取り直してから、もう一度走ります。モデルの使用は、急な要求の後ろで待ちます。
  - `user_job` のとき: 走っている呼び出しが終わってから、窓がモデルの使用を返します。
  - 窓が閉じ始めてから、呼び手が `yield` を聞くまでに送った要求は断りません。自分のモデルの使用を取り、急な要求の後ろで待ちます。`429 window_closing` を返すのは、呼び手が `yield` を聞いたあとだけです。
- 1 つの `batch` の手順を止めるのは 2 回までです。3 回目は、止めずに終わるのを待ちます (長い生成が、何度でも最初からやり直しになるのを防ぐため)。止めた回数は、ログの `a batch step made way for an interactive call` に出ます。
- 止めないもの: ストリームで返している呼び出し (返し始めた答えは取り消せない)、AI サービス (OCR・文字起こし・画像など。ai-worker は接続が切れても処理を続けるので、止めても GPU は空かない)、埋め込み (16 件ずつ枠を取り直すので、もとから区切りごとに割り込める)。
- 止められる `batch` の手順は、呼び手が答えをまとめて頼んでも、上流へは**ストリームで**送ります。答えは AI-Router が組み立て、呼び手にはまとめて返します。止めるときはストリームを閉じます。サーバーは閉じたストリームで生成をやめるので、止めた分の GPU が空きます。止められなくなった手順 (2 回止めたあと) は、頼まれたとおりにまとめて送ります。

**次に載せるモデルの選び方** (予算に入らず、同じグループに一緒に載せられないとき):

1. 載っているモデルの窓は、すぐ出ます。予算に入る (下ろさずに載る) モデルも、すぐ出ます。
2. 載せ替えが要るモデルは、ほかのモデルの窓が守られているあいだは待ちます。窓が守られるのは、最低の時間 (3 分) のあいだと、そのあとも呼び手に仕事が残っている (`pending` > 0) あいだで、上限の時間 (20 分) に達したら、ほかのモデルが待っているときに限り終わります。
3. 載せ替えを待つ需要の中では、**窓をもらったのが一番古いトークン**から (トークンが順に回る)。同じトークンの中では、件数と古さの得点 (`ln(1+件数) + ln(1+古さ(分))`) の大きい方。

需要は、呼び手が最後に言ってから 60 秒覚えます (窓を頼んだあと、204 でもう一度頼むまでの間も順番に数えるため)。

### 作業ディレクトリと結果の記憶

**AI-Router は呼び手のファイルを預かりません** (router-holds-no-files-2026-11-20.md)。`/v1/files` はありません。要求が終わったあとに、呼び手のファイルの中身・成果物は `router.db` にも `<data_dir>/files/` にも残りません。

- **作業ディレクトリ** `<data_dir>/files/tmp/`: 要求の間だけ。要求が運ぶファイル (文字起こしの録音・OCR・顔・CLIP の画像・ジョブの入力) を、受けるそばから書き、中身から種類を決め (`sniff`)、処理し、要求が終われば (切れたときも) 消します。ジョブが作る成果物も、ここで作って呼び手へ流し、1 つずつ流し終えたそばから消します。起動のときは `tmp/` を空にし、古い版が作った `blobs/` も消します。
- **席**: 要求の席 (`uploads_per_token`) は本文を読む前に取ります。1 つのトークンの要求が作業ディレクトリに持つ分は `spool_mb_per_token` まで、全体は `spool_mb` までで、超えると `429 uploads_busy` (`Retry-After: 5`)。`upload_idle_seconds` (既定 60 秒) の間なにも送らない要求は `408 upload_idle` で終え、席と領域を返します。1 回に受けるのは `max_file_mb` まで (超えると `413 file_too_large`)。multipart の部分は受けるそばから読み、部分の見出しは 1 MiB までしか持ちません (超えても終わらないなら `400 invalid_multipart`)。
- **種類は中身で決めます**: 先頭のバイトを見て、音声 (WAV・FLAC・MP3・Ogg・AAC・AIFF・MP4/M4A・WebM)・動画 (MP4・QuickTime・WebM)・画像 (PNG・JPEG・GIF・WebP・BMP・TIFF) だけを受けます。ほかは `415`。ファイル名と `Content-Type` は信じません。
- **結果の記憶 (memo)**: 文字起こし・OCR の結果は、中身の SHA-256 などを鍵に、トークンごとに覚え、同じものを作り直しません。覚えるのは結果の文字 (JSON) だけで、ファイルではありません。方針の `memo` が `true` のトークンだけ。覚える時間は `[files] memo_ttl_seconds` (既定 3600 秒)、全体は `memo_mb`。1 分ごとに期限の切れたものを消します。
- **ジョブの入力・出力**は [ジョブ](#ジョブ) を見てください。
- **`router.db` の形** (2026-11-20): `files`・`blobs`・`files_held`・`jobs` の表が無くなったので、スキーマが替わっています。前の形の `router.db` は開くときに止まります (`SchemaMismatch`)。ファイル (と `-wal`・`-shm`) を消して作り直してください (移すコードはありません。トークン・表・束も作り直しになります)。方針の欄も `files_bytes`・`files_ttl_seconds` から `jobs`・`memo` に替わり、古い欄を持つ方針は読めません。`[files]` の `total_mb`・`files_per_owner` も、書いてあれば設定が読めません。
- 中身はログに出しません。

### AI サービスの API

どれも、行の選び方・クラス・窓・同時実行数・順番待ちは、チャットや埋め込みと同じです。

- **行**: 要求の `model` (文字起こしと読み上げは欄、画像の読み取りは欄 `model`) は、行の `id`、なければ行の `model` の名前。書かなければ、トークンが使える、その系統の行のうち、死活が `up`、まだ見ていない、`down` の順で先の 1 つ。名前が表に無い・方針が挙げていない行は `404 model_not_found` (OpenAI の SDK で `model: "whisper-1"` と書くなら、行の `id` を `whisper-1` にする)。
- **クラス**: 独自の欄 `priority` (本文・multipart の欄)、なければ `X-AI-Priority`。`batch` は窓の下 (`X-AI-Window`) だけ。
- **順番**: 行の枠 (`max_parallel`、既定 1) をクラスの順・トークンが順に回る順で待ち、そのあと行のモデルの使用を取ります。AI サービスは 1 つずつしか受けないので、2 件目は、サービスに 409 で断られず、ここで待ちます (最長 600 秒、過ぎると `503 model_busy`)。
- **失敗**: エンジンが頼んだ値を `400`・`422` で、code を付けて断ったら `422 engine_rejected` と理由 (`error.detail`。エンジンの言葉を 300 字まで、URL・パスは `<removed>`)。それ以外の AI サービスの失敗は `502 upstream_error` (サービスの言葉は答えに出さず、ログに行の id とともに残す)。呼び手が切れると、サービスへの呼び出しも、画像の生成の job も止めます。
- 欄で受けて使わないもの (OpenAI の欄でサービスが取れないもの) は、`X-AI-Ignored` に名前を並べます。

#### POST /v1/audio/transcriptions

OpenAI の文字起こし。multipart で、録音は `file`。音声か動画なら何でも受けます (音声の取り出しと窓への区切りは whisper のサービスの中で、録音の長さによりません)。

| 欄 | 中身 |
| --- | --- |
| `model` | 行 (上) |
| `response_format` | `json` (既定・`{"text"}`)・`text`・`verbose_json` (`task`・`language`・`duration`・`text`・`segments[]` = `id`・`start`・`end`・`text`・`avg_logprob?`・`no_speech_prob?`、秒)・`srt`・`vtt`。ほかは `unsupported_response_format` |
| `language`・`prompt` | 言語コード・初期プロンプト。whisper のサービスへ渡します |
| `stream` | `"true"` で SSE (`transcript.text.delta` / `transcript.text.done`) で返します (`response_format` は `json` または `verbose_json` のみ) |
| `temperature`・`timestamp_granularities[]=word` | 読んで使いません (`X-AI-Ignored` で知らせます) |
| `priority` | クラス |

- 同じ録音 (中身のハッシュ) を、同じトークンが、同じ行で頼むと、サービスを呼ばずに前の結果で答えます。トークンごとに別で、方針の `memo` が `false` のトークンは覚えません ([結果の記憶](#作業ディレクトリと結果の記憶))。
- 録音は、受けながら仮置きの一時ファイルに書き、サービスへ送ったら消します。1 回に受けるのは `[files] max_file_mb` まで。multipart の読み方 (見出しを 1 MiB までしか持たない・文字の欄は 64 KiB まで・`upload_idle_seconds` の間なにも来なければ `408 upload_idle`) と一時の領域の上限 (`uploads_per_token`・`spool_mb_per_token`・`spool_mb`) は、[作業ディレクトリと結果の記憶](#作業ディレクトリと結果の記憶)のとおりです。

#### POST /v1/audio/speech

OpenAI の読み上げ。JSON `{"model", "input", "voice", "speed", "response_format", "priority"}`。`input` は 4,096 字まで (`input_too_long`)。エンジンが 1 回に取る 1,000 字を超える分は、文の終わりで切って順に読み、1 つの WAV に繋ぎます。`voice` はエンジンの声の `id` (無ければ先頭の声。ほかは `unknown_voice`)。`speed` は 0.5 から 2.0 (`invalid_speed`)。`response_format` は `wav` だけ (ほかの形は `unsupported_response_format`)。`pitch` (−1〜1)・`intonation` (0〜4)・`volume` (0〜4)・`pre_phoneme_length` と `post_phoneme_length` (声の前と後の無音、0〜5 秒)・`kana` (かな記法で読む。切らずに 1 回で送り、1,000 字を超えると `input_too_long`) は `tts-wrapper` の行だけの設定で、他の行では読み捨てて `X-AI-Ignored` に書き (範囲と既定は `GET /v1/engines` の `tts.params`)、範囲外は `invalid_pitch`・`invalid_intonation`・`invalid_volume`・`invalid_phoneme_length`、ラッパーが記法を読めなければ `422 invalid_kana` で、誤りの位置を `error.problems` に入れます ([api/reference.md](api/reference.md))。答えは `audio/wav` (PCM 16 bit。モノラルか、`tts-wrapper` の行ならステレオもある)。声の言語は、エンジンの声の一覧から付けます。

`tts-wrapper` の行 (VOICEVOX・COEIROINK) では、声の `id` は **`voicevox.<数>`・`coeiroink.<数>`** です (`GET /v1/engines` の `tts.voices` が出す。数は 10 桁までの整数で、符号・先頭の 0 は不可)。`voicevox.<数>` の形の声は、一覧に無くても形の検査だけで通してラッパーへ送ります (VOICEVOX は動いているときだけ一覧が分かり、一覧を聞くことが VOICEVOX を起動するため)。そのスタイルをラッパーが知らなければ `400 unknown_voice`、ラッパーのそのほかの失敗は `502 upstream_error` です。声のキャラクターごとの利用規約は、AI-Router は判断しません ([別の機械のエンジン](#別の機械のエンジン-tts-wrappertriposrtrellis2hyperflow))。

#### POST /v1/audio/accent-phrases・GET /v1/audio/voices/{id}/*

`tts-wrapper` の行だけの道です (sskrc/ai-router#23。ほかのエンジンの行は `400 accent_not_supported`・`404 not_found`)。形の詳細は [api/reference.md](api/reference.md#39-音声-v1audio)。

- **`POST /v1/audio/accent-phrases`** `{"input", "voice"}`: 文のアクセント句 (VOICEVOX の `AccentPhrase` の形)・同じ読みの記法 `kana`・読めない文字の `warnings`。VOICEVOX の声はモーラの高さと長さつき、COEIROINK の声は読みとアクセントだけ。ラッパーの `POST /kana` で読み、VOICEVOX の声は `/raw/voicevox/accent_phrases` でその声の高さと長さを足します。
- **`POST /v1/audio/speech` の `accent_phrases`** (`input` の代わり): 直したアクセント句で読み上げます。VOICEVOX の声は `/raw/voicevox/mora_data` (書いていない高さ・長さ) と `/raw/voicevox/synthesis`。COEIROINK の声は記法にして `/tts` (`kana: true`) で、効くのはアクセントだけ (送った高さ・長さは `X-AI-Ignored`)。
- **`GET /v1/audio/voices/{id}/icon`・`/portrait`・`/policy`**: 声のアイコン・話者の立ち絵 (PNG)・利用規約 (`{"voice", "policy", "license"}`)。VOICEVOX は `/raw/voicevox/speaker_info`、COEIROINK は `/raw/coeiroink/v1/speakers` と `/v1/speaker_policy`。読んだものは 64 MiB まで覚えます。
- `tts.voices[]` には `speaker` (話者名)・`style` (スタイル名)・`speaker_uuid` も出ます。

#### POST /v1/images/generations

OpenAI の画像の生成。JSON `{"model", "prompt", "n", "size", "response_format", "priority"}` と、エンジンの欄 `negative_prompt`・`seed`・`steps`。

- `prompt` は 4,000 字まで。`n` は 1 から 8 で、行の `max_images` (既定 4) まで。`size` は `"幅x高さ"` で、各辺は 64 から 4096 の 16 の倍数、行の `max_image_side` (既定 1024) まで。書かなければ 1024 (行の上限が小さければそれ)。行の上限を超えると `n_over_limit`・`size_over_limit`。
- 答えは `{"created", "data": [{"b64_json"}]}`。`response_format` は `b64_json` だけです (AI-Router は画像を預からないので、`url` は `400 unsupported_response_format`)。
- 画像は PNG で、中身を見て確かめます。エンジンが言った大きさと違う・PNG でない・失敗したときは `502`。
- `quality`・`style`・`background`・`output_format`・`output_compression`・`moderation`・`user` は読んで使いません (`X-AI-Ignored`)。

#### POST /v1/ocr・/v1/faces・/v1/clip/image・/v1/clip/text

AI ワーカーの API (`/api/ai/ocr`・`faces`・`embed`・`encode-text`) を、トークンと順番待ちの下に置いたものです。応答はワーカーの JSON のまま (座標は、送った画像に対する 0〜1 の比率: 画像を縮めて送るなら、呼び手は縮めた画像に対するものとして読む)。

| 道 | 要求 | 答え |
| --- | --- | --- |
| `POST /v1/ocr` | multipart: `image`。`device` (`auto`・`cpu`・`cuda:<n>`、既定 `auto`)・`model`・`priority` | `{text, layout, coordinate_space, image_size, provider, device, warnings}` |
| `POST /v1/faces` | multipart: `images` (繰り返し)。32 枚まで・合計 128 MiB まで。`frame_ms` (任意): 動画から切った 1 枚ごとの時刻 (ミリ秒、静止画は `null`) の JSON の配列を、枚数ぶん、`images` と同じ順で。顔の `frame_ms` と `detector_face_id` の時刻になる (合わなければ `400 invalid_frame_ms`) | `{"results": [{"faces": [...]} \| {"error"}, …]}` (入れた順) |
| `POST /v1/clip/image` | 同じ (`frame_ms` も)。`include_perceptual_hash` (`true`・`false`) | `{"results": [{"embedding", …}, …]}` |
| `POST /v1/clip/text` | JSON `{"texts": [...]}` 256 件まで・各 1,000 字まで | `{"model", "vectors": [[…] \| null, …]}` |

- 画像は PNG・JPEG・GIF・WebP・BMP・TIFF で、中身を見て確かめます (ほかは `415`)。1 枚 64 MiB まで。multipart の読み方と一時の領域の上限は、文字起こしと同じです ([作業ディレクトリと結果の記憶](#作業ディレクトリと結果の記憶))。
- OCR は、同じ画像・行・`device` を同じトークンが頼むと、前の結果で答えます。

#### POST /v1/images/background-removal

画像 1 枚の背景を消し、PNG を同じ応答で返します (系統 `background-removal`、エンジンは ai-worker の `birefnet` のモードの BiRefNet。方針は [birefnet-background-removal-2026-12-01.md](AI/plan/done/birefnet-background-removal-2026-12-01.md))。要求は multipart の `image` (1 枚、64 MiB まで、中身で画像と確かめる) と、`output` (`rgba` 既定・`mask`)・`background_removal_model` (`general` 既定・`matting`・`lite`)・`model`・`priority`。答えは `image/png` そのもので、大きさは EXIF の向きを直した後の入力と同じです。画像はそのままエンジンへ送り、デコード・向き・画素数の上限 (36 メガピクセル) はエンジンがします (超えると `413 image_too_large`、読めないと `415 unreadable_image`)。ジョブではなく、OCR と同じ同期の呼び出しです (1 枚は GPU で約 1.2 秒。モデルを読み込む最初の 1 枚と、モデルを替えた 1 枚は 6〜11 秒)。表がもうある AI-Router では、`birefnet` の行を管理画面で足します (既定の表は表が空のときだけ)。欄と誤りの一覧は [api/reference.md の 3.17](api/reference.md#317-画像の背景を消す-post-v1imagesbackground-removal)、エンジンの側は [backends/birefnet.md](backends/birefnet.md)。

### Web 検索 (POST /v1/search)

この機械の SearXNG (`[search] searxng_url`) で Web を検索します (段 W1。方針は [ai-router-web-search-2026-11-07.md](AI/plan/done/ai-router-web-search-2026-11-07.md) の §1)。独自の API です。SearXNG は表の行ではなく、GPU も使わないので、順番待ちを通りません。トークンの方針の `services` に `search` があるトークンだけが使えます。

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

エンジンの長い仕事 (数分かかる分離・曲の生成) は、ジョブで頼みます。**ジョブは 1 本の要求の中で終わります**: 入力は本文の multipart、進み具合と出力は同じ接続の応答です。AI-Router は何も預かりません ([作業ディレクトリと結果の記憶](#作業ディレクトリと結果の記憶))。

```
POST /v1/jobs   multipart/form-data
  spec  (application/json)  {"kind": "separation", "model": "<行の id>", "params": {"separation_model": "two-stems", "stems": ["vocals"]}, "priority": "user_job"}
  input (ファイル。種類を問わず名前は `input`。1 つだけ)
→ 200 multipart/mixed; boundary=…   (ジョブが終わるまで流れ続ける)
    part: {"type":"progress","state":"queued"|"loading"|"running","stage"?,"progress"?,"ahead"?}   状態が変わるたび
    part: {"type":"heartbeat"}                                                                      15 秒ごと
    part: 成果物 (Content-Type: 中身の型。Content-Disposition: attachment; name=…; filename=…; filename*=UTF-8''…。
          X-AI-Output-Meta: {"name","mime_type","bytes"})  できたものから 1 つずつ。stem ごとなど
    part: {"type":"done","warnings"?:["truncated"]}  か  {"type":"failed","error":{"code","message"}}
```

呼び手が切れればジョブは取り消され (エンジンのジョブも消す)、作業ファイルも消えます。ルーターが途中で止まれば流れが切れ、呼び手はそのジョブを失敗 (`router_restarted`) として扱います (自動でやり直しません)。`ai-router-client` の `RouterClient::job(&JobRequest, Vec<JobInput>)` が、この流れを `JobEvent` (`Progress`・`Heartbeat`・`Output`・`Warning`・`Done`・`Failed`) として読みます。出来事の part の `state` は、行の枠か GPU の順番を待つ間が `queued` (`ahead` つき)、モデルを入れ替えている・読み込んでいる間が `loading`、動いている間が `running` です。

| `kind` | 入力 | `params` | 出力 |
| --- | --- | --- | --- |
| `separation` | part `input`: 音声か動画。先頭の 20 分を、ffmpeg で 16 bit・ステレオ・44.1 kHz の WAV にしてエンジンへ渡す (超えるなら `done` の `warnings` に `truncated`) | `separation_model` (行の管理者が許し、エンジンが持つモデル。書かなければ先頭)・`stems` (そのモデルの stem から) | stem ごとに 1 ファイル `<stem>.wav` (か `.flac`) |
| `music` | なし | `tags` (必須・2,000 字まで)・`lyrics` (16,000 字まで。歌の無い曲を作れないエンジンには必須)・`duration` (秒。長さを歌詞で決めるエンジン (`lyrics`) には書かない・秒で決めるエンジン (`duration`) には必須・歌詞で決めて秒で止めるエンジン (`capped`) には任意で、そこで止める。エンジンの最短 `min_seconds` (言わなければ 5) から行の上限 `max_duration` まで)・`seed`・`plan` (`full`・`melody`・`off`)・`score` (`abc-yue2` の ABC だけ・64,000 字まで。MIDI・JSON は渡せない)・`only_score`・`candidates` (YuE2-Turbo だけ 2 まで)・`quality` (`draft`・`standard`・`high`。行のエンジンが `qualities` で言う段だけ。言うエンジンの行へ回る) | 曲ごとに `music-<n>.<ext>` と、楽譜があれば `score-<n>.abc` (`text/vnd.abc`) |
| `cover` | part `input`: 音声か動画。先頭の 10 分を 24 kHz・モノラルの FLAC にしてエンジンへ渡す (40 MiB まで) | `tags` (必須。`only_score` では省ける)・`lyrics` (YuE2-Turbo では必須。録音を受けて歌の無い曲を作れる music-gen の行は無しでもよい)・`seed`・`plan` (`full`・`melody`。書かなければエンジンの既定で、楽譜を扱う music-gen の行では `melody` = 旋律だけ。和音も要るなら `full`)・`only_score` (起こした楽譜だけ。music-gen の行)・`score_format` (`only_score` のときだけ。`abc` (既定)・`json` (ABC に畳む前のイベント)・`midi`・`all` (3 つとも)。`abc` 以外は、採譜の道 (`GET /api/ai/transcribe`) を持つ music-gen の行だけ。どの形も旋律 2 本・コード・構造までで、ベースやドラムは出ない)・`quality` (`draft`・`standard`・`high`。行のエンジンが `qualities` で言う段だけ。言うエンジンの行へ回る) | `music-1.<ext>` と楽譜。採譜 (`only_score`) は `score-1.abc` (`text/vnd.abc`)・`score-1.json` (`application/json`)・`score-1.mid` (`audio/midi`) のうち頼んだもの |
| `upscale` | part `input`: 画像 (PNG・JPEG・GIF・WebP・BMP・TIFF)。[高解像度化](#高解像度化-upscale) | `upscale_model` (書かなければ先頭の 2 倍のモデル) | `<元の名前>-x<倍率>.png` の 1 ファイル。アルファがあれば付けて返す |
| `image` | なし | `prompt` (必須・4,000 字まで)・`negative_prompt` (`negative` も可・4,000 字まで)・`size` (`<幅>x<高さ>`・64〜4,096 の 16 の倍数・`auto` 可)・`n` (`count` も可・1〜8、既定 1)・`seed`・`steps` (1〜200) | `image-1.png`〜`image-<n>.png` (`image/png`) |
| `video` | part `input`: 画像。**任意** (あれば先頭の画像から `i2v`、なければ文だけの `t2v`)。[動画](#動画-video) | `prompt` (必須)・`steps`・`frames`・`res`・`seed` | `video.webm` (`video/webm`) の 1 ファイル |
| `mesh` | part `input`: 画像 (必須)。[メッシュ](#メッシュ-mesh) | `format`・`mc_resolution`・`remove_background`・`foreground_ratio` | `mesh.glb` (`model/gltf-binary`) か `mesh.obj` (`model/obj`) の 1 ファイル |

- **欄**: `model` は行の id か `model` の名前 (カバーは、エンジンを書かなければ YuE2-Turbo の行だけ)。書かなければ、AI-Router が系統の行を選びます ([行の選び方](#get-v1engines))。`engine` は曲 (`music`) を作るエンジンの種類の名前 (`music-gen`・`ace-step`・`yue2-turbo`。カバーは `yue2-turbo` (既定) か、録音を受ける行への `music-gen`。ほかは `400 invalid_engine`) で、行を名指ししない呼び手が、どのエンジンで作るかを言います。名指した種類の行だけが作ります (`music-gen` に `ace-step` の行は入りません。v0.13.0 から。前は系統の名前で、`music-gen` が `ace-step` の行も含んでいた)。`image`・`video`・`mesh`・`upscale`・`separation` には `engine` を書けません (書くと `400 invalid_engine`)。`priority` は書かなければ `user_job` (トークンの `max_class` まで下げる。`batch` は窓の下だけ、`X-AI-Window`)。知らない欄は `invalid_params` (`params`)・`invalid_json` (外側)。
- **頼むときに確かめること** (流れが始まる前に `4xx` で返します): 方針の `jobs` (`false` なら `403 jobs_not_allowed`)・`spec` の形 (`spec_missing`・`invalid_spec`)・入力の種類 (`input_missing`・`input_not_expected`・`unsupported_media`)・欄の範囲・エンジンが言う能力 (モデルの一覧・`GET /api/ai/music`)。合わなければ、順番を待たずに `400` を返します。
- **順番**: ジョブはトークンとクラスごとの同時実行数に数え (待っている間も。超えると `429 too_many_running`)、そのあと行の枠をクラスの順で待ちます。エンジンは 1 つずつしか受けないので、同じエンジンへの 2 件目は、エンジンに 409 で断られずに、ここで `queued` のまま待ち、1 件目が終わると進みます。待つのは最長 30 分で、過ぎると `failed` (`model_busy`)。
- **取り消し**: 呼び手が接続を切る (または成果物を 120 秒読まない) と、ジョブを止め (エンジンのジョブも消すので、エンジンは GPU を使い続けない)、作業ファイルを消します。順番を待っているジョブも同じで、エンジンには届きません。「ジョブを消す」API はありません。
- **失敗**: `failed` のとき、`error.code` は `engine_failed` (エンジンの失敗・形や大きさがエンジンの言ったものと違う。エンジンの言葉は答えに出さずログに残す。高解像度化ではプログラムの失敗・出力が PNG でない・大きさが違う)・`conversion_failed` (ffmpeg が入力を読めなかった。高解像度化・動画・メッシュでは、画像を読む子が動かなかった。画像を読む子が入っていない機械の動画では、PNG・JPEG でない先頭の画像)・`unreadable_image`・`image_too_large` (高解像度化・動画・メッシュ。ふつうは頼むときに 400 で断る)・`out_of_memory` (動画: エンジンのジョブが `code: out_of_memory` で失敗した。メッシュ: エンジンが CUDA のメモリ不足 (507) と答えた。`mc_resolution` を自動で下げて送り直すことはしない。呼び手が下げて頼み直す)・`audio_too_long` (カバーの FLAC が 40 MiB を超える)・`model_busy`・`file_too_large` (出力が 1 ファイルの上限 `max_file_mb` に収まらない)・`internal`。呼び手の側では、流れが `done`・`failed` なしで切れることを `router_restarted` と呼びます。出力は 1 つも残りません。
- **記録を持ちません**: ジョブの一覧・様子・消す API (`GET /v1/jobs`・`GET`/`DELETE /v1/jobs/{id}`) と `jobs` の表はありません。走っているジョブはメモリの数 (走っている件数) だけです。
- **出力のファイル**は、できたそばから接続へ流して消えます。呼び手が受け取って自分で保存します (RAG-System の呼び手は part の本文をそのままディスクに書き、メモリに全部は置きません)。

#### 高解像度化 (upscale)

エンドポイントの表の行ではなく、AI-Router が動かすこの機械のプログラム (realesrgan-ncnn-vulkan) です。`model` は書かないか `upscale` だけ (ほかは `404 model_not_found`)。

- **モデル**: `params.upscale_model` は、`GET /v1/engines` の `upscale.models` の `id` です。2 倍は `caidas/swin2SR-lightweight-x2-64` (先頭・既定)・`caidas/swin2SR-classical-sr-x2-64`、4 倍は `caidas/swin2SR-classical-sr-x4-64`・`caidas/swin2SR-compressed-sr-x4-48`・`caidas/swin2SR-realworld-sr-x4-64-bsrgan-psnr`・`xinntao/RealESRGAN_x4plus_anime_6B`。知らない id は `400 unknown_upscale_model`。
- **画像は子が読む**: AI-Router の本体は、他人の画像を読みません。変換用の子 `ai_router_image` (変換用の利用者・空の環境・ネットワークなし・専用の作業場所で動く) が、頼むときに画像の大きさを見て、動かすときに向きを直した 8 ビット RGB の PNG とアルファに分け、モデルのあとでアルファを戻します。モデルが作った PNG は、ヘッダ (署名と大きさ) を見て、元の 1〜4 倍に収まらなければ `engine_failed` にします。
- **頼むときに確かめること**: 画像として読めるか (`400 unreadable_image`)・画素数が `max_megapixels` (既定 24 百万画素) 以下か (`400 image_too_large`)・プログラムと子が入っているか (入っていなければ `503 model_down`。`GET /v1/capabilities` の `services` の `upscale` は `unavailable`)。
- **クラス**: `interactive` か `user_job` (既定)。`batch` と窓 (`X-AI-Window`) は受けません (窓は表の行のためのもの): `400 batch_not_supported`・`400 window_not_supported`。
- **順番**: GPU の順番待ちには、この機械のグループ (ループバックの AI サービスの行のグループ、無ければ `local`) の、サービス `upscaler`・モデル名なしの 1 つのモデルとして載ります 。モデルの枠は 1 つで、2 件目は `queued` のまま待ちます。同じグループのほかのモデル (分離・読み上げなど) は、高解像度化が使っている間は載らず、終われば進みます。
- **やり直し**: メモリ不足らしい失敗 (`out of memory`・`vk`・`tile` を含む言葉) のときは、`tile_sizes` の次の小さいタイルでやり直します。ほかの失敗はそこで終わります。CPU への切り替えはありません。
- **進み具合**: `stage` は `reading`・`upscaling`・`retrying with smaller tiles`・`finishing` (アルファを戻す)・`saving`。`progress` は、モデルが出す百分率を 0.15〜0.93 に写したものです。

#### 動画 (video)

HyperFlow H3 Flash (`hyperflow` の行。別の機械のエンジン) が作ります。映像と音声が入った WebM が 1 つ出ます。入力 (part `input`) の画像は**任意**で、あれば `i2v`、なければ `t2v` です (`flf2v`・`ref` は頼めません)。エンジンは値の一覧を答えないので、AI-Router が文書の値を持ち、頼むときに検べます (`GET /v1/engines` の `video-gen` が同じ値を答える)。

| `params` | 値 | 誤りの code |
| --- | --- | --- |
| `prompt` | 必須。空白だけは不可・2,000 字まで | `invalid_prompt` |
| `steps` | 4 か 6 (既定 4) | `invalid_steps` |
| `frames` | 56・73・90・107・124 (既定 56、24 fps)。行の `max_duration` (秒) × 24 以下 | `invalid_frames` |
| `res` | `640x352`・`704x384`・`864x480`・`1056x576`・`1344x768` (既定 `864x480`) | `invalid_res` |
| `seed` | 0〜2147483647 (省略で乱数) | `invalid_seed` |

ほかの欄・型の違いは `invalid_params` です。行の `max_duration` は、書かなければ 6 秒 (全部の `frames` が通る)。音楽の行の `max_duration` と同じ欄ですが、動画は 6 秒、音楽は 120 秒が既定です。

- **段**: `preparing` (画像があるとき。子が向き・大きさ・形式を整える)・`generating` (進み具合はエンジンの値を 1 秒ごとに聞く)・`receiving` (出力を取る)。
- **画像**: 画像を読む子 (`ai_router_image`) が JPEG に整えて送ります。子が入っていない機械では、PNG・JPEG だけがそのまま通ります。**頼むときに** `400 unreadable_image`・`400 image_too_large`・`400 unsupported_image` (子が無い機械で PNG・JPEG でないとき) で断ります。
- **長さ**: 開始の待ちもエンジンのキュー (最大 8) の待ちも生成も合わせて 30 分の 1 つの期限で、過ぎれば諦めてそのジョブを取り消します (`engine_failed`)。取り消し (`DELETE`) は、エンジンのジョブが止まる (60 秒まで) まで、行の枠を手放しません。
- **失敗**: エンジンの失敗・出力が違う形 (出力の道が別のジョブのもの・WebM でない・長さが合わない) は `engine_failed` (エンジンの言葉は答えに出さずログに残す)。
- **向こうに残るもの**: 動画を取ったあと、AI-Router は `DELETE /api/jobs/<id>` で向こうのジョブと `out/<id>.webm` を消させます (最善で、どの答えも無視。道が無い古い版では、`out/<id>.webm` が増え続け、片づけは向こうの運用者の仕事です)。
- **メモリ不足**: エンジンのジョブが `code: out_of_memory` で失敗すれば、呼び手のジョブは `out_of_memory` (短く・小さくして頼み直す)。ほかの `code` と `code` の無い失敗は `engine_failed`。
- **ライセンス**: 重みは MiniMax H3 Community License です。地域の制限と AI 生成の明示・表示の義務は AI-Router が判断せず、運用者と呼び手の責任です ([別の機械のエンジン](#別の機械のエンジン-tts-wrappertriposrtrellis2hyperflow))。

細かい決め (開始の答えが届かないときの二重の開始の防ぎ方・出力の道の検査ほか) は [ai-service-protocols.md](ai-service-protocols.md) の `hyperflow` の節です。

#### メッシュ (mesh)

TripoSR (`triposr` の行。別の機械のエンジン) が、1 枚の画像から 3D のメッシュを作ります。エンジンの `POST /generate` は答えが来るまで接続を開ける同期の API なので、AI-Router がジョブで包みます。入力 (part `input`) の画像は**必須**です (画像でなければ `415 unsupported_media`、なければ `400 input_missing`)。

| `params` | 値 |
| --- | --- |
| `format` | `glb` (既定)・`obj` |
| `mc_resolution` | 32〜320 (既定 256) |
| `remove_background` | 真偽 (既定 真) |
| `foreground_ratio` | 0.5〜1.0 (既定 0.85) |

値の誤り・知らない名前・型の違いは、頼むときに `400 invalid_params` です。

- **段**: `uploading` (画像を子が整えて送る)・`generating`・`receiving`。進み具合 (`progress`) はありません。
- **画像**: 呼び手の画像は AI-Router が読みません。`ai_router_image` (子) が向きを直し、長辺 2,048 以内の PNG に書き直したものだけを送ります。透明の扱いは `remove_background` で変わります: 真 (既定) なら alpha を残した RGBA (どこも不透明な alpha は付けずに RGB。縮めるときは alpha を前乗算して縮め、戻すので、透明な縁が暗くなりません)、偽なら灰 (128) に合成した 8 ビット RGB です (エンジンの文書が alpha の読み方を書いていないための決めで、本物での確認はまだです)。子が入っていない機械では、**頼むときに** `503 model_down` です。読めない・大きすぎる画像は、頼むときに `400 unreadable_image`・`400 image_too_large` で断ります。
- **失敗**: エンジンが CUDA のメモリ不足 (507) と答えれば `out_of_memory` (自動で下げて再試行しない)。ほかのエンジンの失敗・形の違う出力は `engine_failed`。
- **取り消し**: `DELETE` で記録と出力はすぐ消えますが、エンジンの推論は止まらないので、**行の枠とモデルの使用は、エンジンへの要求が返るまで手放しません** (次のジョブは、その後に始まります)。
- **応答が無いとき**: 要求が時間切れ (330 秒) になったり、エンジンの応答が始まる前に接続が切れたりしたとき、エンジンは推論を続けていることがあります。そのときは `POST /unload` (推論が終わるまで答えない) を最大 10 分待ってから順番を手放します (モデルは RAM へ退く)。エンジンの応答が始まったあとの失敗 (本文が遅い・途中で切れる・HTTP の誤り・形の違う出力) と、接続できなかったときは、推論が終わっているので待ちません。
- **待っているあいだ**: AI-Router 自身がその行に要求を開けているあいだ (と、その間に始まった巡回が終わるとき) は、エンジンの `/status` が答えなくても、行は `up`・`busy` です。`GET /v1/capabilities`・`GET /v1/models` の表も同じです。
- 出力は 256 MiB まで (`[files] max_file_mb` が小さければそちら)。形 (glb のチャンク・obj の文) を検べ、違えば捨てます。

細かい決めは [ai-service-protocols.md](ai-service-protocols.md) の `triposr` の節です。

**TRELLIS.2** (`trellis2` の行) でも、同じ `kind: "mesh"` で PBR テクスチャ付きのメッシュを作れます。エンジンの非同期のジョブ (`POST /api/jobs`) を AI-Router が追い、エンジンの段 (`sparse_structure`・`shape`・`texture`・`bake` など) と進み具合をそのままジョブの `progress` に出します。`params` はエンジンのもの (`pipeline`・`seed`・段ごとの steps と guidance・`decimation_target`・`texture_size`・`texture_format`・`remesh`・`remove_background`・`foreground_ratio`) で、画像の透明はいつも保ちます。全体で 30 分、GPU の順番はパイプラインごとの大きさ (エンジンの `/api/info` の実測) で取ります。行の選び方 (`engine`・`params` の欄) と細かい決めは [backends/trellis2.md](backends/trellis2.md) です。

### 別の機械のエンジン (tts-wrapper・triposr・trellis2・hyperflow)

VOICEVOX・COEIROINK のラッパー (`tts-wrapper`)・TripoSR (`triposr`)・TRELLIS.2 (`trellis2`)・HyperFlow (`hyperflow`) は、**AI-Router の機械では動かしません**。運用者が別の機械で立てたエンジンを、行の URL で指します。**セットアップは何も入れず・起こさず**、既定の行の表にも載りません (`deploy/ai-services.json` のこれらのサービスは `runtime`・`unit`・`install`・`port` を持ちません)。行は管理画面で足します。エンジンの API をそのまま話します (`/api/ai/*` の約束ではありません)。

| 系統 (サービス) | 仕事の種類 | 呼び方 | 行の URL の例 |
| --- | --- | --- | --- |
| `tts-wrapper` | `tts` | `POST /v1/audio/speech`・`POST /v1/audio/accent-phrases`・`GET /v1/audio/voices/{id}/*`・`GET /v1/engines` の `tts.voices` | `http://<機械>:50031` |
| `triposr` | `mesh-gen` | `POST /v1/jobs` の `kind: "mesh"` | `http://<機械>:8000` |
| `trellis2` | `mesh-gen` | `POST /v1/jobs` の `kind: "mesh"` (`engine: "trellis2"` か TRELLIS.2 の `params`) | `http://<機械>:8000` |
| `hyperflow` | `video-gen` | `POST /v1/jobs` の `kind: "video"` | `http://<機械>:7861` |

- **鍵**: どれも、エンジンの API キーを行の `api_key` に書くと、**`X-API-Key`** で行の URL にだけ送ります (ほかの系統の `Authorization: Bearer` とは別)。`api_key` は秘密で、管理画面は保存したあとの値を見せません。
- **私的なネットワークだけ**: 行の URL が公開アドレスなら、鍵があってもなくても設定の検査が `needs_private_address` で断ります (ループバック・私的アドレス・私的な名前は通る)。TLS のプロキシを置くなら、その私的な名前を URL に書きます。エンジンの認証は鍵 1 つだけで、HTTPS ではありません。向こうの機械では、AI-Router の機械のアドレスだけを通してください。
- **利用規約は AI-Router が判断しません**: VOICEVOX・COEIROINK のキャラクターごとの規約 (クレジット・商用・用途)、HyperFlow の重み (MiniMax H3 Community License: 地域の制限・AI 生成の明示・表示の義務) は、運用者と呼び手の責任です。AI-Router は声を断らず、クレジットも AI 生成の印も足しません。管理者は行の `license_note` に自分の言葉で書けます (`GET /v1/engines` には出ません)。
- **向こうに残るもの**: エンジンの側に、生成した音・動画・メッシュが残ることがあります (HyperFlow の古い版は消す道が無く、増え続けます)。
- **下ろす**: `tts-wrapper` は `POST /unload` (他の呼び手が使っていて `409` なら 5 秒おきに最大 3 回やり直す)、`triposr` は `POST /unload` (推論が終わるまで答えない。モデルは RAM へ退く)、`trellis2` と `hyperflow` は `POST /api/offload` (動いていれば `409`、失敗ではない)。
- **GPU の順番待ち**: `triposr` は `/status` の `vram_reserved_mb` をモデルの大きさとして渡します。`trellis2` はジョブごとにパイプラインを名前にしたモデルの順番を取り、大きさは `/api/info` の `measured_peak_vram_mb` です。`tts-wrapper` と `hyperflow` は大きさを言わないので、1 つずつ載ります。`hyperflow` の行のグループは HyperFlow だけにすることを勧めます。
- 仕様の全部 (道・守ること・信じないもの) は [ai-service-protocols.md](ai-service-protocols.md) の「自分の API で話すエンジン」です。

### 管理の API

管理の API (`/admin/tokens`・`/admin/endpoints`・`/admin/bundles`・`/admin/disabled`・`/admin/arbiter`・`/admin/activity`・`/admin/gpus`、`benchmarks`、`models/discover`・`models/check`・`endpoints/unload`・`endpoints/rename`・`docs`) は [api/admin-api.md](api/admin-api.md) にまとめました。方針の `admin` が `true` のトークンだけが呼べます。管理のトークンは `token create` で、方針に `"admin": true` を書いて作ります。アプリには付けません。

## 管理画面

`apps/ai-router-admin/` の Vite のアプリ (React) です。トークンの作成・方針の編集・一時的な無効・取り消し、GPU グループ・行・束の一時的な無効、エンドポイントの表、束、順番待ちの様子を、[管理の API](#管理の-api) で扱います。日本語と英語があります。

```bash
pnpm install --frozen-lockfile                 # LXD の dev コンテナの中で、リポジトリ直下から (pnpm の workspace 全体。frontend-web と同じ決まり)
cd apps/ai-router-admin
node_modules/.bin/vite build --configLoader runner    # dist/ ができる
```

設定ファイルの `admin_ui_dir` に `dist/` を指すと、AI-Router が **`/ui/`** で配ります (`/` は `/ui/` へ移す)。`admin_ui_dir` が無ければ、画面は出ません。AI-Router を外に開いていても、`/ui/` と `/admin/` は、セットアップでは既定で外に出しません (`AI_ROUTER_ADMIN_PUBLIC = false`。コンテナの中の 127.0.0.1 からだけ。外から使うなら `true`。[セットアップ](setup.md))。 `admin_ui_dir` がリンクなら、要求ごとにその先を見るので、新しいビルドへリンクを付け替えれば、再起動なしで次の要求から新しい画面になります (セットアップはそうして置きます)。

- ファイルにトークンは要りません。画面が管理トークンを聞き、**そのタブの `sessionStorage` にだけ**置きます (タブを閉じるとサインアウト)。`/admin/...` の呼び出しがトークンの検査を通ります。`401` が返ると、画面はサインアウトします。
- 配るときの方針は `script-src 'self'` です (`default-src 'none'`・`connect-src 'self'`・`frame-ancestors 'none'`。値は `router/src/admin_ui.rs`)。ビルドはインラインのスクリプトを書きません。
- 管理画面の部品 (ドロップダウン・ダイアログの層・ショートカット・テーマ・スタイルシート・共通の訳) は、`apps/ai-router-admin/src/` の自前のものです。エンドポイントの表の行の編集の部品 (`apps/ai-router-admin/src/screens/endpoints/editor/`) とその訳 (`src/locales/*.json` の `rowEditor`) は管理画面のものです。管理画面は、ほかのリポジトリの画面のコードを読みません。型は Rust の試験が書く `apps/ai-types` から読みます。
- 作り方・確かめ方: `apps/ai-router-admin/e2e/README.md` (本物の AI-Router を起動して、ブラウザで一通り動かす)。

### GET /v1/capabilities

そのトークンの方針で絞った答えです。呼び手のアプリは、これを見て自分の動作を変えます。URL・グループ・API キーは出しません。

| 欄 | 中身 |
| --- | --- |
| `router` | `version`・`public_url` (設定したとき)・`checked_at` (最後の巡回が終わった時刻、ミリ秒) |
| `token` | `id`・`name`・`default_class`・`max_class`・`classes` (指定できるクラス、急な順)・`concurrency`・`rate_per_minute`・`external_providers`・`jobs`・`memo` |
| `services` | 方針の `services` の系統ごとに `state` (`up`・`down`・`unknown`・`unavailable`)・`rows`・`up`。`unavailable` は、使える行が無い。`upscale` だけは行ではなく、プログラムと画像を読む子が入っているとき `up` (`rows` と `up` は 1)、入っていなければ `unavailable`。`search` も行ではなく、`[search] searxng_url` があれば `rows` は 1 で、`state` は死活の巡回が SearXNG に見たもの。無ければ `unavailable` |
| `rows` | 使える行: `id`・`service`・`kind`・`state` (`up`・`down`・`unknown`)・`external` (公開 API か)・`latency_ms`。LLM の行は `model`・`label`・`context_length`・`images`・`thinking`・`thinking_levels`・`tools`・`web_search`・`max_parallel` (能力は `GET /v1/models` と同じ値。巡回が聞いたサーバーの答えと表を合わせたもの、無い欄は分からない。`web_search` は互換 API がサーバー側の `web_search` を動かすか)。埋め込みの行は `model` |
| (束) | **束は `rows` に 1 行として出ます** (`bundles` の配列はありません)。`id` は束の名前、`kind` は `llm`、`label` は束の `label`、`service`・`model` は使える最初の中の行のもの、`state` は中のどれかが `up` なら `up`・無ければ `unknown` のものがあれば `unknown`・それ以外は `down`、`external` は使える中の行のどれかが公開 API か、`latency_ms` は答えている行の一番良いもの、能力は使える中の行の最小、`web_search` は行と同じ決まり、`max_parallel` は使える中の行の合計。束が持つ行は `rows` に出ません。`services` の `llm` は、束を 1 行と数えます (`rows`・`up`) |

行が見えるのは、系統が `services` にあり、id (または `*`) が `models` にあり、公開 API の行なら `external_providers` が `true` のときです。束は名前が `models` にあり、中に使える行が 1 つ以上あるときに見えます (束の中の行は、公開 API かどうかだけを調べ、行の id では数えません)。束が持つ行は、それ自身は見えません。

### GET /v1/engines

エンジンが何をできるかの答えです (段 R8)。呼び手は「系統」を頼み、表の行は指しません。そのために、利用者に出す選択肢 (分離のモデル・読み上げの声) と、頼みを切る上限 (曲の長さ・絵の大きさ) を、ここから読みます。トークンの方針で絞り、URL・グループ・API キーは出しません。

AI-Router は、死活の巡回 (15 秒ごと) で、**答えた行の実エンジンに尋ねて**持っています (`engine_info`)。要求のたびにエンジンへは尋ねません。答えない行 (落ちている行・尋ねても答えない行) は載せません。まだ尋ねていない (起動の直後) ときと、どの行も答えないときは、トークンの系統の項目はあって、中は空です (`checked_at` は最初の巡回まで無い)。呼び手は何も出さず、ジョブは AI-Router が断ります。

| 欄 | 中身 |
| --- | --- |
| `checked_at` | エンジンに最後に尋ねた時刻 (ミリ秒) |
| `separation` | `models`: 使える行のエンジンが持ち、行の `allowed_models` が許すモデル (許す一覧が無い行は、エンジンの先頭だけ)。`id`・`label`・`stems`。全部の行の和で、同じ id は 1 つ。stem が 16 を超えるモデルは載せない |
| `tts` | `voices` (`id`・`name`・`lang`。`tts-wrapper` の行の声は `speaker`・`style`・`speaker_uuid` も。全部の行の和。`tts-wrapper` の行の声は `voicevox.<数>`・`coeiroink.<数>`。COEIROINK が先で、VOICEVOX の声は動いているときに聞いた写し) と、答えた最初のエンジンが自分を言う `about` (`engine`・`version`・`model`・`license`・`credits`) |
| `music` | `engines`: エンジンの種類 (`service`: `music-gen`・`ace-step`・`yue2-turbo`、表の順。`family` も付く) ごとに 1 つ。`capabilities` (エンジンが言う: `length`・`max_seconds`・`min_seconds`・`score`・`plans`・`instrumental`・`audio_input`・`qualities` (受ける `quality` の段。言わなければ空)・`score_formats` (カバーの採譜で書ける形。採譜の道を持たなければ空)) と `limit_seconds` (行の上限で切った一番長い曲。系統の行の最大)。種類に行がいくつかあれば、`capabilities` は「どれかの行ができること」を合わせたもの (最長は最大・最短は最小・真偽はどれかが真・`plans`・`qualities`・`score_formats` は和・`length` が行で違えば `capped`)。行を名指さない依頼は、それができる行へ回る |
| `image-gen` | `max_side` (長い辺。16 の倍数)・`max_count` (1 回の枚数)。答えた行の、それぞれの最大。エンジンが `GET /api/ai/image` に答えるとき (答える行だけのとき) は、省略できる欄 `steps`・`negative`・`min_side` も |
| `background-removal` | `models` (`id`・`label`・`description`。答えた行のエンジンのものの和で、同じ id は 1 つ)・`outputs` (`rgba`・`mask`)・`max_pixels` (言った行の最小。どれも言わなければ無い) |
| `clip` | `model` (画像の埋め込み (CLIP) が作るベクトルのモデル名。clip のサービスの状態の `image_embedding.model`)。答えた最初の行のもの。写真のベクトルを持つアプリが、これと記録を突き合わせる (変わると写真を索引し直し、まだ聞けていない間は写真のベクトルを古いとは見ない・検索は字句だけで答える、といった作りにできる) |
| `upscale` | `models` (`id`・`scale`・`label`・`description`)・`max_megapixels`。この機械にプログラムが無いと、`models` は空 |
| `video-gen` | `video` ジョブが取る値: `modes` (`t2v`・`i2v`)・`steps`・`frames`・`resolutions`・`fps`・`max_seconds`・`max_prompt_chars`。エンジンは自分の値を答えないので、AI-Router が文書の値を言う (`frames` は行の `max_duration` で切った、行の最大)。行が 1 つも答えていなければ中は空 |
| `dialogue` | `GET /v1/dialogue` の値: `rows`・`sample_rate` (24000)・`frame_samples` (3200)・`max_seconds`・`voices`・`default_voice` (`haru-server` の `/health` から)。`haru-server` の行は [backends/haru-server.md](backends/haru-server.md) |
| `mesh-gen` | `mesh` ジョブが取る値: `formats` (`glb`・`obj`)・`min_mc_resolution`・`max_mc_resolution`。同じく文書の値で、行が答えていなければ中は空 |

方針が系統を挙げていなければ、その系統の項目はありません (行の id を `models` で絞ると、見える行も絞られます)。

**行の選び方**: ジョブや呼び出しが行を名指ししないとき、AI-Router は「頼みに応えられる行」を選びます。分離は、頼んだ `separation_model` を持つ行。読み上げは、`voice` を持つ行。画像は、`size` と `n` が行の上限に収まる行。曲は、`duration` が行の上限に収まる行。背景を消すのは、頼んだ `background_removal_model` を持つ行。尋ねた結果が無い行 (まだ尋ねていない) は外しません。落ちていて答えない行は、それしか無くても選びません。どの行も応えられなければ、いつもの選び方になり、その行のエンジンが断ります (`unknown_separation_model`・`unknown_voice`・`size_over_limit` ほか)。行の id か `model` を書けば、その行です。

## アプリからつなぐ (ai-router-client)

アプリ (AI-Router の API を呼ぶサーバー) は、AI-Router の URL とトークンだけを持ち、AI-Router の答えで動作を変えます (段 C1)。ここには、ファイルやデータを持つアプリのサーバーが AI サービスを呼ぶ側の使い方を、Rust のクライアント `ai-router-client` を中心に書きます。チャットは RAG-System (`sskrc/RAG-System-2`) のものです。トークンの作り方と、つなぐアプリの例は [connect-apps.md](connect-apps.md) です。

### クライアント

クレート `ai-router-client` (`apps/backend-rs/router/client/`) は、AI-Router の API の型つきのクライアントです。`ai-router-core` だけに頼り、HTTP のクライアントは自分で作らずに、呼び手の `Clients` の `ai` を使います (リダイレクトを辿らないので、トークンは 3xx の先へ行きません)。`ai-router` が答えの型を共有するため (`GET /v1/capabilities` の `Capabilities`・`Reach`・`Concurrency`・`ServiceKind`)、`ai-router` もこのクレートに頼ります (向きは `ai-router` → `ai-router-client` → `ai-router-core`)。

```rust
let router = RouterClient::of(&clients, "http://127.0.0.1:8700", "air_…");   // どちらかが空なら None (AI-Router を使わない)
let answer = router.capabilities().await?;                                     // answer.offers(ServiceKind::Ocr) ほか
```

| 呼び出し | 道 |
| --- | --- |
| `capabilities()` | `GET /v1/capabilities` |
| `engines()` | `GET /v1/engines` (`Engines`: `separation`・`tts`・`music`・`image-gen`・`video-gen`・`mesh-gen`・`dialogue`・`upscale`・`clip`・`background-removal`) |
| `embed(model, inputs, &CallOptions)` | `POST /v1/embeddings` (base64 で受け、`Embedded {model, vectors, prompt_tokens}`) |
| `open_window`・`renew_window`・`close_window` | 窓 (`Demand {pending, oldest_age_seconds}`。更新で窓が無いのは `None`) |
| `job(&JobRequest, Vec<JobInput>)` | ジョブ。入力を本文で送り、`JobEvent` の流れ (`Progress {state, stage, progress, ahead}`・`Heartbeat`・`Output {name, filename, content_type, meta, body}`・`Warning`・`Done`・`Failed {code, message}`) を返す。流れが `Done`・`Failed` なしで終わると `Failed { code: "router_restarted" }` |
| `transcribe`・`speech`・`generate_images` | 文字起こし・読み上げ・画像の生成 |
| `accent_phrases(input, voice, model, &CallOptions)`・`speech_of_accent_phrases(&AccentSpeechRequest)` | `POST /v1/audio/accent-phrases` (`AccentReading {voice, kana, accent_phrases, warnings}`。句の型 `AccentPhrase`・`Mora` は `ai-contract` の `accent`)・`accent_phrases` の読み上げ (`tts-wrapper` の行だけ) |
| `voice_icon`・`voice_portrait`・`voice_policy` | `GET /v1/audio/voices/{id}/icon`・`/portrait` (PNG の bytes)・`/policy` (`VoicePolicy {voice, policy, license}`)。id が `[A-Za-z0-9_.-]` の 64 字でなければ送らない |
| `transcribe_stream`・`speech_stream` | 文字起こしの部分結果 (`TranscriptEvent::{Delta, Done}`)・読み上げの音を作りながら (`(content_type, Stream<Bytes>)`) |
| `ocr`・`faces`・`clip_images`・`clip_text` | `/v1/ocr`・`/v1/faces`・`/v1/clip/image`・`/v1/clip/text` |
| `remove_background(image, background_removal_model, CutOutput, model, &CallOptions)` | `POST /v1/images/background-removal` (PNG の bytes。`CutOutput::Rgba`・`Mask`) |

- 呼び出しごとの指定は `CallOptions`: `class` (`X-AI-Priority`) と `window` (`X-AI-Window`)。裏の処理は `CallOptions::in_window(id)`。
- 失敗は `Error`: `Unreachable` (届かない)・`Status {status, code, retry_after_seconds}` (AI-Router が断った。`code` は上の表のコード)・`Unreadable` (答えが読めない)。`is_temporary()` は待てば通るもの (届かない・429・502・503)、`is_invalid_token()` はトークンを AI-Router が知らないとき。接続の失敗の文に、AI-Router の URL は入りません。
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

### インデックスと検索 (段 C2)

インデックスを作るアプリは、文書と写真のインデックス・検索の問い合わせの埋め込みを、AI-Router の API で動かせます。AI-Router を設定していなければ、インデックスの仕事はキューで待ち、検索は字句だけで答える作りにできます。

| 仕事 | クラス | 頼み方 |
| --- | --- | --- |
| 画像の説明 (キャプション) | `batch` | 窓 `{"work": {"model": 行の id}}` の下で `RouterClient::chat` (`POST /v1/chat/completions`、`X-AI-Window`)。画像は長辺 1536 に縮めた写し |
| OCR・顔・CLIP の画像 | `batch` | 窓 `{"work": {"row": 行の id}}` の下で `POST /v1/ocr`・`/v1/faces`・`/v1/clip/image` (顔・CLIP は 12 枚か 48 MB ずつ) |
| 文字起こし | `batch` | 窓の下で `POST /v1/audio/transcriptions`。16 kHz の FLAC を 1 つで送る。長い音声を区切るのは文字起こしのサービスで (R5)、クライアントは 1 時間まで待つ |
| 本文・キャプション・OCR の埋め込み | `batch` | 埋め込みの行の窓 (部屋が無ければ `204`) の下で `POST /v1/embeddings`、16 件ずつ |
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
| 画像の生成 | 行の上限に合わせて切る。できた画像を作り直して確かめる | `POST /v1/images/generations` (`b64_json`)。呼びかけを切ると、AI-Router がエンジンのジョブを止める |
| 読み上げ | 声と長さの確認 | `POST /v1/audio/speech` (`interactive`)。長い文は AI-Router が切って 1 つの WAV に繋ぐ |
| 字幕の翻訳・吹き替えの訳 | 文の単位への組み立て・番号の読み取り・メモリの写し | `POST /v1/chat/completions` (`user_job`、`reasoning_effort: none`) |

- **入力は本文で、出力は流れから**: 入力は要求の本文 (multipart の `input`) に流して送り (メモリに全部は載せない)、出力は応答の part の本文を、ジョブの作業場所へそのままディスクに書きます。フォルダへの保存は呼び手がします。AI-Router に消す物はありません。
- **進み具合と取り消し**: 流れの `progress` の出来事 (`state`・`stage`・`progress`・`ahead`) を画面のジョブに写します。取り消しは、流れを読むのをやめて接続を切ることで、エンジンの仕事が止まります。AI-Router の再起動で流れが切れたジョブは失敗 (`router_restarted`) として扱い、利用者がやり直します。
- **クラス**: 画面の前で待つ吹き替え・読み上げが待つジョブは `interactive`、それ以外は `user_job`。呼び手は GPU のグループを持たないので、順番は AI-Router が決めます。
- **エンジンの情報は AI-Router の答えで読みます** (段 R8): 分離のモデルと stem・読み上げの声と自己紹介・音楽の能力と長さの上限・画像の上限は、`GET /v1/engines` の答えです。呼び手は、AI-Router の巡回のたびに (`capabilities` と一緒に) これを読んで持ち、画面の選択肢と、頼みの切り方に使います。ジョブは**行を名指ししません**: 分離はモデル、読み上げは声、曲は `engine` の系統、画像は大きさと枚数を言い、行は AI-Router が選びます。AI-Router がまだ言っていない・どのエンジンも答えないときは、選択肢が空で、その機能は出しません。そのため、AI-Router の表と呼び手の表が同じ id の行を持つ必要は、ファイルのジョブにはありません。
- **失敗の言葉**: AI-Router のコード (`engine_failed`・`model_busy`・`image_too_large`・`router_restarted` ほか) は、ジョブの失敗の文にします。

### 用途の割り当て (段 C5a)

アプリが持つ用途の割り当て (チャット・キャプション・字幕の翻訳など) は、**AI-Router の `GET /v1/models` の `id`** (行の `id` か、束の名前) を持ちます。アプリが自分の行の表を持っていても、その表の `id` は割り当てに使いません。

- 要求は `model` に、保存した `id` をそのまま入れます。行・束の解決は AI-Router (束なら、その `row_choice`) で、呼び手は束の中を知りません。窓 (キャプション) の `work.model` も同じです。
- 選択肢は、呼び手が `capabilities` (巡回で持っている答え) から作ります (行・束の順。落ちている行も載せ、用途を受けられるかを言うとよい)。
- AI-Router に無い `id` (外れた行) を飛ばして既定に戻す、AI-Router に届かない間は保存した値を見せる、といった扱いは、呼び手が決めます。書き換える移行はしません。

## チャットは RAG-System のもの

チャット (ハーネス・組み込みツール・MCP・`run_code`・chat-ui) は、RAG-System (`sskrc/RAG-System-2`) のものです。A1 (2026-11-14) で、AI-Router からターン API (`/v1/turns`)・短いトークン (`airs_`・`POST /v1/session-tokens`)・設定 `[turns]`・`[harness]`・トークンの方針の `tools`・`mcp_servers` を外し ([chat-product-split-a1-2026-11-14.md](AI/prs/chat-product-split-a1-2026-11-14.md))、別のプロダクト `sskrc/ai-chat` (チャットサーバー) に分けました。2026-11-20 に ai-chat を廃止し、チャットは RAG-System へ戻りました (RAG-System の `ai-chat-move-back-2026-11-20.md`)。ターンのループは RAG-System のバックエンドのプロセスの中で動き、ターン API・短いトークン・SDK はありません。道具とハーネスの動きは、RAG-System のリポジトリの `docs/AI_Chat.md`・`docs/chat-harness.md` にあります。

AI-Router がチャットに出すのは、次の互換 API だけです。RAG-System のサーバーが、自分の AI-Router のトークンで次を呼びます。

- LLM: `POST /v1/messages` (Anthropic の形) と `POST /v1/chat/completions` (OpenAI の形)。拡張の見出し (要求の `X-AI-End-User`・`X-AI-Wait-Events`、クラスの `X-AI-Priority`。`X-AI-Row` は埋め込みと AI サービスの応答だけ)。[POST /v1/chat/completions・POST /v1/messages](#post-v1chatcompletionspost-v1messages)
- 裏の処理の許可: 窓 (`POST /v1/windows`・`/renew`・`DELETE`)。[窓](#窓)
- 使えるもの: `GET /v1/capabilities`・`GET /v1/engines`・`GET /v1/models`。
- 道具が頼む API: ジョブ (`POST /v1/jobs`)・文字起こし・読み上げ・画像の生成・Web 検索 (`POST /v1/search`)。

## 予定

方針の段 ([ai-router-2026-11-01.md](AI/plan/done/ai-router-2026-11-01.md) の §11) のとおりに足します。R7 のあとは、呼び手のつなぎ (段 C。C1・C2・C4 は済み)・リポジトリの分離 (D2)・公開の前のセキュリティの見直し (D3) です。チャット (chat-ui を含む) は RAG-System (`sskrc/RAG-System-2`) が持ちます。
