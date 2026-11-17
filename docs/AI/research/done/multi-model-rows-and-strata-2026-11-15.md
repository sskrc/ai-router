# 1 行で複数モデル・Strata のアンロードと思考の深さ・束と行の関係の調査 (2026-11-15)

利用者の要望 (原文の要旨):

- (a) OpenAI 互換・Anthropic 互換・Ollama 互換の API を指定したとき、**モデルをサーバーから自動で取り、チェックマークを入れて追加できる**ようにしたい。つまり 1 つのバックエンド (行) で複数モデルを持てるようにしたい。
- (b) Strata (別の機械のバックエンド) に**モデルのアンロード**を実装したい。`docs/NewBackends/Readme.md` に「llama.cpp のために OpenAI 互換の API にモデルをアンロードする機能を追加する」とある。Strata は Anthropic 互換 API のほうが ThinkingEffort (思考の強さ) が効きやすい気がするので、**Strata 専用の行の type を作るべきか**を検証したい。
- (c) 既存の束 (`llm_bundles.rs`) と行の関係。

この文書は**事実だけ**を書く (研究の決まり)。直し方・設計は書かない。調べたのは `apps/backend-rs/` の `core`・`router`・`contract`・`llm-wire`、管理画面 `apps/ai-router-admin/src/screens/endpoints/`、`docs/`。コードは変えていない。llama.cpp の事実は、**2026-11-15 に取った master のソース**と README、公式文書で確かめた (用いた URL は 9 節)。AI-Router が同梱する llama.cpp は **b10087** (`native-stack.manifest.json`) で、**master と b10087 の差は見ていない**。

## 0. 先に分かったこと (3 つ)

1. **llama.cpp の router mode へのアンロードは、もう入っている** (段 L1、[new-backends-l1-2026-11-15.md](../../prs/new-backends-l1-2026-11-15.md))。`openai` の行に `router_mode: true` を書くと、`release_model` が `POST <根>/models/unload` を送る。`docs/NewBackends/Readme.md` の 1 行 (ファイル名と中身が同じ。git に未追跡) は、この段の入力で、**中身は 1 行だけ**。
2. **Strata の実体はこのリポジトリのどこにも書かれていない**。`grep -ri strata` で出るのは `docs/AI/prs/ai-liveness-polling-2026-10-18.md` の 2 か所 (53・58 行。「別ノードの 3 つ (P40 と Strata の機械、落ちている)」「チャットのメニュー ... 選んでいる行 (Strata)」) だけ (`~/Desktop/RAG-System-2` に同じ文書の写し)。行の表は設定ファイルでなく SQLite の `router.db` に入る (`docs/ai-router.md` 111 行) ので、Strata の行の `service`・URL・`router_mode` の有無は、**dev の `router.db` を見ないと分からない** (この調査では見ていない)。`ai-router-dev.toml` に行は無い。以下、Strata は「llama.cpp の llama-server を指す LLM の行」という利用者の想定で書く。
3. **管理画面にも API にも「サーバーのモデル一覧を取る」口は無い**。管理の API は `tokens`・`endpoints`・`bundles` だけ (`router/src/admin.rs` 48〜54 行)。`GET /models` を呼ぶのは死活の巡回 (数を数えるだけ) と L1 のアンロード (載っているかを見るだけ) で、**モデルの id を行に取り込む処理は無い**。

## 1. 行のデータ構造と「1 行 = 1 モデル」の埋め込まれ方

### 1.1 行と type の一覧

行は `ai_router_core::config::AiEndpoint` (`core/src/config.rs` 52 行〜)。必須は `service`・`url`・`group`、あとは任意の欄。`service` の一覧は `deploy/ai-services.json`:

| family | service |
| --- | --- |
| llm | `ollama`・`openai`・`anthropic` |
| whisper / ai-worker / tts / separation | `whisper`・`yomitoku`・`face`・`clip`・`kokoro`・`separator` |
| 別の機械のエンジン | `image-gen`・`music-gen`・`yue2-turbo`・`tts-wrapper`・`triposr`・`hyperflow` |
| embedding | `embedding` |

LLM の `service` は `LlmProvider` (`llm-wire/src/llm.rs` 41〜 行) の 3 値だけ (`LlmProvider::of`)。**4 つ目の LLM type は `llm.rs` の enum に 1 つ足し、`llm_wire_callers.rs` の試験が「`llm.rs` の外で系統を見分けない」ことを見張っている** (`llm.rs` 冒頭のコメント)。

行の欄ごとに、持てる service は `ai_backends::traits` (`core/src/ai_backends.rs` 121 行) が決め、`normalize_ai_endpoints` (`config.rs` 327 行) が持てない欄を捨てる。LLM の行の欄は `llm_row_fields` (`ai_backends.rs` 189 行): `model`・`label`・`temperature` (Anthropic は無し)・`context_length`・`images` (Ollama は無し)・`thinking`・`thinking_level`・`thinking_levels`・`thinking_wire` (Ollama は無し)・`router_mode` (`openai` だけ)・`max_parallel`。

### 1.2 書き方 (TOML でなく JSON)

- 行の表は TOML に書かない。`router.db` の `endpoints` 表 (`position, id, service, url, body`、`router/src/endpoints.rs` 64〜 行) に、**行の JSON (`AiEndpoint` をそのまま) が `body` に入る**。入口は 3 つ: 管理の CLI `ai_router endpoints import <JSON>` (`docs/ai-router.md` 134 行)・管理の API `PUT /admin/endpoints` (表を丸ごと置換。`admin.rs` 218 行)・セットアップの最初の表 (`--if-empty`)。
- JSON の例 (`docs/ai-router.md` 189 行、`endpoints.rs` の試験): `{"service": "ollama", "url": "http://127.0.0.1:11434", "group": "gpu1", "model": "gemma4:e4b", "id": "gemma", "api_key": "..."}`。OpenAI 互換の URL は `/v1` つき (`LlmProvider::url_example`、`llm.rs` 158 行: `http://127.0.0.1:8080/v1`)。Anthropic は `https://api.anthropic.com` (`/v1` つきも受ける。`anthropic_compat::url`)。
- `endpoints::parse` (25 行) は厳密 (形の違う行・知らない service・URL なし・id の重なりがあれば全体を断る。空の表も断る)。上限 512 行。

