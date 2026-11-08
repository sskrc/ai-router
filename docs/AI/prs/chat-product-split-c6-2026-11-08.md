# チャットサーバーの `/v1/capabilities` と、AI-Router と外部 API を聞く巡回 (段 C6、2026-11-08)

★ の段。読むだけの子のレビュー (漏れは見つからず・変異 10 個のうち 9 個が落ちた・試験 3 回と `taskset -c 0` で揺れなし・黙る AI-Router でも答えは 1 ms 台) が見つけた可用性の穴 2 つ (A: 断られた結び付けが AI-Router の足止めを招く・B: 外部 API の問い合わせが AI-Router の巡回を遅らせる。どちらも実験で再現された) とそのほかの指摘を直してからコミットした (下の「レビューで直したこと」)。親の判断で承認: `max_file_bytes`・外部 API の `down` でターンを止めない・AI-Router の行と束の `unknown` は前のまま (AI-Router 自身が呼べなければ 503 で返す)・まだ聞いていない結び付けのターンだけ答えを 2 秒まで待つ。

方針は [chat-product-split-2026-11-07.md](../plan/open/chat-product-split-2026-11-07.md) の §1 (「`/v1/capabilities` の `tools` → チャットサーバーの `/v1/capabilities`」)・§2 (AI-Router を呼ぶ形)・§3 (4 段・提供元の表・`narrow`。「アプリと chat-ui は、効いている組を `/v1/capabilities` の `tools` で知る」)・§10 (「組み込みツールの 4 段 (C2・C6)」) と C6 の行 (C2a・C2b・C3・C5 の注記)。先に済んだ段は [chat-product-split-c1-2026-11-07.md](chat-product-split-c1-2026-11-07.md) (`501 not_yet` にした道・断られた結び付けの 60 秒)・[chat-product-split-c2a-2026-11-08.md](chat-product-split-c2a-2026-11-08.md) (接続の行・`rows_for`)・[chat-product-split-c2b-2026-11-08.md](chat-product-split-c2b-2026-11-08.md) (`Reachability::router_service`・`ToolAccess`・`TurnTools`)・[chat-product-split-c3-2026-11-08.md](chat-product-split-c3-2026-11-08.md) (`RouterSide`・`ChatMedia::offered`・`run::uses_router`)・[chat-product-split-c5-2026-11-08.md](chat-product-split-c5-2026-11-08.md) (短いトークンの狭めた方針)。形の手本は AI-Router の `router/client/src/capabilities.rs`・`router/src/capabilities.rs`、巡回の手本は `router/src/liveness.rs`、行の能力の決まりは [chat-product-split-r5-2026-11-07.md](chat-product-split-r5-2026-11-07.md) (読むだけ。`apps/` は変えていない)。

## 答えの形

`GET /v1/capabilities` (アプリのトークンでも短いトークンでも。トークンなし・取り消し済みは前のとおり `401 invalid_token`)。型は `chat/apps/backend-rs/host-contract/src/capabilities.rs` (`ai_host_contract::capabilities`、ハーネスが再エクスポート)、TypeScript は `chat/apps/chat-types/src/capabilities.generated.ts` (`@sskrc/chat-types/capabilities`、書くのは host-contract の `the_frontend_types_are_generated_from_the_capabilities`)。

アプリのトークン (release の実行ファイルを模擬の AI-Router につないだ実物。root でない機械なので ffmpeg の道具は出ない):

```json
{"server": {"name": "ai-chat", "version": "0.2.0"},
 "token": {"id": "<id>", "name": "app", "rate_per_minute": 600, "concurrency": 4, "concurrency_per_user": 2,
           "files_bytes": 104857600, "files_bytes_per_user": 104857600, "files_ttl_seconds": 3600,
           "max_file_bytes": 536870912, "session_tokens_per_user": 32, "skip_confirmation": false},
 "router": {"state": "up", "checked_at": 1794103745415},
 "connections": [{"name": "router", "kind": "ai_router", "state": "up", "checked_at": 1794103745415}],
 "rows": [{"id": "router/gemma", "name": "gemma", "connection": "router", "label": "Gemma", "kind": "row", "state": "up",
           "external": false, "context_length": 8192, "tools": true}],
 "services": [{"kind": "whisper", "state": "up"}, {"kind": "upscale", "state": "unavailable"}, {"kind": "separation", "state": "unavailable"},
              {"kind": "image-gen", "state": "down"}, {"kind": "music", "state": "unavailable"}, {"kind": "search", "state": "up"}],
 "tools": {"providers": {"builtin:agent": true, "builtin:code": false, "builtin:generate": true, "builtin:media": true, "builtin:web": true},
           "off": [], "names": ["web_search", "todo_write", "ask_user", "task", "tool_search", "create_simulation", "media_transcript"]},
 "mcp_servers": []}
```

同じアプリの短いトークン (`{"end_user": "さくら", "narrow": {"tools": {"providers": {"builtin:media": true}}, "files_bytes": 1048576}}`):

```json
{"server": {"name": "ai-chat", "version": "0.2.0"},
 "token": {"rate_per_minute": 600, "concurrency": 4, "concurrency_per_user": 2, "files_bytes": 104857600,
           "files_bytes_per_user": 1048576, "files_ttl_seconds": 3600, "max_file_bytes": 536870912, "skip_confirmation": false},
 "short": {"end_user": "さくら", "expires_at": 1794105546},
 "router": {"state": "up", "checked_at": 1794103745415},
 "connections": [{"name": "router", "kind": "ai_router", "state": "up", "checked_at": 1794103745415}],
 "rows": [{"id": "router/gemma", "name": "gemma", "connection": "router", "label": "Gemma", "kind": "row", "state": "up",
           "external": false, "context_length": 8192, "tools": true}],
 "services": [{"kind": "whisper", "state": "up"}, {"kind": "upscale", "state": "unavailable"}, {"kind": "separation", "state": "unavailable"}],
 "tools": {"providers": {"builtin:agent": false, "builtin:code": false, "builtin:generate": false, "builtin:media": true, "builtin:web": false},
           "off": [], "names": ["tool_search", "media_transcript"]},
 "mcp_servers": []}
```

