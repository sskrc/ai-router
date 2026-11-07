# `llm-wire` に、AI-Router の互換 API を呼ぶ口を足した (段 L2a、2026-11-08)

Release の crate の差分が大きい (約 940 行、うち試験が約 400 行) ので、一度コミットせずに親のレビューに出した。レビュー (読むだけの子。旧 `llm-wire` と新を並べた workspace で 23 の見本を比べ、直の Anthropic の行の挙動が、下の「答えが変わるところ」のほか前と同じことを確かめた。`llm-wire` を 8 回続けて流して揺れなし) の指摘を直してからコミットした。直したのは、断りと流さない答えの本体の読み取りを `idle` と止めで縛る・呼び手の見出しで通信の枠を決めるものを落とし `Debug` で値を伏せる・`ChatReply` を広げない・`apply_user`・`apply_thinking` が形の違う本文で panic しない・`is_drafted` を消す・拡張の綴りを router と突き合わせる試験・誤りの文の時間・説明と記録の不正確。crate の版は L2a では上げない (`llm-wire` はまだどの Release にも入っていない。次の Release の版は親が RN12・S2 の前に決める)。

方針は [chat-product-split-2026-11-07.md](../plan/open/chat-product-split-2026-11-07.md) の §2 (拡張 3 つ)・§6 (`llm-wire`)・§9 の L2。前の段は [chat-product-split-l1-2026-11-07.md](chat-product-split-l1-2026-11-07.md) (`llm-wire` の決まり)・[chat-product-split-r-2026-11-07.md](chat-product-split-r-2026-11-07.md) (R1〜R3 の見出しと待ちの知らせ)・[chat-product-split-c2a-2026-11-08.md](chat-product-split-c2a-2026-11-08.md) (チャットの `router_call` が写した流れの読み手と、`llm-wire` に無かった口)。利用者向けの取り決めは [docs/ai-router.md](../../ai-router.md) の「拡張の見出し」。

C2a のチャットは、AI-Router を互換 API (`POST /v1/messages`) で呼ぶのに、`llm-wire` の Anthropic の流れの読み手を写して (`chat/apps/backend-rs/harness/src/router_call.rs`) 自前で HTTP を組んでいた。`llm-wire` に、見出しを足す口・答えの頭を返す口・知らない出来事を渡す口・黙ってよい時間・`message_delta` の読んだ量が無かったためである。L2a で `llm-wire` (と `ai-router-client`) にその口を足した。チャットの写しを消すのは L2b (`chat/` の側) で行う。

今の呼び手 (`ai-router` の互換 API・凍結の写し `router/turns-frozen/harness`・`chat/` のハーネス) の型と関数は変えていない (消した `tool_draft::is_drafted` は、試験のほかに呼び手が無かった)。答えが変わるところは下の「答えが変わるところ」にまとめた。

## 何を足したか

| 置き場 | 足したもの |
| --- | --- |
| `llm-wire/src/anthropic_compat.rs` | `send_message(http, endpoint, body, &MessageCall, sink, stop) -> Result<MessageAnswer, MessageError>`: `POST /v1/messages` を 1 回送って読む。流すかは本文の `"stream"` で決まる。`LlmClient` の Anthropic の呼び出し (流す・流さない・速さの測り) と `chat_message` は、これを通るようにした (読み手は 1 つ)。`MessageCall { headers, idle, timeout, window, drafted }` (`Debug` は見出しの名前だけ)・`WIRE_OWN_HEADERS`・`MessageAnswer { reply, headers }`・`MessageError` (下)。`apply_user(body, user_id)`: `metadata.user_id`。`build_chat_body_with(body, &Drafted)`・`convert_tools_with(tools, &Drafted)`。`StreamItem { Event(StreamEvent), Unread(Value) }` と `StreamAccumulator::read(bytes) -> Vec<StreamItem>` (読まない出来事も来た順に)・`StreamAccumulator::drafting(Drafted)`・`StreamAccumulator::finish_with_failure() -> (ChatReply, Option<Value>)` (`error` の出来事の中身を来たまま) |
| `llm-wire/src/llm.rs` | `ReplySink::other_event(&Value)` (既定は何もしない)。`LlmClient::with_drafted(Drafted)`。`AssistantReply::from_wire(reply, context_length)` (前の非公開の `assistant_reply_from`)。`stream_anthropic_reply` は消して `send_message` に替えた |
| `llm-wire/src/openai_compat.rs` | `StreamAccumulator::drafting(Drafted)`。`apply_thinking` は本文がオブジェクトでなければ何もしない (下の「形の違う本文」) |
| `llm-wire/src/tool_draft.rs` | `Drafted` (下書きを出す道具の名前の組。呼び手が渡す。`Default` は何も出さない)・`Drafted::of`・`Drafted::harness_files` (呼び手が組を渡さない口の既定。A1 まで)。`is_drafted` は消した |
| `llm-wire/src/guards.rs` | 番人 `the_wire_names_no_extension_of_a_server` (下の「番人」) |
| `router/client/src/extensions.rs` (新) | 拡張の綴り (`PRIORITY`・`WINDOW`・`END_USER`・`PREFER_ROW`・`WAIT_EVENTS`・`ROW`・`CLASS`・`WAIT_EVENT`)・`class_name`・`Extensions { class, prefer_row, wait_events }.headers()`・`answered_row(&HeaderMap)`・`Wait::of(&Value)`。`client.rs` の `X-AI-Priority`・`X-AI-Window` の綴りと `class_name` (`jobs.rs` も) はここを読む |
| `router/src/client_tests.rs` | `the_extensions_are_asked_and_read_in_the_clients_spellings` (下の「番人」) |
| `chat/apps/backend-rs/harness/src/llm_calls.rs` | `the_readers_of_the_stream_agree` に `#[ignore]` だけ (下の「C2a の試験」) |

