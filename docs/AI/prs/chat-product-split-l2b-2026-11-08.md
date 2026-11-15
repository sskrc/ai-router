# チャットの `router_call` の写しを消し、下書きを出す道具をアプリが言うようにした (段 L2b、2026-11-08)

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §9 の L2。前の段は [chat-product-split-l2a-2026-11-08.md](chat-product-split-l2a-2026-11-08.md) (`llm-wire` の `send_message` と `ai-router-client` の `extensions`。「L2b に渡すこと」)・[chat-product-split-l2c-2026-11-08.md](chat-product-split-l2c-2026-11-08.md) (router の綴り)。写しを置いた段は [chat-product-split-c2a-2026-11-08.md](chat-product-split-c2a-2026-11-08.md)、その場面の試験は [chat-product-split-c7-2026-11-08.md](chat-product-split-c7-2026-11-08.md)。L2a・L2b・L2c が揃ったので、方針の L2 の行に ✅ を付けた。

C2a のチャットは、AI-Router の互換 API (`POST /v1/messages`) を呼ぶのに、`llm-wire` の Anthropic の流れの読み手を `chat/apps/backend-rs/harness/src/router_call.rs` に写していた (`Lines`・読む輪・`reply_from`・`read_in`)。L2a で `llm-wire` に口ができたので、写しを消して `send_message` を呼ぶ。読み手は `llm-wire` の 1 つになった。

## 何を変えたか

| 置き場 | 変えたこと |
| --- | --- |
| `harness/src/router_call.rs` | 消した: 流れの読み手の写し (`Lines` と読む輪・尾の送り直し)・`read_in`・`reply_from`・`class_word`・見出しの綴り (`x-ai-priority`・`x-ai-wait-events`・`x-ai-prefer-row`・`x-ai-row`)・`read_error_body`・`read_json_capped` の呼び出し。替えた: 本文は `build_chat_body_with` (ターンの `Drafted`)・`apply_user`、見出しは `Extensions { class, prefer_row, wait_events }.headers()`、呼び出しは `send_message` (`MessageCall { headers, idle, timeout, window, drafted }`)、答えた行は `answered_row`、答えは `AssistantReply::from_wire`。足した: `Waits` (シンクの包み。読まない出来事を `Wait::of` で読み、最初の断片より前の待ちだけを `RouterSink::waiting` に)・`said` (`MessageError` をコードだけの文に)。製品のコードは 339 行から 233 行 |
| `harness/src/llm_calls.rs` | `chat_once` に `drafted: &Drafted` を足し、AI-Router の歩 (`RouterAsk::drafted`) と外部 API の歩 (`LlmClient::with_drafted`) に渡す。`the_readers_of_the_stream_agree` を反転 (下の「試験の反転」)。試験の `step_with` (道具と組を渡す歩) |
| `harness/src/agent_step.rs` | 歩に `self.hosts.drafted()` を渡す |
| `harness/src/host_tools.rs` | `HostToolSet::drafted`: ターンのアプリの道具のうち `drafts` を言うものの組 |
| `harness/src/lib.rs`・`Cargo.toml` | `Drafted` を読む。`ai-router-client` の注釈に `extensions` |
| `harness/src/testing.rs` | 試験のファイルのアプリ (`FakeFiles`) の書く道具 (`EditText`) が `drafts` を言う |
| `host-contract/src/contract.rs` | `HostToolSpec::drafts` (任意。偽なら JSON に出さない。TypeScript は `drafts?: boolean`) |
| `chat-types/src/hostTools.generated.ts` | 書き直した (`AI_ROUTER_WRITE_GENERATED=1`) |
| `chat-sdk-ts/src/hostTools.ts` | `HostToolDefinition::drafts`。言ったときだけ `drafts: true` を送る |
| `server/src/turns/tests.rs` | `a_tool_of_the_caller_that_writes_a_file_is_drafted_as_it_is_written` |
| `chat/README.md`・`chat-sdk-ts/README.md` | `drafts` の段落 |
| 方針 | L2 の行を済みに (✅)。S3 の行に「RAG-System の書く道具は `drafts: true` を言う」 |

