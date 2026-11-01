# AI-Router を別のリポジトリに分ける (段 D2、2026-11-02)

方針は [ai-router-remaining-2026-11-02.md](../plan/open/ai-router-remaining-2026-11-02.md) の「D2 の手順」。設計は [ai-router-2026-11-01.md](../plan/done/ai-router-2026-11-01.md) の §10。
**この文書は書き足していく。今は「段 0 と段 1 の途中」まで。D2 は済んでいない (下の「状態」)。**

利用者の許可 (2026-11-02): GitHub の利用者 `sskrc` の下に**非公開の**リポジトリ `ai-router` を作る・`git filter-repo` で履歴を書き換えた**写し**をそこへ push する・このリポジトリの main に AI-Router の部分を外す**通常のコミット**を積む。このリポジトリの履歴の書き換え・force push・公開リポジトリは許可の外。

## 段 0: 始める前の状態 (済み)

- 始点のコミット: `04eb7ba48911255df04e14ec9dde63c9bd8700ee`。目印のタグ `pre-ai-router-split-2026-11-02` をこのコミットに打って push した。
- この時点で通ったもの: `cargo test --workspace` (2,466 件、落ちるのは無し・3 件は ignored)・`cargo clippy --workspace --all-targets -- -D warnings` (0 件)・`tsc` (frontend-web・ui-kit・chat-ui・ai-types・ai-router-admin・ai-router-sdk-ts・example-minimal-chat)・`eslint` (エラー 0、frontend-web の警告 103 は前から)・`vitest` (frontend-web 1,813・ui-kit 211・chat-ui 309・ai-router-admin 46・ai-router-sdk-ts 71)・`chat-ui` の `check:example` (8 件)・`example-minimal-chat` の `check:example` (15 件)・`scripts/check-settings-registry.sh`・`scripts/check-doc-links.py` (656 ファイル、0 件)。
- 前からの 1 件: `scripts/check-code-doc-refs.py` が `sqlite_preview.rs` の `security-review-2026-10-07.md has no PA-12` と `webvensimEmbed.ts` の `docs/EMBEDDING.md` を挙げる (この段の前からで、触っていない)。

## 段 1: このリポジトリの中で先に直す

### 1-a. `ai-contract` を切った (AI-Router の答えの型)

`apps/backend-rs/contract/` (`ai-contract`、lib 名 `ai_contract`)。I/O も状態も持たず、serde と (試験用の) ts-rs だけに頼る。**AI-Router の答えを読む側 (アプリ・`ai-router-client`) と、答える側 (rag-core の AI の部分・router) が、互いに頼らずに同じ型を読む**ための crate。

| 何 | 元の場所 | 今の場所 |
| --- | --- | --- |
| `ServiceKind`・`Family`・`Offered` (AI サービスの系統) | `core/src/ai_services.rs` | `contract/src/ai_services.rs` |
| `ThinkingLevel`・`ThinkingSupport`・`ThinkingAsk` ほか | `core/src/thinking.rs` | `contract/src/thinking.rs` |
| `ByteLineBuffer` (SSE・NDJSON の行切り) | `core/src/byte_lines.rs` | `contract/src/byte_lines.rs` |
| `LeaseClass` | `core/src/arbiter/gpu.rs` | `contract/src/lease.rs` |
| `EngineAbout`・`Credit`・`Voice`・`SeparationModel`・`OutputShape`・`audio_extension`・`separation_stem_max_bytes`・プロトコルの上限の定数・`EncodedTexts` | `core/src/ai_service_client/heavy.rs`・`mod.rs` | `contract/src/engine.rs` |
| `MusicPlan`・`MusicLength`・`ScoreDialect`・`MusicCapabilities` | `core/src/ai_service_client/music.rs` | `contract/src/music.rs` (`checked` は `pub` にした) |
| `TranscriptionChunk`・`TranscriptionResult`・`TRANSCRIPTION_SAMPLE_RATE` (文字起こしの答え) | `core/src/transcription.rs` | `contract/src/transcription.rs` (保存の形・クエリの検索・音声の取り出しは rag-core に残る) |
| `ToolProvider`・`ToolPolicy`・`mcp_provider` (トークンの方針) | `core/src/tool_policy.rs` | `contract/src/tool_policy.rs` (`unknown_providers` を足した。設定の検査 `check_tool_policy` は rag-core に残る) |
| `ImageUpscaleModelSpec`・`IMAGE_UPSCALE_MODELS`・`IMAGE_UPSCALE_OUTPUT_FORMAT`・`image_upscale_model_spec`・`image_upscale_model_catalog` | `core/src/image_upscale.rs` | `contract/src/image_upscale.rs` (プログラムの場所・読む形式・既定のモデル (env) は rag-core に残る)。**1-e で、モデルの表は router の `upscale_models.rs` に移り、contract には出力の形式 `IMAGE_UPSCALE_OUTPUT_FORMAT` だけが残った** |

