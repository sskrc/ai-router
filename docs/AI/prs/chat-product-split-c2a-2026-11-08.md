# ハーネスの LLM の呼び出しを接続の表と AI-Router の互換 API に替え、順番待ちの部品への依存を外した (段 C2a、2026-11-08)

一度、入れると AI-Router の workspace が組めなくなるので止まった (下の「AI-Router の `turns` との関係」)。親が凍結の段 ([chat-product-split-freeze-2026-11-08.md](chat-product-split-freeze-2026-11-08.md)、4607346) で `turns` の読むハーネスを写しに替えたので、入れ直した。そのあとのレビューの指摘 (下の「レビューで直したこと」) を直して入れた。

方針は [chat-product-split-2026-11-07.md](../plan/open/chat-product-split-2026-11-07.md) の §2 (チャットサーバーが AI-Router を呼ぶ形・拡張・「C1 で残した C2 の条件」)・§3 (トークンの `connections`)・§4・§5 と C2 の前半 (C2a。組み込みツールを絞る 4 段・`ToolProvider`・`ToolPolicy` の移動は C2b)。元の調査は [harness-placement-2026-11-07.md](../research/open/harness-placement-2026-11-07.md) の §2・§3。先に済んだ段は [chat-product-split-c1-2026-11-07.md](chat-product-split-c1-2026-11-07.md) (チャットサーバー・C2 の条件)・[chat-product-split-r-2026-11-07.md](chat-product-split-r-2026-11-07.md) (R1〜R3 の見出し)・[chat-product-split-r5-2026-11-07.md](chat-product-split-r5-2026-11-07.md) (capabilities の能力)・[chat-product-split-l1-2026-11-07.md](chat-product-split-l1-2026-11-07.md) (`llm-wire`)・[chat-product-split-p-2026-11-08.md](chat-product-split-p-2026-11-08.md) (チャットの型)。

ハーネスは、AI-Router のプロセスの中の部品 (行の枠 `llm_slots`・束の行選び `row_choice`・`llm_bundles`・GPU のグループ `gpu_group`・`arbiter`・表の行 `config::LlmModel`) で LLM を呼んでいた。C1 は、それが何も待たせないように、AI-Router の互換 API の OpenAI の形を指す行を 1 本作って渡していた。C2a で、ハーネスは「接続」の行を受け、AI-Router の互換 API (Anthropic の形と拡張の見出し) か、外部の API (`llm-wire` の `LlmClient`) で呼ぶ。枠・束の選び・GPU は AI-Router の仕事で、チャットは見出しで頼むだけになった。

## 何を替えたか

