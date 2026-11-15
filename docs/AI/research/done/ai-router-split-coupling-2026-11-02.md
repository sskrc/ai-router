# D2 の前に分かった、RAG-System と AI-Router のつながり (2026-11-02)

> 2026-11-15: **この調査から出た修正は全部入ったので、`done/` に移した (AI-Router の側の写し)。** 測ったのは分ける前の RAG-System の木 (`pre-ai-router-split-2026-11-02`) の事実で、直し方は D2 の段 1〜4 で入った: `fs` が AI の部品を読む形は切れ、リポジトリは分かれ ([repo-split-2026-11-02.md](../../prs/repo-split-2026-11-02.md))、`Settings` の AI の行・ハーネス・`loop_tests/`・`aiApi`/`userJobs`/`chatTools`/`hostTools` の生成物の書き手は、その後のチャットの分割と名残の削除で、AI-Router から消えたか ai-chat へ移った。RAG-System の側の同名の文書の扱いは RAG-System の側が決める (ここは動かさない)。以下は書いた日の事実で、直していない。

> 注 (2026-11-15): ui-kit (`sskrc/ui-kit`・`@sskrc/ui-kit`) は **2026-11-14 に解体した** ([ui-kit-dissolution-2026-11-14.md](../../plan/open/ui-kit-dissolution-2026-11-14.md))。ai-chat の chat-ui は自己完結し (`--chat-*` の色と自分のソースだけ)、AI-Router の管理画面・RAG-System も自分の部品を持つ。`sskrc/ui-kit` はアーカイブした (読み取り専用)。以下の ui-kit の記述は、書いた日の決めと事実で、直していない。

D2 (リポジトリを分ける) の段 1 を始めて測ったこと。**事実だけで、直し方は書かない** (直し方は [ai-router-remaining-2026-11-02.md](../../plan/open/ai-router-remaining-2026-11-02.md) の D2 と、記録 [ai-router-split-2026-11-02.md](../../prs/ai-router-split-2026-11-02.md))。数えたのは始点 `04eb7ba4` の木 (`pre-ai-router-split-2026-11-02`) から。

## 1. 「`fs` が AI の部品を読む」は、ほとんどが試験の道具

`fs` (`apps/backend-rs/src`) が rag-core の AI の部品を読む行を、本番のコードと試験のコードに分けて見た。

- **本番で読むのは薄い**: `ServiceKind`・`Family`・`Offered` (系統名・提供の有無)、`ThinkingLevel` (チャットの要求の欄)、`OutputShape`・`SeparationModel`・`EngineAbout`・`Voice`・`MusicCapabilities` (ジョブの型・画面の答え)、`image_upscale` の表 (ジョブの入力の検査)、`transcription` の型と保存の形 (索引の文字起こし)、`tool_policy` (ツールの方針)、`row_choice::RowLiveness` (trait の実装 1 つ)、`ai_backends` の `AiAssignments`・`Purpose` (割り当ての設定)、`openai_compat::{image_part, guess_image_mime}` (キャプションの画像の部品)。`config::{AiEndpoint, LlmModel, llm_models, parse_ai_endpoints}` を本番で読む所はほぼ無い (試験の準備だけ)。
- **試験で読むのが多い**: `ai_service_client::mock` (`wav_bytes`・`png_bytes`・`SAMPLE_SCORE`・`yue2_music()`、偽の AI-Router・偽のジョブの材料)、`llm`・`llm_bundles`・`llm_slots`・`row_choice`・`thinking`・`tool_draft`・`tool_policy` (すべて `ai_chat/loop_tests/` と `router_tests.rs`)。`persistence.rs` の `name_first_turn` は `#[cfg(test)]` で、本番に呼び手が無い。

## 2. `fs` の `ai_chat` はハーネスの枠組みの上に建っている

`apps/backend-rs/src/ai_chat/mod.rs` は `use ai_harness::*;` (全部) と `use ai_harness::{language, lines, ports};` を持つ。`fs` が `ai_harness` を読むのは 54 か所 (25 ファイル)。本番のコードが読む名前 (名前の頻度から。`ToolError` 56・`Offer` 26・`ToolSpec` 18・`ToolResult` 39・`ToolDef` 19・`HostToolOutcome` 15・`HostTools` 9・`ChatContext` 19・`ChatState` 5・`ImageCopy` 12・`ListedFile`・`PendingTake`・`FileRow`・`StagedFile`・`Maker`・`ChatFiles`・`CardRecord` 10・`LoopEvent` 9・`TurnRecord` 13・`trim_text` 20・`approval_key` 13 ほか) は、手順 (2) の「`host_tools`・`wire`・`result`・`text` の一部」より広い:

| harness のモジュール | `fs` の本番が読む主な名前 |
| --- | --- |
| `contract` | `HostTools`・`HostToolCall`・`HostToolOutcome`・`HostToolSpec`・`HostPhase`・`AppRules`・`HostApproval` |
| `tool_spec` | `Tool`・`ToolSpec`・`ToolClass`・`Switch`・`Offer`・`ToolError`・`Detail`・`final_error` (fs_host の道具の表がこの枠組みで書かれている。`Offer` は `Settings` と `Liveness` を見て道具を出すか決める) |
| `result` | `ToolResult`・`ToolDef`・`presented_files`・`ChatSessionState` |
| `args`・`schema`・`lines`・`text`・`limits`・`chat_lookup`・`error_text`・`dispatch` | 引数の読み取り・スキーマの形・行の扱い・上限の定数 |
| `ports` | `ChatFiles`・`PendingStore`・`Maker`・`ImageCopy`・`CurrentSettings`・`FileRow`・`ListedFile`・`StagedFile`・`CAMERA_FRAME_MIME` |
| `loop_context` | `ChatContext`・`ChatState`・`OwnHosts`・`AppPrompt`・`HostTurn`・`ImageCopies` (`ServerChat` が `ChatContext` を抱える) |
| `followup`・`approval`・`ask_user`・`turn_stop`・`pending`・`wire`・`turn_loop`・`loop_guard` | `CardRecord`・`OperationFollowUpRequest`・`approval_key`・`Question`・`SessionAlive`・`take_pending_operation`・`LoopEvent`・`TurnRecord` |

`ServerChat` (`src/ai_chat/context.rs`) は `core: ChatContext` (設定・HTTP クライアント・モデルの状態と枠) を抱え、`ServerChat::new` は空の `ChatCatalog::refusing()` などを渡す。**ループ本体 (`agent_step`・`turn_loop`・`subagent`・`llm_calls`・`mcp`・`http_request`・`searxng`・`code_sandbox`・`run_code` ほか) を `fs` が本番で動かすことは無い** (チャットの 1 ターンは AI-Router が動かす。`router_turn::run`)。

## 3. `ai_chat/loop_tests/` は fs の本物のサーバーを要る

`apps/backend-rs/src/ai_chat/loop_tests/` は 16 ファイル・5,185 行・試験 122 件 (`#[tokio::test]`・`#[test]`)。先頭に「`ai_harness::…` の試験で、サーバー (ストア・プール・木) が要るもの」と書かれ、`ServerChat`・`ApiState`・ファイルの道具 (`fs_host.rs`) を使う。ハーネスの crate (`harness/`) 自身の試験は 63 件で、ほとんどは `code_sandbox_tests.rs` (21)・`http_request.rs` (14)・`guards.rs` (8)・`subagent.rs`・`turn_loop.rs` (8 ずつ)。ループ・承認・MCP・質問・フォローアップ・プロンプト・道具の表を通して確かめているのは、`loop_tests/` だけ。AI-Router の側では `router/src/turns/tests.rs` と `router/tests` が、ターン API を通してハーネスを動かす。

## 4. ハーネスが読む `Settings` の欄

`harness/` が `Settings` から読む欄は、`Kind::Carried` の 8 行 (`ai_endpoints`・`ai_model_bundles`・`code_sandbox_enabled`・`ai_chat_http_request_enabled`・`ai_chat_http_allow_hosts`・`ai_llm_slot_wait_seconds`・`ai_chat_max_parallel_reads`・`ai_chat_max_parallel_subagents`) と `ai_tool_policy` (RAG-System の設定でもある行)。`router/src/turns/settings.rs` の `turn_settings` が、AI-Router の `[turns]` から `Settings` を作ってハーネスに渡す。`harness/src/ports.rs` の `CurrentSettings::current() -> Arc<Settings>` がハーネスの入口。

## 5. rag-core の中で AI の部品がつながっている所