### 型と関数

```rust
// llm_wire::anthropic_compat
pub struct MessageCall {
    pub headers: HeaderMap,          // 呼び手の見出し。WIRE_OWN_HEADERS の名前は送らない。Debug は名前だけ ([redacted])
    pub idle: Option<Duration>,      // 何も届かない間の上限: 頭まで・流れのバイトの間・断りと流さない答えの本体 (一度に読む)
    pub timeout: Option<Duration>,   // 全体の上限 (流れも含む)
    pub window: Option<u64>,         // ReplySink::prompt_read の窓
    pub drafted: Drafted,            // 下書きを出す道具
}
pub const WIRE_OWN_HEADERS: [&str; 13];   // x-api-key・anthropic-version と通信の枠 (下)
pub struct MessageAnswer { pub reply: ChatReply, pub headers: HeaderMap }   // 止めて頭が来なければ空
pub enum MessageError {
    Unreached(reqwest::Error), Silent(Duration), Refused { status: StatusCode, body: String },
    BrokeOff(reqwest::Error), Failed(Value), Unreadable(String),
}
impl MessageError { pub fn text(&self, model: &str) -> String }   // wire の 1 行
pub async fn send_message(http, endpoint, body: &Value, call: &MessageCall, sink: &mut impl ReplySink, stop) -> Result<MessageAnswer, MessageError>;
pub fn apply_user(body: &mut Value, user_id: Option<&str>);
pub fn build_chat_body_with(body: &ChatBody<'_>, drafted: &Drafted) -> Value;
pub fn convert_tools_with(tools: &[Value], drafted: &Drafted) -> Vec<Value>;
impl StreamAccumulator { pub fn read(&mut self, bytes: &[u8]) -> Vec<StreamItem>; pub fn drafting(drafted: Drafted) -> Self; pub fn finish_with_failure(self) -> (ChatReply, Option<Value>) }

// llm_wire::llm
trait ReplySink { fn other_event(&mut self, event: &Value) -> impl Future<Output = ()> + Send { async {} } }
impl LlmClient { pub fn with_drafted(self, drafted: Drafted) -> Self }
impl AssistantReply { pub fn from_wire(reply: oai::ChatReply, context_length: Option<u64>) -> Self }

// ai_router_client::extensions
pub struct Extensions { pub class: Option<LeaseClass>, pub prefer_row: Option<String>, pub wait_events: bool }
impl Extensions { pub fn headers(&self) -> HeaderMap }
pub fn answered_row(headers: &HeaderMap) -> Option<String>;
pub struct Wait { pub ahead: u64, pub done: bool }
impl Wait { pub fn of(event: &Value) -> Option<Self> }
```

## 判断

