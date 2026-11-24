# モデル一覧の取得・アンロードの管理 API・思考の深さの送り方 (段 R1)

方針は [admin-redesign-benchmark-multimodel-2026-11-16.md](../plan/done/admin-redesign-benchmark-multimodel-2026-11-16.md) の J2・J3 と「取り決め」、事実は [multi-model-rows-and-strata-2026-11-15.md](../research/done/multi-model-rows-and-strata-2026-11-15.md) の §2〜§4。2026-11-16。進捗表の ✅ は検証が通ったあとに付けた (末尾の「検証」)。

## 変えたこと

### 1. `POST /admin/models/discover`

- `llm-wire` に「id を読む関数」を足した (`router/src/admin.rs` から `LlmServer::list_models` を呼ぶ。系統の見分けは `llm.rs` の中だけ)。
  - OpenAI 互換: `GET <url>/models` の `data[].id` (`openai_compat::listed_models`)。`status.value` があれば `loaded`/`loading` を `loaded: true`、それ以外を `false`、`status` が無ければ `null`。重複・空の id・id の無い項目は捨てる。
  - Anthropic: `GET <url>/v1/models?limit=1000` (`x-api-key`・`anthropic-version`)、`has_more` なら `after_id=<last_id>` で次のページ (`anthropic_compat::list_models`)。最大 20 ページ。`has_more` で `last_id` が無い・同じ id が続く場合はそこで止める。
  - Ollama: `GET <url>/api/tags` の `models[].name` (無ければ `model`)。`loaded` は `GET /api/ps` が答えたときだけ (`ollama::listed_models`)。
- `router_mode` の推定 (OpenAI 互換だけ): 一覧のどれかに `status` があれば `true`。無ければ根の `GET /props` を読み、`role: "router"` なら `true`、llama-server の形 (`default_generation_settings`) で `role` が無ければ `false`、それ以外 (クラウド・ほかのサーバー) は `null`。Anthropic・Ollama は常に `null`。
- 鍵: 本文の `api_key` (空でないもの) が最優先。無ければ `row_id` の保存済みの鍵 (`AiEndpoint::api_key_to_send`。行の鍵、無ければ `OPENAI_API_KEY` など) を、**行の service と URL (末尾の `/` は無視) が本文と同じときだけ**使う。同じでなければ鍵なしで問い合わせる (調査 §2.2 の「鍵は付けた URL にだけ」)。`row_id` が行に無ければ 404。環境変数の鍵は保存済みの行の分にしか使わない (画面に打った任意の URL へ送らない)。
- 鍵が出ない所: 応答 (成功も失敗も)・ログ (`debug` の 1 行に鍵は無い)・エラーの `detail`。拒否は**状態行だけ** (`HTTP 401 Unauthorized`。サーバーが本文に鍵 (一部伏せ字) を書き写すことがあるので本文は使わない)。接続の失敗の文は reqwest のもので URL は含むが、ヘッダも userinfo も含まない (userinfo は入口で断る)。試験 `a_discovery_asks_with_the_saved_or_the_typed_key_and_never_says_it` がログを取って確かめる。
- 時間切れ・大きさ: 1 回の答えは 10 秒 (L1 の `GET /models` と同じ)、全体は 30 秒 (`DISCOVER_TIMEOUT`、Anthropic のページ送りや `/props` の 2 回目のため)。redirect は追わず proxy も読まない (`Clients` の既存の流儀)。読む大きさは **4 MiB** (`AI_MODEL_LIST_MAX_BYTES`)。根拠: 状態の答えの 1 MiB は、OpenRouter のような中継の `GET /models` (説明・価格つきで 1 MB 前後) に足りず、16 MiB (`AI_RESPONSE_MAX_BYTES`) は一覧に大きすぎるので、その間の 4 倍にした。上限を超える一覧は**切らずに** `discover_unreadable` (切った一覧は「モデルが足りない一覧」と見分けがつかない)。1 つの一覧は最大 5000 件 (`MODEL_LIST_MAX_MODELS`)、超えたら先頭だけで `note` に書く。
- **SSRF** (管理者の権限で任意の URL に GET を送る口になる): 保存時に行の URL を見る関所は LLM の行には無いので、この口の入口で `check_discover_url` が見る: `http`/`https` だけ・ホストがある・userinfo (ユーザー名・パスワード) 禁止・`?`/`#` 禁止・2048 文字まで・**リンクローカルの IP リテラル (`169.254.0.0/16`・`fe80::/10`。クラウドの資格情報の置き場) は禁止**。断ると 400 `invalid_url` と日本語の `detail`。**残るリスク**: (a) loopback・私設 LAN・名前 (DNS) で解決される内部のアドレスへの `GET` は通る (管理者が行の URL として書ける先と同じで、行を保存すれば同じ所へ巡回の `GET /models` が毎回飛ぶので、新しい到達先ではない)。(b) 名前が 169.254.x.x に解決される場合は見えない (ルーターは名前を自分では引かない)。(c) 戻りは `data[].id`/`models[].name` の文字列と `loaded`/`router_mode` の真偽値、拒否のときの状態行だけで、本文はそのまま返さない (内部の HTTP サービスの中身を読み出す口にはならない。ただし JSON の `data[].id` を持つ内部のサービスの id は読める)。(d) 管理トークンを持つ人だけが呼べる (`admin_only`)。レート制限は付けていない。
- エラー: 400 `invalid_json` (本文の形・知らない欄)・`invalid_service` (`ollama`/`openai`/`anthropic` 以外)・`invalid_url` (`detail`)、404 `not_found` (`row_id`)、502 `discover_unreachable`・`discover_refused`・`discover_unreadable` (どれも `detail` に上の文)、504 `discover_timeout`。管理者でなければ 403 `admin_required`。