| 置き場 | 替えたこと |
| --- | --- |
| `harness/src/rows.rs` (新) | ハーネスの行 `ModelRow` (行の値 `id` = `<接続>/<名前>`・名前 `name`・表示名・接続・`LlmRow`・`confirm_reads`・`external`・`up`・`tools`・束か・呼び方 `Via`)。`ModelRow::key`・`ModelRow::direct`。`Via::Router(RouterLink)` (利用者・クラス・AI-Router のトークンの呼び出しの席・名前で呼べる行・黙ってよい時間) と `Via::Direct`。カードの行 `CardRow`。`find_row` (行の値だけ) と `find_named` (行の値か、名前) |
| `harness/src/router_call.rs` (新) | AI-Router への 1 歩: `POST /v1/messages`。本文・変換・読み手・思考の結び付けは `llm-wire` の Anthropic の口 (`anthropic_compat`)。足すのは `metadata.user_id`・`X-AI-Priority`・`X-AI-Wait-Events: 1`・`X-AI-Prefer-Row`、読むのは `X-AI-Row`・`ai_router_wait`・`message_delta` の `input_tokens`・`event: error` のコード。`max_tokens` は送らない。誤りは AI-Router のコードだけで、`message` もアドレスも言わない。流れは 900 秒黙ったら諦める (`ROUTER_IDLE`) |
| `harness/src/llm_calls.rs` | `RowClient` が答えた行と固定した行 (`Route`) を持つ。`TurnModels` は接続の行から (`resolve`)。`served` (カードが名指す行の値)・`shown_row`・`card_row`・`follow_on` (続きのターンをカードの行に移す)・`says_prompt_first` (AI-Router の行は偽)・`window` (AI-Router の行は capabilities の窓)。`chat_once` は `Via` で呼び分け、枠も GPU も取らない。AI-Router の待ちは `status` の `slot_wait` と `inference`。消したもの: `pick_turn_row`・`chat_group`・`slot_user`・`slot_wait`・`make_ready`・`resolve_image_model`・`analyze_image` (チャットに使い手が無い)・`resolve_for_turn` |
| `harness/src/turn_settings.rs` | `ai_endpoints`・`ai_model_bundles`・`ai_assignments`・`ai_llm_slot_wait_seconds`・`validate` を消し、`llm_rows: Vec<ModelRow>` |
| `harness/src/loop_context.rs` | `ChatContext` から `llm_slots`・`row_choice` を消した |
| `harness/src/catalog.rs` | `ChatCatalog` は何も引き込まない catalog 1 つ (外部 API の答えの写し)。Ollama の窓の環境変数 (`config::ollama_window`) を読まない |
| `harness/src/tool_spec.rs` | `Reachability` は機械の答え (`deployment`) だけ (`RowLiveness`・`music_capabilities`・`Offer::serves` を消した)。行の死活は行の `up` |
| `harness/src/subagent.rs` | 子の行はターンの接続の行 (`delegable_rows`: 落ちていない・ツールを呼べないと言わない・公開 API の行は親と同じもの)。GPU のグループの順と `InteractiveLease` を消した。`subagent_start.group` は接続の名前 |
| `harness/src/{agent_step,approval,followup,turn_loop,dispatch,schema}.rs` | カードの行は `served` (`stamp_card_row`・読み取りのカード・委任のカード)。`runs_on_named_row` は `served` と比べる。`followup_row` (カードが名指す行)・`OperationRuns::operation` |
| `harness/src/testing.rs` | `rows_of` (外部 API の行を JSON から)・`wire_row`・`FakeRouter` (互換 API の Anthropic の形の模擬。AI-Router の本物の形: `message_start` の `input_tokens` は 0、読んだ量は `message_delta`。見出し・待ち・待ちの間隔・黙る・思考・断り・流れの途中の `event: error`)。`drive` は続きのターンを `follow_on` する |
| `harness/src/guards.rs` | `the_chat_names_none_of_ai_routers_queue` (新) と、その番人の試験。クレートの一覧は workspace の `members` 1 つ (`chat_members`) |
| `harness` の `tool_policy`・`thinking` | `ai_router_core::tool_policy` (core の再エクスポート) を `ai_contract::tool_policy` に読み替えた (型は動かしていない。移すのは C2b)。`ai-contract` を依存に足した |
| `server/src/config.rs` | `[[connections]]` (`name`・`kind`・`url`・`api_key_file`・`confirm_reads`・`[[connections.models]]`) と検査 (`ai_router` は 1 つだけ)。`[turns] slot_wait_seconds` を消した |
| `server/src/connections.rs` (新) | 接続の表。外部 API の鍵をファイルから読む (`read_key`: 通常のファイル・持ち主以外が読めない・持ち主はサーバーの実行利用者か root・64 KiB 以下。`Debug` は出さない)。外部 API の行 (`direct_rows`、行の値は `<接続>/<id>`) |
| `server/src/policy.rs` | `connections` (既定は無し) と `concurrency` (ターンの数、既定 4) |
| `server/src/turns/upstream.rs` | `rows_for`: トークンの接続を順に探し、モデルのある接続の行を返す。失敗した接続は飛ばして次を探し、どこにもモデルが無いときだけ失敗のコードを返す。設定に無い接続は `500 connection_not_configured`。AI-Router の行は capabilities の LLM の行 (モデルのあるもの) と束。断られた結び付けの覚えは C1 のまま |
| `server/src/turns/mod.rs` | `Turns` から `slots`・`choice` を消し、`connections` と AI-Router のトークンの呼び出しの席 (`router_places`) を足した。`admit` はトークンの `concurrency` も数える (`Full::Machine`・`Full::Token`) |
| `server/src/turns/run.rs` | 接続の行でターンを作る。決定のターンはカードの行に `follow_on`。`turn_started.row`・`turn_end.row` は `shown_row`。窓は `TurnModels::window` |
| `server/src/turns/ports.rs` | `ChatReach` は機械の答えだけ。`DbPending::peek` はカードも返す |
| `server/src/cli.rs` | `token list` に接続の列。`token create` は接続の無い方針を知らせる。`token create`・`set-policy` は設定に無い接続を書いた方針を断る |
| `chat/README.md` | 接続・拡張・断るコード・設定・方針の欄 |

## 接続の表

```toml
[router]
url = "http://127.0.0.1:8700"

[[connections]]
name = "router"
kind = "ai_router"            # AI-Router の互換 API (Anthropic の形と拡張)。鍵はチャットのトークンに結び付けた AI-Router のトークン
# confirm_reads = true        # 既定: 読み取りはクリックを待つ

[[connections]]
name = "cloud"
kind = "anthropic"            # か "openai" (OpenAI 互換)。チャットサーバーが llm-wire の LlmClient で呼ぶ
url = "https://api.anthropic.com"
api_key_file = "/etc/ai-chat/keys/cloud"
# confirm_reads = false       # 既定: 運用者が送ると決めた先
[[connections.models]]
id = "claude"
model = "claude-sonnet-4-5"
context_length = 200000
thinking = "always"
thinking_levels = ["low", "medium", "high"]
```