rag-core は `pub use ai_contract::{ai_services, byte_lines, thinking}` と、`ai_service_client::heavy`・`music`・`arbiter::gpu` の再エクスポートで、**今までのパス (`common::ai_services` など) をそのまま使える**。呼び出し側は 1 行も変えていない。サービスへの HTTP の呼び出し (`AiService` の method・`RemoteJob`・`SpeechRequest` ほか) は、サービスと話すのは AI-Router だけなので rag-core に残した (D2 で AI-Router へ移る)。

**`music_score` は動かさなかった。** §10 の一覧は「AI-Router へ移す」と書くが、`router/`・`harness/` は 1 行も読んでおらず、RAG-System の画面の楽譜 (メタデータ・検証) だけが読む。RAG-System に残る。

### 1-b. `ai-router-client` が rag-core を読まなくなった

アプリが `ai-router-client` を git の依存 (タグ) で取るとき、AI-Router の rag-core (別の写し) を一緒に連れてこないために。

- 依存は `ai-contract` だけ (`rag-core` は外した。番人 `the_client_depends_on_the_contract_alone` が、`fs`・`ai-router`・`ai-harness`・`rag-core` のどれにも頼らないことを見る)。
- `RouterClient::of` は `&rag_core::http::Clients` でなく `&reqwest::Client` を受ける (アプリの `Clients::ai`)。アプリ側の入口は `services::ai_router::router_client(&clients, url, token)` の 1 つ (`clients.ai` を触るファイルを増やさない。`http.rs` の名簿の番人に合わせた)。
- 上限付きで本文を読む小さな道具 (`read_capped`・`read_json_as_capped`・`join_url`・`body_too_large`) は `router/client/src/body.rs` に持つ (rag-core の `http` と同じ読み方の写し 約 50 行。**ずれの恐れがある基盤**として次の一覧に載せる)。

### 確かめたこと (1-a・1-b)

`cargo test --workspace` 2,466 件・clippy 0 件。ビルドの版を数える `build_version` の番人は、`include_str!` が `contract/` から `deploy/ai-services.json` を読むため、`core/src/source_scan.rs` の走査に `contract/src` を足して通した。

### 1-c. 確認の台本が frontend-web の道具を借りなくなった (境界の参照 (5) の 1 つ)

`apps/e2e-kit/chrome.mjs` (`package.json` を持たない共有の置き場。pnpm の workspace には入らない) に、`apps/frontend-web/e2e/lib.mjs` の**汎用の半分** (Chrome を起こして DevTools で動かす・`evaluate`・`waitFor`・`click`・`byText`・`byLabel`・`shot`・`stepper` ほか) を写した。API の模擬 (`mockApi`・`makeInodes`・既定のシェル) は写していない。chat-ui の `examples/check.mjs`・管理画面の `e2e/checks.mjs`・最小の例の `check/check.mjs` は、こちらを読む。frontend-web の `lib.mjs` は模擬を足した版のまま残る。**ずれの恐れがある写し** (道具なので、片方の直しはもう片方にも入れる)。確かめた: chat-ui の `check:example` 8 件・最小の例の `check:example` 15 件が通る・eslint 0。管理画面の `e2e/checks.mjs` は、`import` が解決し構文が通ることまで (本物の `ai_router` と `dist/` を作っての実行は未)。

### 1-f (1 回目). `ai-host-contract` を切った (呼び手の取り決め)

利用者の決め (2026-11-02): A = (ii) (`fs` は `ai-harness` に頼らず、`ai-host-contract` と `ai-router-client` と `ai-contract` だけに頼る。ハーネスの枠組みは harness に残す)。

`apps/backend-rs/host-contract/` (`ai-host-contract`、lib 名 `ai_host_contract`)。serde・async-trait・regex・tracing だけに頼る葉の crate。設定もモデルも読まない。