### 2. `POST /admin/endpoints/unload`

- 本文 `{ row_id }` → 200 `{ released: boolean, detail?: string }`。`row_id` が行に無ければ 404 `not_found`。
- 下ろすのは既存の道 (`LlmServer::release`。`release_model` が中で呼ぶ。結果を返すようにして、`release_model` の記録は同じ): Ollama は `keep_alive: 0`、`router_mode: true` の `openai` 行は `POST <根>/models/unload` を 1 回送り `GET /models` で消えるのを待つ。待ちは最大 30 秒 (1 秒おきに 30 回) で、その間 HTTP の応答は返らない。
- `released: false` と日本語の `detail` を 200 で返す場合: LLM の行でない・model が空 / Anthropic (仕組みが無い) / `router_mode` でない `openai` 行 / **使用中** / サーバーが `status` を返さない (単体の llama-server) / 一覧が読めない / 断られた (HTTP の番号を書く) / 頼んだがまだ載っている。
- **使用中の扱い** (`evict_model` の流儀: アービターは使用中のモデルを下ろさない): アービターの表 (`state.serving.gpu.snapshot()`) で行の `(group, service, model)` の使用数が 1 以上なら送らずに `released:false`・「N 件の処理が使っている」と返す。確認と下ろしは 1 つの操作ではないので、確認のあとに始まった呼び出しは、下りたモデルをサーバーに読み込み直させる (Ollama は呼び出しで、router mode は自動ロードで戻る。壊れはしない)。アービターが下ろすときの `evicting` の印は外から付けられない。下りたあとは `forget_unloaded` で表を直す (その間に使われた行は消さない)。
- `released: true` は「サーバーがもう持っていない」で、もともと載っていなかった場合も `true` (区別しない)。

### 3. `openai` 行・Anthropic 型の行の思考の深さ

- **llama.cpp の master のソースで欄名を確かめた** (`tools/server/server-common.cpp` 1664〜1665 行・`server-chat.cpp` 657〜668 行。2026-11-16 に取得): 要求の `reasoning_budget_tokens` (別名 `thinking_budget_tokens`。既定 -1 = 無制限) を読み、思考の開始・終了タグが取れるモデルにだけ効く。`reasoning_effort` は `"none"` なら思考を切り、それ以外は `chat_template_kwargs["reasoning_effort"]` に入れるだけ。`chat_template_kwargs` はそのまま通る。Anthropic 互換の `/v1/messages` は `thinking.type == "enabled"` の `budget_tokens` (省略 10000) を `thinking_budget_tokens` に写し、`output_config.effort` を `reasoning_effort` に写す (`adaptive`・`disabled` は無視)。
- `ThinkingWire` に 3 値を足した (`contract/src/thinking.rs`)。送る中身は `openai_compat::apply_thinking`・`anthropic_compat::apply_thinking` が 1 か所ずつ決める:

| 値 | 系統 | 思考 on (深さあり) | 思考 off |
| --- | --- | --- | --- |
| `chat_template_effort` | openai | `chat_template_kwargs: {enable_thinking: true, reasoning_effort: <深さ>}` | `{enable_thinking: false}` |
| `reasoning_budget` | openai | `chat_template_kwargs: {enable_thinking: true}` + `thinking_budget_tokens: <深さのトークン数>` (深さが無ければ budget は送らない) | `{enable_thinking: false}` + `thinking_budget_tokens: 0` |
| `budget_tokens` | anthropic | `thinking: {type: "enabled", budget_tokens: <深さのトークン数>}` (深さが無ければ 8192。`max_tokens` 未満に切り詰め、1024 に満たなければ欄を送らない。`output_config` は付けない) | `thinking: {type: "disabled"}` |

  深さのトークン数 (`ThinkingLevel::budget_tokens`、AI-Router の選び方で、どのサーバーも値を決めていない): minimal 1024・low 2048・medium 4096・high 8192・xhigh 12288・max 15360。下限は Anthropic の `budget_tokens` の最小 (1024)、上限は Anthropic 型の呼び出しの `max_tokens` (16384) 未満。既存の `reasoning_effort`・`chat_template_kwargs` は変えていない。`carries_depth` は `chat_template_kwargs` だけが偽のまま (新しい 3 値は深さを運ぶ)。`LlmProvider::thinking_wires`: openai = `[reasoning_effort, chat_template_kwargs, chat_template_effort, reasoning_budget]`、anthropic = `[disabled, between_tools, budget_tokens]`。行ごとにトークン数を書く欄は足していない (管理画面の担当が要るなら別の段)。
- **router mode のモデルごとの `/props`** (`ModelCatalog::props`): 根の `/props` が `role: "router"` ならもう一度 `/props?model=<モデル>` を読み、答えを**モデルごとのキー**でキャッシュする (根の答えは 1 つのキーのまま)。`router_mode` の欄は見ない (`LlmRow` には無く、`LlmRow` は変えていない: 呼び手に見える型を変えないため)。モデルの答えが無いときは根の答えを使う (今までと同じ)。**`GET /props?model=` は router の既定で、そのモデルを自動で読み込む** (`server-models.cpp` の `proxy_get`。`autoload` の問い合わせ値か `--models-autoload` が決める): 死活の巡回・メニューの能力の読み (`facts_without_pull`) は VRAM を取ってはいけないので `&autoload=false` を付け (読み込まれていないモデルは 400 → 能力が分からないまま。今までと同じ)、呼び出しの前の `facts` だけが付けない (どうせその呼び出しで読み込む)。
- 試験: `apply_thinking` の 3 値と budget の写し (`the_ways_of_saying_how_deeply_a_llama_server_thinks`・`a_budget_row_sends_enabled_with_a_budget_under_max_tokens`)、`/props?model=` の組み立て (`a_router_is_asked_of_one_model_and_told_not_to_load_it`)、モデルごとの能力・キャッシュ・鍵・`autoload=false` (`a_routers_models_are_heard_one_by_one_and_the_round_loads_none`)。

### 4. 試験・型・画面側の最小の追加

- `llm-wire` (axum の模擬): 3 系統の一覧・ページ送り・鍵の出し方 (Bearer / `x-api-key`)・失敗が鍵を含まないこと・endless な本文が 4 MiB で止まること。`router/src/admin.rs`: discover (保存済みの鍵・打った鍵・別 URL に鍵が行かない・ログに鍵が無い・URL の断り 10 種・3 系統)、unload (`MockLlamaRouter` で router の行・使用中・方法のない行・単体のサーバー・一覧の失敗・403)、管理者でないと `403` (2 本の新しいルートを既存の表に足した)。
- `apps/ai-types/src/aiSettings.generated.ts` (手で保つ型): `ThinkingWire` の 7 値と `AI_SERVICE_TRAITS` の `thinking_wires`。
- `apps/ai-router-admin/src/api/{routes,client,types}.ts` に `discoverModels`・`unloadEndpoint` と型 (`DiscoverRequest`・`DiscoverAnswer`・`UnloadAnswer`)、`contract.test.ts` の `ROUTE_PATTERNS` と「client が組む道」に 2 本。`.tsx` は触っていない。
- `locales/{ja,en}.json` の `rowEditor.thinkingWire` に 3 キー (`chat_template_effort`・`reasoning_budget`・`budget_tokens`)。`hint.anthropic` の文 (「切るときの送り方」) は `budget_tokens` が「入れるときの送り方」でもあるので古くなった。管理画面の担当が直す。

## 見つけたこと

