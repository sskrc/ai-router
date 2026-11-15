# Anthropic の行に途中の `system` を位置のまま送る (段 W8、2026-11-08)

方針は [ai-router-web-search-2026-11-07.md](../plan/done/ai-router-web-search-2026-11-07.md) の W8。途中の `system` を受けるようにした段は [ai-router-web-search-w7-2026-11-08.md](ai-router-web-search-w7-2026-11-08.md) (特に「署名との関係」)、サーバー側の `web_search` は [ai-router-web-search-w2-2026-11-07.md](ai-router-web-search-w2-2026-11-07.md)、思考の署名は [anthropic-thinking-signature-tool-search-2026-10-28.md](anthropic-thinking-signature-tool-search-2026-10-28.md)。利用者向けは [docs/ai-router.md](../../ai-router.md) の「途中の `system`」。

**結論**: 途中の `role: "system"` を受ける Anthropic の行 (本家の API で、Anthropic の文書が挙げるモデル) には、`system` のメッセージを位置のまま送る。turn-scoped のものは `clear_at` を付けたまま、言わなくなった後も同じ位置に送る (beta の見出しつき)。前のメッセージを書き換えないので、最上位の `system` は要求ごとに変わらず、思考は外さない。ほかの行は W7 のまま (最上位の `system` に足し、合わなくなる思考は外す)。

**印の既定**: 行の設定ではなく、行の URL とモデルで決まる。**本家の API (`https://api.anthropic.com`、末尾の `/v1` は有無どちらも) で、文書の `supportedModels` の 10 のモデルのときだけオン。ほかは全部オフ** (互換のサーバー・前に置いたゲートウェイ・Bedrock などの別の口・Sonnet 5・文書に無いモデル)。オフの行は W7 の形で、どの Anthropic の形のサーバーも受ける。

## 公式の取り決め (2026-11-08 に読んだ)

出典 (どれも 2026-11-08 に WebFetch で読んだ):