`apps/` は変えていない。

## 判断

### 下書きを出す道具の名前は、チャットでなくアプリが言う

方針と L2a の「L2b に渡すこと」の 6 は、「ハーネスの道具の名前 (`write_file`・`edit_file_replace`・`edit_file_lines`) をハーネスに持つ」だった。これはハーネスの番人 `the_harness_says_nothing_of_the_app` とぶつかる。この番人は、ハーネスの製品のコードがアプリの道具の名前 (`write_file|edit_file|…`) を書かないことを見る。チャットではファイルの道具はアプリ (RAG-System の `FsHost`) のもので、ハーネスの組み込みの道具に、ファイルの本文を書くものは無い。名前をチャットのサーバーに置いても、同じことを別の所でするだけになる。

「この道具の引数はファイルの本文で、長く書かれる」は、道具を持つアプリが知っている。そこで `HostToolSpec` に `drafts` を足した。番人は弱めていない。

- ハーネスは、ターンのアプリの道具のうち `drafts` を言うものの組 (`HostToolSet::drafted`) を、歩ごとに `chat_once` に渡す。AI-Router の歩は `RouterAsk::drafted` から `build_chat_body_with` (`eager_input_streaming`) と `MessageCall::drafted` (流れの下書き) へ、外部 API の歩は `LlmClient::with_drafted` へ渡す。チャットは `llm-wire` の既定 (`Drafted::harness_files`) に頼らない。言わない道具は、名前が `write_file` でも下書きを出さない (試験で見た)。
- 組は歩ごとに渡す (`TurnModels` に持たせない)。道具の組はターンの `AgentLoop` が持ち (`hosts`)、子 (`task`) は自分の組を持つ。行の側に持たせると、子を作る所 (`TurnModels::on`・`follow_on`) で写し忘れる道ができる。
- 同じプロセスのアプリ (`HostTools::in_process`) も、`tools()` で `HostToolSpec` を返すので、同じ欄で言う。ハーネスの行の表 (`ToolSpec` の `EditText`・`body`) から決める案は採らなかった: 話すだけのアプリ (チャットサーバーではアプリは全部そう) に効かない。
- 欄は任意で、偽なら JSON に出さない (`target_args`・`family` と同じ)。前の形の JSON はそのまま読め、SDK の既存の答えの形も変わらない。
- 響き: RAG-System の書く 3 つの道具は、S3 で `drafts: true` を言うまで、チャットサーバーでは書きかけのカードを出さない (方針の S3 の行に書いた)。RAG-System は今は AI-Router の凍結した `turns` を通るので、今の画面は変わらない (凍結の写しは `Drafted::harness_files` のまま。A1 まで)。

### 待ちの知らせは、シンクの包みで読む

`send_message` は、読まない出来事 (`ai_router_wait`) を断片の間の来た位置で `ReplySink::other_event` に渡す。チャットの `Waits` は、その出来事を `extensions::Wait::of` で読み、まだ何も来ていなければ `RouterSink::waiting` に渡す。断片 (本文・思考・下書き・始めの読んだ量) か、ほかの読まない出来事が来たら、その後の待ちは渡さない (C2a の `Lines` の「ほかの出来事の後の知らせは捨てる」と同じ。L2a の判断どおり、確かめるのは呼び手)。ほかの読まない出来事は、呼び手のシンクの `other_event` にそのまま渡す。

### 失敗の文

`said` が `MessageError` から文を作る。文は前と同じ (`Unreadable` のほか)。`Refused` は状態と本体の `error.code` か `type` (本体が空なら状態だけ)、`Failed` は `error` の `code` か `type`、`Unreached` は reqwest の種類だけ、`Silent` は待った秒、`BrokeOff` は「切れた」、`Unreadable` は「読めない」。AI-Router の `message`・reqwest の文・`Unreadable` の中身 (URL を含みうる) は使わない。

## 振る舞い