| 欄 | 中身 | AI-Router の答えとの違い |
| --- | --- | --- |
| `server` | `name: "ai-chat"`・`version` (サーバーの印) | AI-Router は `router` (`version`・`public_url`・`checked_at`) |
| `token` | `rate_per_minute`・`concurrency`・`concurrency_per_user` (`Policy::user_concurrency`)・`files_bytes`・`files_bytes_per_user` (無ければ `files_bytes`)・`files_ttl_seconds`・`max_file_bytes` (`[files] max_file_mb` をバイトで)・`skip_confirmation`。アプリのトークンだけ `id`・`name`・`session_tokens_per_user` | チャットの欄だけ (クラス・クラスごとの同時数・`external_providers` は結び付けた AI-Router のトークンのもの) |
| `short` | 短いトークンだけ: `end_user`・`expires_at` (秒) | AI-Router には無い |
| `router` | AI-Router をどの道でも使うトークンだけ: `state` と最後に聞いた時刻 (`checked_at`、ミリ秒) | — |
| `connections` | トークンの `connections` の順に `name`・`kind` (`ai_router`・`openai`・`anthropic`)・`state`・`checked_at` | — |
| `rows` | 接続の順にそのモデル: `id` (「接続/名前」)・`name` (ターンの `model`)・`connection`・`label`・`kind` (`row`・`bundle`)・`state` (`up`・`down`・`unknown`)・`external`・`context_length`・`images`・`thinking`・`thinking_levels`・`tools` | AI-Router の `rows` の `service`・`model` (上流の名前)・`latency_ms`・`max_parallel`・`web_search` は無い。束も `rows` に `kind: bundle` で入れた |
| `services` | トークンの道具が呼ぶ AI-Router のサービスだけ (`whisper`・`upscale`・`separation`・`image-gen`・`music`・`search`)。`state` は AI-Router の答え (`up`・`down`・`unknown`・`unavailable`) | 全部の種類でなく、`rows`・`up` の数も無い (`engines` も写さない) |
| `tools` | `providers`・`off`・`names` (下) | 同じ形。`names` はチャットの 4 段の後 |
| `mcp_servers` | トークンが挙げ、この機械にあり、`mcp:<サーバー>` を切っていないサーバー | 同じ |

- **`state` の言葉 (`ConnectionState`)。** `up` (巡回が最近聞いた)・`down` (外部 API が答えない)・`unknown` (巡回がまだ聞いていない、か `stale_seconds` の間聞けていない)・`refused` (鍵を断られた)・`unavailable` (AI-Router のトークンを結び付けていない・この機械に `[router]` が無い)。
- **出さないもの (セキュリティの決め)。** AI-Router と外部 API の URL・鍵・結び付けた AI-Router のトークンとその指紋 (SHA-256)・上流のモデルの名前 (AI-Router の行の `model`、外部 API の `[[connections.models]] model`。`label` は運用者の名前、無ければ `name`。ターンの行の名前 (`ModelRow.label`: 確認待ちのカードの文・サブエージェントの `model_label`・`task` の定義の一覧) も同じ決まりにした: 前は無ければ上流のモデルの名前で、ターンの出来事に出ていた (C2a から))・ほかのトークンの名前と設定・この機械のほかの MCP のサーバーの名前 (`providers` の `mcp:` はトークンが挙げたものだけ)。短いトークンには、元のトークンの `id`・`name`・短いトークン自身の id・署名を出さない (`short` は画面が自分の期限を知るためだけ。C5 の注記の「入れるか」は「入れる」と決めた)。この機械が設定に持たない接続をトークンが書いていても、説明できるものが無いので `connections` に出さない (ターンは前のとおり `500 connection_not_configured`)。
- **アプリのトークンの `X-AI-End-User`。** ファイルの道と同じ読み方で利用者を名指せ、その利用者の置き場の量で「ファイルを作る道具」を数える。短いトークンが別の利用者を名指すと `403 end_user_mismatch` (`TokenRecord::end_user_for` の 1 か所)。

## 4 段との対応 (`tools`)

ターンと同じ部品で作る (`server/src/capabilities.rs`)。だから「ターンに出るもの」と食い違わない (試験で、同じトークンのターンの定義とプロンプトの一覧と突き合わせた)。

| 段 | `/v1/capabilities` | 作り方 |
| --- | --- | --- |
| 1. 機械 | `names` に効く | ハーネスの行の `Switch` (`offered_tools`。`code_sandbox`・`http_request`・`web_search`・`task` の行) とサーバー自身の道具 (`ChatMedia::offered`: AI-Router のサービス・曲のエンジン・AI-Router の仮置きの量・`yt_dlp`・ffmpeg を封じ込められるか・画像を作り直す子・持ち主の量)。AI-Router の答えは巡回が聞いたもの (`ChatReach`)。MCP のツールは、そのサーバーの最後の一覧 (`McpHost::offered_names`。古ければ後ろで取り直し、答えは待たない) |
| 2. アプリ | `providers`・`off`・`names` | トークンの `tools`・`mcp_servers` (`Policy::access`) を `settings::steps_policy` (`TurnTools` の `builtin` なし) にかけた `ToolPolicy` |
| 3. 利用者 | 同上 | 短いトークンの方針はもう狭めてある (`TokenRecord.policy`、C5) ので、同じ作り方 |
| 4. ターン | 外 | 要求の `builtin` は要求ごと |

