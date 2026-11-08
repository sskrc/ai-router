# AI-Router のターン API の試験をチャットサーバーへ振り分け、模擬の AI-Router に互換 API の場面を足し、ハーネスの Web 検索を AI-Router と同じ読み方にした (段 C7、2026-11-08)

方針は [chat-product-split-2026-11-07.md](../plan/open/chat-product-split-2026-11-07.md) の C7 の行 (C2a・C3・C4・C5・C6・G9・B1・W9 の注記) と §6。先に済んだ段は [chat-product-split-c2a-2026-11-08.md](chat-product-split-c2a-2026-11-08.md) (模擬の AI-Router に足す場面)・[chat-product-split-c3-2026-11-08.md](chat-product-split-c3-2026-11-08.md) (メディアと Web 検索)・[chat-product-split-c4-2026-11-08.md](chat-product-split-c4-2026-11-08.md) (ファイル)・[chat-product-split-c5-2026-11-08.md](chat-product-split-c5-2026-11-08.md) (短いトークン)・[chat-product-split-c6-2026-11-08.md](chat-product-split-c6-2026-11-08.md) (巡回)・[chat-product-split-g9-2026-11-08.md](chat-product-split-g9-2026-11-08.md) (`presented_files` の `id`)・[chat-product-split-b1-2026-11-08.md](chat-product-split-b1-2026-11-08.md) (試験の土台)・[ai-router-web-search-w9-2026-11-08.md](ai-router-web-search-w9-2026-11-08.md) (`search_answer`)。写した元は AI-Router の `apps/backend-rs/router/src/turns/tests.rs` と `router/src/search/searxng.rs` (読むだけ。`apps/` は変えていない)。

## 何を変えたか

| 置き場 | 変えたこと |
| --- | --- |
| `server/src/turns/tests.rs` | 模擬の AI-Router (`FakeRouter`) を AI-Router が書く形に: `message_start` は `id`・`model`・`content: []`・`stop_reason: null` のある全体の形で `input_tokens` 0・`output_tokens` 1、`message_delta` は `stop_sequence: null` つき (`router/src/anthropic_wire.rs` の `start`・`finish`)。返事ごとに `{"fail"}` (内容の後に `event: error`)・`{"delay_ms"}`、`X-AI-Row` を言わない (`unsaid`)、モデルごとの返事の列 (`replies_of`)。Web 検索の答えの欄 (`besides`)。AI-Router の試験 2 つを写し (`a_failed_change_of_the_callers_is_not_let_go_as_done`・`a_rejected_card_runs_nothing`)、前からの 3 つに確かめを足した |
| `server/src/turns/tests/compat.rs` (新) | C2a の注記の場面 4 つ (下の「互換 API の場面」) |
| `server/src/turns/tests/mcp.rs` (新) | 外部 MCP サーバーの試験の写し |
| `server/src/turns/tests/media.rs` | `view_image` と yt-dlp の「常に許可」の写し。AI-Router を通す Web 検索の答え・情報の箱・候補 |
| `server/src/config.rs` | `[harness]` の設定の試験の写し |
| `server/src/turns/services.rs` | `RouterSide` の `RouterSearch` は `ai-router-client` の `search_answer` を呼ぶ (W9 (c)) |
| `harness/src/searxng.rs` | W9 の (a)〜(c) と、文と URL の扱いを AI-Router と同じに (下の「Web 検索」) |
| `harness/src/prompt.rs` | `merge_unique_items` の鍵に `id` (G9) |
| `chat/README.md` | 「Web 検索」の段落 |
| [repo-split-2026-11-02.md](repo-split-2026-11-02.md) | 「ずれの恐れがある写し」の SearXNG の行 |

## AI-Router の試験の振り分け

AI-Router の `router/src/turns/tests.rs` の試験は 28。チャットの試験の名前は、書いていなければ同じ名前 (`server/src/turns/tests.rs`)。