- `ai_router` は `[router]` が要る (無ければ起動しない)。1 つだけ。`url`・`api_key_file`・`models` は書けない。外部 API は `url` と `models` が要り、`api_key_file` は絶対パス。名前は英数字と `-_.`、64 文字まで、重ならない。
- トークンの方針: `{"connections": ["router", "cloud"], "concurrency": 4, ...}`。`connections` が空 (既定) のトークンは `403 connection_not_allowed`。外部 API の接続は、ここに書かない限り使えない (既定で許さない)。設定に無い接続を書いた方針は CLI が断り、トークンを作った後に設定から外した接続は、ターンで `500 connection_not_configured`。ターンの `model` は書いた順に探す。
- AI-Router の行の能力 (窓・画像・思考と深さ・ツール・死活・`external`) は capabilities の値 (R5)。外部 API の行は設定の値と、`LlmClient` が行のサーバーに尋ねる値 (R5 の規則。画像と窓は `image_capability`・`window`)。

## AI-Router への要求

```http
POST /v1/messages
x-api-key: <結び付けた AI-Router のトークン>
anthropic-version: 2023-06-01
X-AI-Priority: user_job
X-AI-Wait-Events: 1
X-AI-Prefer-Row: gemma-b            (前のステップに答えた行。無ければ送らない)

{"model": "gemma", "messages": [...], "system": "...", "tools": [...], "stream": true,
 "thinking": {"type": "adaptive", "display": "summarized"}, "output_config": {"effort": "high"},
 "metadata": {"user_id": "さくら"}}
```

- 応答の `X-AI-Row` を、ターンの答えた行にする。流れの最初の `event: ai_router_wait` は `status` (`slot_wait` の `ahead`、`done` で `inference`) にする。読んだ量は `message_delta` の `input_tokens` (`message_start` は 0)。
- 思考: ユーザーのスイッチを送る (オンは `adaptive` と深さ、オフは `disabled`)。行が考えるかは AI-Router が答えた行について決める。思考の署名は答えた行に結び付けて (`bind_blocks`) `transcript_append` に載り、次の要求は `X-AI-Prefer-Row` の行で結び付けを確かめる。AI-Router は行が替われば外す (R2)。
- `max_tokens` は送らない: AI-Router は行の上限として読み、チャットのステップには上限が無い (C1 の OpenAI の形と同じ)。

## 判断

- **利用者の名は本文の `metadata.user_id` で送る。** チャットの `end_user` はどの文字でもよく、`X-AI-End-User` は ASCII だけ。名の決まり (前後の空白を除いて 1〜256 文字・制御文字なし) は R1 と同じなので、チャットが受けた名は AI-Router で必ず名として読まれる (本文の欄の使えない値は AI-Router が黙って読み飛ばすが、そうならない)。見出しと本文の 2 つの道にしない。トークンの id を前に付けないのは、256 文字を超えうるため。同じ AI-Router のトークンを 2 つのチャットのトークンに結び付けると、同じ名の利用者は AI-Router では 1 人になる (公平さと前の行の覚えだけ。権限は変わらない)。
- **カードが名指す行 (SE-33)。** `X-AI-Prefer-Row` は「空いていればその行」で、固定しない。要求を送った時点で行は内容を受け取るので、「答えた行を見てから確認を求め直す」は送る前にはできない。そこで、行の同一性を次のように決めた (`TurnModels::served`):
  - 行は「接続 + 名前」の 1 つの値 (`ModelRow::key`、`<接続>/<名前>`) で名指す。接続の名前に `/` は入らない (英数字と `-_.`) ので、最初の `/` までが接続。カード・承認の覚え (`task_delegate:` の鍵も)・委任のカードの行・子の `parent_model_id` はこの値で、比べるのもこの値だけ (`find_row`)。ターンの `model`・`task` の `model_id`・出来事の `row` は名前のまま (`find_named` は 1 つの接続の行の中で名前でも探す)。2 つの欄 (接続と行の id) にしなかったのは、比べる所が 1 つの値で済み、片方を比べ忘れる道が無いため。前の名前だけの書き方のカードは、どの行の値とも合わないので結果を渡さない (移行の読み方は書かない)。
  - 行 (名前で呼んだ行・外部 API のモデル): その行。
  - 運用者のネットワークの中だけの束 (capabilities の `external` が偽): 束。どの行が答えても外に出ない。束の中の行は管理者が「1 つのモデル」と決めたもの。
  - 公開 API の行を含みうる束: 答えた行 (`X-AI-Row`)。トークンがその行を名前で呼べるなら、ターンをその行に固定する (以後の要求の `model` がその行)。答えた行が分からない (AI-Router が `X-AI-Row` を言わない、まだ答えていない) ときは `<接続>:unanswered`: `/` を含まないので行の値になりえず、どの行にも合わない。
  続きのターンは、カードの行がターンの接続の行 (名前で呼べる行か、運用者のネットワークの中だけの束) なら、そこに移って動く (`follow_on`)。カードの行が公開 API の行を含みうる束 (カードの後に束が公開 API の行を持った場合も) には移らない。移れないときは、結果を渡さず、もう一度頼むよう伝える (前からの「別のモデル宛て」の文)。`runs_on_named_row` も行の値かを確かめてから比べる。サーバーは決定の前にカードを覗き (`DbPending::peek`)、`turn_started` より前に移す。