| 何 | 元の場所 | 今の場所 |
| --- | --- | --- |
| 呼び手のツールの取り決め (`HostToolSpec`・`HostToolCall`・`HostToolOutcome`・`ApprovalCard`・`HostTools` ほか) | `harness/src/contract.rs` | `host-contract/src/contract.rs` |
| ターンが画面に流す出来事 (`LoopEvent`・`CameraWords`・`UsageReading`) | `harness/src/wire.rs` | `host-contract/src/wire.rs` |
| ツールの定義と結果 (`ToolDef`・`ToolResult`・`ToolPayload` と各ペイロード・`SimulationPayload`) | `harness/src/result.rs`・`simulation.rs` | `host-contract/src/result.rs` (`ChatSessionState` はループの状態なので harness に残る) |
| ツールの失敗 (`ToolError`・`Failure`) | `harness/src/tool_spec.rs` | `host-contract/src/tool_error.rs` |
| モデルのツール呼び出し・文脈の使用量 (`ToolCall`・`ContextUsage`) | `core/src/openai_compat.rs`・`llm.rs` | `host-contract/src/call.rs` (rag-core が再エクスポート) |
| 小さな文字列 (`trim_text` ほか)・上限の定数・URL を消した失敗の文 | `harness/src/{text,lines,limits,error_text}.rs` | 同じ名前で `host-contract/src/` |

harness は `pub use ai_host_contract::{contract, error_text, limits, lines, text, wire}` と `result` の再エクスポートで今のパスを保つ。`fs` はまだ `ai_harness::*` 経由で読んでいる (この後の段で、本番のコードを `ai_host_contract` に向け、`ai_harness` から外す)。確かめた: `cargo test --workspace` 2,466 件・clippy 0 件。

### 1-d (一部). 画像のメッセージ部品と試験の材料を `ai-contract` へ

- `data_url`・`image_part`・`guess_image_mime` (OpenAI の形の画像の部分) を `contract/src/image_message.rs` へ。索引のキャプションが AI-Router の互換 API へ送るメッセージに使う。rag-core の `openai_compat` が再エクスポート。
- 試験の材料 `wav_bytes`・`png_bytes`・`SAMPLE_SCORE`・`yue2_music` を `contract/src/testing.rs` (`test-support` の feature) へ。`fs` の偽の AI-Router・偽のジョブが使う。`ai_service_client::mock` が再エクスポート。
- 残り (決めた): `ai_backends::{AiAssignments, Purpose}` は RAG-System の設定の型で、rag-core に残す (AI-Router の写しでは `traits` の側だけが残る)。`RowLiveness` は `fs` の本番の読みを `&Liveness` に替えた (`separation_served`・`upscale_served`)。`impl RowLiveness for Liveness` は、`server_ports.rs` (ハーネスのループの試験専用の入口) が消えるまで残る。

### 1-i (一部). `hostTools.generated.ts` を host-contract の試験が書く

呼び手のツールの型は `ai-host-contract` の型なので、TypeScript を書く試験も crate の中に移した (`host-contract/src/contract.rs` の `ts_tests`。`RAG_WRITE_GENERATED=1 cargo test -p ai-host-contract --features ts` で書く)。生成物の内容は同じで、先頭の「Made from」の行だけが変わった。`chatTools`・`aiApi`・`userJobs` は未。

### 1-e. 高解像度化のモデルは AI-Router が言う (RAG-System は表を読まない)

RAG-System (`fs`) が高解像度化のモデルを知る道は、`GET /v1/engines` の `upscale` (R8: モデルと画素の上限) 1 本になった。