C2a・C7 の試験 (ハーネスの `FakeRouter` の `llm_calls::router_tests`、サーバーの `compat.rs` の 4 ほか) は、呼び出しに組の引数を足したほかは書き換えずに全部通る。変わらないもの: SSE の分割 (同じ `StreamAccumulator`)・途中の `event: error` のコード・`message_start` が 0 のときの `message_delta` の読んだ量・0 をゲージに出さない・`idle` (頭まで・流れのバイトの間。待ちの知らせと ping で数え直す)・止め (頭の前は空の答え、流れの間はそこまでの答え)・改行の無い最後の行の尾・ping・思考の結び付け・`max_tokens` を送らない・`metadata.user_id`・見出しの値。

写しと答えが変わるところ:

| 場面 | 写し | 今 |
| --- | --- | --- |
| 下書き (`tool_draft`・`eager_input_streaming`) | `llm-wire` の既定 (`write_file`・`edit_file_replace`・`edit_file_lines`) | ターンのアプリが `drafts` を言う道具だけ (上の判断)。外部 API の行も同じ |
| `message_start` も `message_delta` も 0 でない読んだ量を言い、値が違う (AI-Router の後ろの Anthropic の行で、`message_delta` が累計を言うとき) | `message_delta` の値 | `message_start` の値 (`llm-wire` の L2a の規則。直の Anthropic と同じ) |
| `message_start` の後、最初の断片の前の待ちの知らせ | 捨てた | 渡す。AI-Router は待ちを `message_start` の前にしか書かない (`router/src/anthropic_wire.rs` の `wait` は `start` を呼ばない) ので、起きない |
| 流れが上限で切れた | `AI-Router failed the step` | `AI-Router's answer could not be read` (読めなかったのであって、AI-Router が失敗を言ったのではない) |
| `error` の欄の無い `event: error` (形の壊れたもの) | `AI-Router failed the step: error` (出来事の `type`) | `AI-Router failed the step` |
| 断りの本体を読む間・流さない答えの本体を読む間の止め | 見なかった | 本体の無い断り・空の答え (L2a の `send_message` の決まり) |
| 流す歩の断りの本体 | 時間で縛らなかった | `idle` で縛る |
| 流さない歩の頭が来ない | `tokio` の時計か reqwest の時計の早い方。`tokio` が先なら `said nothing for 900 s` (待ったのは 1,800 秒) | reqwest の全体の時計 (`timeout` 1,800 秒) で `did not answer in time` |
| `X-AI-Prefer-Row` | `HeaderValue` になる値なら送った | 前後の空白を除き、見える ASCII のときだけ (`Extensions::headers`、AI-Router が読める値)。行の id は `X-AI-Row` (`to_str`) から来るので、実際は同じ |

### `llm-wire` に足してほしいもの

無い。写しが持っていて `llm-wire` に無い挙動は、待ちの知らせを「最初の断片より前だけ」読むこと (呼び手の仕事。`Waits`) だけだった。改行で終わらない最後の行の読まない出来事を `finish` が渡さないこと (L2a の記録) は、写しの `Lines` も同じ (最後の行を読まなかった)。`Refused` が答えの見出し (`Retry-After`) を持たないことも、写しは読んでいなかった。

## 試験の反転 (`the_readers_of_the_stream_agree`)

C2a のこの試験は、同じ流れを写し (`router_call`) と `llm-wire` (`LlmClient`) に読ませ、2 つの読み手が同じ答えを作ることを見ていた。写しを消したので、AI-Router の歩も外部 API の歩も `send_message` を通る。「2 つの読み手が一致する」は意味を失った。

消さずに、`one_reader_gives_the_turn_what_it_expects_on_either_connection` に反転した。読み手は 1 つでも、その周りは 2 つある: AI-Router の歩 (`router_step` → `router_call::call`: `Extensions`・`Waits`・`bind_blocks` (答えた行)・`from_wire`) と、外部 API の歩 (`LlmClient::chat`: 自分の本文・`with_drafted`・`bind_blocks` (行の id)・`from_wire`)。どちらかの周りがずれる (組を片方にだけ渡す・本文の作り方が違う・読んだ量の扱いが違う) と、ターンが接続によって違う答えを見る。試験は:

- 同じ流れを両方の接続で読み、答え・出来事・送った道具の定義が同じこと。Anthropic の形 (読んだ量 77 が先) と AI-Router の形 (`message_start` が 0、`message_delta` が 77) の両方で。
- ターンの期待: 読んだ量 77・書いた量 5・窓 8192、本文・思考と署名・呼び出し・`ToolCalls`。ゲージは、相手が先に言うときだけ 77 で、0 は出ない。
- 組が `write_file` を名指すとき、下書きの出来事が 1 つ (`a.md`) で、`eager_input_streaming` もその定義だけ。組が空なら、どちらの接続でも下書きも `eager_input_streaming` も無い (`llm-wire` の既定の名前に頼っていれば落ちる: 下の変異 M3)。

消すと、2 つの接続の歩をターンの外から突き合わせる試験が無くなる (`FakeRouter` の試験は AI-Router の歩だけ、`llm-wire` の試験は `LlmClient` だけを見る)。

## 試験の件数

| crate | 前 (C7 の後) | 後 | 差 |
| --- | --- | --- | --- |
| `ai-harness` | 221 (ignore 2) | 224 (ignore 1) | 消した 1: `router_call::tests::the_lines_say_the_waits_what_was_read_and_the_code` (写しの `Lines` の試験。`Lines` と一緒に消えた。待ちの読み方は `a_wait_is_told_only_before_the_reply`、読んだ量は `llm-wire` の `what_was_read_is_the_starts_else_the_ends` とここの反転した試験が見る)。反転して走るようになった 1: `the_readers_of_the_stream_agree` → `one_reader_gives_the_turn_what_it_expects_on_either_connection`。足した 3: `router_call` の `a_failure_is_said_by_its_code_alone` (各 `MessageError` の文に AI-Router の `message`・URL・読めなかった中身が無い)・`a_wait_is_told_only_before_the_reply` (`Waits`: 待ち・思考の後の待ちは捨てる・ほかの出来事は渡す・ほかの出来事の後の待ちも捨てる)、`llm_calls` の `the_apps_say_which_of_their_tools_are_drafted` (`HostToolSet::drafted`・JSON の `drafts`)。ignore の残り 1 は前からのサンドボックスの 1 件。221 − 1 + 1 + 3 = 224 |
| `ai-chat-server` | 220 | 221 | `a_tool_of_the_caller_that_writes_a_file_is_drafted_as_it_is_written` (ターン API の道具の `drafts` が、流れの `tool_draft` (ファイル・行数・本文なし) と `eager_input_streaming` になる。言わない `write_file` は下書きされない) |
| `ai-chat-base` | 75 | 75 | |
| `ai-host-contract` (`--all-features`) | 17 | 17 | `the_types_say_what_a_call_changes` に `drafts?: boolean` を足した |
| SDK (vitest) | 95 | 95 | `HostTools` の既存の試験に `drafts` を足した |

## 変異 (5。落ちる試験の重ならない組で入れ、落ちることを見て戻した)

| | 変異 | 落ちた試験 |
| --- | --- | --- |
| M1 | `Waits` が断片の後の待ちも渡す | `a_wait_is_told_only_before_the_reply` |
| M2 | `Failed` を AI-Router の `message` で言う | `a_failure_is_said_by_its_code_alone`・`the_place_of_a_call_goes_back_however_the_step_ends`・サーバーの `compat::a_stream_that_fails_in_its_middle_fails_the_turn_with_its_code` |
| M3 | `chat_once` が両方の接続に `Drafted::harness_files()` を渡す (チャットが `llm-wire` の既定の名前に頼る) | `one_reader_gives_the_turn_what_it_expects_on_either_connection`・サーバーの `a_tool_of_the_caller_that_writes_a_file_is_drafted_as_it_is_written` |
| M4 | `HostToolSet::drafted` がアプリの言うことを読まない (いつも空) | `the_apps_say_which_of_their_tools_are_drafted`・サーバーの `a_tool_of_the_caller_that_writes_a_file_is_drafted_as_it_is_written` |
| M5 | 流す歩に `idle` を渡さない | `a_step_waits_while_ai_router_says_something_and_not_longer` |