- **答えた行と `turn_started`。** `turn_started` は最初の呼び出しより前に出る。答えた行が分かるまで遅らせると、モデルの読み込み (AI-Router は待ちを知らせない) の間、画面が何も出せない。続きのターンでは、呼び手のツールの実行 (`host_tool_call`) が最初の呼び出しより先に来るので、遅らせると呼び手が答えられない。そこで `turn_started.row` は分かっている行 (固定した行・カードの行、無ければターンが名指す名前)、`turn_end.row` は最後に答えた行にした。
- **同時数。** AI-Router の `concurrency` は、トークンとクラスごとの「同時の呼び出し」(枠を待つ間も数える)。チャットのトークンの `concurrency` は「同時のターン」で、別のもの。ターンの数は始めに数えて断る (`429 too_many_running`、`Retry-After: 1`)。途中の 429 を無くすため、結び付けた AI-Router のトークン (指紋) と受けるクラス (`max(要求, max_class)`) ごとに、AI-Router の `concurrency` の数の席を持ち (`Turns::router_places`、`tokio::sync::Semaphore`)、呼び出しは席を待ってから送る (待つ間は `status` の `slot_wait`、`ahead` なし。待つ間にターンを止めると、何も送らずに終わる)。サブエージェントで 1 つのターンが同時に呼ぶ分も、同じ AI-Router のトークンを結び付けた別のチャットのトークンの分も数える。席は答え・失敗・止めたときのどれでも返る。既定の 4 は、AI-Router のトークンの `interactive` の既定と同じ。これで、このチャットサーバーの呼び出しが AI-Router の数を超えることは無い。同じ AI-Router のトークンをほかの所でも使えば、途中の 429 はありうる (README にもそう書いた。前の下書きの「途中で 429 で断られない」「`interactive` の同時数以下にすると待たない」は、サブエージェントと共有のトークンで成り立たないので弱めた)。`MAX_WAITING_PER_ROW` (32) を席で埋めるのは、運用者が AI-Router のトークンの同時数を高くしたときだけ。
- **黙ってよい時間 (`ROUTER_IDLE`、900 秒)。** 前の下書きはステップ全体に 600 秒の上限を置いていた。AI-Router は枠の待ち (`SLOT_WAIT` 600 秒。前の数が替わるたびに知らせる) のあとに、行のモデルが GPU で空いて読み込まれるのを黙って待つ (`MODEL_WAIT` 600 秒と読み込み) ので、正しく待っているステップを切っていた。そこで全体の上限をやめ、AI-Router から何も届かない間の上限にした: 要求を送ってから応答の頭まで、と流れの断片の間。待ちの知らせ・ping・断片が届くたびに数え直す。900 秒は、AI-Router が黙る最も長い間 (`MODEL_WAIT` 600 秒) に読み込みの分を足したもの。つながったまま答えない相手は 900 秒で諦める。流さないステップ (`stream: false`) は AI-Router が全部できるまで何も言わないので、全体で 1,800 秒 (枠の待ちと `MODEL_WAIT` の和)。値は `RouterLink::idle` で行に持たせ、試験は短くして見る。
- **`confirm_reads` は接続ごと。** AI-Router は確認する (呼び出しを別の機械の行に回しうる)、外部 API は確認しない (運用者が送ると決めた先。前の表の公開 API の行の既定と同じ)。運用者が `confirm_reads` で替えられる。
- **外部 API の鍵。** 設定の本文に書かず、ファイル (`api_key_file`) を起動のときに読む。断るもの: 通常のファイルでないもの (ディレクトリ・FIFO・デバイス)・持ち主以外が読み書きできるもの (`mode & 0o077` が 0 でない。グループも)・持ち主がサーバーの実行利用者 (`geteuid`) でも root でもないもの・64 KiB を超えるもの (読む前に大きさを見て、読むのも 64 KiB と 1 バイトまで)。シンボリックリンクはたどる: 運用者が鍵を自分の置き場へのリンクにすることがよくあり、確かめるのはたどった先のファイル。開いた 1 つのファイル記述子で確かめてから読むので、確かめた後に差し替えられない。`O_NONBLOCK` で開くので、FIFO で起動が止まらない。変換の子と MCP の子は別の利用者なので読めない。鍵は外部 API の行の `LlmRow` にだけ入り、AI-Router への要求には入らない (試験で見た)。
- **誤りの文のアドレス。** AI-Router への呼び出しは自分で文を作る (`HTTP 503 rows_busy` のようにコードだけ。無ければ `type`。AI-Router の `message` も reqwest の文も使わない)。流れの途中の `event: error` も同じで、`llm-wire` の読み手が作る文 (`message` を含む) は使わない。外部 API の `llm-wire` の文 (reqwest の文が URL を含む) は、ループが前から `shown_error` で URL を外してから画面と呼び手に渡す。`chat_once` では外さない (ログには URL が残る: 運用者のもの)。
- **接続の失敗は次を探す。** `rows_for` は、AI-Router の接続が失敗しても (トークンを結び付けていない・断られた・答えない)、次の接続でモデルを探す。どこにもモデルが無いときに限り、最初に失敗した接続のコードを返す (`model_not_found` より詳しい)。設定に無い接続は運用者の誤りなので、飛ばさずに `500 connection_not_configured` で断る (飛ばすと別の接続のターンが誤りを隠す)。CLI は設定に無い接続を書いた方針を断るので、500 になるのはトークンを作った後に設定から接続を外したとき。
- **AI-Router の接続は 1 つ。** `[router]` も結び付ける AI-Router のトークンも 1 つなので、2 つ目の `ai_router` は同じ行・同じ席の別名になる。設定で断る。
- **ハーネスは AI-Router を知る。** 呼び分け (`Via`) と `router_call` はハーネスに置いた。ハーネスは接続の行を受けて呼ぶ所で、チャットサーバーだけが使う。呼び出しを外から渡す trait にすると、ハーネスの試験が呼び出しを持たなくなる。
- **`tool_draft::is_drafted` (L1 の残し)。** `llm-wire` の `convert_tools` と `StreamAccumulator` の中で決まり、呼び手から渡す口が無い (`ChatBody` に欄が無い)。`llm-wire` は `apps/` なので変えていない (方針の L2)。
- **番人は Rust の字句で読む。** 前の下書きの番人は行の文字列を探していたので、`use ai_router_core::{config::…, http::…}`・`use ai_router_core as core;`・`//` を含む文字列の行で外れた。`proc-macro2` (試験だけの依存) でソースを字句に分け、`ai_router_core` (と、どのファイルで付けた別名でも) の後の `::` の次の名を部品として読む。`use` のまとめ (`{…}`) はそれぞれの頭、`*` は部品 `*` (基盤でないので落ちる)。文字列・生の文字列・コメントは字句の中なので名指さない。読むクレートは workspace の `members` 1 つから (`chat_members`。`the_chat_reads_only_the_crates_it_is_allowed_of_ai_router` も同じ一覧)。