- `RouterState` に `upscale_models()` と `can_upscale()` (種類を出していて、AI-Router の高解像度化が 1 つ以上のモデルを挙げる) を足した。`Liveness::answers("upscale")` は `can_upscale()` を見る。プログラムが無い機械の AI-Router は `models: []` を答えるので、そのとき・古い AI-Router (`engines` を言わない) のとき・届かないとき (`engines` は届かない間は前の答えのまま、最初から無ければ空) は、高解像度化は出さない。分離・読み上げの `can_separate`・`can_speak` と同じ形。
- `GET /jobs/capabilities` の `upscale.models` は AI-Router が言ったモデル (`ai_router_client::engines::UpscaleModel` をそのまま返す。`api::jobs` の同じ形の写しは消した)。`default_model_id` はその先頭 (AI-Router 自身の既定)。画面に見える JSON の形は同じ。
- ジョブの開始 (`user_jobs::upscale::choose_model`): 名前が無ければ先頭。名前があって一覧があれば、一覧に無いものは 400。一覧が空なら名前をそのまま AI-Router に渡し、AI-Router のジョブが断る (`unknown_upscale_model`)。名前も一覧も無ければ失敗。ジョブの実行側 (`Upscale::on_router`) はモデルを表で確かめるのをやめた。
- 消したもの: env `AI_IMAGE_UPSCALE_MODEL_ID` (`setup/host/10-settings.sh` と `docs/settings-reference.toml` の行も)・`default_image_upscale_model_id`・`image_upscale_model_spec`・`image_upscale_model_catalog`・`binary_path`・`installed` (どこも読んでいなかった)。チャットの `{image_upscale_models}` の差し込みは、本番のターンでは AI-Router に送られず、どの道具の説明にも置き場が無かったので `substitutions` を空にした。
- 移したもの: モデルの表 (`ImageUpscaleModelSpec`・`IMAGE_UPSCALE_MODELS`、`native_model_name` を持つ) とプログラムの既定の場所 (`DEFAULT_BINARY`) は、AI-Router だけが読むので `router/src/upscale_models.rs` に。`ai-contract` の `image_upscale` には、RAG-System も読む出力の形式 (`IMAGE_UPSCALE_OUTPUT_FORMAT`) だけが残り、rag-core の `image_upscale` は、その再エクスポートと、渡せる拡張子 (形式の表の `upscale_in`) だけになった。
- 試験: `an_upscale_is_offered_with_the_models_the_router_lists` (AI-Router の答えを変えると、選択肢・既定が変わる。モデルが空・`upscale` が無いときは出さない)・`the_model_is_one_the_router_lists` (`choose_model`)・`the_engines_are_asked_with_the_capabilities_and_kept_while_the_router_is_slow` に `upscale` を足した (偽の AI-Router の HTTP で、届いた答えが残る・404 で空になる)・`an_upscale_is_offered_while_the_router_has_an_upscaler_that_answers` に「モデルが空」「engines を言わない」を足した。確かめた: `cargo test` (fs 1,504・router 324・rag-core 511 ほか)・clippy 0 件・`scripts/check-settings-registry.sh`。

### 試験の振り分け (B) の台帳

`apps/backend-rs/src/ai_chat/loop_tests/` は始点で 16 ファイル・5,185 行・試験 122 件。1 件ずつ振り分けた結果をここに積む (旧い試験名 → 新しい場所、または重複で消した理由)。

| 旧い試験 (`ai_chat::loop_tests::…`) | 新しい場所・理由 |
| --- | --- |
| `host_tools::the_frontend_types_are_generated_from_the_card` | `ai-host-contract` の `contract::ts_tests::the_frontend_types_are_generated_from_the_card` (移した。内容は同じ) |
| `tool_set::*` 6 件 (`the_core_is_loaded_and_the_rest_is_named`・`calling_a_deferred_tool_loads_it_and_asks_again`・`loading_appends_without_moving_the_rest`・`a_search_finds_by_name_and_by_words`・`a_call_in_the_request_loads_its_tool`・`a_child_keeps_its_share`) | harness の `tool_set::tests` (同じ名前)。`own_index()` は `ToolIndex::default()` に。道具の定義が `defer` を自分で言う (呼び手の道具は `HostToolSpec::defer` で言う) 形にした |
| `loop_guard::*` 3 件 (`a_rewritten_body_is_still_the_same_call`・`the_refusal_names_the_error_it_repeats`・`a_failure_stays_open_until_the_same_path_goes_through`) | harness の `loop_guard::tests` (同じ名前)。`own_index()` は、ファイルの道具の行を模した作り物の行 (`files_index()`) に |
| `simulation::*` 3 件 | harness の `simulation::tests` (同じ名前)。`ServerChat` と SQLite の代わりに `testing::test_chat()` の `MemoryFiles`。「別の利用者は読めない」の確認は会話のストア (fs) の性質なので、この試験からは外した (ストアの試験が持つ) |
| `agent_step::*` 12 件 (読みの並列・結果の順・止め・MCP の読み・ゲージの推定ほか) | harness の `agent_step::tests` (同じ名前)。ファイルの道具は `testing::FakeFiles` (読みは即答・`/` への書き込みは失敗) と `files_rows()`、設定は `MemorySettings::edit`、モデルは本物の AI の代わりに axum の台本の応答 |
| `approval::tests::*` 4 件・`read_confirmation_tests::*` 5 件・`stopped_card_tests::*` 1 件・`web_search_card_tests::a_search_after_a_read_waits_for_the_user` | harness の `approval::tests`・`read_confirmation_tests`・`stopped_card_tests`・`web_search_card_tests` (同じ名前)。読んだ後にカードの結果を読む試験は `testing::test_chat_with_files` (`FilesApp`) の道具を使う。Web 検索を持つ機械は `FixedDeployment`+`AllUp` で作る |
| `approval::web_search_card_tests::a_conversation_that_read_is_remembered_by_its_flag` | fs の `ai_chat::persistence::read_flag_tests` (会話のストアに「読んだ」の旗を持つのは fs の性質) |
| `ask_user::*` のうち 5 件 (`a_small_models_shapes_are_taken_and_other_is_dropped`・`answers_keep_only_what_was_offered`・`a_message_sent_past_the_question_skips_it`・`no_policy_answers_and_no_child_asks`・`the_same_question_is_not_asked_again`) | harness の `ask_user::tests` (同じ名前)。場所の引き当ては作り物 (`Err("no storage")`) |
| `ask_user::a_place_is_looked_up_again_as_the_user`・`a_question_waits_for_the_answer_and_the_answer_reaches_the_model`・`a_question_right_after_a_retryable_failure_is_sent_back_once` | **未** (fs の `place_in_storage` と、fs の試験専用の駆動役 `loop_tests/driver.rs` を通る。駆動役を harness のループの入口に替えるときに振り分ける) |