- **拡張の綴りは `ai-router-client` に置き、`llm-wire` は 1 つも名指さない。** `llm-wire` は 3 系統の口で、チャットが外部の Anthropic の API を直につなぐときも、AI-Router を通さないアプリも使う。`X-AI-*` と `ai_router_wait` は AI-Router の取り決めで、`X-AI-Window` と同じく AI-Router の公開のクライアントが持つ。`llm-wire` は `ai-router-client` に頼れない (番人 `the_wire_builds_on_the_contract_alone`) ので、`llm-wire` に `RouterExtras` のような型を置くと、綴りが `llm-wire` と `ai-router-client` の 2 か所になる。そこで `llm-wire` は「呼び手の見出しを送る」「答えの頭を返す」「読まない出来事を呼び手に渡す」だけを持ち、綴りと値の決まりは `ai_router_client::extensions` の 1 か所にした。値の決まり: 行の id は AI-Router が見出しから読める値 (空でない・見える ASCII。AI-Router は `to_str` で読み、読めなければ `400 invalid_prefer_row`) だけを名指し、読めない値は名指さない。利用者の名 (`metadata.user_id`) は Anthropic の API の欄なので `llm-wire` (`apply_user`)。名の決まり (長さ・制御文字) は呼び手のもの (チャットは前から `end_user_name` で検めている)。`X-AI-End-User` は ASCII だけなので `Extensions` に入れていない (チャットは本文で送る。C2a の判断)。
- **AI-Router の側 (`router/src`) の綴りは、まだ自前。** `router` は `ai-router-client` に頼っているので、互換 API の読み手も `extensions` の定数を読めば 1 か所になる。その読み替えは L2c (`router/src` は別の子 (W7) が書いている最中なので、そのコミットの後)。それまでは、`router/src/client_tests.rs` の試験が、本物の router に client の綴りで頼み、client の綴りで読む (片方がずれれば落ちる)。
- **黙ってよい時間は、`llm-wire` が呼び手の値で数える。** 方針は「生きている印を呼び手に知らせる口」だったが、印の使い道は C2a の `ROUTER_IDLE` (頭まで・流れのバイトの間の上限) だけである。印をコールバックで渡すと、呼び手は呼び出しと並べて時計を回す別の future を作り、シンクと時計で状態を分け合い、時計が切ったときは「止めた答え」として返る (失敗として区別できない)。`llm-wire` はバイトが届く所を持っているので、そこで `MessageCall::idle` を数え、`MessageError::Silent` で返す形にした。数えるのは、頭まで・流れのバイトの間 (ping・待ちの知らせ・断片のどれが届いても数え直す)・断りの本体と流さない答えの本体 (この 2 つは一度に読むので、読み終えるまでを 1 つの `idle` で縛る)。
- **止め。** `send_message` は、頭を待つ間・断りと流さない答えの本体を読む間・流れの間の全部で `stop` を見る。止めたときの答え: 頭の前なら空の答え (頭も空)、流さない答えを読む間なら空の答えとその頭、断りを読む間なら本体の無い断り (`Refused { body: "" }`。状態は分かっているので失敗のまま)、流れの間ならそこまでの答え。断りの本体が `idle` の間に来ないときも、本体の無い断りにした (`Silent` でなく): 状態が断りを言っているので。
- **失敗は分けて返す。** C2a の決まりで、AI-Router への呼び出しの失敗はコードだけで言う (アドレスも AI-Router の `message` も言わない)。`llm-wire` の文は reqwest の文 (URL を含む) と相手の `message` を含むので、そのままでは L2b が写しを消せない。そこで `send_message` は `MessageError` (届かない・黙った・断られた (状態と本体)・切れた・失敗した (`error` の中身、来たまま)・読めない) を返し、呼び手が自分の言葉にする。`LlmClient` は `MessageError::text` で 1 行にする (`refusal_names_thinking` が読む断りの文は前と同じ `error_text`)。**`Unreadable(String)` の中身には reqwest の文 (URL 入り) が入りうる** (流さない答えの本体が途中で切れたとき、上限つきの読み取りが reqwest の文を返す)。中身は `llm-wire` の 1 行のためのもので、呼び手が外 (アプリ・画面) に出すときは中身を使わず「読めない」と言い換える (L2b の手順に書いた)。
- **`error` の中身は `ChatReply` に足さない。** 生の値は `StreamAccumulator` の中に持ち、`finish_with_failure` で `ChatReply` と組で返す (`finish` は前のまま `ChatReply` だけ)。`ChatReply` は OpenAI 互換と共有の公開の型で、欄を足すと外で全部の欄を書いて作る呼び手が組めなくなる。`finish` の前に取り出す形にしなかったのは、最後の行が改行で終わらないとき、その行 (`error` の出来事でありうる) を読むのが `finish` だから。
- **読まない出来事は、来た順に渡す。** `StreamEvent` に欄を足すと、`chat/` の `router_call` の網羅の `match` が組めなくなる (足すだけで壊れる)。そこで `StreamAccumulator::read` が `StreamItem` (読む出来事か、読まない出来事の JSON) を来た順に返し、`push` は前のまま読む出来事だけを返す。`send_message` は読まない出来事を `ReplySink::other_event` に、断片の間の来た位置で渡す。`ping` と `content_block_stop` は API の出来事なので渡さない。待ちの知らせが「最初の断片より前」であることは AI-Router の約束で、確かめるなら呼び手 (C2a の `Lines` は、ほかの出来事のあとの知らせを捨てていた)。**最後の行が改行で終わらず、それが読まない出来事なら、`finish` はそれを渡さずに捨てる** (`finish` は出来事を返さない)。AI-Router の待ちの知らせは流れの先頭に来るので、実害は無い。
- **呼び手の見出しで、wire と HTTP のクライアントが決める名前は送らない (`WIRE_OWN_HEADERS`)。** `x-api-key`・`anthropic-version` (wire が付ける行の鍵と版) と、通信の枠を決める `host`・`content-length`・`transfer-encoding`・`connection`・`keep-alive`・`te`・`trailer`・`upgrade`・`content-type`・`content-encoding`・`accept-encoding`。reqwest 0.12.28 の `RequestBuilder::headers` は、渡された名前を置き換える (`replace_headers`)。外さないと、呼び手の `x-api-key` が行の鍵を置き換え、`content-length: 3` が本体を 3 バイトで切り、`content-type: text/plain` が型を変える (レビューで確かめた)。`accept-encoding` は、この crate の reqwest が圧縮を解かない (`gzip` などの feature が無い) ので、圧縮を頼むと読めない本体が返るため。`authorization` は落とさない (`x-api-key` でなく Bearer で鍵を読む中継がありうる。呼び手の見出しは呼び手のもの)。
- **`MessageCall` の `Debug` は見出しの値を伏せる。** 呼び手の見出しは鍵を持ちうる (`authorization`)。名前だけを出し、値は `[redacted]` (`LlmRow`・`Endpoint` の `Debug` と同じ扱い)。
- **形の違う本文。** `apply_user`・`apply_thinking` (Anthropic と OpenAI 互換の両方) は、前は `body["…"] = …` で書いていて、本文や `metadata` がオブジェクトでないと panic した。今は、本文がオブジェクトでなければ何もしない (この API の要求ではない。相手が断る)。`metadata` がオブジェクトでなければ、`{"user_id": …}` に置き換える (この API は `metadata` にオブジェクトしか取らない)。オブジェクトの `metadata` のほかの欄は残す。