### 1.3 「1 行 = 1 モデル」が埋め込まれている場所

宣言そのものが `config.rs` 46〜51 行のコメント (「LLM rows are **one row = one model**: the same URL appears once per model it should serve」)。実体は次のとおり。

| 場所 | 前提 |
| --- | --- |
| `AiEndpoint.model: Option<String>` (`config.rs` 66 行) | 欄が**文字列 1 つ**。Vec ではない |
| `derive_row_id` (243 行) | id が `sha256(service\|url\|model)` の先頭 12 桁。model が id の材料 |
| `LlmModel::from_endpoint` (497 行) / `llm_models` (702 行) | `model` が空の LLM 行は**行として数えない** (`None`)。`LlmModel.model: String` (1 つ)。`label` の既定は `"{model} @ {group}"` |
| `LlmRow.model` (`llm.rs`) と `LlmClient::model()` | 呼び出しは行の `model` を 1 つ使う。空なら `the {provider} row has no model` |
| `llm_slots.rs` | 枠は**行の id** で数える (`acquire_for(&row.id, row.max_parallel, ...)`、323 行・`is_free` 392 行)。`max_parallel` は行の欄 |
| `row_choice.rs` | 束の中の行選びは `RowLiveness::answers(service, url)` と `group` だけを見る (行の model は見ない)。`RowChoice` の使用数は**グループごと** |
| `llm_bundles.rs` | `ModelBundle.members` は**行の id** の列。`check_model_bundles` (91 行) は「LLM の行で `model` が空でない」ことを求める |
| `gpu_group.rs` | `endpoint_key`・`llm_key` (52・58 行) = `ModelKey(group, service, model)`。アービターの表はモデル単位。`evict_model` (104 行) は `endpoint.model == key.model` の行を探して `release_model(&key.model)` を送る (109 行)。**複数モデルを 1 行に持つと、この一致の比べ方が成り立たない** |
| `router/src/models.rs` | `GET /v1/models` の `id` は**行の id**または束の名前 (`ModelEntry`・`row_target` 68 行・`resolve` 75 行)。要求の `model` も行の id か束の名前で引く。方針 (`policy.models`) も行の id・束の名前を並べる (`policy.rs` 142 行) |
| `router/src/row_facts.rs` | サーバーが言ったモデルの能力 (窓・画像・思考・ツール) は**行ごと**に持つ |
| `router/src/liveness.rs` | 死活は**(service, URL) ごと**に 1 回 (`targets` 258 行: 「The table lists an LLM server once per model」)。**同じ URL の複数行を 1 つのサーバーとして巡回するのは既にある** (試験 `a_server_listed_once_per_model_is_asked_once`) |
| `llm-wire` の `ModelCatalog` | `/props` の答えのキャッシュは**サーバーの URL をキー**にする (`llm.rs` 484 行: `remembered(endpoint.base_url.clone(), ...)`)。モデルでは分けない。`refused_thinking`・`refused_levels` は行の id がキー |
| 管理画面 | 行 1 枚のカードに `model` の入力欄が 1 つ (`LlmFields.tsx` の `ModelFields`)。保存は `PUT /admin/endpoints` に**表の全行**を送る (`EndpointsScreen.tsx` の `save` → `api.saveEndpoints(rows)`)。新しい行は `newRow` (`endpointRows.ts`) が `randomUUID()` の id を付ける |
| 生成された型 | 管理画面の `AI_SERVICE_TRAITS`・`AiEndpoint` の TS 型は Rust の試験が `apps/ai-types` に書く (`docs/ai-router.md` 896 行)。欄を足すと、この生成も変わる |

**すでにある「1 行で複数モデル」の前例**: `separation` の行の `allowed_models: Vec<String>` (`config.rs` 148 行)。エンジンの `GET /api/ai/models` が返す一覧のうち、管理者が許したものだけを利用者が選べる (`permitted_models` 203 行。無ければエンジンの先頭の 1 つ)。管理画面では **1 行のテキスト入力 (カンマ区切り)** (`LimitFields.tsx` の `AllowedModelsField`)。チェックマークの一覧ではない。これは LLM のアービターには関わらない (`separation` の行のモデルは `ModelKey` の model を持たない)。

### 1.4 呼び手の側 (参考)

- 呼び手 (ai-chat・RAG-System) は `GET /v1/models` の `id` をそのまま保存する (`docs/ai-router.md` 1028 行)。複数モデルを 1 行に持たせたとき、その行から出る `id` が何になるかで呼び手の保存値が変わる。この調査では ai-chat のコードは読んでいない。
- 同じ URL に model だけ違う行を並べる使い方は**今も許され、本数の上限は無い** (`docs/ai-features.md` の行の表の前文。`MAX_ROWS` 512 は表全体)。row の `api_key` は行ごとに持つ。

## 2. サーバーからのモデル一覧の取得

### 2.1 今のコードで呼んでいるもの

