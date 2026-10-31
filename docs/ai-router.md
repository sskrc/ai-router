# AI-Router

AI-Router は、AI の機能 (LLM と AI サービスの振り分け・GPU の割り振り・チャット) を RAG-System から分けて、別のサーバーとして出す計画です。
RAG-System には AI-Router の URL とアクセストークンだけを設定し、ほかのアプリケーションも同じトークンの仕組みで使えるようにします。
全体の設計と段は [方針](AI/plan/open/ai-router-2026-11-01.md) にあります。

この文書に書くのは、**いま動くものだけ** (段 R1) です。ほかは [予定](#予定) に、方針へのリンクだけを置きます。

## いま動くもの

- アクセストークンの作成・一覧・取り消し (管理の CLI)
- エンドポイントの表と束の取り込み (管理の CLI)
- 表の死活の巡回 (15 秒ごと)
- `GET /healthz` と `GET /v1/capabilities`

LLM を呼ぶ API (OpenAI 互換・Anthropic 互換) と GPU の順番待ちはまだありません。トークンを作って `capabilities` を見るところまでです。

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

**今の段で効くのは、`models`・`services`・`external_providers`・`max_class`・`default_class`・`concurrency`・`rate_per_minute`・`files_*` を `capabilities` に出すところまで**です。要求の中でこれらを守らせる (クラスへの引き下げ・同時実行数と回数の上限・仮置き) のは、互換 API 以降の段です。`tools`・`mcp_servers`・`cors_origins` は、まだ何も制御しません。

### endpoints import

RAG-System の `AI_ENDPOINTS` の設定と同じ形の JSON (行の配列) で、表を**まるごと置き換えます**。行の形・欄・サービス名は RAG-System と同じ (`apps/backend-rs/core/src/config.rs` の `AiEndpoint`、サービスは [deploy/ai-services.json](../deploy/ai-services.json))。

- RAG-System は、読めない行を黙って落としますが、取り込みは厳密です。形の違う行・知らないサービス・URL のない行・同じ id の行が 1 つでもあれば、行の番号を挙げて断り、表は変わりません。空の表も断ります。
- id の無い行には、RAG-System と同じ規則で id を付けます。
- 行の API キーは `router.db` に平文で入ります (AI-Router が行を呼ぶときに使う)。`capabilities` を含めて、API の答えには出しません。

### bundles set

同じモデルとして束ねる行の組を、**まるごと置き換えます**。

```json
[ { "name": "gemma4", "rows": ["local-gemma", "cloud-gemma"] } ]
```

名前は、行の id と重ならないこと (方針の `models` は行と束を同じ名前の空間で数えるため)。中の行は、表にある、`model` を持つ LLM の行です。`[]` で束をなくします。表を取り込み直して束の行が消えたときは、取り込みのときに警告を出し、`capabilities` ではその行を数えません。選び方 (どの行を使うか) と、束の能力が中の行の最小になることは、互換 API の段です。

## 死活

表のサーバー (サービスと URL の組。LLM は 1 モデル 1 行なので、同じサーバーは 1 回だけ) を、裏の巡回が 15 秒ごとに、まとめて 2 秒の待ちで調べます。要求の中では調べません。表は巡回のたびに読み直すので、取り込んだ行は次の巡回で `up` か `down` になります (それまでは `unknown`)。LLM は Ollama の `/api/version`・OpenAI 互換と Anthropic は `GET /models`、そのほかの AI サービスは `/api/ai/status`、YuE2-Turbo は `/internal/load` です (RAG-System の `services::liveness` と同じ)。

## API

トークンは `Authorization: Bearer air_…` で送ります。Anthropic の SDK のために `x-api-key: air_…` も受けます (両方あれば `Authorization`)。エラーは文でなくコードで返します。

| 道 | 認証 | 中身 |
| --- | --- | --- |
| `GET /healthz` | 不要 | `{"status": "ok", "version": …}` |
| `GET /v1/capabilities` | 必要 | そのトークンで使えるもの |

トークンが無い・違う・取り消し済みは、どれも `401 {"error": {"code": "invalid_token"}}` です (`WWW-Authenticate: Bearer` つき)。ルーターに無い道も、トークンが無ければ 401 を返します (道を問い合わせて探せないように)。トークンがあって道が無ければ `404 not_found`。

### GET /v1/capabilities

そのトークンの方針で絞った答えです。RAG-System などの呼び手は、これを見て自分の動作を変えます。URL・グループ・API キーは出しません。

| 欄 | 中身 |
| --- | --- |
| `router` | `version`・`public_url` (設定したとき)・`checked_at` (最後の巡回が終わった時刻、ミリ秒) |
| `token` | `id`・`name`・`default_class`・`max_class`・`classes` (指定できるクラス、急な順)・`concurrency`・`rate_per_minute`・`external_providers`・`files_bytes`・`files_ttl_seconds` |
| `services` | 方針の `services` の系統ごとに `state` (`up`・`down`・`unknown`・`unavailable`)・`rows`・`up`。`unavailable` は、使える行が無い |
| `rows` | 使える行: `id`・`service`・`kind`・`state` (`up`・`down`・`unknown`)・`external` (公開 API か)・`latency_ms`。LLM の行は `model`・`label`・`context_length`・`images`・`thinking`・`thinking_levels`・`max_parallel` |
| `bundles` | 使える束: `name`・`state`・`rows`・`up` (使える行の数と、答えている数) |
| `tools` | `providers` (`builtin:` の 7 つの on/off)・`off` (切ったツール名) |
| `mcp_servers` | 方針のとおり |

行が見えるのは、系統が `services` にあり、id (または `*`) が `models` にあり、公開 API の行なら `external_providers` が `true` のときです。束は名前が `models` にあり、中に使える行が 1 つ以上あるときに見えます (束の中の行は、公開 API かどうかだけを調べ、行の id では数えません)。

## 予定

方針の段 ([ai-router-2026-11-01.md](AI/plan/open/ai-router-2026-11-01.md) の §11) のとおりに足します。

- R2: 互換 API (`/v1/models`・`/v1/chat/completions`・`/v1/messages`)・束の選び方・クラスと同時実行数の上限
- R3: GPU の順番待ちと窓 (`/v1/windows`)・管理の API
- R4: 埋め込み (`/v1/embeddings`)
- R5: AI サービスの API と仮置きのファイル
- R6: ターン API (チャットのハーネス・組み込みツール・外部 MCP)
- R7: セットアップ (ユニット・HTTPS・最初のトークン)