- `task` は、トークンの行のうち答えて、ツールを呼べないと言わない行があれば出る (ターンの行は 1 つの接続のもので、親の行自身が子の行になれる: `delegable_rows(行, Some(行))`)。接続をまたいで決めるので近似で、ターンのモデルの接続しだいで、そのターンには出ないことがある (型の文にも書いた)。
- `tool_search` は、出る道具のうち後で読み込むもの (サーバー自身の道具・MCP のツール・ハーネスの `defer` の行) があるときだけ (ターンの `ToolSet::from_offered` と同じ)。
- `services` はトークンの道具が呼ぶものだけ (`media::calls`。`search` は Web 検索が AI-Router を通るとき)。そのために `media::Needs::Router` に呼ぶサービス (`service`) を足した (行のスイッチと同じかを試験 `a_tool_calls_the_service_its_switch_asks_for` が見る)。

## 巡回 (`server/src/liveness.rs`)

C1〜C5 は、ターンの初めに毎回、結び付けた AI-Router のトークンで `GET /v1/capabilities` を読んでいた (`upstream::router_for`)。AI-Router が黙ると、ターンの始めが待たされた。C6 で、バックグラウンドの巡回が聞き、結果を 1 か所 (`Turns::liveness`) に持つ。**ターンの初め・`/v1/capabilities`・道具の出し分け (`ChatReach::router_service`・`ChatMedia`) は、持った結果を読むだけ**で、AI-Router にも外部 API にも要求を出さない (AI-Router に `capabilities` を聞くのは `liveness.rs` の `ask` だけ。番人 `ai_routers_capabilities_are_asked_by_the_round_alone`)。

| 決め | 中身 |
| --- | --- |
| 間隔 | `[router] poll_seconds` (既定 15。AI-Router 自身の巡回と同じ。1〜3600) |
| 鮮度 | `[router] stale_seconds` (既定 45 = 3 回。`poll_seconds` より長く、86,400 以下)。この間に 1 度も聞けなければ「分からない」(`unknown`、`checked_at` は最後に聞いた時刻)。1 回答えないだけでは道具を消さない |
| 対象 | 生きているチャットのトークンのうち、ターンが AI-Router を使いうるもの (`run::may_use_router`: AI-Router の接続・AI-Router のサービスを呼ぶ道具・AI-Router を通る Web 検索。トークンの方針の広さで見る) に結び付けた AI-Router のトークンで、**要求が一度でも読んだもの** (使われていない結び付けは聞かない)。外部 API だけのトークンの結び付けも聞かない。巡回ごとにトークンの表を読み直すので、結び付けを変える・トークンを取り消すと、次の巡回から対象が変わる |
| 持ち方 | AI-Router のトークンの指紋 (SHA-256) ごと。同じ AI-Router のトークンを結び付けた複数のチャットのトークンは 1 つの答えを読み (その AI-Router のトークンが許すものだけ)、別の AI-Router のトークンの答えは読まない |
| まだ聞いていない | **AI-Router の行も道具も出さない** (安全側)。要求が読むと巡回を起こし (前の巡回から 1 秒あけて)、**ターンはその答えを 2 秒 (`FIRST_ANSWER_WAIT`) まで待つ**。待つのはターンの席を取る前 (`router_for` は `admit` より前) で、要求が切れれば待つのもやめる。来なければ `503 router_unavailable` (`Retry-After: 1`)。`/v1/capabilities` は待たずに `unknown` と答える。一度聞いて答えなかった結び付けは待たない (`Retry-After: 5`)。「まだ聞いていない」と「聞いたが答えない」は、問いの答えか失敗が 1 度でも出たかで分ける |
| AI-Router の `unknown` | AI-Router 自身がまだ調べていないサービスと曲のエンジンも出さない (`RouterSide::answers`・`engine_answers` は `up` だけ)。C3 は「まだ聞いていない」を出す側にしていた (`Availability::answers`)。AI-Router の行と束 (モデル) は前のとおり「落ちていなければ」呼ぶ (AI-Router が決める) |
| 断られる数 (A) | AI-Router は、断ったトークンが送り元のアドレスごとに 1 分に 30 を超えると、残りの 1 分はそのアドレス (チャットサーバー = 全部のアプリ) に答えない (RS-13)。そこで巡回が断られる数は、**どの 1 分でも 5 (`REFUSALS_PER_MINUTE`)** まで。問いはこの残りを超えない数ずつ聞き (一度に 8 まで)、前に聞けた結び付けのために 2 (`KEPT_FOR_THE_HEARD`) を残し、まだ聞けていない・前に断られた結び付けは残りの 3 の中でだけ聞く (残りが無ければ次の巡回に回す) |
| 断られた結び付け (A) | 巡回から外し、その間ターンは `424 router_token_refused`。待ち (60 秒から、断られるたびに倍、1 時間まで) の後に**要求が読んだときだけ**聞き直す (C1 の「読んだときに聞く」形)。結び付け直すと別の結び付け (指紋が違う) として聞く。C1 はチャットのトークンごとに 60 秒覚え、C6 の下書きは巡回ごとに全部聞き直していた |
| 1 回の巡回 (D) | 結び付けを、前に聞いてから長いものから順に聞く (一度も聞いていないものが先)。1 回で 256 (`MAX_BINDINGS`) まで (残りは次の巡回が先に聞く)。1 つの問いは 5 秒と鮮度の 4 分の 1 の小さい方で諦め、**鮮度の半分を超えて終わる問いは始めず**、次の巡回に回す |
| 外部 API (B) | **AI-Router とは別の巡回** (`poll_seconds` ごと) で、生きているトークンが挙げた外部 API の接続に、その鍵で `GET <url>/models` (`llm-wire` の `LlmServer::probe`)。答えたら各モデルの能力 (`LlmClient::abilities`。ターンと同じ catalog で、サーバーの答えは 1 分写す) を**一度に**尋ね、1 つの接続は 8 秒 (`EXTERNAL_DEADLINE`) で切り上げる。鮮度は AI-Router と同じ長さで別に持つ。`401`・`403` は `refused`、ほかの失敗は `down`。結果は `/v1/capabilities` の `connections`・`rows` だけで、ターンは止めない (呼んでみる、C2a のまま) |
| 止まり方 | `serve` が巡回 (2 つの周期を 1 つのタスクで) を起こし、止まるときに止める |
| ログ (K) | 状態・コード・数だけ (トークン・鍵・アドレス・指紋・外部 API の答えの文は出さない)。断られた結び付け・聞けていたのに答えなくなった結び付けはその都度 1 行。起動から一度も答えない結び付けは、1 分続いたものの数を、変わったときだけ warn (前は debug だけで、起動から AI-Router が落ちていると何も見えなかった)。上限で聞けない結び付けの数も、変わったときだけ。`Liveness` の `Debug` は間隔と鮮度だけ |
| 1 分の数 | `router_unavailable` で始まらなかったターンは、トークンの `rate_per_minute` に数えない (`Limits::give_back`。前は 1 つ使っていた) |
| AI-Router を使わない構成 | 外部 API だけ・`searxng_url` を書いた機械の `web_search` は、巡回の答えを読まない (影響を受けない) |