| `followup::*` 6 件 | harness の `followup::tests` (同じ名前)。アプリの要求 (`ChatRequest`) の代わりに、必要な 2 つの欄 (`operation_followup`・`model_id`) だけの試験用の `Request`。場所の引き当ては作り物。設定の行は `MemorySettings::edit` |
| `prompt::*` のうち 7 件 (`a_row_that_confirms_reads_is_not_shown_the_files_lines`・`a_miss_of_the_file_reaches_the_model_as_one_sentence_in_every_place`・`tool_result_message_carries_each_chunk_body_once`・`no_internal_id_reaches_the_model`・`the_users_instructions_sit_below_the_rules`・`the_instructions_cannot_end_their_block`・`non_object_sources_are_passed_through`) | harness の `prompt::tests` (同じ名前)。fs の `EditError`・`set_pending_diff`・`build_file_source` は、試験の中の同じ形の作り物 (編集の失敗は `err_with_file_free`、カードの差分は手で `preview` に入れる) に |
| `prompt::the_admin_switch_takes_them_out` | fs の `ai_chat::persistence::custom_instructions_tests` (利用者の指示を持つのは fs のストア) |
| `prompt::the_model_is_told_of_the_files_and_the_record_keeps_the_words` | fs の `ai_chat::attachments::request_message_tests` (要求の本文を作るのは fs) |

harness の `guards::the_harness_says_nothing_of_the_app` は、`testing.rs` (試験の作り物の「アプリ」。ファイルの道具の名前を持つ) を走査から外した。

## 状態

D2 は**途中**。リポジトリ (`ai-router`) は**まだ作っていない・何も push していない** (段 1 が済むまで 2 以降に進まないと決めたため)。このリポジトリの main は壊れておらず、段 1 の各コミットは `cargo test --workspace`・clippy が通る。

済み: 段 0・段 1 の 1-a〜1-c。残りの段 1 (1-d〜1-i) と、決めてほしいこと A・B・C は、[ai-router-remaining-2026-11-02.md](../plan/open/ai-router-remaining-2026-11-02.md) の「段 1 の進み具合」にある。段 2 以降の手順は同じ文書の「手順」のとおりで、ここまでで変わったのは次の点だけ: 移すものの一覧に `apps/backend-rs/contract/` と `apps/e2e-kit/` を足す・`music_score`・`gpu_inventory`・`text_tokens` は移さない (router が読まない)。

## ずれの恐れがある写し (これまでに作ったもの)

- `apps/backend-rs/router/client/src/body.rs`: rag-core の `http` の上限付きの読み取りの写し (約 50 行)。
- `apps/e2e-kit/chrome.mjs`: `apps/frontend-web/e2e/lib.mjs` の汎用の半分の写し。