## 答えが変わるところ

足しただけの口のほか、今の呼び手 (`LlmClient` の Anthropic の行) で答えが変わるのは次だけ。

| 場面 | 前 | 今 |
| --- | --- | --- |
| `message_start` の読んだ量が 0 で、`message_delta` が読んだ量を言う流れ (AI-Router の後ろの Anthropic でない行) | 0 (`PromptRead(0)` も出した) | `message_delta` の値 (`PromptRead` は出さない) |
| `message_start` が無く、`message_delta` だけが読んだ量を言う流れ | 読んだ量は無し (`usage` 無し) | `message_delta` の値 |
| 流さない Anthropic の `LlmClient::chat` を止める | 止めを見なかった (頭の前に止めても、答えが来るまで待って全文を返した。レビューの見本: 843 ms 後に全文 `"late"`) | 頭の前・本体を読む間に止めると、すぐに空の答え (同じ見本で 201 ms)。流す呼び出しも、頭の前の止めを見るようになった |
| 断りの本体を止める・`idle` の間に来ない | (`idle` は無かった。止めは見なかった) | 本体の無い断り |
| 誤りの文 | 流れが途中で切れた: reqwest の文だけ。JSON でない流さない答え: `anthropic chat returned invalid JSON: …` | `anthropic chat failed for <model>: …` を前に付けた。`anthropic chat failed for <model>: invalid JSON: …` |
| 呼び手の見出し | (口が無かった) | `WIRE_OWN_HEADERS` の名前は送らない |