| API | 呼んでいるか | 呼び口 | 何に使うか |
| --- | --- | --- | --- |
| OpenAI 互換 `GET {base}/models` | **呼ぶ。ただし id は読まない** | `LlmServer::models_request` (`llm.rs` 346 行) → `oai::request(.., GET, endpoint, "models")`。`probe` (282 行) が `data` の**件数**だけ数える (`ServerState::Up.models_listed`)。`reachable` は応答の有無だけ | 死活の巡回 (2 秒の時間切れ、15 秒おき。`liveness.rs` の `PROBE_TIMEOUT`・`INTERVAL`) |
| 同上 (router mode) | 呼ぶ。`data[].id` と `status.value` を**読む** | `oai::unload_router_model` (`openai_compat.rs` 108 行)・`router_model_held` (94 行)。送り先は URL の末尾の `/v1` を除いた根 (`Endpoint::server_root` 49 行) | L1 のアンロードの前後の確認 (1 回 10 秒、最大 30 回、1 秒おき) |
| Anthropic 互換 `GET /v1/models` | 呼ぶ。件数だけ | `models_request` の `Wire::Anthropic` 枝 → `ant::request` (`anthropic_compat.rs` 112 行) | 死活の巡回 |
| Anthropic `GET /v1/models/{model}` | 呼ぶ | `anthropic_compat::model_info` (1165 行)・`ModelCatalog::anthropic_info` (`llm.rs` 489 行、1 分覚える) | `max_input_tokens` と `capabilities.image_input.supported` を読む (窓・画像) |
| Ollama `GET /api/tags` | **どこも呼んでいない** (`apps/` 全体を grep して 0 件) | - | - |
| Ollama `GET /api/ps` | 呼ぶ | `Ollama::ps`・`loaded` (`ollama.rs` 165・171 行) | 載っているモデルの一覧・VRAM の量・アンロードの確認 |
| Ollama `POST /api/show` | 呼ぶ | `Ollama::show` | モデルごとの画像・思考・窓・ツールの能力 |
| llama-server `GET /props` | 呼ぶ | `llama_server_props` (`openai_compat.rs` 882 行)。`{根}/props` (**`?model=` なし**) | 窓 (`default_generation_settings.n_ctx`)・画像・思考の切り替え (`chat_template` に `enable_thinking` があるか)・ツール |

つまり、**3 系統のどれも「モデルの id の一覧を読んで返す」関数は無い**。`GET /models` の本文を読む関数は `router_model_held` (1 つの id を探す) だけ。

### 2.2 認証・時間切れ・上限

- **鍵**: `openai` 行は `Authorization: Bearer` (`http::with_api_key`)、`anthropic` 行は `x-api-key` と `anthropic-version` (`ant::request`)、`ollama` 行は鍵があれば Bearer (`Ollama::request`)。鍵は行ごとで、**その行の URL にだけ**付く (`llm.rs` の `LlmHttp` のコメント)。鍵の優先は行の `api_key`、なければ `OPENAI_API_KEY`/`ANTHROPIC_API_KEY` (`api_key_to_send` 306 行)。
- **答えの大きさ**: `read_json_capped(.., AI_STATUS_MAX_BYTES)` = **1 MiB** (状態の答え。`llm-wire/src/http.rs`)。一覧に使うなら、OpenRouter のような数百モデルを返すクラウドの一覧は、この上限と 16 MiB (`AI_RESPONSE_MAX_BYTES`) のどちらを使うかが決まっていない (今の呼び口は 1 MiB)。
- **時間切れ**: 巡回 2 秒、L1 の `GET /models` 10 秒、`/props` 5 秒、`model_info` 5 秒。クライアントの接続の時間切れは `ai` が 5 秒、`external` が 10 秒 (`core/src/http.rs` 125 行・`Clients::new`)。**`openai`・`anthropic` の行は `external`、`ollama` は `ai` のクライアント**を使う (`LlmServer::new`、`llm.rs`)。
- **リダイレクト**: どちらのクライアントも**追わない** (`redirect::Policy::none()`、`core/src/http.rs` 131 行。SR-67)。環境の proxy も読まない (`no_proxy()`)。
- **SSRF の関所**: LLM の行の URL に、**接続先のアドレスを検査する関所は無い**。行の URL は管理者が書くもの (管理の API は `admin` の方針のトークンだけ。`admin.rs` の `admin_only`) で、`row_reach` (`config.rs` 667 行) は URL の文字だけで ThisMachine / OtherNode / HostedApi に分ける**推測**であり、接続を止めない (「A guess from the URL alone (no lookup)」)。止めるのは別の規則: 自分の API を話すエンジン (`tts-wrapper`・`triposr`・`hyperflow`) の行は公開アドレスを断る (`check_ai_endpoints` 433 行の `NeedsPrivateAddress`)。モデルが選んだ URL を取りに行く経路だけが「検査する中継」を通る (`docs/ai-router.md` 115 行)。
  - したがって、**管理者が画面に打った URL へ AI-Router が `GET` を送る口 (一覧の取得)** を足すと、それは管理者の権限で任意の URL (loopback・内部ネットワーク含む) に `GET` を送る口になる。今の管理の API にそのような口は無い。
- **鍵の扱い (保存と再送)**: 保存後の行の鍵は画面に出ない (`api_key: ""`、`redacted` 386 行)。`PUT` で `""` が来ると、**同じ id・同じ URL の行の今の鍵を残す**。URL が変わった行は鍵を引き継がない (`keep_keys`、`admin.rs` 204 行)。したがって、画面で URL を打ち替えて一覧を取るとき、保存済みの鍵を使えるのは URL を変えていないときだけ、という既存の規則がある。

### 2.3 管理画面のエディタが今どう行を作るか

- 画面は `EndpointsScreen.tsx`。サービスを選ぶ (`SelectMenu` の「行を足す」) と `newRow(service, kinds)` (`endpointRows.ts`) が `{service, url: url_example, group: default_group, id: randomUUID()}` を作り、カードを開く。
- カードの欄は `ConnectionFields` (service・group・url・api_key)・`ModelFields` (model・label・images・context_length・temperature)・`ThinkingFields`・`LimitFields`・`OperationFields` (`max_parallel`・`router_mode`)。**欄の有無はバックエンドの `traits` の `fields` を読んで決める** (`hasField`、サービス名では決めない)。
- `model` は**自由入力の 1 つのテキスト欄** (`placeholder` は `kind.model_example`、Ollama は「無ければ pull」の説明 `can_pull`)。サーバーに聞く部分は無い。保存は表全体を 1 回の `PUT`。
- `router_mode` は `SelectMenu` (オフ/オン) で、管理者が書く (自動では判定しない。`docs/ai-features.md` 52 行)。

## 3. アンロード

### 3.1 今ある実装 (L1)

出どころは [new-backends-l1-2026-11-15.md](../../prs/new-backends-l1-2026-11-15.md)・`docs/ai-features.md` 112〜120 行・`docs/ai-router.md` 576 行。