| AI-Router の試験 | チャットの試験 | 判断 |
| --- | --- | --- |
| `a_turn_answers_and_the_caller_keeps_the_conversation` | 同じ名前 | 写し済み (C1・C2a)。本物の `message_start` (書いた量 1) でも、書いた量が `message_delta` の 3 になることを足した |
| `the_apps_rules_stand_above_the_users_instructions` | 同じ名前 | 写し済み。欠けていた確かめ (利用者の指示の段落が「上の規則…より下に置き」と言う) を足した |
| `a_tool_of_the_caller_is_asked_over_the_stream` | 同じ名前 | 写し済み。欠けていた確かめ (`transcript_append` の道具の結果) を足した |
| `a_failed_change_of_the_callers_is_not_let_go_as_done` | 同じ名前 | **写す** |
| `a_card_is_previewed_approved_run_and_the_turn_goes_on` | 同じ名前 | 写し済み |
| `a_rejected_card_runs_nothing` | 同じ名前 | **写す** |
| `a_card_is_its_owners_and_runs_out` | 同じ名前 | 写し済み |
| `a_turn_can_be_stopped` | 同じ名前 | 写し済み |
| `a_reader_that_comes_back_follows_the_turn` | 同じ名前 | 写し済み |
| `a_call_nobody_answers_ends_with_the_time` | 同じ名前 | 写し済み |
| `an_answer_nobody_waits_for_is_refused` | 同じ名前 | 写し済み |
| `what_is_refused_is_refused_by_code` | 同じ名前 | 写し済み (C1・C2a・C4) |
| `skipping_confirmation_is_for_the_token_that_may` | 同じ名前と `tests/short.rs` の `a_short_token_offers_only_what_it_kept` | 写し済み。短いトークンの部分は C5 で形が違う (元のトークンの `skip_confirmation` を継がず、狭めるときに `true` と書いたものだけ) |
| `a_turn_for_an_end_user_finds_that_end_users_files_and_the_apps` | `a_turn_reads_the_files_it_is_given_and_keeps_what_its_tools_made`・`a_users_turn_is_not_given_the_apps_own_files` | 写さない (C4。挙動が違う: 利用者のターンにアプリ自身のファイルを渡さない) |
| `the_model_is_offered_what_the_policy_allows` | 同じ名前 | 写し済み |
| `a_built_in_tool_runs_in_the_router` | `a_built_in_tool_runs_in_the_server` | 写し済み |
| `a_short_tokens_user_owns_the_turn_and_its_card` | `tests/short.rs` の `a_short_tokens_turn_is_its_users` | 写し済み (C5) |
| `the_model_transcribes_a_file_the_user_gave` | `tests/media.rs` の `a_transcript_lends_the_file_to_ai_router_and_takes_it_back` | 写し済み (C3) |
| `a_job_the_model_asks_for_makes_a_file_of_the_token` | `tests/media.rs` の `a_job_makes_files_of_the_holder_and_ai_router_keeps_none` | 写し済み (C3) |
| `the_router_s_own_tools_follow_the_policy` | `tests/media.rs` の `the_servers_tools_are_offered_by_what_ai_router_says` | 写し済み (C3) |
| `a_model_missing_from_its_server_is_not_fetched` | (無し) | 写さない: チャットは Ollama を呼ばない (接続は AI-Router の互換 API と、外部 API の `openai`・`anthropic` だけ)。モデルの無い名前は `404 model_not_found` (`what_is_refused_is_refused_by_code`)、AI-Router の断りはコードだけ (`a_failed_step_names_no_address`) |
| `an_external_mcp_server_of_the_routers_file_is_used_by_the_tokens_that_list_it` | `tests/mcp.rs` の `an_external_mcp_server_of_the_servers_file_is_used_by_the_tokens_that_list_it` | **写す** (トークンの `mcp_servers` と提供元 `mcp:probe`。ハーネスの `mcp.rs` の試験は MCP の口の単体で、サーバーの設定からターンまでを通すものが無かった) |
| `the_harness_part_of_the_file_is_read_and_held` | `config.rs` の同じ名前 | **写す** (チャットでは URL が無くても AI-Router を通して検索は入る: 前からの `the_trace_is_kept_in_the_data_directory_and_the_environment_is_named`。断るものに `searxng_timeout_seconds = 0` と表でない MCP サーバーを足した) |
| `the_model_is_shown_a_copy_of_a_picture_the_user_gave` | `tests/media.rs` の同じ名前 | **写す** (C3 の写しは `view_image` が出ないことだけを見ていた。写しを作る子 (`CopyMaker`) のある機械で動かす) |
| `the_model_makes_a_picture_that_is_a_file_of_the_token` | `tests/media.rs` の `a_song_is_its_engines_and_a_picture_comes_back_whole` | 写し済み (C3) |
| `the_model_converts_a_file_and_cuts_frames_with_ffmpeg` | `tests/media.rs` の `ffmpeg_converts_and_cuts_frames_into_the_holders_files` | 写し済み (C3) |
| `the_model_uses_yt_dlp_when_the_operator_allows_it` | `tests/media.rs` の `yt_dlp_runs_as_the_operator_allows_and_takes_the_words_as_words` | 写し済み (C3) |
| `a_yt_dlp_download_is_a_card_unless_the_user_allowed_it` | `tests/media.rs` の同じ名前 (と、全部を許す・プライベートのアドレスは上の C3 の試験) | **写す** (何も読む前のダウンロードがカードで yt-dlp に何も聞かないこと、カードの鍵の「常に許可」で動くことが、C3 の写しに無かった) |