道具が AI-Router を呼ぶ `RouterSide` (結び付けたトークンのクライアント・答え・呼び出しの席・クラス) は、ターンの初めに、巡回の答えから作る (`upstream::side_of`。ネットワークに出ない)。席とクラスは前のとおり (C3 の注記)。答えの読み口は `RouterSide::said` (前の名前 `capabilities` は AI-Router の client の呼び出しと同じ名前だったので、番人のために替えた)。

## `/v1/models`

作らない。`501 not_yet` の道を消した (今は `404 not_found`)。チャットサーバーは互換 API (`/v1/messages`・`/v1/chat/completions`) をアプリに出さないので、その一覧の形 (`{"object": "list", "data": [...]}`) の口は要らない。ターンの `model` に書けるものは `/v1/capabilities` の `rows` (能力と死活つき) が言い、同じものを 2 つの形で持つと、ずれる口が増える。方針の §1・§3 にも、チャットサーバーの `/v1/models` を要るとする文は無い (C5 の注記の「`/v1/models` も短いトークンで使える」は、C1 が道を置いたことの言い換え)。`api::not_yet` も消した (使う道が無い)。SDK の `AiRouterClient.models()` と `ChatBackend` の既定のモデル (`defaultModel`) は、P2 で `capabilities` の `rows` に読み替える。

## 変えたもの

| 置き場 | 変えたこと |
| --- | --- |
| `host-contract/src/capabilities.rs` (新) | 答えの型。`RouterService` (チャットの道具が呼ぶ AI-Router の 6 種、綴りは `ServiceKind` と同じ) |
| `host-contract/src/ts_tests.rs`・`chat-types` | `capabilities.generated.ts`・`package.json` の `./capabilities` |
| `harness/src/lib.rs` | `capabilities` の再エクスポート (`tool_policy` と同じ) |
| `harness/src/catalog.rs` | `ChatCatalog::abilities`・`abilities_as_written` (巡回と `/v1/capabilities` が外部 API の行に) |
| `harness/src/mcp.rs` | `McpHost::offered_names` (最後の一覧から。古ければ後ろで取り直す。`status` と同じ)。`spawn_refresh` は走っている間ほかを起こさない (印 `refreshing`、E) |
| `harness/src/rows.rs` | `ModelRow::direct` の名前は `name` (上流のモデルの名前でなく、H) |
| `harness/src/source_tokens.rs` | `calls_of` (名前の呼び出しだけを読む。番人 J が使う) |
| `server/src/liveness.rs` (新) | 巡回 (上の表) |
| `server/src/capabilities.rs` (新) | `GET /v1/capabilities` |
| `server/src/api.rs`・`lib.rs`・`server.rs` | 道 (`/v1/models` と `not_yet` を消した)・巡回を起こす |
| `server/src/config.rs` | `[router] poll_seconds`・`stale_seconds` (既定つき・検査) |
| `server/src/connections.rs` | 外部 API の行の名前は、運用者の `label`、無ければ `id` (H) |
| `server/src/policy.rs`・`cli.rs`・`files.rs`・`session_tokens.rs` | 1 人の利用者の置き場の量を `Policy::user_files_bytes` の 1 か所に (4 か所の同じ計算、G) |
| `server/src/limits.rs` | `give_back` (始まらなかったターンを 1 分の数から返す) |
| `server/src/turns/upstream.rs` | `router_for` は巡回の答えを読み、まだ聞いていない結び付けは 2 秒まで待つ (`heard`・`heard_waiting`・`Unheard`・`side_of`)。AI-Router の行と束を読む 1 か所 `router_entries` (ターンの行と `/v1/capabilities` の `rows` が同じ読み方)。行の名前は `label`、無ければ id (H)。`Upstream` を消した |
| `server/src/turns/services.rs` | `RouterSide` は答えを `Arc` で持つ (`said`)。`answers`・`engine_answers` は `up` だけ |
| `server/src/turns/run.rs` | ターンの初めに AI-Router に聞かない。`uses_router`・`searches_through_router`・`may_use_router`・`configured_servers`。`router_unavailable` のターンを 1 分の数から返す |
| `server/src/turns/settings.rs` | `steps_policy` (ターンの `builtin` なしの方針) |
| `server/src/turns/media.rs` | `Needs::Router` の `service`・`calls` |
| `server/src/turns/mod.rs`・`ports.rs` | `Turns::liveness`・`ChatReach` の文 |
| `server/src/guards.rs` | 番人 J |
| `chat/README.md` | 「できること」と「巡回」の節・設定・断るコード・4 段の表 |