- **送り先ごとの下ろし方** (アービターが「別のモデルが部屋を要る」ときに `EndpointEvictor::evict` → `evict_model` (`gpu_group.rs` 104 行) → `LlmServer::release_model` (`llm.rs` 359 行)):

| 送り先 | 下ろし方 |
| --- | --- |
| `ollama` | そのモデルだけに `keep_alive: 0` を送り (`Ollama::unload`、`/api/chat` に空の `messages`)、`/api/ps` から消えるまで 1 秒おき最大 30 回 (`unload_and_wait` 194 行)。同じサーバーの別のモデルは下ろさない |
| `openai` + `router_mode: true` | `GET <根>/models` で `status.value` が `loaded`/`loading` を確かめ、`POST <根>/models/unload {"model": <行の model>}` を 1 回、`GET /models` を 1 秒おき最大 30 回見て `loaded`/`loading` でなくなるのを待つ (`unload_router_model`)。載っていなければ何も送らない。`status` の無い一覧 (単体の llama-server) には何も送らない (`NotARouter`)。ロードは送らない |
| `openai` (`router_mode` なし)・`anthropic` | **何も送らない** (`release_model` の最後の枝)。この行のグループは他のサービスと分け合えない (`ServiceTraits::needs_group_alone`、`ai_backends.rs` 100 行) |

- **失敗は捨てる**: 一覧が読めない・拒否 (408・409・429 以外の 4xx はすぐ諦める)・30 回見ても載ったまま・`status` の無いサーバーは `warn` に残して先へ進む。
- **`router_mode` は自動判定しない**: クラウド API に `/models/unload` を送らないため管理者が書く欄 (`config.rs` 150〜156 行)。`LlmServer::with_router_mode` は `openai` の系統だけが受ける (`llm.rs` 268 行)。`ServiceTraits::unloads(row)` (111 行) が真の行は、同じグループに他のサービスを置ける。
- **アンロードのキーは行ごと**: 同じ router の URL に model を変えた行を並べ、それぞれ `router_mode: true` にする使い方が今の形 (`evict_model` が `endpoint.model == key.model` の行の URL で `seen` を管理する。109 行)。

### 3.2 llama.cpp の llama-server にできること・できないこと

master のソース (`tools/server/server.cpp`・`server-models.cpp`・`server-http.cpp`) と README で確かめた。

**router mode (モデルを指定せずに起動した llama-server)**:

- ルート (`server.cpp` 555〜559 行): `POST /models` (追加)・`POST /models/load`・`POST /models/unload`・`GET /models/sse`・`DELETE /models`。`GET /models`・`GET /v1/models` は router 用の答え (`get_router_models`)。
- `POST /models/unload {"model": "<id>"}` → `{"success": true}`。**非同期**: 子のプロセスに止めを頼むだけで、状態の変化は監視側が反映する (`server_models::unload`、`server-models.cpp` 1360 行。「status change will be handled by the monitor」)。**読み込みの最中なら強制終了** (「force-killing」)。`model` が一覧に無ければ「model is not found」、走っていなければ「model is not running」のエラー (どちらも `res_err`。状態コードの数字は読んでいない)。
- `POST /models/load {"model": "<id>"}` → `{"success": true}`。
- `GET /models` の `status.value`: `unloaded`・`loading`・`loaded`・`sleeping`・`downloading`・`incomplete` (`unloaded` に `failed: true`・`exit_code` が付くことがある)。L1 が読む値と同じ。
- 1 つのモデル = 1 つの**子の llama-server プロセス**。`--models-max N` (既定 4、0 = 無制限) を超えると**最後に使ったものから自動で下ろす**。`--models-memory-margin N` (空きを MiB で保つ。入らなければ LRU で下ろす)。`--models-autoload`/`--no-models-autoload` (既定は要求のたびに自動ロード)。`--models-dir`・`--models-preset` (INI。プリセットの `load-on-startup`・`stop-timeout` (既定 10 秒)) で一覧を決める。
- 要求のモデルの振り分け: POST は本文の `model` (`/v1/chat/completions`・`/v1/messages` とも `proxy_post`、`server.cpp` 525〜535 行)。GET は `?model=`。
- **`GET /props` (`?model=` なし) は router 自身の答え**で、`role: "router"`・`max_instances`・`models_autoload`・ダミーの `default_generation_settings: {n_ctx: 0}` を返し、**`chat_template`・`modalities` を含まない** (`server-models.cpp` `get_router_props` 2053〜2078 行)。モデルごとの能力は `GET /props?model=<id>` で読む (README の「`/props?model=(model_name)` in router mode」)。**`role: "router"` が router mode の判定に使える**。
- **`--api-key` は `/models/*` にも掛かる**: 認証の前処理 (`server-http.cpp` 347〜373 行) は `GET /health`・`/v1/health` と UI の資産だけを免除し、`Authorization: Bearer <key>` か **`X-Api-Key: <key>`** を受ける。`Authorization` が空のときだけ `X-Api-Key` を見る。L1 の「鍵は Bearer」は通る。**`anthropic` 行の `x-api-key` も通る** (HTTP のヘッダ名は大文字小文字を区別しない)。b10087 でも同じかは未確認。

**単体のモデルのサーバー (`-m model.gguf`)**:

- **アンロードの API は無い**。重みを手放す手段は `--sleep-idle-seconds N` の**自動のスリープ**だけ (モデルと KV キャッシュを RAM から下ろし、次の要求で戻る。`GET /health`・`/props`・`/models`・`/metrics` は時計を進めず起こさない。`/props` の `is_sleeping` で見える)。外から「今すぐ下ろせ」とは言えない。
- `POST /slots/{id}?action=erase` は**そのスロットの KV (プロンプトのキャッシュ) を消す**だけで、重み・VRAM は下りない (README: 「Erase the prompt cache of the specified slot」)。`--slot-save-path` はスロットの保存・復元用。アンロードの代わりにならない。

**まとめ**: Strata が単体の llama-server なら、AI-Router から送れる「下ろす」は無い (スリープの設定をサーバー側で置くしかない)。router mode で起動してあれば、`router_mode: true` で今のコードが下ろす。b10087 に router mode があるか・`/models/unload` の道が master のとおりかは、L1 の記録にも「見られなかったこと」に書いてあり、この調査でも**確かめていない**。