- 流さない呼び出しの止めの変化が呼び手に響くことは、まず無い: 凍結の写しのループ (`router/turns-frozen/harness/src/agent_step.rs` の 349 行あたり) は、ステップのあとで `turn_stopped()` を見て、止めたターンの答えを使わない。OpenAI 互換の流さない呼び出し (`oai::chat_completion`) は、今も止めを見ない (L2a の範囲の外)。
- 直の Anthropic の流れ (`message_start` が読んだ量を言う) の答えは前と同じ。`message_delta` が累計の `input_tokens` を言っても (サーバー側の道具で増えていても)、`message_start` の値を使う。

## 読んだ量 (`message_delta` の `input_tokens`)

規則: **`message_start` の読んだ量 (`input_tokens` とキャッシュの分) が 0 より大きければそれ、0 か無ければ `message_delta` の 0 でない最後の値。** どちらも言わなければ、前と同じく `message_start` の値 (0) か、無し。書いた量は前と同じく `message_delta` の `output_tokens`。

- Anthropic の API は `message_start` で読んだ量を言う (0 にならない) ので、答えは前と同じ (窓の計りは、次のステップが読む量に近い方)。
- AI-Router は、Anthropic でない行の後ろでは `message_start` に 0 を書き、`message_delta` に読んだ量を書く (`router/src/anthropic_wire.rs` の `Stream::start`・`finish`)。その量が採られる。
- `message_start` の 0 は、前に出していた `StreamEvent::PromptRead(0)` を出さなくした (読んだ量ではないので)。C2a の `router_call` も 0 を捨てていた。

## 下書きを出す道具 (`tool_draft`)

- `Drafted` は呼び手が渡す道具の名前の組。新しい口 (`StreamAccumulator::drafting`・`build_chat_body_with`・`convert_tools_with`・`MessageCall::drafted`・`LlmClient::with_drafted`) は、呼び手の組だけを読む。`Default` は何も出さない。
- **`is_drafted` は消した** (呼び手は試験だけだった。古い互換の口は書かない)。試験は `Drafted` の口で書き直した。
- **組を渡さない口 (`StreamAccumulator::new`・`convert_tools`・`build_chat_body`・`LlmClient::new` の既定) は、ハーネスの 3 つ (`write_file`・`edit_file_replace`・`edit_file_lines`。`Drafted::harness_files`) のまま、A1 まで残す。** 頼っているのはチャットだけでない。凍結の写し (AI-Router のターン API、RAG-System のチャット) は `LlmClient::new` の既定で `write_file` の下書きを出しており、直さない決まりなので、既定を消すとターン API の下書きのカードが出なくなる。AI-Router の互換 API (`router/src/completion.rs` の `attach_thinking` の `convert_tools` と `LlmClient`) も既定を読んでいる (思考の結び付けの印は両方が同じ組なら合うので、消すときは両方を `Drafted::default()` にする)。L2b でチャットのハーネスは自分の名前を `with_drafted`・`MessageCall::drafted` で渡し、A1 で凍結の写しと一緒に `Drafted::harness_files` を消す (消すと、頼っている所が組めなくなって全部見つかる。既定を空に替える形にしなかったのは、そのため)。

## 番人

- `llm-wire/src/guards.rs` の `the_wire_names_no_extension_of_a_server` (新): `llm-wire` の本番のコード (試験とコメントの行を除く) が `x-ai-` と `ai_router_wait` を書かないこと。試験は AI-Router の形の見本を読むので綴りを書いてよい。
- `router/src/client_tests.rs` の `the_extensions_are_asked_and_read_in_the_clients_spellings` (新): 本物の router を 1 つのポートで動かし、`Extensions { class: user_job, prefer_row: "b", .. }.headers()` で束 `pair` (行 `a`・`b`) に頼むと、`answered_row` が `b` (束は `a` から始まる)・`X-AI-Class` (`extensions::CLASS`) が `user_job`。行 `a` の枠を塞いで `wait_events` で頼むと、流れの `ai_router_wait` を `Wait::of` が `(0, false)` から `(0, true)` まで読む。client と router のどちらかの綴りがずれれば落ちる。L2c で router が client の定数を読むようになれば、綴りは 1 か所になる。
- 前からの番人は弱めずに通る: `the_wire_builds_on_the_contract_alone` (依存は `../contract` だけ)・`the_wire_makes_no_http_client_and_reads_no_environment`・core の `families_are_told_apart_in_the_wire_only`・`ollamas_paths_are_written_in_the_wire_only`・応答の上限つきの読み取り (`BOUNDED_READ_FILES` の `anthropic_compat.rs` は `read_error_body`・`read_text_capped` と `StreamAccumulator`)・`the_copies_of_the_capped_read_keep_one_test` (`http.rs` は変えていない)・RN7 (`ai_router_says_nothing_of_the_app_that_calls_it`)。`ai-router-client` の `the_client_depends_on_the_contract_alone`・トークンを付けるのは `client.rs` だけ。