## C1 で残した C2 の条件

| 条件 | どうしたか |
| --- | --- |
| 束の行が替わったら確認を求め直す (SE-33) | 塞いだ (上の「カードが名指す行」。行は接続 + 名前の値で、答えた行が分からない束は何も名指さない)。残り: トークンが束しか呼べず束が公開 API の行を含むとき、ターンの中の続きのステップは束の別の行に回りうる (確認を省いた読み取り・「常に許可」の結果を含む)。束の行をトークンの `models` に挙げると塞がる |
| トークンごとの同時数 | 塞いだ。残り: 同じ AI-Router のトークンをチャットの外でも使うと、AI-Router の数はそちらと分ける (途中の 429 はありうる) |
| `turn_started.class` と `row` | `X-AI-Priority` を送る。`turn_end.row` は答えた行、`turn_started.row` は分かっている行 (上の判断)。SDK が `turn_end.row` で `row_id` を書き直すのは P2、RAG-System の `FsHost` は S3 |
| `X-AI-End-User` | 本文の `metadata.user_id` で送る |
| `X-AI-Wait-Events` | `status` に映す |
| Anthropic の形と思考の署名 | 塞いだ |
| `confirm_reads` を接続ごとに | 塞いだ |
| `/props` への GET | AI-Router の行には飛ばない (試験: AI-Router に来た道は `/v1/capabilities` と `/v1/messages` だけ)。外部 API の OpenAI 互換の行には `llm-wire` が 1 分に 1 回尋ねる (R5 のまま。相手は行の URL と同じ) |
| サブエージェント (`task`) | 出る。行は接続の行と束 (死活・ツールで絞る。公開 API の行は親と同じものだけ) |
| 誤りの文の URL | 塞いだ (上の判断)。試験で、ターンの出来事に `127.0.0.1`・`http://` が無いことを見た |

## レビューで直したこと