### 3.3 ほかの互換サーバー (簡潔に)

- **Ollama**: `keep_alive: 0` (`/api/generate` は空の prompt、`/api/chat` は空の `messages`。応答の `done_reason: "unload"`)。載っているものは `GET /api/ps`、持っているものは `GET /api/tags` (`models[].name`・`size`・`details` など)。今のコードは前者 2 つ (`keep_alive`・`ps`) を使い、`/api/tags` は使っていない。
- **LM Studio**: REST の `POST /api/v1/models/unload` (本文に `instance_id`)・`POST /api/v1/models/load`・`GET /api/v1/models` (公式文書。`instance_id` は一覧の `loaded_instances[].id`。同じモデルを複数載せると `key:2` のような形になるという記述は第三者の文書だけで、公式では確かめていない)。CLI は `lms unload <model_key>`・`lms unload --all`。TTL による自動の退避 (`ttl and auto evict`) もある。AI-Router のコードに LM Studio 用の分岐は無い (OpenAI 互換の `openai` 行としては話せるが、`/models/unload` の道が違う: LM Studio は `/api/v1/...`、llama.cpp は `/models/...`)。
- **vLLM・OpenAI・Anthropic 本体**: モデルをアンロードする API は持たない (クラウドは手元の VRAM を使わない)。この調査では vLLM の文書は読んでいない。

## 4. ThinkingEffort (思考の深さ)

### 4.1 AI-Router の枠組み (`contract/src/thinking.rs`)

- 行の欄: `thinking` (`toggle`・`always`・`none`、無ければサーバーの答え)・`thinking_level` (既定の深さ)・`thinking_levels` (利用者が選べる深さ)・`thinking_wire` (送り方)。
- 深さの語 (`ThinkingLevel`): `minimal`・`low`・`medium`・`high`・`xhigh`・`max`。系統が送れる深さ (`LlmProvider::thinking_levels`、`llm.rs` 102 行): Ollama = low〜high、OpenAI 互換 = minimal〜xhigh、Anthropic = low〜max。
- 送る中身は `thinking::resolve` (`thinking.rs` 160 行) が**1 か所**で決める: `row.thinking` のあと `facts.thinking.support` (サーバーの答え) の順。どちらも無い (`None`) か `none` なら **`ThinkingMode::Unsent` = 何も送らない**。`toggle` は、利用者が切れば `Off`、`always` は `On(level)`。
- 送り方 (`ThinkingWire`、`thinking.rs` 102 行)。`thinking_wire` は行の値 → サーバーの答え (`/props` に答えたら `ChatTemplateKwargs`) → 系統の最初、の順 (`LlmClient::thinking_wire`、`llm.rs` 1018 行)。
  - `openai`: `reasoning_effort` (既定の先頭) / `chat_template_kwargs`。
  - `anthropic`: `disabled` / `between_tools` (思考を**切る**ときの `thinking.type`)。

### 4.2 `openai` の行が llama-server に実際に送るもの

`oai::apply_thinking` (`openai_compat.rs` 192 行):

| 送り方 (wire) | 思考 on | 思考 off |
| --- | --- | --- |
| `chat_template_kwargs` (llama-server が `/props` に答えたときの自動の既定) | `chat_template_kwargs: {"enable_thinking": true}` (**深さは載らない**) | `{"enable_thinking": false}` |
| `reasoning_effort` (行で指定したとき) | `reasoning_effort: "<level>"` (深さが無ければ何も送らない) | `reasoning_effort: "none"` |
| 送らない (`Unsent`) | 何も無い | 何も無い |

- `ThinkingWire::carries_depth` は `ChatTemplateKwargs` で偽。`levels_on` が空を返し、`abilities_of`・`choosable_levels` の結果の深さの一覧も空。**管理画面も、`thinking_wire = chat_template_kwargs` の行では深さの欄を出さない** (`LlmFields.tsx` の `familyLevels`)。したがって、**llama-server の行は、行を手で `reasoning_effort` に切り替えない限り、深さを 1 つも送らない**。
- 深さを `reasoning_effort` で送った場合、llama.cpp 側では (`server-common.cpp` 1642〜1650 行): `"none"` なら `enable_thinking = false`、それ以外の空でない値は **`chat_template_kwargs["reasoning_effort"]` に入れて、チャットテンプレートの変数として渡すだけ**。深さが効くのは**テンプレートがその変数を読むモデルだけ**で、読まないテンプレートでは無視される (どのモデルのテンプレートが読むかは、この調査では確かめていない)。
- llama.cpp にはトークン数で思考を切る道がある: 要求の `reasoning_budget_tokens` (別名 `thinking_budget_tokens`、既定 -1 = 無制限、サーバーの `--reasoning-budget N`。N=0 は即終了)。思考の開始・終了タグが取れたモデルでは、サンプリング側で上限を守らせる (`server-common.cpp` 1663〜1677 行)。**AI-Router の `openai` 経路は、この欄を一度も送らない** (`apply_thinking` に無い。`llm_call::apply_openai` も深さは扱わない)。これが「深さを変えても効かない」ことの有力な候補。
- 思考を on にしても、**router mode では `thinking` の欄が空なら何も送らない**: `read_facts` の `OpenAi` 枝 (`llm.rs` 898 行〜) は `llama_server_props(.., endpoint)` を `?model=` なしで呼ぶ。router の `/props` は `chat_template` を含まないので `props_thinking_switch` は `None` → `support: None` → `resolve` は `Unsent` (`row.thinking` を管理者が書いた行だけが送る)。同じ理由で、画像・ツール・窓 (`n_ctx: 0` は捨てる。`props_context_length` 940 行) も、router の行では**サーバーから分からない** (`row.images`・`row.context_length` の値だけ)。`ModelCatalog` の `/props` のキャッシュのキーも URL (モデルではない) なので、`?model=` を付けても、同じ router の複数モデルの答えが 1 つのキーに混ざる。
- `reasoning_format` (llama.cpp の `--reasoning-format`、要求の `reasoning_format`) は AI-Router からは送らない。返ってくる `reasoning_content` を読む側 (`openai_compat` の SSE) は持つ。