写す 6・写し済み 20 (うち 3 つに確かめを足した)・写さない 2。

## 互換 API の場面 (C2a の注記)

`server/src/turns/tests/compat.rs`。AI-Router の接続は読み取りを確かめない設定 (`task` が先にカードにならない、SC-59) で、AI-Router が結び付けたトークンに同時 1 つの呼び出しを許す (`one_place`)。

| 試験 | 場面 |
| --- | --- |
| `the_children_of_a_task_wait_for_their_places_with_the_other_calls` | `task` の 3 つの子 (行 `row2`) と、同じ AI-Router のトークンを結び付けた別のチャットのトークンのターン (450 ms 後に始まる) が、親の歩と並んで 1 つの席を待つ。全部が終わり (断られない)、AI-Router が同時に受けた呼び出しは 1 つ、呼び出しは 7 (親 3・子 3・別のターン 1) |
| `the_place_of_a_call_goes_back_however_its_step_ends` | 流れの途中で失敗した歩・AI-Router が流している間に止めたターン・席を待つ間に止めたターン (AI-Router に何も聞かない) の後、どれも次のターンが席を取れる |
| `a_stream_that_fails_in_its_middle_fails_the_turn_with_its_code` | 内容の後の `event: error` (`message` に歩の言葉とアドレス) で、ターンは `turn_failed` のコードとコードだけの文で終わる。歩の言葉もアドレスも出来事に無い |
| `an_ai_router_that_says_no_row_leaves_the_turn_on_what_it_named` | `X-AI-Row` の無い AI-Router: ターンの行は名指した行・運用者のネットワークの中の束は束のまま・`X-AI-Prefer-Row` を送らない。公開 API の行を含みうる束では読み取りをすぐ断り (`UNHELD_READ`)、読んだものは束に行かない (SE-33) |

本物の `message_start` の形は、模擬の AI-Router そのものを替えた (全部のサーバーの試験がこの形で流れる) うえで、`a_turn_answers_and_the_caller_keeps_the_conversation` が読んだ量 12・書いた量 3 (どちらも `message_delta`) を見る。

## G9: `presented_files` の鍵

`merge_unique_items` の鍵の読み方を 1 つの関数 (`item_key`) にし、`source_key`・`path`・`uuid` の後に `id` を足した。`sources` も同じ関数を通る (アプリのツールの `sources` に `id` だけの行があれば、それも 1 度だけになる)。試験 `prompt::tests::a_file_presented_twice_is_kept_once_by_what_names_it` (`id` だけの行の重なり・違う `id`・`path` が先に効く・`uuid` が先に効く・鍵の無い行は 2 つとも残る)。