## 試験

| crate | 前 | 後 | 足したもの |
| --- | --- | --- | --- |
| `llm-wire` | 89 | 99 | `anthropic_compat` 7: `a_caller_names_the_tools_it_drafts` (呼び手の組だけが下書きと `eager_input_streaming` を得る・既定は何も出さない・組を渡さない口はハーネスの組)・`what_was_read_is_the_starts_else_the_ends` (`message_start` の 25 は `message_delta` の 30 で替わらない・0 なら `message_delta` の 40+キャッシュ 2・始まりが無くても終わりの値・誰も言わなければ作らない・0 は `PromptRead` にしない)・`a_message_goes_with_the_callers_headers_and_comes_back_whole` (AI-Router の形の見本: 見出しが付く・`x-api-key` と版は行の 1 つずつ・呼び手の `content-type: text/plain` と `content-length: 3` は送らず本体は JSON で全部届く・`Debug` は値を伏せる・`metadata.user_id`・`X-AI-Row` を返す・待ちの知らせが断片の間の来た位置で `other_event` に・ping は渡さない・0 の読んだ量を先に言わない・`message_delta` の 42・同じ流れの Anthropic の形と答えが同じ)・`a_call_waits_while_the_server_says_something_and_not_longer` (100 ms ごとの知らせで 700 ms 待っても 300 ms の `idle` で切らない・断片の間 800 ms 黙れば `Silent`・頭が 800 ms 来なければ `Silent`・頭の前の止めは空の答え・`Silent` の文は 1 秒未満を ms で)・`a_body_held_back_keeps_the_call_no_longer_than_its_idle_or_its_stop` (頭のあと本体を 3 秒止める相手: 503 は `idle` 300 ms でも止め 300 ms でも 1.5 秒以内に本体の無い断り・流さない答えは `idle` で `Silent`、止めで空の答えとその頭)・`a_body_of_another_shape_is_left_alone` (`metadata` が文字列・ほかの欄のある `metadata`・オブジェクトでない本文で、`apply_user` と両系統の `apply_thinking` が panic しない)・`a_failure_comes_apart` (断りは状態と本体・`text` は前の `error_text`・流れの `error` と流さない答えの `error` は中身のまま・JSON でない答え・届かない)。`openai_compat` は既存の `a_file_being_written_is_reported_as_it_arrives` に呼び手の組を足した (件数は同じ)。`llm` 1: `a_client_drafts_the_tools_its_caller_names` (Anthropic と OpenAI 互換の両方で `with_drafted` の組だけ・名指さない client は前と同じ `write_file`)。`tool_draft` 1: `a_caller_names_the_tools_it_drafts` (`is_drafted` の試験は `Drafted::harness_files` で書き直した)。番人 1: `the_wire_names_no_extension_of_a_server` |
| `ai-router-client` | 9 | 11 | `extensions` 2: `a_call_asks_for_its_class_its_row_and_its_waits` (見出し 3 つ・何も頼まなければ空・AI-Router が読めない行 (空・空白・ASCII でない・改行) は名指さず残りは送る)・`an_answer_says_its_row_and_a_stream_its_waits` |
| `ai-router` | 384 | 385 | `client_tests` 1: `the_extensions_are_asked_and_read_in_the_clients_spellings` |

直の Anthropic の流れの答えが前と同じことは、既存の `a_stream_is_folded_however_it_is_cut`・`thinking_blocks_go_back_with_their_signatures`・`an_anthropic_stream_reaches_the_sink_and_a_refusal_is_one_line`・`an_anthropic_row_speaks_messages`・`every_family_gives_a_speed_when_measured` がそのまま通ることと、上の `what_was_read_is_the_starts_else_the_ends` で見た (レビューは、旧と新の `llm-wire` に 23 の見本を読ませて比べた)。OpenAI の形は、既存の試験がそのまま通ることと、`a_client_drafts_the_tools_its_caller_names` で見た。

## C2a の試験 `the_readers_of_the_stream_agree` (`#[ignore]`、L2b で反転する)