## 番人

- **足した (J)**: `ai_routers_capabilities_are_asked_by_the_round_alone` (チャットサーバーのコードで `capabilities` を呼ぶ所は `src/liveness.rs` の `ask` だけ。ターンの初めと `/v1/capabilities` のハンドラは AI-Router に出ない)。Rust の字句で読む (`ai_harness::source_tokens::calls_of`: メソッドの呼び出し・型を通した呼び出し・括弧の前の空白を見つけ、パス・欄・型・マクロ・定義・コメント・文字列・試験は見ない)。見本 `the_rounds_guard_finds_what_it_looks_for` と `a_call_is_found_and_nothing_else_of_the_name`。
- 今の番人を全部通す: サーバーの `the_server_is_not_ai_routers`・`the_server_reads_no_environment_variable` (巡回の間隔は TOML)・`the_server_says_nothing_of_the_app_that_calls_it`・`the_server_prints_only_in_its_command_line`・`the_guards_skip_only_the_test_items`・`a_short_token_is_checked_in_the_token_layer_alone`・`ffmpeg_starts_in_one_place_through_the_input_guard`、ハーネスの `the_chat_reads_only_the_crates_it_is_allowed_of_ai_router` (依存は足していない)・`the_chat_names_none_of_ai_routers_queue`・`the_chat_reads_the_tool_policy_of_its_own_contract`・`the_harness_says_nothing_of_the_app`。

## 試験

| クレート | 前 (C5 の後) | レビューの前 | 後 |
| --- | --- | --- | --- |
| `ai-chat-server` | 194 | 202 | 209 |
| `ai-harness` | 217 (ignore 2) | 218 (ignore 2) | 220 (ignore 2) |
| `ai-host-contract` (`--all-features`) | 15 | 17 | 17 |

- サーバー (`turns/tests/capabilities.rs` 12。レビューの前の 8 から 1 つを替え、4 つを足した):
  - 4 段 (`the_tools_are_what_the_four_steps_leave`): 作ったばかりのトークンは空・全部の提供元でターンの定義とプロンプトの一覧と同じ・`builtin:media` を切る・名前で切る・短いトークンの `narrow`・AI-Router のサービスが落ちると消え戻ると出る・AI-Router の `unknown` は出さない。
  - 行 (`the_rows_are_the_models_of_the_tokens_connections`): 接続の順・「接続/名前」・能力・束・上流の名前が出ない・外部 API が巡回に自分の鍵で尋ねられる・外部 API の答えの鮮度 (F)・外部 API が答えないと `down`・AI-Router を使わないトークンに `router` が無い。
  - 上限 (`the_limits_are_the_tokens_and_a_short_tokens_its_own`)。
  - 巡回: `a_request_reads_what_the_round_heard_and_asks_nothing` (聞く前は分からず道具も行も無く、待ったターンは 503・使われていない結び付けは聞かない・聞いた後は `/v1/capabilities` とターンで AI-Router への問いが増えない・黙っても鮮度の間は `up`・鮮度の後は `unknown`・また聞けば戻る)、`a_refused_binding_is_asked_again_only_when_read_after_its_wait` (A: 待ちの後も読まれるまで聞かない・倍の待ち・取り消したトークンの結び付けは聞かない)、`refused_bindings_stay_far_below_ai_routers_throttle` (A: 30 で足止めする模擬の AI-Router に、使われ続ける断られる結び付け 40 本と正しい 1 本。12 回の巡回 (4 回で 1 分として `age` で進める) で、正しい結び付けはいつも `up`・1 分の断りは 5 以下・429 は一度も無い・結び付け直した結び付けはすぐ `up`)、`a_round_takes_every_binding_in_its_turn_and_keeps_to_its_time` (D: 257 本で 1 回目は 256、2 回目で全部・一度に 5 まで・外部 API だけのトークンは聞かない・答えに 1 秒かかる AI-Router で巡回は鮮度の半分 (3 秒) を超えず、全部がいつか聞かれる)、`a_turn_waits_a_moment_for_a_binding_no_round_has_asked` (C: 待って動く・2 秒で切れて `Retry-After: 1`・待つ間は席を取らない・そのターンは 1 分の数に数えない・待つ間に切れた要求は何も始めない)、`the_rounds_say_what_changed_and_nothing_of_a_token` (K: 1 分続いて 1 回だけ・トークンもアドレスも指紋も出ない)、`a_binding_never_heard_wakes_the_round`、`a_slow_external_api_does_not_hold_ai_router_back` (B: 本物の `Liveness::run` で、モデルの情報の道が止まる Anthropic の接続 (3 モデル) があっても AI-Router は 7 秒の間ずっと `up`・外部 API の巡回はモデルを一度に聞き 8.5 秒以内)、`a_round_asks_a_few_at_once_and_so_many_at_most` は D の試験に替えた。
  - トークンをまたがない (`one_tokens_answer_is_its_own_and_says_no_address_or_key`)。
  - そのほか: `turns/tests/media.rs` 2 (`a_tool_calls_the_service_its_switch_asks_for`・H の `a_card_names_its_model_by_its_name_never_the_upstreams`)、番人 2 (J)、`config.rs` に上限の検査 (F)、`connections.rs`・`upstream.rs` の行の名前 (H)。`upstream.rs` の断られた結び付けの試験 1 は消した (覚えは巡回へ)。