- `config.rs` (1,093 行) に、AI の行 (`AiEndpoint`・`LlmModel`・`RowReach`・`llm_models`・`parse_ai_endpoints` ほか) と、RAG-System の設定 (`BackendConfig`・`StoragePool` ほか) が同居する。`settings.rs` は `config`・`ai_services`・`ai_backends`・`llm_bundles`・`thinking`・`tool_policy` を読む。`ai_backends` は `config` を 7 か所読む。
- 部品ごとの読み手 (`rag_core::<名前>` の件数。fs / router・harness・client): `arbiter` 40 / 30 (メディアの枠は fs、GPU は router)・`ai_service_client` 25 / 47・`ai_services` 17 / 9・`transcription` 14 / 3・`image_upscale` 10 / 6・`ai_backends` 10 / 0・`music_score` 3 / 0・`gpu_inventory` 2 / 0・`text_tokens` 10 / 0 (AI ではない)。**`music_score`・`gpu_inventory`・`text_tokens` は router・harness・client が 1 行も読まない**ので、移す側ではない (`music_score` は §10 の一覧に載っていた)。`ai_backends` は router・harness が直には読まないが、rag-core の中の `config.rs` (行の `traits`・`benchmarks`)・`gpu_group.rs` (`traits(...).can_unload`) が読むので、AI の行と一緒に動く。その中の `AiAssignments`・`Purpose` は RAG-System の設定 (`Settings::ai_assignments`) の型でもある。
- `ai_service_client/heavy.rs` は、AI の答えの型 (`EngineAbout`・`OutputShape` ほか) とサービスへの HTTP の method (`impl AiService`)・`RemoteJob` の検査 (`checked`) が 1 つのファイルにある。`music.rs` も同じ (`MusicCapabilities` と `MusicEngine`)。

## 6. 配布・名前の制約 (Cargo)

- アプリが `ai-router-client` を git の依存で取ると、その依存の rag-core も連れてくる。RAG-System 自身も `rag-core` を持つので、**同じ名前の別の crate が 1 つのビルドに 2 つ入る**。`RouterClient::of` が `rag_core::http::Clients` を受けていたので、型も食い違った (段 1-b で `reqwest::Client` にして切った)。
- `ai_services.rs` が `include_str!("../../../../deploy/ai-services.json")` で、リポジトリ直下の `deploy/` を読む。分けた後は、この JSON は AI-Router のリポジトリのもの。RAG-System がこの JSON を読む所は `scripts/build-info.sh` の `sources` (版の印) と、`setup/` の表との照合の試験。

## 7. `apps/ai-types` の生成物の 4 つは、書くのが fs の試験

`apps/ai-types/src/` の `*.generated.ts` 7 つのうち、書くテストの置き場は次のとおり (`settle_generated(GeneratedHome::AiTypes, …)` の呼び出し元):

| ファイル | 書くテスト | 型の定義の場所 |
| --- | --- | --- |
| `turn.generated.ts` | `router/src/turns/wire.rs` | harness の `wire`・router (AI-Router の側) |
| `arbiter.generated.ts` | `core/src/arbiter/mod.rs` | rag-core (GPU・メディアの枠の型。AI-Router の側と RAG-System の側が両方読む) |
| `aiSettings.generated.ts` | `core/src/settings.rs` | rag-core の `Settings` (AI の行) |
| **`aiApi.generated.ts`** | **fs** `src/api/response_types.rs` | fs の `/ai/status` ほか API の答えの型 |
| **`userJobs.generated.ts`** | **fs** `src/services/user_jobs/mod.rs` | fs のジョブ API の型 |
| **`chatTools.generated.ts`** | **fs** `src/ai_chat/loop_tests/tool_spec.rs` (試験専用) | harness の道具の表 (`ai_chat::tool_spec`) |
| **`hostTools.generated.ts`** | **fs** `src/ai_chat/loop_tests/host_tools.rs` (試験専用) | harness の `host_tools` |

チャットの部品 (`chat-ui`) は、この 7 つすべてを読む。**AI-Router の側にしか Rust が無い 3 つ以外は、書き手の試験が fs にある**ので、リポジトリを分けると「AI-Router のパッケージが読む型を、もう一方のリポジトリの試験が書く」形になる。後ろの 2 つは `loop_tests/` (節 3) の中にあり、`loop_tests/` を動かせないとこの 2 つの書き手が無くなる。`aiApi`・`userJobs` は、チャットの部品がアプリの API に期待する形 (アプリの側が満たす取り決め) で、その型の持ち主が決まっていない。

## 8. 分けるときに切れる、画面の側の境界

- `apps/ai-router-admin/src/shared.test.ts` は、`public/theme-init.js` が `apps/frontend-web/public/theme-init.js` と同じ中身であることを見る (原本が frontend-web の側)。
- `apps/ui-kit/src/testing/backendSource.ts` は `../../../backend-rs/` (環境変数 `RAG_BACKEND_SOURCE_DIR` で変えられる) の Rust のソースを読んで、画面の名前とサーバーのを突き合わせる。`ai-router-admin/src/api/itemBody.ts` も同じ読み方。
- 3 つの確認の台本 (chat-ui の `examples/check.mjs`・管理画面の `e2e/checks.mjs`・最小の例の `check/check.mjs`) が読んでいた `apps/frontend-web/e2e/lib.mjs` は、段 1 で `apps/e2e-kit/chrome.mjs` (汎用の半分の写し) に替えた。frontend-web の `e2e/lib.mjs` は、API の模擬 (`mockApi`) を足した版として残る。