`chat/apps/backend-rs/harness/src/llm_calls.rs` の `the_readers_of_the_stream_agree` は、同じ流れを `router_call` (写し) と `llm-wire` (`LlmClient`) に読ませ、AI-Router の形 (`message_start` が 0・`message_delta` が 77) では「読んだ量だけ違う」(`llm-wire` は 0) ことを確かめていた。L2a で `llm-wire` が `message_delta` の量を読むので、この試験の後半は L2a から落ちる (「L2 が来た」合図として C2a が置いたもの)。確かめた落ち方: `assert_eq!(by_router.replace("prompt_tokens: 77", "prompt_tokens: 0"), by_wire, "the same reply but what was read")` で、`by_wire` が `prompt_tokens: 77` になった (置き換える前の 2 つは同じ答え)。`llm-wire` は 0 の `PromptRead` も出さないので、`context` の 0 の出来事も無くなる。

L2a だけを入れると、CI (`ci.yml` がチャットの `cargo test --lib` を流す) が main で落ちたままになる。そこで親の判断で、L2a のコミットでこの試験に `#[ignore = "L2b: router_call の写しを消すときに反転する (chat-product-split-l2a-2026-11-08.md)"]` を付けた (`chat/` の変更はこの 1 行だけ)。**L2b は `#[ignore]` を外し、「AI-Router の形でも同じ答え・同じ出来事」(`assert_eq!(by_router, by_wire)`・`assert_eq!(router_events, wire_events)`) に反転するか、`router_call` の写しと一緒に試験を消す。**

## L2b に渡すこと

チャットのハーネスの `router_call::call` は、次に替わる (約 40 行の読み手の写しと `Lines`・`reply_from`・`read_in` が消える):

1. 本文: `ant::build_chat_body_with(&ChatBody { model, row: made_by, … }, &drafted)`・`max_tokens` を外す・`ant::apply_thinking`・`ant::apply_user(&mut body, end_user)`。
2. 見出し: `ai_router_client::extensions::Extensions { class: Some(class), prefer_row, wait_events: stream }.headers()` を `MessageCall::headers` に。`idle: Some(link.idle)` (流すとき。頭まで・断りの本体・流れのバイトの間を縛る)・`timeout: Some(WHOLE_STEP)` (流さないとき。流さない答えの本体は一度に読むので、`idle` を渡すと本体を読む間も縛る)・`window`・`drafted`。
3. 呼び出し: `ant::send_message(…, stop)`。止めは頭の前・本体を読む間・流れの間のどれでも効く。シンクの `other_event` で `extensions::Wait::of(event)` を読み、`waiting(ahead, done)` に (最初の断片より前のものだけを読むなら、シンクで数える)。
4. 失敗: `MessageError` から、コードだけの文を作る。`Refused { status, body }` は状態と本体の `error.code`/`type` (本体が空なら状態だけ)、`Failed(error)` は `error.code`/`type`、`Unreached` は reqwest の種類 (`is_timeout`・`is_connect`)、`Silent` は「黙った」、`BrokeOff`・`Unreadable` は「読めない」。**`Unreadable` の中身・reqwest の文・相手の `message` は外に出さない** (URL や頼んだ中身を含みうる)。`ai_router_core::http::read_error_body`・`read_json_capped` は要らなくなる。`Refused` は答えの見出しを持たない (下の「残したこと」の `Retry-After`)。
5. 答え: `extensions::answered_row(&answer.headers)`・`ant::bind_blocks(&mut answer.reply, &body, row.unwrap_or(made_by))`・`AssistantReply::from_wire(answer.reply, window)` (読んだ量は `llm-wire` が読む)。
6. 下書き: ハーネスの道具の名前 (`write_file`・`edit_file_replace`・`edit_file_lines`) をハーネスに持ち、外部 API の行の `LlmClient` (`client_for`) に `with_drafted`、AI-Router の呼び出しに `MessageCall::drafted`。
7. ハーネスの依存に `ai-router-client` を足す (チャットが AI-Router から読んでよい 3 つの 1 つ。番人 `the_chat_reads_only_the_crates_it_is_allowed_of_ai_router` の許す範囲)。
8. `the_readers_of_the_stream_agree` の `#[ignore]` を外して反転するか、消す (上)。

## 確かめたこと