M1 と M4、M2 と M5 は組で入れた (落ちる試験が重ならない)。戻すときは、写しておいた元のファイルを `cp` して `touch` し、`cmp` で元と同じことを見た。そのあとの全体の試験は変異の無い木のもの。

## 確かめたこと

重いコマンドはどれも `flock /tmp/claude-heavy.lock systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0 -- env CARGO_BUILD_JOBS=4 CARGO_INCREMENTAL=0` で包み、先に `free -m` を見た (available 約 20 GB。swap の used は 1.7 GB のまま動かなかった: C7 の記録と同じ、前に追い出されたままの分)。

同じ作業ツリーで、別の子 (W8) が `apps/backend-rs/llm-wire` (と `router/src`) を書いている最中だった。チャットのクレートは `llm-wire` を path で読むので、作業ツリーの試験は W8 の書きかけの `llm-wire` の上で流れる (途中で 1 度、W8 の書きかけで `llm-wire` が組めず、待って組み直した)。そこで、HEAD (e15e790) の木に `chat/` の差分だけを重ねた写し (`git archive` と `git apply`、別の `CARGO_TARGET_DIR`) でも全体の試験を流し、同じ件数で通ることを見た。

- `cd chat/apps/backend-rs && cargo test --workspace --locked --all-features --no-fail-fast`: 作業ツリーで 2 回 (変異の前と後)、HEAD に重ねた写しで 1 回。どれも base 75・server 221・harness 224 (ignore 1)・host-contract 17、失敗 0。
- `cargo clippy --workspace --all-targets --no-deps --locked --all-features -- -D warnings`: 警告 0。
- クレートごとの feature なしの `cargo check -p ai-chat-base`・`-p ai-harness`・`-p ai-host-contract`・`-p ai-chat-server`: 通過。
- `cargo build -p ai-chat-server --release --locked`: 通過。
- `AI_ROUTER_WRITE_GENERATED=1 cargo test -p ai-host-contract --features ts -- the_frontend_types the_types_say`: `hostTools.generated.ts` を書き直した。
- SDK (`chat/apps/chat-sdk-ts`): `tsc --noEmit`・ESLint・vitest (95) が通過。`chat-types`・最小の例・chat-ui の `tsc --noEmit` が通過。
- `cd apps/backend-rs && cargo check --workspace --locked --all-targets`: 通過 (`apps/` は変えていない。W8 の書きかけの `router/src/anthropic_wire.rs` の使われない関数の警告が 1 つ出る。この段のものではない)。
- `scripts/check-pack-crates.sh`: HEAD に重ねた写しで OK (`apps/` は変えていない)。
- `python3 -P scripts/check-doc-links.py` (62 files・0 broken)・`python3 -P scripts/check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests` (24): HEAD に `chat/` と文書の差分だけを重ねた写しで通過。作業ツリーでは `check-code-doc-refs.py` が、W8 の書きかけのコードが指すまだ無い文書 (`ai-router-web-search-w8-2026-11-08.md`) の 5 か所で落ちる (この段のものではない)。ほかの 2 つは作業ツリーでも通過。

## 残したこと

- **RAG-System の書く道具の `drafts`** (方針の S3 の行に書いた)。
- **`Drafted::harness_files` を消すのは A1** (前のまま。凍結の写しと AI-Router の互換 API が頼る)。
- **AI-Router を通ると、下書きは書いている間に出ない** (L2a の記録のまま)。AI-Router の互換 API は、行の道具の呼び出しを答えの終わりに 1 つの `input_json_delta` でまとめて書く (`router/src/anthropic_wire.rs`)。チャットは `drafts` の道具のその断片から下書きを 1 度出す (引数が揃ったときで、書いている間ではない)。`eager_input_streaming` は本文に載るが、AI-Router は行に送らない。外部 API の Anthropic の行では、書いている間に出る。