### 4.3 `anthropic` の行が送るもの (`anthropic_compat::apply_thinking`、144 行)

- on: `thinking: {"type": "adaptive", "display": "summarized"}`、深さがあれば `output_config: {"effort": "<level>"}`。
- off: `thinking: {"type": "disabled"}` (wire が `between_tools` なら `"between_tools"`)。
- **`thinking: {"type": "enabled", "budget_tokens": N}` は一度も送らない**。`budget_tokens` はコード中に無い。Anthropic の行は「今のモデルは既定で思考する」ので、サーバーの答えの既定は `Always` (`read_facts` の `Anthropic` 枝)。思考を切れるようにするのは管理者の `thinking: toggle`。温度は送らない (`takes_sampling` が偽)。

### 4.4 llama-server の `/v1/messages` (Anthropic 互換) が受けるもの

`tools/server/server-chat.cpp` の `server_chat_convert_anthropic_to_oai` (391 行〜、master) を読んだ。公式の発表文 (HF のブログ) は「`/v1/messages`・`/v1/messages/count_tokens`、ツール使用、画像、拡張思考 (`thinking` 引数)」を対応としている。

| 要求の欄 | llama.cpp の扱い (master) |
| --- | --- |
| `thinking: {type: "enabled", budget_tokens: N}` | `thinking_budget_tokens = N` (省略時 10000)。これが**思考のトークン上限** (`reasoning_budget_tokens`) になる (653〜660 行) |
| `thinking: {type: "adaptive" \| "disabled" \| "between_tools"}` | **何もしない** (`enabled` の枝だけ)。したがって、`disabled` で思考を切ることは**できない** |
| `output_config: {effort: "<x>"}` | `reasoning_effort = <x>` に写す (662〜668 行)。あとは OpenAI 経路の `reasoning_effort` と同じ扱い (`"none"` → 思考 off、それ以外はテンプレートの変数) |
| `chat_template_kwargs` | **そのまま通す** (`temperature`・`top_p`・`top_k`・`stream`・`id_slot` と同じ「通す欄」。`enable_thinking` を直に書ける。AI-Router は Anthropic 経路でこの欄を送らない) |
| `metadata.user_id` | `__metadata_user_id` に写す |
| `extra_params` | llama.cpp 独自の欄 (`seed`・`min_p` ...) を本文の外から混ぜる口 |
| 入力の `thinking` ブロック | 本文を `reasoning_content` に足す (459〜460 行)。署名は見ない |
| 出力の `thinking` ブロック | `signature: ""` (空) で返す (`server-task.cpp` 753〜756 行・stream は 830・1386 行) |
| 認証 | `x-api-key` (`X-Api-Key`) を受ける (`server-http.cpp` 362 行) |
| `GET /v1/models/{id}` | **ルートが無い** (`server.cpp` 179・180 行は `/models`・`/v1/models` だけ)。AI-Router の `anthropic_info` (窓・画像を読む) は llama-server では `None` |

### 4.5 効かない理由の候補 (事実からの整理。原因の断定ではない)

1. (`openai` 経路) 既定の送り方が `chat_template_kwargs` で、深さを持たない。`reasoning_effort` に切り替えても、llama.cpp はテンプレートの変数として渡すだけ。トークン上限 (`reasoning_budget_tokens`) は送っていない。
2. (router mode) `/props` を `?model=` なしで読むので、思考の切り替え・画像・ツールの能力が分からず、`thinking` の欄を書かない行は思考の欄を**何も送らない**。
3. (`anthropic` 経路を llama-server に向けた場合) `output_config.effort` は `reasoning_effort` に写るので、OpenAI 経路で `reasoning_effort` を送るのと**同じ内部の値**に落ちる。`adaptive`・`disabled` は無視される (切れない)。`budget_tokens` を送る `enabled` を AI-Router が使わないので、トークン上限は掛からない。したがって、**今のコードのままなら、Anthropic 経路に替えても深さの効き方は同じ**。違いが出るのは、`type: "enabled"` と `budget_tokens` を送る実装を足したときと、`chat_template_kwargs` を足したときだけ。
4. (Anthropic 経路の副作用) `GET /v1/models/{model}` が 404 になり、窓 (`max_input_tokens`)・画像の情報がサーバーから取れない (`row.context_length`・`row.images` の値だけ)。`/props` は Anthropic の枝では読まない。温度の欄が無い (`takes_sampling` が偽) ので、`temperature` を llama-server に送れない。
5. (共通) モデルのテンプレートが `reasoning_effort` を読むかどうかは、モデルごと。この調査では、Strata のモデルが何で、テンプレートが何かは分からない。

## 5. 束 (bundle) と行の関係 (c)

- 束は `ModelBundle {id, label, members}` (`llm_bundles.rs` 41 行)。`members` は**行の id**の列。「同じモデルが複数の機械 (またはアカウント) にある」ことを管理者が宣言するもので、「最良の答え」を選ぶ・モデルを混ぜるものではない (ファイル冒頭のコメント)。束は `router.db` の `bundles` 表に入り、管理画面と `ai_router bundles set` が編集する (`docs/ai-router.md` 198 行)。
- 束を呼ぶと、**落ちていない行のうち、前の行 (`X-AI-Prefer-Row` か、同じ利用者が前に使った行) の枠が空いていればそれ、なければ枠が空いてグループの仕事が少ない行、同じなら束の中の順** (`choose_member` 116 行・`docs/ai-router.md` 385 行)。要求の間は行を替えない。
- 束の能力は**中の行の最小** (`least` 138 行): 画像・ツールは全部ができるときだけ、思考の切り替えは全部が持つときだけ、深さは共通のもの、窓は最短。
- 束の名前は、行の id と同じ名前の空間 (`check_model_bundles` が重なりを断る)。方針の `models` も `GET /v1/models` の `id` も行と束を同じに数える。
- 束のメンバーの条件: LLM の行で `model` が空でない (`check_model_bundles` の `NotAnLlmRow`)。行の表を取り込み直して束の行が消えると、取り込みの答えに `bundles_losing_rows` が出て、`capabilities` ではその行を数えない (`admin.rs` の `replace_endpoints`)。
- **束の中の行は「モデル 1 つの行」であることが前提**: `bundle.rows(models)` は `find_llm_model(models, id)` (`LlmModel` の id) で引く。同じ model を複数の機械に置くときに、機械ごとに 1 行 (`url`・`api_key`・`group` が違う) を作って束ねる使い方。
- 「1 行で複数モデル」と束の関係は**直交する**: 束は「複数の行 = 同じモデル」(横に束ねる)、要望 (a) は「1 つのサーバー = 複数のモデル」(縦に持つ)。今の表では、後者は「同じ URL の行を model ごとに並べる」で表せ、それを束ねると「複数の機械に同じモデルがある」になる。