- ハーネス: `mcp.rs` 2 (`the_offered_names_are_the_last_lists_and_never_wait`・E の `one_sweep_runs_behind_the_answers_at_a_time`)・`source_tokens.rs` 1 (`a_call_is_found_and_nothing_else_of_the_name`)。`approval.rs` のカードの行の名前の確かめを、行の名前 (`row`) に合わせた (H)。host-contract 2 (答えの形と綴り・TypeScript の書き出し)。
- 前の試験を合わせたもの: 試験の `Env::bound_token` は、作ったあと要求のように結び付けを読み (`Liveness::router`)、巡回を 1 回流す (`Env::hear`)。`Env::unheard_token` はどちらもしない。途中で模擬の AI-Router の答えを替える試験は、替えたあと `hear` する。「AI-Router に聞かなかった」を見る試験は、巡回の分を数えてから比べる。`a_refused_binding_is_not_sent_again_and_the_others_go_on`・`each_chat_token_calls_ai_router_with_its_own_binding` は、巡回が聞く・ターンは聞かない形に書き直した。`what_is_refused_is_refused_by_code` の答えない AI-Router は `Retry-After: 5`。`ports.rs` の「AI-Router がまだ調べていない `search` は出す」を「出さない」に。`api.rs` の `not_yet` の試験は「`/v1/capabilities` は認証の後ろ・`/v1/models` は無い」に。模擬の AI-Router に鍵ごとの答え (`capabilities_of`)・黙る (`silent`)・答えの遅れと同時の数・`air_ok-` の鍵を、模擬の外部 API にモデルの一覧の道を足した。

**変異** (1 つずつ入れて、関わる試験を流し、戻した。どれも落ちる)。レビューの前の 10 個:

| 変異 | 落ちた試験 |
| --- | --- |
| `tools` を 4 段で狭めない (`steps_policy` の代わりに空の方針) | `the_tools_are_what_the_four_steps_leave`・`the_rows_are_the_models_of_the_tokens_connections` |
| 巡回の答えを結び付けをまたいで共有する (どの指紋にも最初の答え) | `one_tokens_answer_is_its_own_and_says_no_address_or_key` |
| URL を出す (`server.name` に AI-Router の URL) | `the_limits_are_the_tokens_and_a_short_tokens_its_own`・`one_tokens_answer_is_its_own_and_says_no_address_or_key` |
| 毎ターン AI-Router に聞く形に戻す (ターンの初めに巡回を流す) | `a_request_reads_what_the_round_heard_and_asks_nothing` |
| AI-Router の `unknown` を出す側に倒す (`Availability::answers`) | `the_tools_are_what_the_four_steps_leave`・`ports::ai_routers_services_are_what_it_said` |
| まだ聞いていない (`router` 無し) を出す側に倒す | `a_request_reads_what_the_round_heard_and_asks_nothing`・`ports::ai_routers_services_are_what_it_said` |
| 断られた結び付けを覚えない | (レビューの前の試験) |
| どのトークンの結び付けも聞く (`may_use_router` がいつも真) | `media::ai_router_is_asked_only_by_a_turn_that_may_use_it` |
| 鮮度を見ない | `a_request_reads_what_the_round_heard_and_asks_nothing` |
| 結び付けの数の上限を外す | (レビューの前の試験) |

レビューの後の 10 個:

| 変異 | 落ちた試験 |
| --- | --- |
| A: 断られる数を残りに収めない (まだ聞けていない結び付けをいつも足す) | `refused_bindings_stay_far_below_ai_routers_throttle` |
| A: 断られた結び付けを巡回で聞き直す (断られても巡回の対象から外さない) | `a_refused_binding_is_asked_again_only_when_read_after_its_wait`・`a_refused_binding_is_not_sent_again_and_the_others_go_on` |
| B: 外部 API を AI-Router と同じ巡回に戻す (1 つの周期で `round`) | `a_slow_external_api_does_not_hold_ai_router_back`・`a_turn_waits_a_moment_for_a_binding_no_round_has_asked`・`a_binding_never_heard_wakes_the_round` |
| C: 待たない | `a_turn_waits_a_moment_for_a_binding_no_round_has_asked` |
| D: 位置をずらさない (指紋の順だけ) | `a_round_takes_every_binding_in_its_turn_and_keeps_to_its_time` |
| E: 取り直しの印を外す | `mcp::…::one_sweep_runs_behind_the_answers_at_a_time` |
| F: 外部 API の答えの鮮度を見ない (レビューの M14) | `the_rows_are_the_models_of_the_tokens_connections` |
| H: 行の名前に上流のモデルの名前 | `media::a_card_names_its_model_by_its_name_never_the_upstreams`・`upstream::ai_routers_rows_are_what_its_capabilities_say` |
| J: ハンドラが AI-Router の `capabilities` を呼ぶ | `guards::ai_routers_capabilities_are_asked_by_the_round_alone` |