- `cd apps/backend-rs && cargo test --workspace --locked --no-fail-fast`: 全部通過。core 307・`llm-wire` 99 (前 89)・router 393 (前 384。L2a の 1 件と、同じ作業ツリーで別の子 (W7) が書いている最中の試験 8 件を含む。L2a のコミットの分だけなら 385)・contract 13・client 11 (前 9)・`ai_router_image` 7+7・凍結の写し 186+3。`cargo test -p llm-wire` をさらに 3 回続けて流し、時間の試験も揺れなし。
- `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0。
- `scripts/check-pack-crates.sh`: 通過 (tarball の workspace で `llm-wire` の 99 件が通る。`extensions.rs` は `router/client/src` ごと入る。スクリプトは変えていない)。
- `cd chat/apps/backend-rs && cargo check --workspace --locked --all-features --all-targets`: 通る (`llm-wire` の今の口は変えていない)。`cargo test --locked --all-features -p ai-harness`: 207 通過・ignore 2 (`the_readers_of_the_stream_agree` と、前からのサンドボックスの 1 件)。
- `python3 -P scripts/check-doc-links.py`・`check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests`: 通過。
- 生成した型 (ts-rs) は変えていない (新しい型に `TS` は無い)。
- 確かめの途中で、router の試験が `ai_router_client::extensions` を見つけられずに組めなかった。`apps/backend-rs/target` の client の成果物 (`libai_router_client-9e1510….rlib`) が、`extensions` の無いソースから作られたまま「新しい」と読まれていた。cargo は path の crate の成果物の名前を workspace の根からの相対の道で決め、依存の記録も crate の根からの相対の道で持つので、同じ形の別の写し (HEAD の木など) を同じ `CARGO_TARGET_DIR` で組むと、その成果物がこの木のものとして使われる。client と `llm-wire` の `lib.rs` の時刻を新しくして組み直させた。写しの木で確かめるときは、別の `CARGO_TARGET_DIR` を使う。

## 残したこと

- **L2b** (上の「L2b に渡すこと」)。
- **L2c: router の綴りを `ai_router_client::extensions` の定数に読み替える。** 互換 API の `completion.rs` (`x-ai-prefer-row`・`x-ai-wait-events`・`x-ai-end-user`・`x-ai-row`・`x-ai-class`・`x-ai-priority`)・`chat_request.rs` の `WAIT_EVENT`・`calls.rs`・`embeddings.rs`・`search.rs` の `x-ai-priority`、`class_name` の写し 2 つ (`completion.rs`・`policy.rs`)。`router/src` を書いている別の子 (W7) のコミットの後。
- **`Drafted::harness_files` を消すのは A1** (上の「下書きを出す道具」)。
- **`Refused` は答えの見出しを持たない。** 429・503 の `Retry-After` が失われる。L2b が待ち時間を読みたければ、`Refused` に見出しを足す (`MessageAnswer` と同じく `HeaderMap`)。C2a の `router_call` も読んでいなかった。
- **`MessageAnswer::headers` は答えの頭を全部返す。** 呼び手は信頼できるコードで、`X-AI-Row` だけを読む。そのままにした。
- **OpenAI 互換の流さない呼び出しは止めを見ない** (前から。上の「答えが変わるところ」)。
- **AI-Router を通ると下書きが出ない (前から)。** AI-Router の互換 API は、行の道具の呼び出しを答えの終わりにまとめて書く (`anthropic_wire.rs` の `Stream::calls`、`completion.rs` の `Forward` は `tool_draft` を持たない)。チャットが AI-Router の行で `write_file` を呼ぶと、書きかけのカードは出ない。`eager_input_streaming` も AI-Router が本文から読まない (行に送るのは `llm-wire` の既定の組)。L2a の範囲の外。
- **利用者向けの文書。** `docs/ai-router.md` の「Release の crate」の `llm-wire` の行と「拡張の見出し」に、`ai_router_client::extensions` と `anthropic_compat::send_message` を書き足すとよい。同じ時刻に別の子が `docs/ai-router.md` を書いているので、L2a では触っていない。
- **crate の版は上げていない** (`llm-wire` はまだどの Release にも入っていない。次の Release の版は親が RN12・S2 の前に決める。レビューは 0.3.0 を勧めた)。`ChatReply`・`StreamEvent`・`ChatBody` の形は変えていない。

## 気づいたこと (範囲の外)

- `llm-wire` の `every_family_gives_a_speed_when_measured` は、ホストの負荷が高いと揺れる (100 ms の間で速さを測るので。HEAD でも落ちる)。L2a では変えていない。