## 6. Strata 専用の type を作る場合と、既存の type の拡張で済ませる場合 (材料)

Strata を「`router_mode` の llama-server を指す行」と想定する。**型 (type) を足す側**は `LlmProvider` に 4 つ目 (例: `strata`)、**拡張側**は `openai` (または `anthropic`) の行に欄を足す。コードの事実から:

| 観点 | 専用 type (4 つ目の LLM type) | 既存の `openai` の拡張 | 既存の `anthropic` の拡張 |
| --- | --- | --- | --- |
| アンロード | `LlmProvider::unloads`・`release_model` に枝を足す。L1 の `unload_router_model` は `openai_compat` にあり、別の type から呼べる | **今あるもの** (`router_mode`)。足すものは無い | `Wire::Anthropic` の `release_model` は何もしない (`llm.rs` 359 行の最後の枝)。llama-server の `/models/unload` を `anthropic` から呼ぶ枝を足す必要がある。`has_router_mode` は `OpenAi` だけ (`llm.rs` 82 行)。`with_router_mode` も `OpenAi` だけが受ける |
| 思考の深さ | 専用の `apply_thinking` を書ける (budget・`chat_template_kwargs` など) | `apply_thinking` に枝を足す (`ThinkingWire` に値を足す。管理画面の `thinking_wires`・`rowEditor.thinkingWire.*` の訳も) | `apply_thinking` に `enabled`+`budget_tokens` の枝を足す。`output_config.effort` は `reasoning_effort` と同じ値に落ちる (4.4) |
| モデルごとの能力の読み (`/props?model=`) | `read_facts` に専用の枝を足す | `read_facts` の `OpenAi` 枝を router mode で `?model=` つきにし、キャッシュのキーに model を足す必要 (4.2) | llama-server に `GET /v1/models/{id}` が無い (4.4)。能力はサーバーから取れない |
| 認証の付け方 | 専用に選べる | Bearer (llama-server は受ける) | `x-api-key` (llama-server も受ける。4.4) |
| `row_reach` / グループ | `hosted_by_default`・`default_group` を type ごとに決められる (`default_llm_group`、`config.rs` 22 行)。`openai`/`anthropic` は既定が `cloud`、ローカルの llama-server は管理者が `gpu1` を書く必要 | 同左 (llama-server の行は group を手で書く) | 同左 |
| 変えるファイルの数 | `llm.rs` の enum・`of`・`as_str`・`hosted_by_default`・`thinking_wires`・`thinking_levels`・`url_example`・`model_example`・`unloads`・`api_key_env` と、`match` の枝 (`probe`・`models_request`・`read_facts`・`release_model`・`complete` など `Wire` を見る所)。`ai-services.json` に service を足す。`deploy`・生成された TS の型・管理画面の訳・アイコン (`serviceIcons.ts`)・`docs`。`llm_wire_callers.rs` の試験が「`llm.rs` の外で系統を見分けない」ので、外には出ない | 欄の追加なら `config.rs`・`ai_backends.rs` (`RowField`・`llm_row_fields`)・管理画面の `OperationFields`/`ThinkingFields`・生成の型・docs | 同上 + `Wire::Anthropic` の枝 |
| 呼び手 (ai-chat・RAG-System) から見えるもの | `GET /v1/models` の `id` は行の id。**service の名前は呼び手には出ない** (`ModelEntry` に service は無い。URL・グループ・鍵も出さない) | 同じ | 同じ |
| ai-chat が AI-Router の `llm-wire` を tarball で読む | **新しい type は `llm-wire` の公開の型を変える**。ai-chat は `ai-router-assets.manifest.json` の sha256 で固定しており、「契約を変えると AI-Router の Release が先」(`docs/AI/research/done/new-backends-2026-11-15.md` 5 節) | `LlmRow` の欄を足す場合は同じ。欄の追加が `LlmRow` を変えなければ影響は小さい | 同左 |
| 既存の行・データ | 既存の行は変わらない (`router.db` の `service` に新しい名前が入る) | 既存の行の欄が増えるだけ (`serde(default)`) | 同左 |

この表から言えること (事実の範囲):

- 要望 (b) のアンロードだけなら、**新しい type は要らない** (`openai` + `router_mode` が既にその実装)。足りないかもしれないのは、`router_mode` が自動判定でなく手で書く欄である点 (3.2 の `role: "router"` で判定できる事実はある)。
- 思考の深さについては、**Anthropic 互換にすれば効く、という根拠はコードにも llama.cpp のソースにも無い** (4.5 の 3)。効き方を決めるのは、(i) どの欄を送るか (`reasoning_effort` か `thinking_budget_tokens`/`reasoning_budget_tokens` か `chat_template_kwargs`)、(ii) モデルのテンプレートがその欄を読むか、(iii) router mode のときモデルごとの `/props?model=`。1 と 3 は `openai` 経路にも `anthropic` 経路にも同じように足せる。
- 「専用 type」は、Strata に固有の振る舞い (例: 常に router mode・思考は `enabled`+`budget_tokens`・モデルごとの `/props?model=`) を `LlmProvider` の 1 つの枝にまとめられる代わりに、`llm.rs` の `Wire` に 3 つ目の別の系統を足す (`OpenAi` と同じ HTTP を話す系統が 2 つになる)。`Wire` を見る `match` の網羅は、枝を足すとコンパイラが洩れを示す。