## 確かめたこと

重いコマンドは、どれも `flock /tmp/claude-heavy.lock systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0` で包み、流す前に空きのメモリを見た。作業ツリー (G9 の子の `chat/apps/chat-ui`・`example-minimal-chat` の書きかけがある木) で流した。

- `cd chat/apps/backend-rs && cargo test --workspace --locked --all-features --no-fail-fast` を 3 回と、`taskset -c 0` で 1 回: どれも server 209・harness 220 (ignore 2)・host-contract 17、失敗 0、揺れなし (1 つの CPU では server が 64 秒)。
- `cargo clippy --workspace --all-targets --no-deps --locked --all-features -- -D warnings`: 警告 0。`Cargo.lock` は変わらない。
- 型: `AI_ROUTER_WRITE_GENERATED=1 cargo test --locked --all-features -p ai-host-contract -p ai-chat-server -- the_frontend` で `capabilities.generated.ts` を書いた (ほかの生成物は変わらない)。
- `cd chat && corepack pnpm install --frozen-lockfile`、chat-types の `tsc`、SDK の ESLint・`tsc`・vitest (74)・`build`。SDK と chat-ui のコードは変えていない。chat-ui と最小の例は G9 の書きかけなので流していない。
- `cargo build -p ai-chat-server --release --locked` の実行ファイルを、手元の模擬の AI-Router (Python の stdlib。AI-Router と同じく、1 分に 30 の断りで残りの 1 分を 429 にする。答えは 0.3 秒) と模擬の外部 API に、`poll_seconds = 2`・`stale_seconds = 6` でつないだ:
  - 起動の直後の最初のターンは、巡回の答えを待って 1.0 秒で `done`。
  - 断られる結び付け 40 本 (その全部のトークンで毎秒 `/v1/capabilities` を読む) と正しい 1 本で 65 秒: 正しい結び付けは一度も `up` を外れず、模擬が断ったのは 6 回 (1 分に 3)、429 は 0。
  - 模擬の外部 API を止めると、9 秒後に `cloud` が `down`、`router` は `up` のまま。
  - ログは起動と止まりの 3 行と、断られた結び付けの 6 行だけ。トークン・鍵・上流のアドレスは 0 件。
  - レビューの前の確かめ (起動の直後は分からず道具なし→巡回の後に出る→`/v1/capabilities` とターンで AI-Router への問いが増えない→AI-Router を止めると鮮度の後に分からない、短いトークンの答え) も同じ形で通った。
- `cd apps/backend-rs && cargo check --workspace --locked --all-targets`: 通過 (`apps/` は変えていない。AI-Router の `turns` は凍結の写しを読む)。
- `python3 -P scripts/check-doc-links.py`・`python3 -P scripts/check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests`: 通過。
- `ai-router-dev` の実機には入れていない (dev の AI-Router は 8a3a754 のままで `router.db` の作り直しが要り、壊れた形のまま触らない)。

## レビューで直したこと

| 指摘 | 直したこと | 試験 |
| --- | --- | --- |
| A (優先。断られた結び付けを巡回ごとにまとめて聞き直し、AI-Router の足止め (1 分 30) を招いて全部のアプリを止める) | 上の「巡回」の「断られる数」「断られた結び付け」: 1 分の断りを 5 まで (前に聞けた結び付けに 2 を残す)・断られたものは巡回から外し、倍々の待ちの後に要求が読んだときだけ・使われていない結び付けはそもそも聞かない | 上の A の 2 つ・release の確かめ |
| B (優先。外部 API の問い合わせが AI-Router の巡回を遅らせ、AI-Router が「分からない」に落ちる) | 外部 API は別の周期 (同じタスクの別の future)。モデルを一度に聞き、接続ごとに 8 秒で切る | `a_slow_external_api_does_not_hold_ai_router_back` |
| C (最初の問いを待つ間の結び付けが `Retry-After: 5`) | 「まだ聞いていない」(答えも失敗もまだ) と「聞いたが答えない」を分け、まだ聞いていない結び付けのターンだけ 2 秒まで待つ (席の前・要求が切れればやめる)。`router_unavailable` は 1 分の数から返す | `a_turn_waits_a_moment_for_a_binding_no_round_has_asked` |
| D (上限の 256 が偏る・巡回が鮮度より長くなりうる) | 前に聞いてから長い順・鮮度の半分を超えて終わる問いは始めない・上限で聞けない数のログは変わったときだけ | `a_round_takes_every_binding_in_its_turn_and_keeps_to_its_time` |
| E (古い一覧の間、要求ごとに取り直しのタスクを作る) | `spawn_refresh` に「走っている」の印 (終われば落ちても下ろす) | `one_sweep_runs_behind_the_answers_at_a_time` |
| F (外部 API の答えの鮮度を見る試験が無い・設定の上限の試験) | 試験を足した。README に `poll_seconds` の上限 3600 | `the_rows_are_the_models_of_the_tokens_connections`・`the_file_is_read_with_its_defaults`・`a_file_that_is_not_what_it_should_be_is_refused` |
| G (同じ計算が 4 か所) | `Policy::user_files_bytes` | 前の試験 |
| H (ターンの行の名前が上流のモデルの名前で、カードとサブエージェントの `model_label` に出ていた。C2a から) | 行の名前は `label`、無ければ `name` (AI-Router の行・束、外部 API のモデル、`ModelRow::direct`) | `a_card_names_its_model_by_its_name_never_the_upstreams`・`ai_routers_rows_are_what_its_capabilities_say`・`an_external_apis_models_are_its_rows` |
| I (型の文の言い過ぎ) | `rows[].kind` の意味の違いを書き、`names` の `task` が近似であることを書いた | — |
| J (新しい境界の番人) | `ai_routers_capabilities_are_asked_by_the_round_alone` (上の「番人」) | 番人とその見本 |
| K (起動から一度も聞けない結び付けが debug にしか出ない) | 1 分続いたものの数を、変わったときだけ warn | `the_rounds_say_what_changed_and_nothing_of_a_token` |
| L (方針の文書の編集は G9 のコミットの後) | G9 のコミットを待って当てた | — |