## Web 検索 (W9 の注記の (a)〜(c))

| | 前 | 後 |
| --- | --- | --- |
| (a) 答え | `clean_text_value` で読む: 固定の版の答えはオブジェクトなので、モデルにオブジェクトの JSON の文字列が 240 字で切れて渡っていた | `answer_of`: オブジェクトなら `answer` の文 (無いもの (天気・翻訳) は渡さない)、文字列ならそのまま。出どころの URL も渡す |
| (b) 情報の箱の題 | `label`・`title` から: 固定の版では `title` が空で、題がいつも空 | `infobox_of`: `infobox`、無ければ `label`・`title` (ほかの版の SearXNG のため)。ページは `id`、無ければ `urls` の最初の URL |
| (c) AI-Router を通す検索 | `RouterSearch::search` は結果だけ (`ai-router-client` の `search`): 答え・情報の箱・候補は出ない | `RouterSearch::search` は `SearchAnswer` (`search_answer`)。`router_search_payload` が答え・情報の箱・候補を固定の版の形に戻し、直に呼ぶときと同じ関数で読む |

モデルに渡る外のサイトの文の扱いを、AI-Router の `router/src/search/searxng.rs` と同じにした:

- **制御文字**: `clean_text` が制御文字を空白にする (結果の題・抜粋・エンジンにも効く)。
- **長さと数**: 答え 3・240 字、情報の箱 3・題 120 字・本文 220 字、候補 5・160 字 (定数を AI-Router と同じ名前で持つ)。数えるのは読めたものだけ (`filter_map` してから `take`。AI-Router と同じ。前は先頭の 3 つを取ってから読んでいた)。候補は文字列だけ (前は数も文字にしていた)。
- **URL**: `address` (AI-Router の写し): `http`・`https` の絶対 URL、2,048 字まで、空白と制御文字なし、`//` で始まるものは https。結果はこの URL が無ければ渡さない (前は 500 字で切った文を URL として渡していた。`javascript:` も通った)。題が無ければ URL。画像とサムネイルの URL も同じ決まりで、そうでなければ渡さない (`//thumbs…` のサムネイルが取れるようになった)。
- **要約の形**: 答えと情報の箱に URL があれば、その下に `  URL: …` の行を足した (結果の `   URL:` と同じ)。`raw` の `answers`・`infoboxes` は `ai-router-client` の型の形 (`{"text", "url"}`・`{"title", "content", "url"}`)。chat-ui はこの欄を読んでいない。

`corrections` と答えなかったエンジンは、AI-Router が返さないので、直に呼ぶときだけ出る (W9 の判断のまま)。

試験 (`harness/src/searxng.rs`):

- `the_text_passes_on_no_control_character`: 答え・情報の箱・候補の行は AI-Router の同じ名前の試験と同じ文 (最初の行だけ、結果を `parse_result` で読む)。
- `a_result_is_told_with_an_address_it_can_give`: AI-Router の `a_result_is_answered_with_addresses_it_can_give` に当たる。`//` の https・`data:` の画像は渡さない・URL の無い結果・`javascript:`・`ftp:`・相対・空白・2,048 字を超えるものは無し。
- `what_searxng_says_besides_reads_the_same_whichever_way_the_search_went`: 固定の版の形の SearXNG の答え (答え 5・情報の箱 5・候補 9、制御文字・タグ・URL でない URL つき) を、機械の SearXNG として直に読んだ要約と、同じ答えを AI-Router が返した形 (`routers_answer`、AI-Router の読み方の結果を手で書いたもの) で読んだ要約が、1 文字も違わない。中身 (答えの文と URL・情報の箱の題とページ・候補・上限・制御文字が無い・JSON の文字列にならない) も見る。
- サーバーの `tests/media.rs` の `the_web_search_goes_through_ai_routers` は、模擬の AI-Router の答え・情報の箱・候補が要約に出ることを見る (前は「出ない」ことを見ていた)。