**一行の推奨 (事実から)**: Strata のためだけの type は、今のコードの事実からは必要が出ていない。`openai` 行の `router_mode` (済) と、思考の送り方・router mode のモデルごとの能力の読みの 2 つを、既存の type の欄の拡張として足すほうが、変える場所が少ない (ただし Strata のモデルとテンプレートが分からないので、思考の深さが実際に効くかは実機で確かめるまで言えない)。

## 7. 要望 (a) に必要な変更の影響箇所 (設計でなく一覧)

「1 つの行 (サーバー) で複数モデルを持つ」ためには、1.3 の表の次の箇所の前提が変わる:

1. **データ**: `AiEndpoint.model` (1 つ) → 複数の model を持つ形。`LlmModel::from_endpoint` が 1 行 → 複数の `LlmModel` を出す形 (`llm_models` は `filter_map` で 1 行 1 つ)。`row.id` が 1 つの行 1 つの id のまま、モデルごとの id をどう決めるか (`derive_row_id` は `service|url|model`)。
2. **id を引く先**: `GET /v1/models` の `id`・要求の `model`・方針の `models`・束の `members`・呼び手の保存値は、すべて**行の id**を指す。複数モデルの行から出るモデルの id が、保存済みの行の id と同じ名前の空間に入る。
3. **枠・使用数・アービター・アンロード**: 枠 (`llm_slots.rs`) は行の id で数え `max_parallel` は行の欄。`evict_model` (`gpu_group.rs` 109 行) は `endpoint.model == key.model`。`ModelKey` は既にモデル単位。
4. **死活と能力**: 死活は (service, URL) 単位で既に共有 (`targets`)。能力 (`row_facts`) は行単位、`/props` のキャッシュは URL 単位 (router mode では `?model=` が要る)。
5. **束**: メンバーは行の id。複数モデルの行のモデルを束のメンバーにするには、メンバーの名指しがモデルの id になる必要がある (`check_model_bundles` の「LLM の行で `model` が空でない」)。
6. **取り込み・保存**: `PUT /admin/endpoints` は全行の置換で、行の id と URL で鍵を引き継ぐ (`keep_keys`)。一覧を取る口 (管理の API の新しい道) は無い。保存した行の鍵を使う場合の規則は 2.2。
7. **画面**: `model` の 1 欄 → 一覧とチェックマーク。`AllowedModelsField` (テキスト 1 行) が今ある唯一の複数モデルの入力。保存前に取ってくる一覧は、行がまだ保存されていない (id はあるが鍵が `router.db` に無い) ときの扱い。
8. **取得の関数**: 3 系統の一覧の取得 (2.1): OpenAI 互換 `GET /models` の `data[].id` を読む関数・Anthropic の `GET /v1/models` (ページ送り: `limit` 既定 20・最大 1000、`after_id`・`has_more`・`last_id`) ・Ollama の `GET /api/tags` の `models[].name`。いずれも今は呼んでいない (`/models` は件数だけ)。
9. **応答の大きさ**: 一覧の読みは今 1 MiB (2.2)。

## 8. 読んでいないこと・確かめていないこと

- Strata の行 (dev の `router.db`) の実際の `service`・URL・`router_mode`・モデル・テンプレート。dev へは触っていない。
- 同梱の llama.cpp **b10087** に router mode・`/models/unload`・`/props?model=`・`/v1/messages` の `output_config`・`thinking_budget_tokens` があるか。master のソースで読んだ事実は b10087 の事実ではない (L1 の記録にも同じ未確認がある)。
- llama.cpp の router mode の `/models/unload` が失敗したときの HTTP の状態コード (`res_err` の既定の数字)。
- Anthropic 互換の `GET /v1/models` を、Anthropic 本体以外の互換サーバー (llama-server・LiteLLM・gateway) が返すかどうか。llama-server は `/v1/models` を持つ (OpenAI の形。`status` つき)。
- OpenAI 互換の `GET /models` の形の差 (OpenRouter・Gemini の互換層・vLLM の `data[].id` 以外の欄)。コード中の試験の資料に Gemini の互換層・llama-server がある (`openai_compat.rs` 冒頭) が、一覧の形は見ていない。
- LM Studio・vLLM の文書の細部 (LM Studio の `instance_id` は公式の例の 1 つだけ読んだ)。
- どのモデルのテンプレートが `reasoning_effort` を読むか。
- ai-chat・RAG-System 側のコード (呼び手が行の id をどう保存し、一覧の形に何を期待するか)。
- 管理画面を動かして画面を見ることはしていない (コードだけ)。

## 9. 用いた URL

- llama.cpp README: https://raw.githubusercontent.com/ggml-org/llama.cpp/master/tools/server/README.md (2 回に分けて読んだ。`/models/unload` の詳細は README の抜粋に無く、ソースで確かめた)
- llama.cpp のソース (master、2026-11-15 に取得): `https://raw.githubusercontent.com/ggml-org/llama.cpp/master/tools/server/` の `server.cpp`・`server-models.cpp`・`server-http.cpp`・`server-chat.cpp`・`server-common.cpp`・`server-task.cpp`
- llama.cpp の Anthropic 互換の追加の PR: https://github.com/ggml-org/llama.cpp/pull/17570 (初版は `thinking.type == "enabled"` だけ。いまの master も `enabled` だけ)
- llama.cpp の発表: https://huggingface.co/blog/ggml-org/anthropic-messages-api-in-llamacpp
- Anthropic の Models API: https://platform.claude.com/docs/en/api/models-list
- Ollama API: https://raw.githubusercontent.com/ollama/ollama/main/docs/api.md
- LM Studio: https://lmstudio.ai/docs/developer/rest/unload (検索の結果。本文は読んでいない)・https://lmstudio.ai/docs/cli/unload・https://lmstudio.ai/docs/api/ttl-and-auto-evict

この文書は事実の記録で、修正方針は含まない。方針は `plan/open/` に別の文書として置く (調査と方針は分ける)。