1. **`GET /props?model=` は router では自動ロードを起こす** (上)。調査 §4.2 の「`?model=` を付ければ」は、そのまま使うと liveness の巡回がモデルを読み込む。`autoload=false` を付けた。
2. **`LlmRow` に `router_mode` が無い**ので、`LlmClient` は router mode を知らない (`LlmServer::with_router_mode` を呼ぶのは `AiEndpoint::llm_server` だけ)。能力の読みは `role: "router"` の自動判定にした。
3. **`LlmFields.tsx` の `familyLevels` は `thinking_wire === 'chat_template_kwargs'` だけ深さの欄を隠す** (調査 §4.2 のとおり)。新しい 3 値は深さを運ぶので、深さの欄は出てよい (今のコードでもそうなる)。ただし openai の既定の送り方は、行が `thinking_wire` を書かないとき、`/props` に答えれば `chat_template_kwargs` のまま (深さなし)。実機で深さを効かせるには行に `reasoning_budget` などを書く必要がある。
4. 同梱の llama.cpp **b10087** に `thinking_budget_tokens`・`/props?model=`・`autoload` の問い合わせ値があるかは確かめていない (master と同じとは限らない)。`thinking_budget_tokens` を選んだのは、master の読み順 (`reasoning_budget_tokens` を先に、無ければ `thinking_budget_tokens`) から古い名前と見え、Anthropic 経路が写す名前でもあるため。
5. `Ollama::unload_and_wait` の「まだ載っている」の `warn` は呼び出し側 (`release_model`) に移した (戻り値が `bool` になった。ログの文は系統で 1 本になった)。
6. 画面のテスト `pnpm -C apps/ai-router-admin test` は、別の担当が作業中の画面の欠けた翻訳キー・CSS トークン・種類の表 (`admin.*`・`--tone`・`categories`) で 3 件落ちている。**この段の変更 (api の契約・`rowEditor.thinkingWire` のキー) の試験は通る** (`src/api` と `src/locales` の他の試験)。

## 見られなかったこと

- **実機 (Strata) では何も確かめていない**: `reasoning_budget`・`chat_template_effort`・`budget_tokens` が実際に思考の深さを変えるか、`/models/unload` が通るか、同梱の b10087 が master と同じ欄を読むか。この PC に llama.cpp のモデルが無い。模擬 (axum) で送る本文と問い合わせを確かめただけ。
- OpenRouter・Gemini の互換層・vLLM の `GET /models` の実物の形 (`data[].id` 以外の欄)。実物の一覧は取っていない。Anthropic 本体の `GET /v1/models` も実機は叩いていない (公式文書の形で作った)。
- 名前が 169.254.x.x に解決される場合・DNS の再束縛 (上の SSRF の残り)。

## 検証

- `cd apps/backend-rs && cargo test --workspace --no-fail-fast`: 全部通る (contract 10・router 431・router bin 7+9・client 11・core 377・llm-wire 108)。途中で落ちたのは既存の表の試験 1 件 (`each_service_has_its_line` の Anthropic の `thinking_wires` が 2 → 3) で、期待を直した。`cargo clippy --workspace --all-targets --all-features -- -D warnings`: 通る。
- `python3 scripts/check-doc-links.py` (148 files, 0 broken)・`python3 scripts/check-code-doc-refs.py` (OK): 通る。
- `pnpm -C apps/ai-router-admin test`: 3 件落ちる (上の「見つけたこと」6。別の担当が作業中の画面の分で、この段の変更ではない)。`src/api` (ルートの一致を含む) と `src/locales` の言語間の一致は通る。
- 新しい試験の名前: llm-wire の `an_openai_list_reads_ids_and_the_routers_own_word`・`an_anthropic_list_is_read_page_by_page`・`an_ollama_list_says_loaded_from_ps`・`a_list_that_fails_says_why_and_never_the_key`・`a_routers_models_are_heard_one_by_one_and_the_round_loads_none`、router の `a_discovery_asks_with_the_saved_or_the_typed_key_and_never_says_it`・`a_discovery_refuses_a_url_the_router_should_not_get`・`a_discovery_lists_the_other_two_families_too`・`an_unload_is_asked_of_a_router_row_and_refused_for_a_model_in_use_or_without_a_way`。
- 変異は試していない。

## API の事実 (利用者向け文書の担当へ)

- `POST /admin/models/discover`: 本文 `{service: "openai"|"anthropic"|"ollama", url, api_key?, row_id?}` (知らない欄は 400 `invalid_json`)。200 `{models: [{id, loaded: bool|null}], router_mode: bool|null, note?: string}`。エラーは `{"type":"error","error":{"type","code","message","detail"?}}` の既存の形で、コードは 400 `invalid_json`/`invalid_service`/`invalid_url`、403 `admin_required`、404 `not_found`、502 `discover_unreachable`/`discover_refused`/`discover_unreadable`、504 `discover_timeout`。
- `POST /admin/endpoints/unload`: 本文 `{row_id}`。200 `{released: bool, detail?: string}` (`released:false` のときだけ `detail`、日本語)。404 `not_found`、400 `invalid_json`、403 `admin_required`。
- 取り決め (plan の「取り決め」) と違う所は無い (`note` は日本語の文、`loaded`・`router_mode` は「言わない」とき `null` で省略はしない)。