## G1・P2・C7・I1・V1 に送ること (方針の各行に書き足した)

- **G1** (chat-ui の「できること」): 読む欄は `tools.names` (いまターンに出る組み込みツール。`tool_search` は道具の読み込みの仕組みなので「できること」には出さない) と、出ない理由を言うなら `services[].state` (`down`・`unknown`・`unavailable`) と `router.state`・`connections[].state`。モデルの選びは `rows` (`name` をターンの `model` に、`label` を見出しに、`state`・`images`・`thinking`・`thinking_levels`・`context_length` を出し方に)。注意: 同じ `name` が 2 つの接続にあると、後の接続の行はターンの `model` から呼べない (メニューに出さない)・`checked_at` はミリ秒で `short.expires_at` は秒・`names` の `task` はモデルしだいで出ないことがある。短いトークンの画面は `short.expires_at` で作り直しの時を知る。アプリのツールはここに無い (アプリが渡す項目)。
- **P2** (SDK): `client.ts` の手書きの `Capabilities` (AI-Router の形) を `@sskrc/chat-types/capabilities` の `Capabilities` に替え、`status.ts` の `chatStatus` を新しい形で読む (`rows[].kind` の意味が変わる: AI-Router はサービスの種類 `llm`、チャットは `row`・`bundle` で束も `rows` に入る。今の `kind === 'llm'` の絞りでは行が 0 になる)。`AiRouterClient.models()` (`/v1/models`) は無くなったので消すか `capabilities().rows` に読み替え、`ChatBackend.defaultModel` も。`not_yet` (501) は返らなくなった。`router_unavailable` は `Retry-After: 1` (巡回を起こした) と `5` があり、どちらもトークンの 1 分の数に数えない。例の `check.mjs` の capabilities の確かめを新しい形に。
- **C7**: 模擬の AI-Router のサービスと巡回の場面は `server/src/turns/tests/capabilities.rs` と `tests.rs` の `FakeRouter` (`capabilities_of`・`silent`・`capabilities_delay`・`air_ok-` の鍵)。写す AI-Router の `tests.rs` の試験は、`Env::bound_token` (読んで巡回を流す) と `Env::unheard_token` を使い分ける。外部 API の答えの鮮度・巡回が鮮度より長くなる場面 (B・D) の試験はそこにある。
- **I1**: インストーラが書く設定に `[router] poll_seconds`・`stale_seconds` (既定のままでよい)。足す利用者・ユニット・秘密は無い。
- **V1**: (i) 巡回は、使われている結び付けの AI-Router のトークンを 15 秒ごとに AI-Router へ、外部 API の鍵をその API の `/models` と (OpenAI 互換では) `/props`・(Anthropic では) `/v1/models/{id}` へ送る (同じ相手。AI-Router の R5 の巡回と同じ)。(ii) A の直し方 (1 分の断り 5・倍々の待ち・読まれたときだけ)。前に聞けた結び付けがまとめて取り消された (運用者が AI-Router のトークンを一度に取り消した) ときは、1 分に 5 で止めるので、その間ほかの結び付けの答えも古くなりうる (安全側に倒れて道具が消える)。(iii) B の分け方 (外部 API は別の周期・接続ごと 8 秒)。(iv) 短いトークンの画面にも、アプリ全体の上限と AI-Router のサービスの死活と `server.version` が見える (低)。(v) `/v1/capabilities` に回数の上限は無い (メモリを読むだけ。MCP の一覧が古いと取り直しを後ろで起こすが、走っている間はほかを起こさない、E)。(vi) H: ターンの出来事 (カードの文・`model_label`) に上流のモデルの名前が出ていた (C2a から) のを直した。

## 方針に書き足したこと

- §3 の「実装で決めたこと (C5)」の後に「実装で決めたこと (C6)」: 答えの形・`tools` は 4 段の 3 つまでで、ターンと同じ部品・巡回 (間隔・鮮度・使われている結び付けだけ・指紋ごと・安全側・起こして 2 秒待つ・断りの数と倍々の待ち・外部 API は別の周期)・`/v1/models` を作らない。
- C6 の行の状態に ✅ と確かめ方。G1・P2・C7・I1・V1 の行に、上の「送ること」。

## 親の判断 (決まったこと)

- `max_file_bytes` (バイト。同じ `token` の `files_bytes` と同じ単位) で承認。
- 外部 API の `down` でターンを止めない (C2a のまま)。
- AI-Router の行と束の `unknown` は前のまま (AI-Router 自身が呼べなければ 503 で返す)。道具だけ `up` で出す。
- まだ聞いていない結び付けのターンだけ、答えを 2 秒まで待つ (席を取る前)。`/v1/capabilities` は待たない。

## 残したこと

- `docs/ai-router.md` は変えていない (AI-Router の挙動は変わらない)。チャットサーバーの文書は `chat/README.md`。
- 前に聞けた結び付けがまとめて取り消されたときの、ほかの結び付けの答えの古さ (V1 の (ii))。