| 指摘 | 直したこと | 試験 |
| --- | --- | --- |
| 1 (SE-33、接続をまたぐ同じ名前) | 行を「接続 + 名前」の 1 つの値で名指す (上の「カードが名指す行」)。前の名前だけの書き方は読めない | `a_card_does_not_go_to_a_row_of_another_connection_with_the_same_name` (AI-Router の行 `gemma` のカードが、外部 API の `gemma` に移らず結果も渡らない) |
| 2 (答えた行の分からない公開 API の束) | `served` は `<接続>:unanswered` (行の値になりえない)。`follow_on`・`runs_on_named_row` は公開 API の行を含みうる束に移らない・合わない | `a_bundle_that_reaches_out_with_no_row_said_hands_on_nothing` (`X-AI-Row` の無い AI-Router・カードの後に束が公開 API の行を持った場合) |
| 3 (読んだ量) | `router_call` が `message_delta` の `input_tokens` (とキャッシュの分) を読む。`message_start` の 0 は窓の量にしない。AI-Router の行の `says_prompt_first` は偽 (ステップの前は見積もり)。`FakeRouter` を AI-Router の本物の形に | `what_a_step_on_ai_router_read_is_said_at_its_end`・サーバーの `a_turn_answers_and_the_caller_keeps_the_conversation` (`turn_end.context_usage` が 12)・`the_lines_say_the_waits_what_was_read_and_the_code` |
| 4 (接続の失敗) | 上の「接続の失敗は次を探す」 | `a_connection_that_fails_keeps_no_turn_from_the_others` |
| 5 (600 秒の全体の上限) | 上の「黙ってよい時間」。席の待ちは前から止める (`until_turn_stopped`) | `a_step_waits_while_ai_router_says_something_and_not_longer` (250 ms ごとの知らせで 1 秒待っても 600 ms で切らない・黙れば 400 ms で切る)・`the_place_of_a_call_goes_back_however_the_step_ends` |
| 6 (鍵のファイル) | 上の「外部 API の鍵」 | `a_key_file_is_its_owners_alone` (`644`・`640`・`620`・`604` を断る・リンクをたどる・ディレクトリへのリンクと FIFO を断る・64 KiB を超えると断る・鍵でない中身を断る) |
| 7 (番人の抜け道) | 上の「番人は Rust の字句で読む」 | `the_queues_guard_finds_what_it_looks_for` (`use` のまとめ・別名・`extern crate … as`・URL の文字列の行・マクロの中・`*`・`{self, …}`・基盤でない部品・ほかのファイルの別名を見つけ、コメント・文字列・生の文字列・別名の無い `core::` を見ない) |
| 8 (`router_call` の写し) | 方針の §9 に L2 を足した。写しと `llm-wire` の読み手が同じ流れで同じ答えと出来事を作ることを試験にした | `the_readers_of_the_stream_agree` (Anthropic の形では全部同じ。AI-Router の形では読んだ量だけ違う、を確かめる: L2 で落ちる) |
| 9 (コードと文書) | 方針の P2 の行のコードを `connection_not_allowed`・`connection_not_configured`・`router_token_*`・424 に (C1 の `router_not_configured` 500 は C2a で無くなった)。`connection_not_configured` は上の「接続の失敗は次を探す」の通りに揃え、CLI が設定に無い接続を書いた方針を断る。README の「ターンの途中で AI-Router に 429 で断られない」「`interactive` の同時数以下にすると待たない」を弱めた。§2 の SE-33 の【塞いだ】を書き直した | `a_policy_names_only_the_connections_of_the_file` |
| 10 (コードだけ・止めた待ち・`ai_router` 1 つ) | 誤りは AI-Router の `code` だけ (流れの途中の `event: error` も)。席を待つ間に止めると何も送らず、席は答え・失敗・止めたときに返る。`ai_router` の接続は 1 つ (設定の試験の `relaxed` を直した) | `the_place_of_a_call_goes_back_however_the_step_ends`・`the_connections_are_read_and_checked` |
| 11 (記録だけ) | 下の「残したこと」と方針の C2・C5・C6・C7・B1 の行 | |

## 番人