## 判断

- **振り分けは名前でなく場面で。** AI-Router の試験 1 つが、チャットでは C3〜C6 の別の試験に分かれて写っているものがある (yt-dlp・`skipping_confirmation`)。場面ごとに見て、写っていない部分だけを写した (`view_image` の実行、yt-dlp の何も読む前のカードと「常に許可」)。写し済みの試験には、写すときに落ちていた確かめだけを足した。
- **C2a の場面は `compat.rs` の 1 つに。** ハーネスの `FakeRouter` の試験 (`llm_calls::router_tests`) は 1 つの歩を見る。サーバーの試験は、チャットのトークン・結び付け・巡回・席の表 (`Turns::router_places`)・ターン API を通して、同じことがターンの外から見えるかを見る。特に、子 (`task`) と別のチャットのトークンのターンが同じ席の表を使うことは、ハーネスの試験では見えない。
- **模擬の AI-Router の途中の `event: error` の `message` に、アドレスでない文も入れた。** 最初はアドレスだけを入れたが、ループの `shown_error` が URL を外すので、「コードだけを渡す」を外す変異が落ちなかった (下の変異の M-c)。AI-Router の `message` は歩の言葉を言いうる (`router_call` の `code_in` の注釈) ので、それに当たる文を入れた。
- **URL の決まりを結果にも。** 方針の文は答え・情報の箱の (a)〜(c) と「外のサイトの文 (制御文字・長さ・URL) を AI-Router と同じ扱いに」。結果の URL を揃えないと、AI-Router を通す検索 (URL の無い結果は来ない) と直の検索で、渡る結果と数が違う。揃えた。
- **`the_harness_part_of_the_file_is_read_and_held` は `config.rs` に。** 設定の試験は `config.rs` の `mod tests` にあり、ターンの試験の土台は要らない。

## 試験の件数

| クレート | 前 (B1 の後) | 後 |
| --- | --- | --- |
| `ai-chat-server` | 210 | 220 (写す 6・互換 API の場面 4) |
| `ai-harness` | 217 (ignore 2) | 221 (ignore 2) (G9 1・Web 検索 3) |
| `ai-chat-base` | 75 | 75 |
| `ai-host-contract` (`--all-features`) | 17 | 17 |

## 変異 (13。1 つずつか、落ちる試験の重ならない組で入れ、落ちることを見て戻した)

| | 変異 | 落ちた試験 |
| --- | --- | --- |
| M-a | 歩が席を取らない (`router_step` の `_place`) | `the_children_of_a_task_wait_for_their_places_with_the_other_calls`・`the_place_of_a_call_goes_back_however_its_step_ends`・前からの `the_calls_of_one_ai_router_token_keep_to_its_concurrency`・ハーネスの 2 つ |
| M-b | 失敗した歩が席を返さない (`std::mem::forget`) | `the_place_of_a_call_goes_back_however_its_step_ends` (次のターンが時間切れ) |
| M-b2 | 席を待つ歩を止められない | `the_place_of_a_call_goes_back_however_its_step_ends` (止めても流れが終わらない)・ハーネスの 1 つ |
| M-c | 途中の `event: error` を `llm-wire` の文 (`message`) で伝える | `a_stream_that_fails_in_its_middle_fails_the_turn_with_its_code` (模擬の `message` にアドレスだけのときは落ちなかった。上の判断)・ハーネスの 1 つ |
| M-d | `X-AI-Row` が無ければ名指した名前を答えた行にする | `an_ai_router_that_says_no_row_leaves_the_turn_on_what_it_named`・ハーネスの `a_bundle_that_reaches_out_with_no_row_said_hands_on_nothing` |
| M-G | 鍵に `id` を読まない | `a_file_presented_twice_is_kept_once_by_what_names_it` |
| M1 | 答えのオブジェクトを JSON の文字列で読む (C7 の前の (a)) | `the_text_passes_on_no_control_character`・`what_searxng_says_besides_reads_the_same_whichever_way_the_search_went`・サーバーの `the_web_search_goes_through_ai_routers` |
| M2 | 情報の箱の題を `label`・`title` だけから読む (C7 の前の (b)) | `what_searxng_says_besides…`・`the_web_search_goes_through_ai_routers` |
| M3 | AI-Router を通す検索が結果だけを渡す (C7 の前の (c)) | `what_searxng_says_besides…` (2 つの要約が違う)・`the_web_search_goes_through_ai_routers` |
| M4 | `clean_text` が制御文字を通す | `the_text_passes_on_no_control_character`・`what_searxng_says_besides…` |
| M5 | どの文も URL にする (`address`) | `a_result_is_told_with_an_address_it_can_give`・`the_text_passes_on_no_control_character` |
| M6 | `view_image` が送られたバイトのままをモデルに渡す | `the_model_is_shown_a_copy_of_a_picture_the_user_gave` |
| M7 | yt-dlp のダウンロードを、何か読んだ後だけのカードにする | `a_yt_dlp_download_is_a_card_unless_the_user_allowed_it` |

