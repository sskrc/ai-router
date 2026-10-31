# AI-Router

AI-Router は、AI の機能 (LLM と AI サービスの振り分け・GPU の割り振り・チャット) を RAG-System から分けて、別のサーバーとして出す計画です。
RAG-System には AI-Router の URL とアクセストークンだけを設定し、ほかのアプリケーションも同じトークンの仕組みで使えるようにします。
全体の設計と段は [方針](AI/plan/open/ai-router-2026-11-01.md) にあります。

この文書に書くのは、**いま動くものだけ** (段 R1・R2) です。ほかは [予定](#予定) に、方針へのリンクだけを置きます。

## いま動くもの

- アクセストークンの作成・一覧・取り消し (管理の CLI)
- エンドポイントの表と束の取り込み (管理の CLI)
- 表の死活の巡回 (15 秒ごと)
- `GET /healthz` と `GET /v1/capabilities`
- 互換のチャット API: `GET /v1/models`・`POST /v1/chat/completions` (OpenAI)・`POST /v1/messages` (Anthropic)。束と行の選び方・利用者 (トークン) ごとに公平な行の枠・クラスとトークンごとの同時実行数・429

GPU の順番待ち (モデルの出し入れ) と窓はまだありません。互換のチャット API は、行の枠までを通します (段 R3 で `use_model` が入ります)。

## 組む・動かす

`apps/backend-rs` の Cargo の workspace のクレート `ai-router` (`apps/backend-rs/router/`) で、バイナリは `ai_router` です。頼るのは `rag-core` だけで、バックエンド (`fs`) は使いません。

```bash
cd apps/backend-rs
cargo build --release -p ai-router            # target/release/ai_router
ai_router --config /etc/rag-system/ai-router.toml serve
```

セットアップのユニットと HTTPS は段 R7 で入ります。それまでの `serve` は、**同じ機械か信頼できる閉じた経路だけ**に向けてください。待ち受けは平文の HTTP です。

## 設定ファイル (TOML)

機械に属する 3 つだけを書きます。`--config` で指さなければ `/etc/rag-system/ai-router.toml` を読みます。知らないキーはエラーです。

```toml
listen     = "127.0.0.1:8700"          # 必須。待ち受けのアドレス (既定は置かない)
data_dir   = "/var/lib/ai-router"      # 必須。絶対パス。router.db を置く
public_url = "https://ai.example.com"  # 任意。プロキシの後ろで呼び手が使う URL。capabilities に出す
```

トークン・エンドポイントの表・束・方針は、設定ファイルではなく SQLite の `<data_dir>/router.db` に置きます。管理の CLI が同じファイルを書くので、サーバーを動かしたまま変えられます (取り消したトークンは次の要求から断ります)。

- ディレクトリは 0700、`router.db` は 0600 で作ります。表の行の API キーが入っているためです。
- スキーマは `router/src/schema.sql` の 1 本です。別のスキーマで作った `router.db` は、開くときに止まります。移行はしません。メッセージの指示に従って、ファイル (と `-wal`・`-shm`) を消してください。
- 環境変数は読みません。

## 管理の CLI

```
ai_router [--config <file>] serve
ai_router [--config <file>] token create --name <名前> --policy <JSON のファイル>
ai_router [--config <file>] token list
ai_router [--config <file>] token revoke <id|名前>
ai_router [--config <file>] endpoints import <JSON のファイル>
ai_router [--config <file>] bundles set <JSON のファイル>
```

ファイルの代わりに `-` を書くと、標準入力から読みます。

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
| `services` | 使えるサービスの系統: `llm`・`embedding`・`whisper`・`ocr`・`faces`・`clip`・`tts`・`separation`・`upscale`・`image-gen`・`music` | なし |
| `external_providers` | 公開 API の行 (OpenAI・Anthropic・公開のホスト) を使ってよいか。利用者のデータが外へ出る | `false` |
| `default_class` | 要求が指定しないときのクラス: `interactive`・`user_job`・`batch` | `max_class` (書かなければ `interactive`) |
| `max_class` | 指定してよい一番急なクラス。`default_class` は、これより急にはできない | `interactive` |
| `concurrency` | クラスごとの同時実行数 `{interactive, user_job, batch}` | 4・2・2 |
| `tools` | 組み込みツールの方針。`providers` (`builtin:web`・`mcp:<サーバー>` の on/off) と `tools` (ツール名の on/off)。名前のない提供元は off、ツールは提供元に従う。提供元が off のツールを `true` にしても on にはならない | すべて off |
| `mcp_servers` | 使ってよい外部 MCP のサーバー名 | なし |
| `files_bytes`・`files_ttl_seconds` | 仮置きの容量 (バイト、0 は無し) と期限 | 0・3600 |
| `rate_per_minute` | 1 分あたりの要求の回数 | 600 |
| `cors_origins` | 画面から直接つなぐときに許す出どころ (`https://host[:port]`、パスなし) | なし |

`builtin:` の提供元は `files`・`photos`・`media`・`web`・`generate`・`code`・`agent` です。

**今の段で効く欄**:

- `models`・`services`・`external_providers`: `capabilities`・`GET /v1/models`・チャットの `model` の解決。
- `default_class`・`max_class`・`concurrency`・`rate_per_minute`: 互換のチャット API の要求 ([クラスと上限](#クラスと上限))。
- `files_*` は `capabilities` に出すだけです (仮置きは段 R5)。`tools`・`mcp_servers`・`cors_origins` は、まだ何も制御しません。

### endpoints import

RAG-System の `AI_ENDPOINTS` の設定と同じ形の JSON (行の配列) で、表を**まるごと置き換えます**。行の形・欄・サービス名は RAG-System と同じ (`apps/backend-rs/core/src/config.rs` の `AiEndpoint`、サービスは [deploy/ai-services.json](../deploy/ai-services.json))。

- RAG-System は、読めない行を黙って落としますが、取り込みは厳密です。形の違う行・知らないサービス・URL のない行・同じ id の行が 1 つでもあれば、行の番号を挙げて断り、表は変わりません。空の表も断ります。
- id の無い行には、RAG-System と同じ規則で id を付けます。
- 行の API キーは `router.db` に平文で入ります (AI-Router が行を呼ぶときに使う)。`capabilities` を含めて、API の答えには出しません。

### bundles set

同じモデルとして束ねる行の組を、**まるごと置き換えます**。形は RAG-System の設定 `AI_MODEL_BUNDLES` と同じです (`rag_core::llm_bundles::ModelBundle`)。

```json
[ { "id": "gemma4", "label": "Gemma 4", "members": ["local-gemma", "cloud-gemma"] } ]
```

`label` は省けます (メニューに出す名前。省くと `id`)。`id` は、行の id や別の束の id と重ならないこと (方針の `models` は行と束を同じ名前の空間で数えるため)。`members` は、表にある、`model` を持つ LLM の行です。同じ行を 2 回書くと 1 回にします。`[]` で束をなくします。表を取り込み直して束の行が消えたときは、取り込みのときに警告を出し、`capabilities` ではその行を数えません。

`ai_router bundles set` は R1 では `{"name", "rows"}` の形でした。R2 で RAG-System と同じ型に合わせたので、スキーマ (`bundles` の表) も替わっています。R1 で作った `router.db` は開くときに止まります。消して作り直してください。

## 死活

表のサーバー (サービスと URL の組。LLM は 1 モデル 1 行なので、同じサーバーは 1 回だけ) を、裏の巡回が 15 秒ごとに、まとめて 2 秒の待ちで調べます。要求の中では調べません。表は巡回のたびに読み直すので、取り込んだ行は次の巡回で `up` か `down` になります (それまでは `unknown`)。LLM は Ollama の `/api/version`・OpenAI 互換と Anthropic は `GET /models`、そのほかの AI サービスは `/api/ai/status`、YuE2-Turbo は `/internal/load` です (RAG-System の `services::liveness` と同じ)。

## API

トークンは `Authorization: Bearer air_…` で送ります。Anthropic の SDK のために `x-api-key: air_…` も受けます (両方あれば `Authorization`)。

| 道 | 認証 | 中身 |
| --- | --- | --- |
| `GET /healthz` | 不要 | `{"status": "ok", "version": …}` |
| `GET /v1/capabilities` | 必要 | そのトークンで使えるもの |
| `GET /v1/models`・`GET /v1/models/{id}` | 必要 | トークンが使える束と行 |
| `POST /v1/chat/completions` | 必要 | OpenAI 互換のチャット (ストリームあり・なし) |
| `POST /v1/messages` | 必要 | Anthropic 互換のチャット (ストリームあり・なし) |

トークンが無い・違う・取り消し済みは、どれも `401 invalid_token` です (`WWW-Authenticate: Bearer` つき)。ルーターに無い道も、トークンが無ければ 401 を返します (道を問い合わせて探せないように)。トークンがあって道が無ければ `404 not_found`。

### エラー

誤りは文でなくコードで返します。形は、OpenAI の SDK と Anthropic の SDK のどちらも自分の欄を読めるようにしてあります。

```json
{"type": "error", "error": {"type": "rate_limit_error", "code": "too_many_running", "message": "too_many_running"}}
```

`code` が判断に使う値で、`message` は `code` と同じです。`type` は状態から決めます (400 `invalid_request_error`・401 `authentication_error`・403 `permission_error`・404 `not_found_error`・429 `rate_limit_error`・503 `overloaded_error`・それ以外 `api_error`)。429 と 503 の一部は `Retry-After` (秒) を付けます。

| 状態 | `code` | いつ |
| --- | --- | --- |
| 400 | `invalid_json`・`model_missing`・`messages_missing`・`invalid_message`・`invalid_tool`・`invalid_tool_call`・`invalid_priority` | 要求の形が違う |
| 400 | `unsupported_content`・`unsupported_image_url`・`unsupported_tool`・`unsupported_n` | ルーターが扱わないもの (音声・文書のブロック、`data:` でない画像の URL、Anthropic が動かすツール、`n` が 2 以上) |
| 400 | `images_not_supported` | 画像を、画像を読めない行に送った |
| 400 | `invalid_max_tokens`・`invalid_temperature`・`invalid_top_p`・`invalid_stop` | 呼び出しの欄の値が読めない (`max_tokens` は 1 以上の整数、`temperature` は 0 から 2 (Anthropic の形は 1)、`top_p` は 0 から 1、`stop` は空でない文字列の 16 個まで) |
| 400 | `unsupported_response_format`・`unsupported_tool_choice` | 読めない `response_format` (`text`・`json_object`・`json_schema` のほか。Anthropic の形は `json_schema` だけ)・`tool_choice` (`none`・`auto`・`required`・名指しのほか) |
| 400 | `tool_choice_needs_tools`・`unknown_tool_choice` | 道具を強いる `tool_choice` に道具が無い・名指した道具が `tools` に無い |
| 400 | `max_tokens_not_supported`・`temperature_not_supported`・`top_p_not_supported`・`stop_not_supported`・`response_format_not_supported`・`tool_choice_not_supported` | 選んだ行の系統が、その形の欄を持たない (下の表) |
| 403 | `service_not_allowed` | トークンの方針に `llm` がない |
| 404 | `model_not_found` | 名前が表に無い・方針が挙げていない・公開 API の行でトークンが許されていない (どれかは言わない) |
| 429 | `too_many_running`・`rate_limited`・`queue_full` | [クラスと上限](#クラスと上限) |
| 502 | `upstream_error` | 行のサーバーが失敗した (中身はログにも答えにも出さない。行の id だけログに出る) |
| 503 | `model_down` | 行が死活の巡回で落ちていた (束なら、全部落ちていた) |
| 503 | `rows_busy` | 行の枠を、待つ上限 (600 秒) まで待っても取れなかった |

### GET /v1/models

トークンが使える LLM の行 (方針の `models` が id を挙げ、公開 API の行なら `external_providers` が `true`) と束 (名前を挙げたもの) を、行・束の順に返します。OpenAI の一覧と Anthropic の一覧の欄を 1 つにしてあるので、どちらの SDK でも読めます。

```json
{"object": "list", "has_more": false, "first_id": "local", "last_id": "gemma",
 "data": [{"id": "gemma", "object": "model", "type": "model", "created": 0, "created_at": "1970-01-01T00:00:00Z",
           "owned_by": "ai-router", "display_name": "Gemma 4", "kind": "bundle", "state": "up",
           "context_length": 8192, "images": false, "thinking": "toggle", "thinking_levels": ["low", "high"]}]}
```

`kind` は `row` か `bundle`。`state` は `up`・`down`・`unknown`・`unavailable`。URL・グループ・鍵は出しません。**束の能力は、中の使える行の最小**です: 画像は全部が読めるときだけ・思考の切り替えは全部が持つときだけ・深さは共通のもの・窓は一番短いもの。`capabilities` の `bundles` にも同じ欄が出ます。

### POST /v1/chat/completions・POST /v1/messages

`model` に行の id か束の名前を書きます。受けた形をルーターの中の形 (`LlmClient` が取る形) に読み、選んだ行の API (Ollama・OpenAI 互換・Anthropic) で送り、返事を、受けた形に書き直します。OpenAI で受けて Anthropic の行へ、Anthropic で受けて Ollama の行へ、どの組み合わせも通ります。

- **ツール**: `tools` の定義はそのままモデルに渡し、モデルの呼び出し (`tool_calls`・`tool_use`) はそのまま返します。ルーターはツールを動かしません。結果は呼び手が次の要求で返します。
- **画像**: `data:` の URL (OpenAI の `image_url`)・base64 (Anthropic の `image` ブロック)。ルーターは、呼び手が指した別の URL を取りに行きません。
- **ストリーム**: OpenAI は `chat.completion.chunk` と `data: [DONE]` (`stream_options.include_usage` を付けると、最後に使用量)。Anthropic は `message_start` から `message_stop`。道具の呼び出しは、引数が全部そろってから、本文のあとに 1 つずつ出ます (引数の途中は流れません。Ollama の行は呼び出しを丸ごと 1 回で渡すので流しようがなく、OpenAI 互換・Anthropic の行の引数の断片は `LlmClient` が溜めて 1 つにしてから渡します。見送った理由は [llm-call-options-2026-11-01.md](AI/prs/llm-call-options-2026-11-01.md))。呼び手が切れると、行への呼び出しも止まり、枠と同時実行の数は返ります。
- **思考**: OpenAI で受けたときは `reasoning_content` に出します。`reasoning_effort` は `none` で切り、ほかは深さにします。Anthropic では `thinking` が `enabled`・`adaptive` のときだけ思考を頼み (`disabled` と無指定は切る。ただし切れない行は考える)、`output_config.effort` を深さにします。
  - Anthropic の行の思考は、署名ごと、来たとおりに返します。呼び手がそれを次の要求に付けて返すと、同じ行に署名のまま届きます。ストリームでは、署名が全体のあとに分かるので、思考のあとの本文は署名まで待たせて出します (思考の本文は流れます)。
  - 束が前と別の行に替えたときは、前の思考を外して送ります (行ごとに結び付く署名なので)。前の行は、トークンと束ごとに、ルーターが覚えています (再起動で忘れ、そのときは思考を送ります)。
  - 署名のない思考 (Ollama などの行のもの) は、`thinking` を頼んだ呼び手にだけ、署名が空の `thinking` ブロックとして出します。呼び手が返してきても、署名のない思考は送りません。
- **呼び出しの欄**: `max_tokens` (OpenAI の `max_completion_tokens` も)・`temperature`・`top_p`・`stop` (Anthropic は `stop_sequences`)・`response_format` (Anthropic は `output_config.format`)・`tool_choice` は、`rag_core::llm_call::CallOptions` に読み、選んだ行の系統の形で送ります (段 B2b)。要求が欄を持たなければ、行の設定だけが使われます (行の `temperature`・Anthropic の行の既定の `max_tokens` 16384)。要求の `temperature` は、行の `temperature` より先です。`null` は無いのと同じです。`tool_choice: "none"` (Anthropic は `{"type": "none"}`) は欄でなく、道具を渡しません。`auto` も欄ではありません。`metadata`・`n` (2 以上は断る) などは読みません。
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
- **答えた行**: 応答のヘッダ `X-AI-Row` (行の id) と `X-AI-Class` (どのクラスで受けたか)。応答の `model` は、呼び手が書いた名前 (束なら束の名前)。
- **終わり方** (`finish_reason`・`stop_reason`) は、行が言ったとおりです。長さで切れたら `length`・`max_tokens`、止め文字に当たったら `stop`・`stop_sequence`、断ったら `content_filter`・`refusal`。そうでなく道具の呼び出しがあれば `tool_calls`・`tool_use`、なければ `stop`・`end_turn`。行が何も言わなかった (呼び手が止めた) ときも、この最後の 2 通りです。

#### 束と行の選び方

- 行を名前で呼ぶと、その行。束を呼ぶと、落ちていない行のうち、**前にそのトークンが同じ束で使った行の枠が空いていればそれ**、空いていなければ、枠が空いていて、グループの仕事が少ない行 (同じなら束の中の順)。要求の間は替えません。
- **行の枠** (`max_parallel`) は、`rag_core::llm_slots` が配ります。**トークンを「利用者」として**、待っているトークンのうち、その行の枠を最後にもらったのが一番前のトークンへ。同じトークンの中は届いた順です。トークン A が 3 件待っているところへ B の 1 件が来ると、B は A の 2 件目より先に走ります。
- 1 つの行で待てるのは 32 件までで、超えると `429 queue_full`。待つのは最長 600 秒で、過ぎると `503 rows_busy`。

#### クラスと上限

- 要求のクラスは、ヘッダ `X-AI-Priority` (`interactive`・`user_job`・`batch`)、OpenAI 互換の `service_tier: "flex"` (`batch`)・`"priority"` (`interactive`) の順に読みます。無ければ、トークンの `default_class`。トークンの `max_class` より急なものは、`max_class` に下げて受けます (断らない。受けたクラスは `X-AI-Class`)。
- トークンごと・クラスごとの**同時に走る要求の数** (`concurrency`) を超えると `429 too_many_running` (`Retry-After: 1`)。数えるのは、行の枠を待っている間も含みます。
- トークンごとの**1 分あたりの要求の数** (`rate_per_minute`、チャットの要求だけ) を超えると `429 rate_limited` (`Retry-After` は次の 1 分までの秒)。
- 数はプロセスの中にあり、再起動で 0 に戻ります。
- `batch` の要求を、窓の外では受けない決め (方針 §4) は、窓 (段 R3) と一緒に入ります。いまの `batch` は、同時実行の数の上限だけを受けます。

### GET /v1/capabilities

そのトークンの方針で絞った答えです。RAG-System などの呼び手は、これを見て自分の動作を変えます。URL・グループ・API キーは出しません。

| 欄 | 中身 |
| --- | --- |
| `router` | `version`・`public_url` (設定したとき)・`checked_at` (最後の巡回が終わった時刻、ミリ秒) |
| `token` | `id`・`name`・`default_class`・`max_class`・`classes` (指定できるクラス、急な順)・`concurrency`・`rate_per_minute`・`external_providers`・`files_bytes`・`files_ttl_seconds` |
| `services` | 方針の `services` の系統ごとに `state` (`up`・`down`・`unknown`・`unavailable`)・`rows`・`up`。`unavailable` は、使える行が無い |
| `rows` | 使える行: `id`・`service`・`kind`・`state` (`up`・`down`・`unknown`)・`external` (公開 API か)・`latency_ms`。LLM の行は `model`・`label`・`context_length`・`images`・`thinking`・`thinking_levels`・`max_parallel` |
| `bundles` | 使える束: `name`・`label`・`state`・`rows`・`up` (使える行の数と、答えている数)・`context_length`・`images`・`thinking`・`thinking_levels` (中の使える行の最小) |
| `tools` | `providers` (`builtin:` の 7 つの on/off)・`off` (切ったツール名) |
| `mcp_servers` | 方針のとおり |

行が見えるのは、系統が `services` にあり、id (または `*`) が `models` にあり、公開 API の行なら `external_providers` が `true` のときです。束は名前が `models` にあり、中に使える行が 1 つ以上あるときに見えます (束の中の行は、公開 API かどうかだけを調べ、行の id では数えません)。

## 予定

方針の段 ([ai-router-2026-11-01.md](AI/plan/open/ai-router-2026-11-01.md) の §11) のとおりに足します。

- R3: GPU の順番待ちと窓 (`/v1/windows`)・管理の API
- R4: 埋め込み (`/v1/embeddings`)
- R5: AI サービスの API と仮置きのファイル
- R6: ターン API (チャットのハーネス・組み込みツール・外部 MCP)
- R7: セットアップ (ユニット・HTTPS・最初のトークン)