- `harness/src/guards.rs` の `the_chat_reads_only_the_crates_it_is_allowed_of_ai_router`: `ai-router-core` の例外の理由を「ループとサーバーの基盤」に、外れる段を B1 だけにした。読むクレートは workspace の `members` から (`chat_members`)。
- 同じファイルに `the_chat_names_none_of_ai_routers_queue` (新): チャットの全部のクレート (workspace の `members`) のソース (試験も) が、順番待ちの部品 (`arbiter`・`llm_slots`・`row_choice`・`gpu_group`・`ai_backends`・`llm_bundles`・`ai_service_client`) と表の行 (`config`) を名指さないこと。`ai_router_core::<部品>` は `FOUNDATIONS` の基盤だけ (部品ごとに理由と外れる段 B1)。使われなくなった部品は一覧から消さないと落ちる。読み方は上の「番人は Rust の字句で読む」。番人が見つけることの試験 `the_queues_guard_finds_what_it_looks_for`。入れる前のチャットサーバーで、`upstream.rs`・`run.rs`・`mod.rs`・`ports.rs`・`settings.rs` の名を見つけて落ちることを確かめた。
- `ai-router-core` を直に名指す所 (C2a の後): `http` (`Clients`・上限つきの読み取り・`EgressClient`)・`egress_proxy`・`util`・`language`・`process`・`scratch`・`setup_constants`・`data_dir`・`env` (MCP の子の環境と試験)・`converter`・`converter_sandbox`・`logging`。起動のログの `media pool` の行 (`arbiter` が起きていた) は出なくなった。ただし、基盤の部品が裏で順番待ちと表の行を読んでいる (下の「残したこと」)。

## 試験の件数

| クレート | 前 (P1 の後) | 後 |
| --- | --- | --- |
| `ai-chat-server` | 80 | 95 |
| `ai-harness` | 187 (と ignore 1) | 199 (と ignore 1) |
| `ai-host-contract` (`--all-features`) | 6 | 6 |

- ハーネス: 消した 11 (行の枠 4・GPU のグループ 1・束の行選び 1・画像の行選び 2・Ollama の画像の説明 1・束と既定の設定 1・表の行の `confirm_reads` の既定 1。どれも順番待ちか表の行のもの)、足した 23 (`rows` 2・`router_call` 2 (断りのコード・流れの行の読み)・`llm_calls` の AI-Router 14 (拡張の見出し・待ちの知らせ・公開 API の行を含む束の固定・カードの行と続きのターン・思考の結び付け・思考のスイッチ・呼び出しの席・断りのコード・接続をまたぐ同じ名前・答えた行の分からない束・黙ってよい時間・席の返しと止めた待ち・読んだ量・2 つの読み手) と、アドレスがアプリに届かない 1・`turn_settings` 1・`approval` 1 (読み取りの確認は接続の値)・番人 2)。187 − 11 + 23 = 199。サブエージェントの試験は、接続の行で書き直した (落ちた行・ツールを呼べない行・公開 API の行は親と同じものだけ・外部 API の接続はどれも)。
- サーバー: C1 の 19 のターンの試験は、模擬の AI-Router を Anthropic の形 (`/v1/messages`、`X-AI-Row`、待ちの知らせ、`message_start` の 0 と `message_delta` の読んだ量) に書き直して全部通した (`/props` を尋ねた、を「`/v1/capabilities` と `/v1/messages` のほかを尋ねない」に)。足した: 設定 1 (接続の検査)・接続 2 (外部 API の行と鍵・鍵のファイルの検査)・CLI 1 (設定に無い接続の方針)・`Turns` 2 (トークンの同時数・呼び出しの席)・ターン 9 (拡張と答えた行・公開 API の行を含む束の読み取りが尋ねた行にだけ渡る (名前で呼べるとき/呼べないとき)・`confirm_reads` を切った接続・外部 API はトークンが書いたときだけで鍵が混ざらない・失敗した接続が次の接続を止めない・同時数で始めに断る・同じ AI-Router のトークンの呼び出しが同時数を超えない・失敗の文にアドレスが無い・`task` が接続の別の行で動く)。`upstream` の C1 の行の試験は capabilities から行を作る試験に替えた。80 + 15 = 95。

## 確かめたこと

- `cd chat/apps/backend-rs && cargo test --workspace --locked --all-features` を 3 回: server 95・harness 199 (ignore 1)・host-contract 6、失敗 0。
- `cargo clippy --workspace --locked --all-features --all-targets -- -D warnings`: 警告 0。
- `cargo build -p ai-chat-server --release --locked` の実行ファイルを、手元の模擬の AI-Router (Python の stdlib。capabilities と `/v1/messages` (AI-Router の本物の形: `message_start` の `input_tokens` 0、`message_delta` に 42)、`X-AI-Row`、待ちの知らせ) と、同じ模擬の外部 API (`/v1/chat/completions`) につないで確かめた:
  - 設定に無い接続 (`ghost`) を書いた方針は `token create` が断った。
  - AI-Router の束 `gemma` のターン (`end_user: さくら`): `turn_end` は `row: gemma-a`・`context_usage` が `prompt_tokens: 42`・`completion_tokens: 5`・窓 8192。窓の量は、ステップの前の見積もりのあと 42 になった。模擬に来た `metadata.user_id` は `さくら`、`X-AI-Priority: interactive`・`X-AI-Wait-Events: 1`、`max_tokens` は無し。
  - AI-Router のトークンを結び付けていないトークン (`connections: ["router", "cloud"]`) の `model: gpt` のターンは、外部 API の答えで終わった (AI-Router の接続の失敗で止まらない)。どこにも無い `model: nowhere` は `403 router_token_missing`。結び付けたトークンの `gpt` も外部 API で動いた。外部 API に AI-Router のトークンは届かなかった。
  - 前の確かめ (凍結の後): `/healthz` は 200、起動のログは接続の一覧だけ (`media pool` の行は無い)。`token list` に接続の列。`status` (`slot_wait` の `ahead: 1`、`inference`)。接続を書いていないトークンは `403 connection_not_allowed`。