戻すときは、写しておいた元のファイルを `cp` してから `touch` し (cargo が時刻で組み直さない罠)、元と同じことを `cmp` と `git diff` で見た。そのあとの 3 回の全体の試験は変異の無い木のもの。

## 確かめたこと

重いコマンドはどれも `flock /tmp/claude-heavy.lock systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0 -- env CARGO_BUILD_JOBS=4 CARGO_INCREMENTAL=0` で包み、先に `free -m` を見た (available 19〜20 GB。swap の used は 1.7 GB のまま動かなかった: 前に追い出されたまま戻っていない分)。

- `cd chat/apps/backend-rs && cargo test --workspace --locked --all-features --no-fail-fast` を 3 回: 3 回とも base 75・server 220・harness 221 (ignore 2)・host-contract 17、失敗 0。
- `cargo clippy --workspace --all-targets --no-deps --locked --all-features -- -D warnings`: 警告 0 (試験を足した後にもう一度)。
- クレートごとの feature なしの `cargo check -p ai-chat-base`・`-p ai-harness`・`-p ai-host-contract`・`-p ai-chat-server`: 通過。
- `cargo build -p ai-chat-server --release --locked`: 通過。
- `cd apps/backend-rs && cargo check --workspace --locked --all-targets`: 通過 (`apps/` は変えていない)。
- `scripts/check-pack-crates.sh`: OK。`python3 -P scripts/check-doc-links.py`・`python3 -P scripts/check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests` (24 件): 通過。
- `Cargo.lock` は変わらない (新しい依存は無い)。生成した型 (`*.generated.ts`) も変わらない (Web 検索の型は書き出していない)。

## 残したこと・親に送ること

- **AI-Router の側の注釈が古い。** `apps/backend-rs/router/src/search/searxng.rs` の冒頭の注釈は「ハーネスは制御文字を通し、答えを文字列として、情報の箱の題を `label`・`title` から読む」と言う。C7 でハーネスはルーターと同じに読むようになった。`apps/` はこの段で触らないので、列 A の段で直す (repo-split の行は直した)。
- **途中で失敗した歩の内容。** 流れの途中の `event: error` の前に届いた文は、`content` の出来事として呼び手に届いたまま、ターンは `failed` で終わる (`turn_end.answer` は失敗の文)。この段では変えていない (試験も、届いた文については何も言わない)。
- **AI-Router の行の思考の署名と `message_start`。** 模擬の AI-Router の `message_start` は本物の形にしたが、思考のブロック (`thinking`・`signature_delta`) を流す場面はハーネスの `FakeRouter` にだけある (`thoughts_go_back_to_the_row_that_made_them`)。サーバーの試験に足すなら、模擬の返事に `{"think"}` を足す。