- [Mid-conversation system messages and tool changes](https://platform.claude.com/docs/en/build-with-claude/mid-conversation-system-messages): 本文・前書き (`featureMetadata`)・Limitations・Availability の節
- [Get a Model (Models API)](https://platform.claude.com/docs/en/api/models/retrieve): `capabilities` の欄の一覧
- [Models overview](https://platform.claude.com/docs/en/models/overview) と [Model IDs and versioning](https://platform.claude.com/docs/en/about-claude/models/model-ids-and-versions): モデルの id の形
- [Versions](https://platform.claude.com/docs/en/api/versioning): `anthropic-version` ごとの違い
- 先頭の埋め (prefill) の扱い: [Claude API errors](https://platform.claude.com/docs/en/api/errors)・[What's new in Claude 4.6](https://platform.claude.com/docs/en/about-claude/models/whats-new-claude-4-6)・[Claude Opus 5.5 migration guide](https://platform.claude.com/docs/en/models/opus-5-5/migration-guide) (WebSearch の要約で読んだ。本文は開いていない)

### 確かめたこと

- **受けるモデル**: 前書きの `supportedModels` は `claude-fable-5-1`・`claude-mythos-5-1`・`claude-fable-5`・`claude-mythos-5`・`claude-mythos-preview`・`claude-opus-5-5`・`claude-opus-5`・`claude-sonnet-5-5`・`claude-haiku-5-5`・`claude-opus-4-8`。本文に「This feature is not available on Claude Sonnet 5. Use the top-level `system` field there instead.」。4.6 の世代からの id は日付の無い `claude-{name}-{major}[-{minor}]` で、それ自体が固定の版 (別名ではない)。
- **受ける口**: `supportedPlatforms` は Claude API・Claude Platform on AWS・Claude Models on Google Cloud (Anthropic managed / Google managed)・Amazon Bedrock。Microsoft Foundry は挙がっていない。beta の見出しは要らない (「No beta header is required」)。`anthropic-version` で決まるものではない (版の表に途中の `system` は無い。AI-Router が送る `2023-06-01` のままでよい)。
- **見分ける手段が API に無い**: Models API の `capabilities` は `batch`・`citations`・`code_execution`・`context_management`・`effort`・`image_input`・`pdf_input`・`server_tools`・`structured_outputs`・`thinking` だけで、途中の `system` の欄は無い。行に聞いて決めることはできない。
- **置ける場所**: 何かを言うメッセージは、`user` の直後 (ツールの結果だけの `user` も) か、サーバー側のツールの結果で終わる `assistant` の直後で、`assistant` の前か末尾。先頭は不可。ほかの場所は 400。続く `system` のメッセージはまとめて 1 つとして判じる。
- **turn-scoped**: `clear_at: "next_user_message"` は beta `mid-conversation-system-clear-at-2026-08-21` が要る (無いと欄が知らないものとして断られる)。後ろに `user` のメッセージ (ツールの結果だけのものも) が来ると、配列に残ったまま何も言わなくなる。「Resend cleared messages verbatim」: 落とす・作り直す・`clear_at` を変えるのは前のメッセージの書き換えで、Claude 5.1 以降ではそれより後の思考が前の部分の検査 (prefix check) に落ちる。直後が `user` のものは 400。中身は文字だけで、`output_config`・`cache_control` は 400。
- **思考とキャッシュ**: 送った `system` のメッセージを書き換える・消すと、そこから先のキャッシュと、Claude 5.1 以降ではそれより後の `assistant` の思考がすべて無効になる。`system` のメッセージを足すだけなら、前の並びは変わらない。
- **先頭の埋め**: Claude 4.6 以降のモデルと Mythos Preview は、`assistant` で終わる会話 (先頭の埋め) を 400 で断る。上の 10 のモデルはどれもこれに入る。

### 確かめられなかったこと

- 本家の API に実際に送ること (鍵が無い)。確かめは模擬のサーバーだけ (下の「限界」)。
- 受けないモデル (Sonnet 5) に途中の `system` を送ったときのエラーの形。オフにするので送らない。
- 前に置いたゲートウェイが途中の `system` と `clear_at` を通すか。分からないのでオフにした。

## 決めたこと

### 印 (行が受けるか)

- `llm_wire::anthropic_compat::takes_system_messages(url, model)` の 1 か所で決める: スキームが `https`・ホストが `api.anthropic.com`・ポートが既定・利用者名と問い合わせが無い・パスが空か `/v1`、かつモデルが `SYSTEM_MESSAGE_MODELS` (上の 10) のどれかに完全に一致。`LlmRow::takes_system_messages` が系統 (Anthropic) を足す。
- 行の設定 (エンドポイントの表の欄) にはしなかった。欄にすると、運用者が「受ける」と書いた互換のサーバーで 400 (→ 502) になる道ができ、表・管理画面・生成した型まで変わる。前に置いたゲートウェイや新しいモデルを「受ける」にしたいときは、この表に足すか、欄を足す段を別に立てる (親に聞きたいこと)。
- 印は `/v1/models`・`/v1/capabilities` に出さない。呼び手から見た取り決め (受ける場所・断るもの・効き方) はどちらの行でも同じで、違うのは行に届く形 (署名とキャッシュ) だけなので。
- ルーターは `Serving::system_in_place` (既定 `LlmRow::takes_system_messages`) で読む。試験はここを替えて、模擬のサーバーを本家の API の代わりにする。系統の確かめ (`row.provider == Anthropic`) は `serve` に置き、試験の替え方によらず OpenAI・Ollama の行は W7 の形のまま。

### 送る形 (`llm-wire`)

`convert_messages_as(messages, mark, SystemMessages::InPlace)`。`SystemMessages::Joined` は今までの `convert_messages` と同じ (`convert_messages` と `build_chat_body_with` はそれを呼ぶ)。`ChatBody` は変えていない (チャットのハーネスが構造体を直に作っている)。

- 会話の最初のメッセージより前のもの (要求の `system` と先頭の `system` のメッセージ) は、最上位の `system` に足す。先頭は API が断る位置で、いつも先頭なので、後の要求でも同じに足される。
- それより後のものは、`{"role": "system", "content": 文}` (turn-scoped なら `"clear_at": "next_user_message"` を付ける) として、API が受ける位置に置く:
  - 直前が `user` の項目で、次に `assistant` が来るとき、その `assistant` の前に置く。末尾ならそこに置く。
  - `assistant` の直後のもの・`user` の直前のものは、後ろの `user` のメッセージの後ろ (次の `assistant` の前か末尾) まで待たせる。その `user` のメッセージで言わなくなる turn-scoped のものは落とす (API は直後が `user` のものを断る。W7 でも言わないもの)。`assistant` が 2 つ続く間のものも、次の `user` の後まで待つ。
  - 待たせる動かし方は、後ろのメッセージによって前の並びを変えない。だから、ある `assistant` の前の並びは、その返事を作った要求で送った並びと同じになる (試験 `what_came_before_a_thought_is_sent_again_as_it_was` が、会話のどの返事についてもこれを見る。`Joined` では成り立たないことも見る)。
  - 末尾が `assistant` (先頭の埋め) のときは、その後ろに置く。上の 10 のモデルは先頭の埋めをどのみち 400 で断るので、置き方を工夫しても通らない。
- 送る本文に `clear_at` があれば、`beta_of` が `CLEAR_AT_BETA` を返し、`LlmClient` が `anthropic-beta` の見出しに付ける。無ければ付けない。
- `LlmClient::with_system_messages(SystemMessages)` で呼び手が選ぶ。既定は `Joined` で、`LlmClient` は行を見て勝手に切り替えない。チャットのサーバー (同じ `llm-wire` で外の API を呼ぶ) の振る舞いは変わらない。

### ルーターの側

- `anthropic_wire::parse` は、何かを言う `system` のメッセージを全部 `messages` に入れ (turn-scoped なら `clear_at` つき)、思考も全部 `thinking_blocks` に入れる。W7 の形の行だけが読むもの (言わなくなった turn-scoped のメッセージの位置と、W7 の `keeps_thoughts` で外す思考の位置) は `ChatRequest::in_place_only` に分けて持つ。
- 行を選んだ後に `ChatRequest::settle_system(in_place)` を 1 回呼ぶ (`attach_thinking` の前)。`in_place` なら全部をそのまま、ほかは言わないメッセージを除き (後ろの思考の位置を詰める)、`clear_at` を外し、外す思考を除く。W7 の形の行に届くものは、W7 と同じ。
- `web_search::open` (封じた結果の読み戻し) は、行を選ぶ前に `messages` の位置で行うので、後で位置を詰めても合う。残った検索の結果 (`run_pending`) とループの歩 (`go_on`) は末尾に足すだけなので、どちらの形でも同じ。
- 何も言わないメッセージ (`output_config.effort` だけのもの) は、今までどおりどちらの行にも送らない (いつも送らないので、前の並びは変わらない)。深さは要求の `output_config.effort` として送る (W7 のまま)。

### 署名とキャッシュ

- 位置のまま送る行では、前のメッセージを書き換えないので `Notes::keeps_thoughts` の外しをしない。外すのは、行が替わったとき (R2) とツールの一覧が変わったとき (`bind_blocks` の印) だけで、W7 の前と同じ。
- 最上位の `system` は、要求の `system` と先頭の `system` のメッセージだけなので、会話が進んでも変わらない。
- キャッシュ: AI-Router は呼び手の `cache_control` を行に送らない (W8 の前から。`user` のブロック・`tools`・`system` のどれも文だけを読む)。だから今は、Anthropic の行で prompt cache は使われていない。W8 で前の並びが要求をまたいで同じになったので、キャッシュを使う段 (自動の `cache_control` を付けるなど) を足せば効く形になった。

### Anthropic と違うところ (足したもの)

- 位置のまま送る行では、AI-Router のサーバー側の `web_search` の結果が、行には呼び手のツールの結果 (`user` の `tool_result`) として届く。そのため、検索の後の歩と `pause_turn` の続きでは、それより前の turn-scoped のメッセージを行は言わない。Anthropic の API では、サーバー側のツールのループと止まった返事の続きでは言い続ける。W7 の形の行では言い続ける (最上位の `system` に足すので)。
  - 直すには、検索の結果の後に、効いている turn-scoped のメッセージを写して足し (Anthropic が呼び手のツールのループに勧める形)、送り返された `assistant` を読み戻すときにも同じ位置に写しを入れる要がある。読み戻しで 1 か所でもずれると思考が検査に落ちるので、この段では入れず、文書の「Anthropic と違うところ」に書いた (親に聞きたいこと)。

## 何を変えたか

| 何 | どこ |
| --- | --- |
| 受けるモデルの表 `SYSTEM_MESSAGE_MODELS`・`API_HOST`・`CLEAR_AT_BETA`・`CLEARED_AT_NEXT_USER`・`takes_system_messages`・`SystemMessages`・`build_chat_body_as`・`convert_messages_as` (位置のまま置く・待たせる・落とす)・`beta_of`。`convert_messages`・`build_chat_body_with` は `Joined` で呼ぶ | `llm-wire/src/anthropic_compat.rs` |
| `LlmRow::takes_system_messages`・`LlmClient::with_system_messages`・Anthropic の呼び出しで `anthropic-beta` を付ける | `llm-wire/src/llm.rs` |
| `InPlaceOnly`・`ChatRequest::in_place_only`・`settle_system` | `router/src/chat_request.rs` |
| `Notes::system` が何かを言うものを全部返す (`Spoken`: 文・turn-scoped か・言わなくなったか)。`parse` が `clear_at` を付けて入れ、言わなくなったものの位置を持つ。`Said::push_to` が思考を全部入れ、W7 で外すものの位置を持つ。説明 | `router/src/anthropic_wire.rs` |
| `Serving::system_in_place`。`serve` が行を選んだ後に `settle_system` と `with_system_messages` | `router/src/completion.rs` |
| 試験 | `llm-wire` の `anthropic_compat::tests` (3)・`llm::tests` (1)、`router` の `anthropic_wire::tests` (1)・`completion::tests` (1。模擬のサーバーが `anthropic-beta` を覚えるようにした)・`web_search::tests` (1) |
| 利用者向け | `docs/ai-router.md` (段の一覧・「途中の `system`」・「Anthropic と違うところ」・「エージェントの CLI を向ける」) |

## どう確かめたか

- 試験 (足したもの):
  - `llm-wire` の `the_claude_api_of_a_model_that_has_them_takes_system_messages_in_place`: 10 のモデルと本家の URL の形 (末尾の `/`・`/v1`・大文字のホスト) はオン。Sonnet 5・4.6/4.7・似た名前・大文字のモデル、`http`・別のポート・別のパス・問い合わせ・利用者名・似たホスト・ゲートウェイ・手元の URL はオフ。
  - `system_messages_go_in_their_place_where_the_api_takes_them`: 先頭のものは最上位へ・`user` の後に位置のまま・`assistant` の後と `user` の前のものは後ろの `user` の後へ・その間の turn-scoped のものは落ちる・`clear_at` が残る・言わなくなったものも送る・`developer`・何も言わないもの・`assistant` が 2 つ続く間・`beta_of`。`Joined` は前と同じ (`convert_messages` と同じ値)。
  - `what_came_before_a_thought_is_sent_again_as_it_was`: 上の会話のどの返事についても、その返事を作った要求の並び (最上位の `system` も) が、後の要求の並びの始まりと完全に同じで、その次が思考つきの `assistant`。`Joined` では成り立たないことも見る。
  - `llm::tests::an_anthropic_row_is_sent_the_system_messages_as_its_caller_says`: 模擬の Anthropic のサーバーが受けた本文と見出し。既定は最上位に足し beta 無し、`InPlace` は位置のままで `anthropic-beta: mid-conversation-system-clear-at-2026-08-21`。`LlmRow::takes_system_messages` は系統も見る。
  - `router` の `anthropic_wire::tests::a_row_that_takes_system_messages_in_place_is_sent_them_all_and_every_thought`: 位置のまま送る行には言わなくなった turn-scoped のものも `clear_at` つきで入り、思考は全部。W7 の形の行には W7 と同じもの (思考の位置を詰めたうえで)。言い続ける turn-scoped のものは、W7 の形では `clear_at` を外す。
  - `completion::tests::a_row_that_takes_system_messages_is_sent_them_in_their_place` (ストリームあり・なし): 模擬の Anthropic のサーバー (`claude-opus-5-5` の行。`Serving::system_in_place` で本家の代わりにした) が受けた `messages` に `role: "system"` が位置のまま並び、beta の見出しがある。3 回続く会話 (ツールの結果ごとに turn-scoped の念押しを足す形) で、最上位の `system` は 3 回とも `top`、前の要求の `messages` が次の要求の始まりと完全に同じ、署名つきの思考が前のメッセージとして来たときと同じ形で戻り、2 つの思考がどちらも外れない。同じ会話を `claude-sonnet-5` の行に送ると W7 の形 (`system` が変わる・思考が外れる・`clear_at` も beta も無い)。モデルの名前が `claude-opus-5-5` の OpenAI の形の行には、言うものだけが位置のまま (`clear_at` 無し・署名無し)。OpenAI の形の要求 (`/v1/chat/completions`) の `system`・`developer` も、位置のまま送る行には位置のまま届く。
  - `web_search::tests::an_anthropic_row_that_takes_system_messages_keeps_its_thoughts_through_the_searches`: 位置のまま送る行で、検索のループの各歩の要求が次の歩の要求の始まりで、最上位の `system` は無いまま。後ろに `system` を足して送り返しても、ループの 2 つの思考 (`SIG1`・`SIG2`) が来たとおりに届く (W7 の `an_anthropic_rows_thoughts_and_the_system_messages` は同じ会話で思考が外れる)。
- 既存の W7 の試験 (`system_messages_are_said_at_their_place`・`a_thought_goes_back_only_under_the_system_messages_it_was_made_with`・`a_system_message_amid_the_conversation_reaches_each_family`・`a_system_message_said_after_a_thought_leaves_it_out`・`system_messages_keep_their_place_through_the_searches`・`an_anthropic_rows_thoughts_and_the_system_messages` ほか) は、変えずに通る。`anthropic_wire::tests` の `parsed` は W7 の形の行に送るもの (`settle_system(false)`) を返すようにした。
- 試験が効くか (変異 8 つ。scratchpad の `w8/mutate.py` で 1 つずつ当てて流し、戻して `touch`。どれも足した試験か W7 の試験が落ちた):
  1. `settle_system` が `in_place` を見ない (いつも W7 の形) → `anthropic_wire` の新しい試験・`completion` の新しい試験・`web_search` の新しい試験
  2. turn-scoped のものを `user` のメッセージで落とさない → `system_messages_go_in_their_place_where_the_api_takes_them`
  3. 先頭のものを最上位に足さない → 同上と `an_anthropic_row_is_sent_the_system_messages_as_its_caller_says`
  4. W7 の形でも思考を外さない → `a_thought_goes_back_only_under_the_system_messages_it_was_made_with`・`a_system_message_said_after_a_thought_leaves_it_out`・`an_anthropic_rows_thoughts_and_the_system_messages` ほか 2 つ
  5. `serve` の系統の確かめを外す → `a_row_that_takes_system_messages_is_sent_them_in_their_place` (OpenAI の形の行に `clear_at` が漏れる)
  6. beta の見出しを付けない → 同上
  7. ホストを見ない → `the_claude_api_of_a_model_that_has_them_takes_system_messages_in_place`
  8. 直前が `assistant` でも `assistant` の前に置く → はじめは生き残った (`assistant` が 2 つ続く形を試験が持っていなかった)。その形を `system_messages_go_in_their_place_where_the_api_takes_them` に足し、落ちることを見た。
- 全体 (作業ツリーで。`chat/` には別の子の書きかけがあり、触っていない):
  - `cargo test --workspace --locked --no-fail-fast`: 全部通過。router 418 (この段で +3)・`llm-wire` 103 (+4)・core 316・contract 13・client 12・image 7 + 7・凍結の写し 186 (+1 ignored) + 3。RN7 の番人 (`router/src/guards.rs`)・`llm-wire` の番人 (`guards.rs`) も中で通った。
  - `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0。
  - `scripts/check-pack-crates.sh`: 通過 (`llm-wire` の 103 件がほかの workspace の下でも通る)。
  - `chat/apps/backend-rs` の `cargo check --workspace --locked --all-features --all-targets`: 通過 (`ChatBody`・`build_chat_body` は変えていない)。
  - `python3 -P scripts/check-doc-links.py`・`check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests` (24 件): 通過。
- dev (`ai-router-dev`) では流していない。dev には Anthropic の行が無く、本家の API の行でだけ振る舞いが変わるため (ほかの行は W7 と同じものを送ることを試験で見た)。

## 限界・残したこと

- **実機の Anthropic には送っていない** (鍵が無い)。確かめは、模擬の Anthropic のサーバー (本家の API の代わりに `Serving::system_in_place` で「受ける」にしたもの) が受けた本文と見出しだけ。本家の API が、この並び (特に `clear_at` を付けた言わなくなったメッセージ・待たせた位置) を受けるか、署名の検査を通すかは、文書から組み立てたもので、実物で見ていない。鍵が手に入ったら、`claude-haiku-5-5` などで 3 回続く会話 (turn-scoped の念押しをツールの結果ごとに足す形) を流し、2 回目と 3 回目が 200 で思考の署名が通ることを見る。
- turn-scoped のメッセージの beta (`mid-conversation-system-clear-at-2026-08-21`) が変わったり外れたりすると、その行で turn-scoped のメッセージを含む要求は上流の 400 (→ `502 upstream_error`) になる。
- 上の「Anthropic と違うところ」(検索の後の歩で turn-scoped のものを言わない)。
- 印は行の URL とモデルで決まるので、前に置いたゲートウェイや、表に無い新しいモデルはオフ。新しいモデルが出たら `SYSTEM_MESSAGE_MODELS` に足す。
- キャッシュは使っていない (上の「署名とキャッシュ」)。