- 型 (ts-rs) は変えていない (`turns/ts_tests.rs` の書き出しの試験はディスクと同じで通る)。
- AI-Router の側: `cd apps/backend-rs && cargo check --workspace --locked --all-targets` が通る (`turns` は凍結の写しを読む)。`apps/` は何も変えていない。AI-Router の `Cargo.toml` は `chat/` を読まない (注釈だけ)。`chat/` から `apps/` へは、`ai-contract`・`ai-router-client`・`llm-wire`・`ai-router-core` の path 依存だけ (番人 `the_chat_reads_only_the_crates_it_is_allowed_of_ai_router` が通る)。
- `python3 -P scripts/check-doc-links.py`・`check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests`: 通過。

## AI-Router の `turns` との関係

AI-Router の `router/src/turns` は A1 まで残り、C2a が消したハーネスの口 (`ChatContext.llm_slots`・`row_choice`、`TurnSettings.ai_endpoints`・`ai_model_bundles`・`ai_llm_slot_wait_seconds`、`TurnModels::resolve_for_turn`、`ChatCatalog::refusing`、`Reachability` の `RowLiveness`・`music_capabilities`) で、AI-Router の中の枠と GPU を通して行を呼ぶ (それが AI-Router のターン API の正しい動き)。C2a を書いた時点では、`turns` が `chat/` のハーネスを path で読んでいたので、C2a を入れると AI-Router の workspace が組めず (ハーネスに `ai-contract` を足すと `apps/backend-rs/Cargo.lock` も替わる)、`apps/` を替えずには直らなかった。止まって作業ツリーを戻し、写しを読ませる案・`turns` を合わせる案 (ターン API の呼び出しが AI-Router の枠を通らなくなるので勧めない)・古い口を残す案を親に返した。親は写しの案を採り、凍結の段 (4607346) で `turns` を `apps/backend-rs/router/turns-frozen/` に向けた。C2a はそのあと `chat/` だけで入る。

## 残したこと

- **L2 (方針の §9 に足した)。** `llm-wire` の流れの読み (`stream_anthropic_reply`) と同じ形のものを `router_call` に持った (約 40 行): 見出しを足す口と、`X-AI-Row`・`ai_router_wait`・`message_delta` の `input_tokens` を読む口が `llm-wire` に無いため。`tool_draft::is_drafted` の道具の名前も `llm-wire` が持つ。どちらも `apps/` の変更 (Release の crate)。写しのずれは `the_readers_of_the_stream_agree` が見る。
- **C2b と C7 (方針の C2・C7 の行に書いた)。** サブエージェントの `permitted` (子に渡してよい行) は、親が固定した行でなく束を見る。固定できない公開 API の行を含む束では「常に許可」が効かない。組み込みツールを絞る 4 段・`ToolProvider`・`ToolPolicy` の移動。
- **C5 (方針の C5 の行)。** ターンの数 (`Turns::admit`) はチャットのトークンの id で数える。短いトークンのターンは元のトークンの id で数える。
- **C6 (方針の C6 の行)。** AI-Router の capabilities はターンの初めに毎回読む (C1 のまま)。死活の巡回と一緒に持つ。外部 API のモデルの能力は、ターンの初めには尋ねない (`LlmClient` が呼ぶときに尋ねる)。`/v1/models`・`/v1/capabilities` で見せるなら巡回で尋ねる。
- **B1 (方針の B1 の行)。** `FOUNDATIONS` の基盤は、順番待ちの部品と表の行を裏で読んでいる: `process`・`converter` は `arbiter::media`、`converter_sandbox` は `config::BackendConfig`、`converter` は `convert_broker`・`source_scan`。チャットのソースは直に名指していないが、閉じてはいない。写すときに切る。
- **C7 (方針の C7 の行)。** サーバーの模擬の AI-Router に、サブエージェントと同時数・席の返し・流れの途中の `event: error`・`X-AI-Row` を言わない AI-Router・本物の `message_start` の形 (`output_tokens` も) の場面を足す (ハーネスの `FakeRouter` には入れた)。
- `turn_started.row` を答えた行にすること (上の判断)。SDK の `row_id` を `turn_end.row` で書き直す (P2)。
- 方針の C2 の行の ✅ は、C2b が済んでから。状態の欄には「C2a 済み」を書いた。
