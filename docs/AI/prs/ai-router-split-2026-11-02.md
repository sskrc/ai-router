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

`apps/e2e-kit/chrome.mjs` (`package.json` を持たない共有の置き場。pnpm の workspace には入らない) に、`apps/frontend-web/e2e/lib.mjs` の**汎用の半分** (Chrome を起こして DevTools で動かす・`evaluate`・`waitFor`・`click`・`byText`・`byLabel`・`shot`・`stepper` ほか) を写した。API の模擬 (`mockApi`・`makeInodes`・既定のシェル) は写していない。chat-ui の `examples/check.mjs`・管理画面の `e2e/checks.mjs`・最小の例の `check/check.mjs` は、こちらを読む。frontend-web の `lib.mjs` は模擬を足した版のまま残る。**ずれの恐れがある写し** (道具なので、片方の直しはもう片方にも入れる)。確かめた: chat-ui の `check:example` 8 件・最小の例の `check:example` 15 件が通る・eslint 0。管理画面の `e2e/checks.mjs` は、次の「1-c の続き」で本物を使って流した。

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

呼び手のツールの型は `ai-host-contract` の型なので、TypeScript を書く試験も crate の中に移した (`host-contract/src/contract.rs` の `ts_tests`。`RAG_WRITE_GENERATED=1 cargo test -p ai-host-contract --features ts` で書く)。生成物の内容は同じで、先頭の「Made from」の行だけが変わった。`aiApi`・`userJobs` は下の「1-i (続き)」で済み。`chatTools` は未 (本線の担当)。

### 1-i (続き). `aiApi.generated.ts` と `userJobs.generated.ts` を ai-contract の試験が書く

型の持ち主は「その型を決める側」。`aiApi` と `userJobs` を読むのは、チャットの部品 (`chat-ui`)・サーバー用の SDK (`ai-router-sdk-ts`)・RAG-System の画面で、**チャットが「ホストのアプリはこう答える」と決めた形**がこの 2 つの中身。そこで型の定義を fs から `ai-contract` に移し、TypeScript を書く試験も `ai-contract` に移した。RAG-System だけが読む型は fs に残り、`apps/frontend-web/src/types/` に書く。

| 型 | 前の定義・書き手 | 今 |
| --- | --- | --- |
| `AiStatus`・`AiModels`・`ChatModelState`・`ChatModelKind`・`ChatModelRow`・`CaptionModelState`・`CaptionModelRow`・`FeatureState`・`VoiceTranscript`・`ChatPreferences`・`ChatPreferencesUpdate` | fs の `ai_chat/{status_payload,provider,voice}.rs`・`api/ai_chat_preferences.rs`。書き手は fs の `api/response_types.rs` | `contract/src/chat_api.rs`。fs は `pub use` で今のパスを保つ |
| `MessageRole`・`MessageStatus`・`ChatSession`・`ChatAttachmentRow`・`MessageView`・`SessionDetailResponse`・`MessageDetails` | fs の `stores/ai_chat_store.rs`・`api/ai_chat_view.rs` | `contract/src/conversations.rs`。同上 |
| `JobKind`・`JobState`・`UserJob`・`JobOutput` | fs の `services/user_jobs/mod.rs`。書き手は同じ所の試験 | `contract/src/user_jobs.rs` |
| `AiBackendsReport`・`AssignableModel`・`ModelKind`・`PurposeRows`・`PinnedSetting`・`AiRouterStatus`・`AiRouterServiceStatus`・`EmbeddingIndexStatus`・`Reach` | fs。`aiApi.generated.ts` に混ざっていた | **fs に残し、`frontend-web/src/types/api.generated.ts` へ** (書き手は fs の `response_types.rs` のまま) |

- 書く試験は `contract/src/ts_tests.rs` (`the_frontend_types_are_generated_from_the_chat_host_answers`・`…_from_the_jobs`)。`RAG_WRITE_GENERATED=1 cargo test -p ai-contract -- the_frontend_types` で作り直す。書く道具 (`settle_generated`・`ai_types_dir`) は `ai-contract` の `testing` (feature `test-support`) に置き、rag-core の `source_scan::settle_generated` もそれを呼ぶ向きにした (書き出しが 1 か所)。host-contract は自分の中の書き方のまま (葉の crate)。
- 設定画面の側の型 (`AiBackendsReport` ほか) を fs に残した理由: 読むのは RAG-System の設定の画面だけで、`AiRouterStatus` は AI-Router の答えを写したものに、アプリが自分で持つ `embedding` (索引の記録) を足した形 (混ざる型を AI-Router の側に置くと、アプリの欄が AI-Router のリポジトリに入る)。`Reach` もそこでしか使われない。AI-Router の答えそのもの (`Capabilities` の `Reach` など) は `ai-router-client` にある。
- 混ざっていた型は 1 つ: `ChatAttachmentRow` は、画面に出さない `router_file` (AI-Router がそのファイルを知る id) を `#[serde(skip)]` で抱えていた。契約の型からは外し、ストアが `StoredAttachment { row, router_file }` (`Deref` で行として読める) を返す形にした (`list_session_files`・`get_attachment`・`find_attachment`)。`ChatMessage` の中の添付は契約の `ChatAttachmentRow` のまま。
- ほかの変更: `JobKind::source()` (ログの行の `Source`) は fs の自由関数 `source_of`。`MessageRole::from_str`・`MessageStatus::from_str` は契約の `from_name` (clippy の `should_implement_trait`)。fs は `ai-contract` を直に依存に持つ。`conversionAdvanced.generated.ts` を書く fs の試験は `…_from_the_advanced_conversion` に名前を替えた (ヘッダの 1 行だけ変わる)。`api.generated.ts` は `Reach` を自分で定義し、`Purpose` を `@rag-system/ai-types/aiSettings` から読む。画面は設定画面の 7 ファイルの import を機械的に付け替えた。
- 生成物の中身: `aiApi.generated.ts` は設定画面の側の型が消えただけ (残った型の中身は同じ)、`userJobs.generated.ts` はヘッダだけ。確かめた: `cargo test --workspace` (fs 1,475・router 324・rag-core 512・contract 14 ほか)・frontend-web の tsc と `src/__tests__`・Config・services・RagSystemChat の vitest・eslint (`Config`・`types`)・chat-ui・ai-types・ai-router-sdk-ts・ui-kit の tsc。

### 1-e. 高解像度化のモデルは AI-Router が言う (RAG-System は表を読まない)

RAG-System (`fs`) が高解像度化のモデルを知る道は、`GET /v1/engines` の `upscale` (R8: モデルと画素の上限) 1 本になった。

- `RouterState` に `upscale_models()` と `can_upscale()` (種類を出していて、AI-Router の高解像度化が 1 つ以上のモデルを挙げる) を足した。`Liveness::answers("upscale")` は `can_upscale()` を見る。プログラムが無い機械の AI-Router は `models: []` を答えるので、そのとき・古い AI-Router (`engines` を言わない) のとき・届かないとき (`engines` は届かない間は前の答えのまま、最初から無ければ空) は、高解像度化は出さない。分離・読み上げの `can_separate`・`can_speak` と同じ形。
- `GET /jobs/capabilities` の `upscale.models` は AI-Router が言ったモデル (`ai_router_client::engines::UpscaleModel` をそのまま返す。`api::jobs` の同じ形の写しは消した)。`default_model_id` はその先頭 (AI-Router 自身の既定)。画面に見える JSON の形は同じ。
- ジョブの開始 (`user_jobs::upscale::choose_model`): 名前が無ければ先頭。名前があって一覧があれば、一覧に無いものは 400。一覧が空なら名前をそのまま AI-Router に渡し、AI-Router のジョブが断る (`unknown_upscale_model`)。名前も一覧も無ければ失敗。ジョブの実行側 (`Upscale::on_router`) はモデルを表で確かめるのをやめた。
- 消したもの: env `AI_IMAGE_UPSCALE_MODEL_ID` (`setup/host/10-settings.sh` と `docs/settings-reference.toml` の行も)・`default_image_upscale_model_id`・`image_upscale_model_spec`・`image_upscale_model_catalog`・`binary_path`・`installed` (どこも読んでいなかった)。チャットの `{image_upscale_models}` の差し込みは、本番のターンでは AI-Router に送られず、どの道具の説明にも置き場が無かったので `substitutions` を空にした。
- 移したもの: モデルの表 (`ImageUpscaleModelSpec`・`IMAGE_UPSCALE_MODELS`、`native_model_name` を持つ) とプログラムの既定の場所 (`DEFAULT_BINARY`) は、AI-Router だけが読むので `router/src/upscale_models.rs` に。`ai-contract` の `image_upscale` には、RAG-System も読む出力の形式 (`IMAGE_UPSCALE_OUTPUT_FORMAT`) だけが残り、rag-core の `image_upscale` は、その再エクスポートと、渡せる拡張子 (形式の表の `upscale_in`) だけになった。
- 試験: `an_upscale_is_offered_with_the_models_the_router_lists` (AI-Router の答えを変えると、選択肢・既定が変わる。モデルが空・`upscale` が無いときは出さない)・`the_model_is_one_the_router_lists` (`choose_model`)・`the_engines_are_asked_with_the_capabilities_and_kept_while_the_router_is_slow` に `upscale` を足した (偽の AI-Router の HTTP で、届いた答えが残る・404 で空になる)・`an_upscale_is_offered_while_the_router_has_an_upscaler_that_answers` に「モデルが空」「engines を言わない」を足した。確かめた: `cargo test` (fs 1,504・router 324・rag-core 511 ほか)・clippy 0 件・`scripts/check-settings-registry.sh`。

### 1-g (済み). `fs` はハーネスに頼らない

- `fs` の `Cargo.toml` から `ai-harness` を外した (dependency も dev-dependency も 0。`cargo tree -p fs | grep ai-harness` は空)。
- 消したもの: `ai_chat/loop_tests/` (全部)・`ai_chat/loop_entry.rs`・`ServerChat` の試験用の `core`・`Deref`・`ServerHosts`・`NoCodeFiles`・`ServerImages`・`impl Reachability for Liveness`・`ChatRequest::host_tools`・`ServerState` の試験用の `core`・`deployment_env.rs` の `EnvDeployment` (ハーネスのターンの設定を環境から読んでいた。残したのは、カードの期限・直接の画像の許可と上限の 3 つの環境変数の読みだけ)・モデルの題付けの試験専用のコード。
- 件数: `cargo test --workspace` 2,473 件 (基準 2,466 件)。fs の試験が減った分は harness へ移り (台帳)、モデルの題付けの試験 2 件と `a_turn_on_a_bundle_records…` の 1 件は、仕組みが本番に無かったので仕組みごと消した。
- 最終の台帳は上の表。`loop_tests/` に 124 件あった試験は、harness へ 100 件ほど・host-contract へ 1 件・fs の本来の置き場へ書き直し・消したものは理由つき、のどれかになっている。

### 1-g (一部). `ServerChat` の本番は `ChatContext` を持たない

- 本番の `ServerChat` は、設定 (`settings`)・カードの置き場 (`pending`: `SqlitePending`)・会話のファイルの置き場 (`chat_files`: `PoolChatFiles`)・`liveness`・`app`・`chat` を直に持つ。ハーネスのループを `fs` で動かす入口の `ChatContext` (`core`)・`Deref`・`with_core`・`over`・`core()` と、それを作るための `ServerHosts`・`NoCodeFiles`・`ServerImages`・`impl CurrentSettings for SettingsStore` は、**`#[cfg(test)]` だけ**にした (残っている `fs_host` の試験が、ループを通して `FsHost` を確かめているため。1-f の担当が `HostTools` の口を直に呼ぶ形に書き直したら消す)。
- `ServerState` (`chat`) の `core: Arc<ChatState>` も試験だけ。本番が使っていた `operation_runs` は `ServerState` の欄 (`Arc<OperationRuns>`、harness の `ChatState` と同じ物を試験で共有) に、カードの期限は `deployment_env::pending_ttl_secs` に。
- harness に、ループの外から使える入口を足した: `chat_lookup::resolve_in(&dyn ChatFiles, …)`・`pending::take_pending_in(&dyn PendingStore, ttl, …)` (今までの `resolve`・`take_pending_operation` はこれに任せる)。`fs` の本番 (`fs_host`・`router_cards`) はこちらを呼ぶ。
- 残っている本番の読み (`Offer`・`Reachability`・`ENV_DEPLOYMENT`) は、`fs_host`・`status_payload` が `ToolSpec` の枠組みを読むからで、1-f の担当が道具の表を `HostToolSpec` だけの形にしたあとで消せる (`deployment_env.rs` の `EnvDeployment` と `server_ports.rs` の `impl Reachability for Liveness`・`liveness.rs` の `impl RowLiveness for Liveness`)。

### 1-f (2 回目). `fs` の本番が `ai_harness` を読まなくなった

`grep -rn "ai_harness" apps/backend-rs/src | grep -v "loop_tests\|#\[cfg(test)\]"` が挙げるのは `ai_chat/deployment_env.rs` (1-g の持ち物。ループを fs で動かす試験の入口の `EnvDeployment`) だけになった。`ai_chat/mod.rs` の `use ai_harness::*` は `#[cfg(test)]` の 1 行だけで、本番は `ai_host_contract` を読む (`Cargo.toml` の `ai-harness` を外すのは `deployment_env.rs` が消えてから)。

**型の持ち主** (基準: RAG-System が画面や保存で読むもの・呼び手の取り決め → `ai-host-contract`。ループの内部 → harness。読む理由が無いものは消した)。harness は `pub use` で今のパスを保つ。

| 何 | 元 | 今 | 理由 |
| --- | --- | --- | --- |
| `HOST_CALL_FIELD`・`EVENT_FIELDS`・`HOST_TOOL_KIND`・`approved_outcome` (+`failure`・`broke_the_contract`) | `harness/host_tools.rs` | `host-contract/contract.rs` | カードの `fields` に載る名前と、`Execute` の答えをカードの結果にする読み方。呼び手とターンが同じに言う |
| `args` の読み取り (`field_str`・`as_usize`・`parse_string_list` ほか)・カードの操作の組み立て (`pending_operation`・`set_pending_*`) | `harness/args.rs` | `host-contract/args.rs` | ツールを書く側の道具。`ToolResult::pending` に渡す形 |
| `tool_def`・`object_schema` | `harness/schema.rs` | `host-contract/schema.rs` | 同じ |
| `Question`・`QuestionOption`・`Pick`・`QuestionAnswer`・`OperationFollowUpRequest` | `harness/ask_user.rs`・`followup.rs` | `host-contract/answers.rs` | 画面が送り、アプリが保つ形 (`turn.generated.ts` に出る) |
| `PREFIX`・`reference`・`ChatFile`・`bare_id`・`reference_id`・`is_file`・`resolve_chat_file`・`FileRow`・`ListedFile`・`Maker`・`StagedFile`・`ImageCopy`・`TurnRecord`・`ChatFiles` (trait) | `harness/ports.rs`・`chat_lookup.rs`・`turn_loop.rs` | `host-contract/chat_files.rs` | 会話のファイルの名前の付け方と行。呼び手のツールも AI-Router のツールも同じに名指す。`resolve` は `&dyn ChatFiles` を受けるので、どちらの側も同じ 1 つ |
| `CAMERA_FRAME_MIME` | `harness/ports.rs` | `host-contract/wire.rs` (`CameraWords` のとなり) | 会話の行に残る印の MIME |
| `MAX_PENDING_OPERATIONS_PER_USER` | `harness/pending.rs` | `host-contract/limits.rs` | カードを保つ側の上限の既定 |
| `user_instructions_section`・`USER_INSTRUCTIONS_OPEN/CLOSE`・`image_description_prompt` | `harness/prompt.rs`・`language.rs` | `host-contract/text.rs` | 設定の画面が見せる文と、アプリが視覚モデルに聞く文。ターンに載る文と同じ 1 つ (`ChatPhrases::image_description_prompt` はここを呼ぶ) |
| `read_capped` (ファイルを上限付きで読む) | `harness/args.rs` | `rag_core::util::read_capped_path` | 基盤。harness の `args::read_capped` は別名 |

**消したもの・置き換えたもの** (fs の本番が読む理由が無かった):

- `run_turn_bound` と `SessionAlive` (harness): ループの外でこれを読む所は fs に無く、task-local を包むだけだった。`SessionAlive` は `runtime.rs` の型になり、**呼び手のツールの呼び出しごとに「ターンを始めた session がまだあるか」を見る** (`router_turn::spawn_call`。無ければ止める印を立てて答えない)。以前は包むだけで誰も読まなかった見張り (SD-42: 失効は誰にも知らされない) が、ここで初めて効く。**挙動の変更**: 呼び出しごとの確認が増えた。
- `ServerState` の `operation_runs` (ハーネスの `OperationRuns`): 本番が読むのは「クリックで実行が失敗した」文だけなので、`FailedClicks` (`router_cards.rs`。1 時間・1 人 200 件) にした。ハーネスの `operation_runs` は試験の `ChatState` の中にだけ残る。
- `take_pending_operation`・`state.pending` の `PendingStore`: `SqlitePending` の `put`/`take` を fs の普通のメソッドにし、ハーネスの `PendingStore` の実装は試験専用に (`server_ports.rs`)。`router_cards` は `state.pending` を直に呼ぶ。
- `ChatSessionState` (ターンが会話に残すもの): `TurnResult` (`persistence.rs`) を fs が持つ。試験では `From<&ChatSessionState>`。
- `Reachability` の `Liveness` への実装 (`server_ports.rs`) は試験専用に。

**道具の表を `HostToolSpec` だけの形に** (`fs_host.rs`・`host_schema.rs`): `ToolSpec`・`Offer`・`Switch`・`Detail`・`Sources`・`row(...)` を使うのをやめた。

- 道具ごとの事実は `FileToolFacts` (名前・provider・`Role` (`Reads`/`EditsText`/`ChangesFiles`/`Shows`)・設定のスイッチ・`defer`・`tracked`・プロンプトの案内)。`FileTool::host_spec()` が `HostToolSpec` (approval・reads・preview・defer・`target_args`・`family`) を作り、`FileTool::refusal(&Settings)` が「管理者が切った」「方針で使えない」を言う (文は同じ)。定義 (`host_defs`) は `&Offer` を受けなくなった (どの定義も読んでいなかった)。
- ターンに渡すアプリの規則は `router_turn::app_rules` が `base_rules()` と、出している道具の案内で作る (`AppRules`。`AppPrompt` のうちループだけが読む欄は `loop_entry` へ)。
- **ループを fs で動かす試験の入口** (`own_hosts`・`own_specs`・`own_index`・`run_in_process`・`local_host`・`app_prompt`、道具の「カードの説明の引数・ソースの扱い・ガードが外す引数・変える場所」というループだけの事実) は `loop_entry.rs` に出した。`#[cfg(test)]` の中で、`ServerChat` の `ChatContext` と一緒に消える。
- `FsHost` の振る舞い (preview/execute・確認待ち・読む強制・バックアップ・`edit_match`・`write_file_destination`・`operation_ref`・カードの `kind`/`body`/`guide`) は触っていない。

**`chatTools` の持ち主の分け方** (chat-ui の使い方を読んで決めた): 画面が `CHAT_TOOLS` を読むのは、`ToolTraceView` (呼び出しの行のアイコン = `class`、進み具合の棒 = `job`、コードの出力 = `class === 'code'`、動画のコマ = `class === 'read'`)・`traceTimeline` (`job` のある行は畳まない・`chat.tools.<名前>` の訳の鍵) と、frontend-web の `ragCardKinds` (操作のカードの種類 = ツール名の一覧)。

- AI-Router の側 (`apps/ai-types/src/chatTools.generated.ts`) は、型 (`ToolClass`・`ToolJob`・`ToolProvider`・`ChatToolInfo`) と、**AI-Router のツール (ハーネスの組み込み 8 つと、ルーターが動かす 13) だけ**。書く試験は `router/src/turns/wire.rs` の `the_frontend_table_of_the_chat_tools_is_generated` (ハーネスの `Tool::ALL` の行と、ルーターのツールの手書きの表)。
- RAG-System の側 (`apps/frontend-web/src/types/fileTools.generated.ts`、`FILE_TOOLS`) は、ファイルのツール 17 本の `class`・`provider`。書く試験は fs の `fs_host::tests::the_frontend_table_of_the_files_tools_is_generated`。`ChatToolInfo` の型は ai-types のものを読む。
- chat-ui は **`ChatHost.tools` (アプリが出すツールの表)** で受ける (F1 の `ChatHost`)。`toolInfo(name, tools)` が「アプリのツール、無ければ AI-Router の `CHAT_TOOLS`」を引く。`standaloneChatHost` は `tools: {}`、frontend-web は `useRagChatHost` が `FILE_TOOLS` を渡す。画面の見た目と振る舞いは変わらない (frontend-web の vitest・chat-ui の vitest が通る)。
- 訳 (`chat.tools.read_file` ほか、ファイルのツール 17 本の ja/en) は今は chat-ui の `locales` にある。chat-ui の試験は AI-Router のツールの訳だけを見て、**ファイルのツールの訳は frontend-web の `fileTools.test.ts` が見る** (`FILE_TOOLS` の全部が両言語に訳を持つ)。訳の置き場そのものを RAG-System の側へ動かすのは、画面の配り方 (決めること (4)) と一緒に決める (**残り**)。
- `aiTypesPackage.test.ts` は変えていない (`exports` は同じ 7 つ。`fileTools.generated.ts` は `ai-types` の生成物と同じ名前を持たないので、写しの検査に触れない)。

### 1-h. ハーネスの設定は harness の型 (`TurnSettings`)、rag-core の `Settings` に AI-Router の行は無い

- harness に `turn_settings.rs` を足した: `TurnSettings` (モデルの行の表・束・割り当て・ツールの方針・フルアクセスの可否・コードの実行と HTTP リクエストの可否・許す先・枠の待ち秒数・並列の数) と、試験の道具の `TurnSettingsLayer` (欄ごとの `Option`)。`llm_models()`・`chat_default_bundle()`・`family_rows()`・`validate()` は `rag_core::settings::Settings` から移した。`CurrentSettings`・`Offer`・`testing::MemorySettings` はこの型を読む。router の `turns::settings::turn_settings` が `[turns]`・表・トークンの方針から作る (今までは `Settings` に詰めていた)。router の `TurnSettings` (今の設定を持つ入れ物) は `RunSettings` に改名した。
- rag-core の `Settings` から 8 行を消した: `ai_endpoints`・`ai_model_bundles`・`code_sandbox_enabled`・`ai_chat_http_request_enabled`・`ai_chat_http_allow_hosts`・`ai_llm_slot_wait_seconds`・`ai_chat_max_parallel_reads`・`ai_chat_max_parallel_subagents`。`Kind::Carried` もなくした (行が無い)。`ai_assignments` (用途 → モデル id)・`ai_tool_policy`・`ai_chat_full_access_enabled` は RAG-System の設定そのものなので残る (RAG-System が `FsHost` の拒否と、AI-Router のターンの `builtin` の絞り込みに読む)。
- fs: `api/dub.rs` の試験・`api/config.rs` の `changed("ai_endpoints")` を消した。
- セットアップの表: ハーネスの設定を環境から読んでいた 30 行 (`AI_AGENT_MAX_STEPS`・`AI_CHAT_TRACE_*`・`AI_MCP_*`・`AI_WEB_SEARCH_ENABLED`・`FS_CODE_SANDBOX_*`・`SEARXNG_TIMEOUT_SECONDS`・`SEARXNG_USER_AGENT`・`AI_CHAT_LLM_TITLES`・`AI_SUBAGENT_MAX_STEPS`) を `setup/host/10-settings.sh` から消した (`EnvDeployment` が消えて、RAG-System はどれも読まない)。許可リストの運び役の 8 名も消した。`docs/settings-reference.toml` は `./async-setup.sh settings --toml` で作り直し、`docs/AI_Chat.md`・`ai-features.md`・`ai-router.md` の名前は AI-Router の設定ファイルのキー (`[harness]`・`[turns]`・`[harness.sandbox]`) か「AI-Router の行・束の表」に言い換えた。
- 生成物: `frontend-web/src/types/settings.generated.ts` は、消えた行の型を持たなくなり、読み込む型 (`AiEndpoint`・`ModelBundle`) も外した。
- 試験: `bundles_are_a_setting_the_chat_default_may_name` を harness の `turn_settings::tests` へ (`TurnSettings` で)。`the_parallel_limits_of_the_chat_are_checked` と `a_carried_row_is_not_read_from_the_environment` は、行が無くなったので消した (数の範囲は router の `the_turns_numbers_reach_the_harness_inside_its_limits` が持つ)。`secrets_are_not_shown…` は AI の行の部分だけ外した。

### `router_turn::spawn_call` の「ターンを始めたサインインが残っているか」の確認

調整役の決め (2026-11-02): 採る。確かめたこと: 見ているのは `bind_turn_to_session` の `alive` で、ターンを始めたときの**サインイン** (`TurnBinding::Session` は利用者のログインの一つ、`NoAuth` はサインインなしの運用) が今も有効かどうか。SSE の読み手 (`live_turns` の relay) は見ていない。試験 `runtime::session_hold_tests::the_turn_is_held_by_the_sign_in_and_not_by_the_stream` を足した (読み手が登録されていなくても `alive()` は真のまま、サインインなしの運用が終わると偽)。**dev の実物** (使い捨ての会話で、途中で接続を切って `stream?after=` でつなぎ直す) での確認は**未**。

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

| `host_tools::*` 10 件 | harness の `host_tools::tests` (同じ名前)。サーバーの駆動役の代わりに `testing::drive` (`turn_loop::run_turn` を入口に、方針・答えたカードのフォローアップ・呼び手のツールの登録・閉じの出来事を行う) と `testing::click_card` (カードの 1 回の実行・実行の記録・失敗時の戻し)。会話の「読んだ」の旗は `outcome.ctx.has_read` で確かめた |
| `ask_user::a_question_waits_for_the_answer_and_the_answer_reaches_the_model`・`a_question_right_after_a_retryable_failure_is_sent_back_once` | harness の `ask_user::tests` (同じ名前)。`drive`・`FakeFiles` を使う。会話の記録に答えを残す確認 (`operation_status`・`question_answers`・履歴) は fs のストアの性質なので外した (`persistence` の試験が持つ) |
| `ask_user::a_place_is_looked_up_again_as_the_user` | fs の `ai_chat::turn_context::place_tests` (`place_in_storage` は fs) |
| `llm_calls::*` 13 件 (`chat_once_tests` 5・`image_row_tests` 4・`bundle_tests::a_turn_on_a_bundle_runs_on_the_member_that_can_take_it`・`slot_tests` 3) | harness の `llm_calls::*` (同じ名前)。`AllUp::down` で落ちた行を作る |
| `llm_calls::a_turn_on_a_bundle_records_its_row_and_the_next_goes_on_with_it` | fs の `loop_tests/llm_calls.rs` に 1 件だけ残した (会話のストアの `last_answering_row`・メッセージの行を見る。fs の駆動役 `chat_stream_inner` を通る) |
| `mcp::*` 24 件 (`status_tests`・`card_tests`・`stdio_env_tests`・`connection_tests` の 7 件ほか) | harness の `mcp::server_free_tests::*` (同じ名前)。python の試験用サーバーと `Probe` は `testing::probe` に出して fs の試験と分け合う |
| `mcp::connection_tests` の 3 件 (`a_pictures_and_sounds_of_a_result_are_filed_in_the_conversation`・`a_card_that_is_run_files_the_result_under_its_message`・`a_picture_is_shown_to_a_row_that_takes_images`) | fs の `loop_tests/mcp.rs` に残した (ImageMagick の変換器と fs のプールを使う) |
| `run_code::*` 2 件・`searxng::*` 2 件 | fs の `loop_tests/` に残した (変換器・ストレージ・プールが要る)。`ServerChat` の `ChatContext` を外すときに fs の持ち物の形に書き直す |

| `schema::*` 4 件 (`photo_search_offers_one_name_per_filter`・`write_file_offers_one_location_argument`・`save_and_present_tools_offer_one_location_argument`・`edit_tool_aliases_say_what_they_alias`) | fs の `host_schema::tests` (同じ名前)。`all_definitions(state)` の代わりに `FileTool::definition()` を並べる |
| `tool_spec::the_shown_arguments_are_in_the_schema` | 3 つに割った: harness の `tool_spec::tests` (同じ名前。組み込みの 8 ツール)・fs の `loop_entry::tests` (同じ名前。ループ専用の事実 = カードの説明の引数がスキーマにある)・fs の `fs_host::tests::every_tool_is_offered_with_a_schema_that_holds_what_it_asks` (`HostToolSpec` の `required`・`target_args` がスキーマにある) |
| `tool_spec::the_policy_takes_a_provider_or_a_tool_out_of_the_offer`・`the_switch_comes_before_the_policy` | harness の `tool_spec::tests` (同じ名前。`run_code`・`http_request`・`task`・`tool_search` ほか組み込み) と fs の `fs_host::tests` (同じ名前。`builtin:files`・`builtin:photos`・`photo_search` のスイッチ) に割った |
| `tool_spec::the_frontend_types_are_generated_from_the_tools` | 2 つに割った: router の `turns::wire::tests::the_frontend_table_of_the_chat_tools_is_generated` (`chatTools.generated.ts` = AI-Router のツール)・fs の `fs_host::tests::the_frontend_table_of_the_files_tools_is_generated` (`fileTools.generated.ts` = ファイルのツール) |
| `tool_spec::the_prompt_guides_the_tools_offered` | harness の `prompt::tests::the_prompt_guides_the_tools_offered` (組み込みの `todo_write`・遅延の `run_code` の案内。出したものだけ)・fs の `fs_host::tests::the_rules_guide_the_tools_offered` (ターンに渡す `app_rules` に、出しているファイルのツールの案内だけが載る) |

件数: `ai_chat/` の試験は 196 → 198 (消した 9 = `schema` 4 + `tool_spec` 5、足した 11 = `host_schema` 4・`fs_host` 5・`loop_entry` 2)、harness は 169 → 173、router は 347 → 348 (`chatTools` の生成)。`fs_host`・`fs_helpers`・`operations`・`safety`・`edit_match`・`grep_tool`・`tools`・`text_diff` の試験は 1 件も減っていない。

| `fs_host::tests` の既存 5 件 (ハーネスのループを通っていたもの) | **fs に残し、`HostTools::call` の `Preview`/`Execute` を直に呼ぶ形に書き直した**: `the_app_offers_the_files_tools_with_the_facts_of_the_rows` (「子のツールの選び」の確認は、`reads`・`approval` の事実の確認に替え、子の選び自体は harness の `subagent` の側)・`a_card_of_the_files_is_the_card_the_screen_knows`・`the_apps_answers_carry_what_the_tools_said` は同じ名前で書き直し、`a_child_is_given_the_files_tools_by_what_they_do` は最初の試験に併せ、`a_turn_changes_the_files_through_the_app` は `a_change_of_the_files_is_a_card_and_the_click_makes_it` に (カードが止める・「常に許可」・ターンの続きはループの振る舞いで、harness の `host_tools::tests` (`full_access_and_always_allow_run_the_card_inside_the_turn` ほか) が持つ)。`FileTool` の名前が harness の組み込みの名前と重ならない確認は、fs から harness を読めないので外した (呼び手のツールが組み込みの名前を取ると AI-Router がターンの始まりで断る: harness の `HostToolError::TakenByBuiltin` の試験) |
| `mcp::filing_tests` 4 件 (`a_pictures_and_sounds_of_a_result_are_filed_in_the_conversation`・`a_card_that_is_run_files_the_result_under_its_message`・`a_picture_is_shown_to_a_row_that_takes_images`・`a_sound_is_known_by_its_bytes`) | harness の `mcp::server_free_tests::filing_tests` (同じ名前)。ImageMagick とプールの代わりに `testing::FakeImages` (PNG の見出しを持つものだけを「JPEG」に直し、他は断る) と `MemoryFiles` (バイトを一時のファイルにも置く) |
| `run_code::*` 2 件 | harness の `run_code::figure_tests`・`chat_file_tests` (同じ名前)。`MemoryFiles::make` が会話の中で作られたファイルを持つ |
| `searxng::*` 2 件 | harness の `searxng::tests` (同じ名前)。環境変数 `SEARXNG_URL` の代わりに `FixedDeployment` の検索の欄。サムネイルは `FakeImages` で (WebP の 320x240 への縮小の確認は変換器の性質なので外し、「取って・つなぎ直して・会話に置いた」ことまでを確かめる) |
| `llm_calls::a_turn_on_a_bundle_records_its_row_and_the_next_goes_on_with_it` | **消した**。次のターンが前に答えた行を続ける動作はハーネスのループを fs で動かす駆動役にだけあり、本番 (AI-Router のターン) は行を AI-Router が選ぶ。読み手の無くなった `AiChatStore::last_answering_row` も消した (行を書く `set_message_row` は残る) |
| `persistence::a_model_title_loses_its_quotes_prefix_and_full_stop`・`a_reply_that_is_not_a_title_keeps_the_automatic_one` | **消した**。モデルに会話の題を付けさせる仕組み (`name_first_turn`・`clean_llm_title` ほか) は試験専用のコードで、本番は最初の発言の 1 行目から付ける `auto_title` だけだった。仕組みごと消した |
| `persistence::a_stop_kills_the_program_a_call_waits_on`・`a_call_after_the_stop_does_not_start`・`a_turn_stops_when_its_session_ends` | harness の `turn_stop::tests` (同じ名前)。`only_the_owner_stops_a_turn` は fs に残し、ハーネスの停止を読む 2 行だけ外した |
| `runtime::an_english_turn_is_not_nudged_into_japanese` | harness の `loop_support::reply_language_tests` (同じ名前) |
| `attachments::an_endless_ollama_vision_reply_is_cut_at_the_limit` | harness の `llm_calls::slot_tests::an_endless_ollama_vision_reply_is_cut_at_the_limit` |
| `safety::pending_store_round_trip_enforces_uid_and_consumes`・`unknown_pending_operation_is_rejected` | fs に残し、ストアの口 (`state.pending.put`/`take`) を直に呼ぶ形に書き直した |
| `turn_context::a_place_is_looked_up_again_as_the_user` | `place_in_storage` を直に呼ぶ形に書き直した (質問の組み立ては harness の `ask_user` の試験) |
| `fs_helpers::a_file_over_the_cap_is_refused_before_it_is_read` | fs に残し、`rag_core::util::read_capped_path` を呼ぶ形に |
| `operations::*` の 12 か所ほか (ファイルのツールの安全の試験) | fs に残し、ハーネスの `dispatch_tool` の代わりに、ファイルの道具を直に走らせる試験用の入口 `fs_host::run_file_tool` と `execute_card` を呼ぶ形に |

harness の `guards::the_harness_says_nothing_of_the_app` は、`testing.rs` (試験の作り物の「アプリ」。ファイルの道具の名前を持つ) を走査から外した。

### 1-c の続き. 管理画面の台本を本物で流した (2026-11-02)

使い捨ての `ai_router` (`target/debug/ai_router` の写しをスクラッチ領域の自分のディレクトリに置いた。データ置き場・`router.db`・ポートは台本が一時に作る。トークンは CLI でその `router.db` にだけ作る。終わりは自分の PID だけを止める) と、コンテナの中で `pnpm build` した `dist/` で、`apps/ai-router-admin/e2e/checks.mjs` を流した。**16 の場面が全部通る** (違うトークンと管理でないトークンを断る・サイン・トークンの作成と秘密の扱い・方針・取り消し・自分は取り消せない・表に鍵が出ない・鍵の保存の 3 通り・行の追加・断られる表・束・順番待ち・英語・暗い表示・スマホの幅 4 画面・サインアウト。全場面でページの例外とコンソールのエラーは無い)。後の変更 (theme-init の置き場所) のあとにもう一度流して、同じく通った。

- 道具・台本・アプリの欠陥は見つからなかった。**落ちた 1 回は流し方の罠**: `TMPDIR` をスクラッチ領域の深い所にして流すと、Chrome が起動できない (`chrome did not start`、30 秒 × 3 回待つ)。Chrome が `TMPDIR` の下に作るソケットのパスが長すぎるためとみられる (`TMPDIR` を既定に戻すと通った)。管理画面の台本の README に書いた。
- 同じ試し中に、**HEAD で落ちていた管理画面の試験 2 件**を見つけた: `contract.test.ts` の「サービスの系統」と「LeaseClass」が、1-a で `core/src/ai_services.rs` と `core/src/arbiter/gpu.rs` から `contract/src/` へ動いた型を、古い場所で探していた。読む先を `contract/src/ai_services.rs`・`contract/src/lease.rs` に直した (次の節で一緒に)。
- 最小の例の `check:example` は 15 件で、1 回目に 2 件 (カードの後の再読み込み) が `did not happen in 10000 ms` で落ち、同じ条件で流し直すと 15 件が通った (cargo のビルドが並走していた間のゆらぎ。台本の `waitFor` の上限は 10 秒のまま)。

### 画面側の境界 (「(5) 分けると切れる参照」のうち画面側の 3 件)

**(a) `theme-init.js` の原本は ui-kit。** 画面の起動前に `data-theme` を打つ小さなスクリプトは、2 つのアプリが 1 字違わない写しを `public/` に持ち、管理画面の試験が「frontend-web の側と同じ」を見ていた (原本が別リポジトリの側になる)。原本を `apps/ui-kit/assets/theme-init.js` 1 つにして (`exports` に `./assets/theme-init.js`)、`public/` の 2 つの写しは消した。`apps/frontend-web/vite.config.ts` と `apps/ai-router-admin/vite.config.ts` に `themeInitPlugin` を足した (`chatSimulationPagesPlugin` と同じ流儀: パッケージの `exports` 越しに読み、ビルドでは束に `theme-init.js` を書き、dev ではサーバーが返す)。ページは今までどおり `/theme-init.js` (管理画面は `/ui/theme-init.js`) を普通の blocking の `<script src>` で読む。**インラインのスクリプトは足していない** (CSP は変えない)。

- 管理画面の dev サーバーは、プラグインの middleware がベースを剥がす前の URL を見るので、`${config.base}theme-init.js` で照合する (最初に `/theme-init.js` で照合して、SPA の HTML が返った。実際に dev サーバーを起こして直した)。
- 試験: 「スクリプトの表が `theme.ts` と同じ」は原本の持ち主の試験へ移した (`ui-kit/src/theme/__tests__/themeInit.test.ts`、5 件)。frontend-web の `themeBootstrap.test.ts` は、「ui-kit の原本を `exports` 越しに読む・`public/` に写しが無い・`index.html` が `<head>` で普通のスクリプトとして読む・インラインのスクリプトが無い」だけを見る (2 件)。管理画面の `shared.test.ts` は、同じ原本を読んでいること (`vite.config.ts` が同じ名前で解く・`public/` に写しが無い・`index.html` の読み方) を見る。
- 確かめた: コンテナの `pnpm build` の `dist/theme-init.js` と、frontend-web の `e2e/build.sh WORKTREE` の `dist/theme-init.js` が、原本と同一 (`cmp`)。管理画面と frontend-web の dev サーバーを起こして `/ui/theme-init.js`・`/theme-init.js` が原本と同一で返る (どちらも自分の PID だけを止めた)。frontend-web の e2e `simulation` の台本 (束を配る道) が通る。

**(b) Rust のソースを読む検査は、読む先のリポジトリに置く。** `backendSource` を使っていた 3 つの場所 (frontend-web・chat-ui・管理画面) を洗った (`grep -rn "backendSource\|backend-rs" apps/{chat-ui,ui-kit,ai-types,ai-router-admin,ai-router-sdk-ts,example-minimal-chat,e2e-kit}` と frontend-web)。

| 検査 | 読む Rust | どちらのリポジトリのものか | 今の置き場 |
| --- | --- | --- | --- |
| chat-ui の `simulationHtml.test.ts` (`harness/src/simulation.rs`)・`cardPreview.test.ts` (`harness/src/mcp.rs`) | harness | AI-Router | ui-kit の `routerSource` (`AI_ROUTER_SOURCE_DIR`) |
| 管理画面の `contract.test.ts` (`router/src/*`・`contract/src/ai_services.rs`・`contract/src/lease.rs`) | router・contract | AI-Router | 同じ `routerSource` |
| frontend-web の `batchCopy.test.ts` (`src/api/files.rs`)・`serverThumbnailExtensions.test.ts` (`core/src/media_types.rs`)・`apiRoutes.contract.test.ts` (`src/` の全部) | fs・rag-core | RAG-System | frontend-web の `src/__tests__/backendSource.ts` の `backendSource`・`backendSources` (`RAG_BACKEND_SOURCE_DIR`) |

- ui-kit の `testing/backendSource` は `testing/routerSource` (`routerSource`) に名前を変えた。「AI-Router の Rust だけを読む」ことが名前に出る。frontend-web が読んでいた 2 件は frontend-web の持ち物に動かし、`apiRoutes.contract.test.ts` が自分で持っていた `backend-rs/src` の位置も同じ 1 か所 (`backendSources('src')`) にまとめた。
- **根は、どちらも「そのアプリのとなりの `apps/backend-rs`」が既定で、リポジトリを分けた後でも同じパスで通る**: AI-Router のリポジトリは `filter-repo` でパスを保つので `apps/ui-kit/../backend-rs` が AI-Router の workspace、RAG-System は `apps/frontend-web/../backend-rs` が RAG-System の workspace (AI-Router の部分が外れた後)。環境変数は別の場所に置くとき用に 1 つずつ (`AI_ROUTER_SOURCE_DIR`・`RAG_BACKEND_SOURCE_DIR`)。分ける前は 2 つが同じ木で同じ `apps/backend-rs` を指す。
- ui-kit の `fileExtensions.ts` の `SERVER_THUMBNAIL_EXTENSIONS` は RAG-System の `media_types.rs` の写しで、それを見張る試験は frontend-web にある (ui-kit のパッケージの値を RAG-System の Rust と突き合わせる。パッケージ越しなので分けた後も通る)。コメントを「RAG-System の backend の `core/src/media_types.rs`」と正した。
- **残る (この段では動かさない)**: chat-ui の `packageBoundary.test.ts` は Rust を読まず、`apps/` の下の ui-kit・chat-ui・ai-types のソースを読むだけで、AI-Router のリポジトリの中で完結する。frontend-web の試験のうち、**となりのパッケージのソースを相対パスで読むもの**が約 30 ある (`__tests__/sourceRoots.ts` の `kitDir`・`chatDir`・`cssModuleClasses`・`chatMount`・`aiTypesPackage`・`translationKeys`・`style/*` ほか)。分けた後は ui-kit・chat-ui・ai-types が `node_modules` のパッケージになるので、読む先が変わる。「パッケージの規約の検査は持ち主 (AI-Router) へ移す」か「`createRequire().resolve('@rag-system/ui-kit/package.json')` で位置を引く」かは、配り方 (決めること (4)) と一緒に決める。`apps/frontend-web/vite.config.ts` の `kitRoot` (`../ui-kit/`、Mermaid の枠の組み立て) も同じ。

**(c) `frontend-web` を名指していた所。** 1 つずつ読んだ結果:

| 場所 | 中身 | 直したこと |
| --- | --- | --- |
| `ui-kit/eslint-rules.js`・3 つの `eslint.config.js` (ui-kit・chat-ui・管理画面) | 「RAG-System の web app の規則に合わせた」という説明のコメントだけ (パス・別名・import は無い。`@rag-system/ui-kit/eslint-rules` は ui-kit のもの) | 文言を「RAG-System の web app の `eslint.config.js` にあるものと同じ規則。ここは何も import しない」に |
| `ai-router-admin/public/theme-init.js` | 写し (上の (a)) | 消した |
| `ai-router-admin/src/shared.test.ts` | 原本を frontend-web の `public/` で見ていた (上の (a)) | ui-kit の原本を見る形に |
| `ai-router-admin/src/api/itemBody.ts` | メッセージの `apps/backend-rs/…` (AI-Router の workspace の道) | `routerSource` の道だと分かる文言に |
| `ui-kit/src/shortcuts/registry.ts`・`shortcuts/__tests__/testRows.ts`・`styles/global.css` | 「frontend-web の `shortcuts/appShortcuts.ts`」「`apps/frontend-web/src/global.css`」の説明 | 「RAG-System の web app が `shortcuts/appShortcuts.ts` でそうしている」のような説明に (道は書かない) |
| `ui-kit/src/utils/fileExtensions.ts` | `apps/backend-rs/core/src/media_types.rs` の道 (RAG-System の Rust) | RAG-System の backend のものと分かる文言に |
| `chat-ui/README.md`・`example-minimal-chat` の README ほか | RAG-System の組み立て方の**例** (frontend-web の `vite.config.ts` の `chatSimulationPagesPlugin` ほか) | 説明の例としてそのまま (分けた後も「RAG-System の例」として読める) |

### 1-k. ずれの恐れがある写しの洗い出しと、同じ内容であることを見る試験 (2026-11-02)

全ファイルを 5 行の窓 (空白を畳み、コメントと `use`/`import` を除く) でハッシュし、AI-Router 側 (`router/`・`harness/`・`host-contract/`・`contract/`・`ai-router-admin`・`chat-ui`・`ui-kit`・`e2e-kit` ほか) と RAG-System 側 (`src/`・`core/`・`frontend-web`・`scripts/`・`setup/`) で同じ窓を持つファイルの組を数えた。出た組は次の表にした (`loop_tests/` の中の写しは、1-g の振り分けが済むと harness の側だけになるので表に入れない)。分けた後は 2 つのリポジトリが相手のファイルを読めないので、**同じ内容であることを見る試験を、両側に同じ形で足した** (相手のファイルを読まない。同じ事例・同じ指紋を両方の試験に書き、片方だけを変えると片方の試験が落ちる)。

### 1-l. `chat.tools.*` の 17 本の訳を frontend-web へ (2026-11-02)

RAG-System のファイル道具 17 本 (`read_file`・`edit_file`・`move_file` ほか) の表示名は、chat-ui の `locales` にあった。chat-ui は AI-Router のリポジトリへ移るので、RAG-System の道具の名前を持たせない。

- `ChatHost.tools` の各行 (`ChatHostTool`) が `labels` (`ja`・`en`) を持てる形にした。chat-ui は `toolLabel(tool, tools, language, t)` で引く。呼び手の表に行があればその `labels`、無ければ AI-Router 自身の道具 (`CHAT_TOOLS`) の訳 `chat.tools.<名前>`、どちらも無ければ `null` (呼び元は `trace.label` か道具の名前に落とす)。
- 17 本の訳は frontend-web の `RagSystemChat/fileToolLabels.ts` (`FILE_TOOL_LABELS`・`RAG_CHAT_TOOLS`) に移し、`useRagChatHost` が `tools: RAG_CHAT_TOOLS` で渡す。chat-ui の `ja.json`・`en.json` からは 17 本を消した。
- 試験: chat-ui の `traceTimeline.test.ts` (`toolLabel`)・frontend-web の `fileTools.test.ts` (2 言語の訳・`RAG_CHAT_TOOLS` が訳を運ぶ・`CHAT_TOOLS` と重ならない)。
- 見た目は変えない。確かめ: chat-ui の vitest 310・frontend-web の vitest 1,814・tsc (chat-ui・frontend-web・ui-kit)・chat-ui の ESLint・`pnpm check:example` (chat-ui 8/8・最小の例 15/15)・frontend-web の e2e `checks.mjs` の chat (`give-back` は 1 回だけ落ちて、再実行で前後とも通った。待ちの揺れ)・`screens.mjs` の `ch-*` 23 場面 (暗い配色) の前後比較 (HEAD の build と作業ツリーの build) は、全要素の計算済みスタイルが一致した。差が出たのは `ch-embedded`・`ch-question-mobile` の独自スクロールバーのつまみ (`ui-oscroll-thumb`) の位置だけで、同じ build を 2 回撮った間 (before と before2) にも同じ差が出るので、撮るたびの揺れである。
- あわせて `rag-core` の `source_scan.rs` の `rust_sources_all` を、あるディレクトリ (`src`・`core/src`・`contract/src`) だけ歩く形にした。`fs` の無い AI-Router のリポジトリで、`rag-core` の番人が通るため。

## 状態

D2 は**途中**。リポジトリ (`ai-router`) は**まだ作っていない・何も push していない** (段 1 が済むまで 2 以降に進まないと決めたため)。このリポジトリの main は壊れておらず、段 1 の各コミットは `cargo test --workspace`・clippy が通る。

済み: 段 0・段 1 の 1-a〜1-c。残りの段 1 (1-d〜1-i) と、決めてほしいこと A・B・C は、[ai-router-remaining-2026-11-02.md](../plan/open/ai-router-remaining-2026-11-02.md) の「段 1 の進み具合」にある。段 2 以降の手順は同じ文書の「手順」のとおりで、ここまでで変わったのは次の点だけ: 移すものの一覧に `apps/backend-rs/contract/` と `apps/e2e-kit/` を足す・`music_score`・`gpu_inventory`・`text_tokens` は移さない (router が読まない)。

## ずれの恐れがある写し

片方を直したら、もう片方も直す。「試験」の列は、両側に足した、同じ内容であることを見る試験。

| 片方 | もう片方 | 何の写しか | 試験 (両方に同じ形) |
| --- | --- | --- | --- |
| `apps/backend-rs/router/client/src/body.rs` (AI-Router。`ai-router-client` の一部で、RAG-System が git の依存で取る) | `apps/backend-rs/core/src/http.rs` の `read_capped`・`read_text_capped`・`read_json_as_capped`・`join_url`・`body_too_large` (rag-core。分けた後は AI-Router の rag-core の写しにもある) | 上限付きの本文の読み取り。クライアントは rag-core に頼らない (RAG-System が 2 つの `rag-core` を連れてこない) ための写し | `a_capped_read_keeps_to_its_limit_and_says_so` が両方の `mod tests` にある (上限の内・ちょうど・超え・0・JSON の Content-Length での断り・`join_url`) |
| `apps/e2e-kit/chrome.mjs` (AI-Router。chat-ui・管理画面・最小の例の台本が読む) | `apps/frontend-web/e2e/lib.mjs` の汎用の半分 (`mockApi`・`makeInodes`・既定のシェルは frontend-web だけ) | headless Chrome を DevTools で動かす道具 (`launch`・`evaluate`・`waitFor`・`byText`・`click`・`stepper` ほか 25 個) | 25 個の宣言の文面の指紋 (`ff5345c40dea3a76`) を両方の試験に書く: `ai-router-admin/src/e2eKitCopy.test.ts`・`frontend-web/src/__tests__/e2eLibCopy.test.ts`。片方の宣言を変えると、その試験が落ちる。両方へ同じ変更を入れ、指紋を 2 か所で更新する |
| `apps/chat-ui/src/__tests__/sourceGraph.ts` の `specifiersOfText` (AI-Router。パッケージの境界の試験が使う) | `apps/frontend-web/src/__tests__/sourceImports.ts` の `specifiersOfText` | TypeScript のソースが名指すモジュールの読み取り (`import`・`export … from`・`import()`・`require`・`import type`・`vi.mock` 系) | 同じ 12 形の入力と同じ答えの事例: `chat-ui/src/__tests__/sourceGraphCopy.test.ts`・`frontend-web/src/__tests__/sourceImportsCopy.test.ts` |
| `apps/backend-rs/router/src/speech_text.rs` の `parse`・`seconds` (`join` と `pieces` はこちらだけ) | `apps/backend-rs/src/services/speech/wav.rs` の `parse`・`seconds` | PCM の WAV のヘッダーの読み取り (長さ・サンプルの取り出し) | 新しい試験は足していない。**同じ試験が両方に元からある** (`a_data_chunk_that_claims_more_than_there_is_gives_what_is_there`・長さと不正な WAV の断り)。RAG-System の側が `seconds` だけを使うので、本来は `ai-contract` か AI-Router の返答に長さを持たせて、この写しを消せる (持ち越し) |
| `apps/backend-rs/router/src/db.rs` の `PRAGMAS` | `apps/backend-rs/src/stores/db.rs` の `CONNECTION_PRAGMAS` | SQLite の接続に必ず当てる PRAGMA (`foreign_keys`・`busy_timeout`・`synchronous`)。後者は `cache_size` が増える | 足していない (値が違ってよい。ここで同じにすると片方の事情を縛る)。**この PRAGMA の 3 行を変えるときは両方を見る**という注意だけ |

値の写し (片方の表をもう片方の試験が相手の Rust と突き合わせるもの) は、持ち主の試験が見張っており、分けた後も通る形になっている: `ui-kit` の `theme-init.js` の表 (ui-kit の試験)・`SERVER_THUMBNAIL_EXTENSIONS` (frontend-web の試験が RAG-System の Rust と)・管理画面の `ROUTE_PATTERNS`・方針の欄・系統・`LeaseClass` (管理画面の試験が AI-Router の Rust と)・チャットの `SECRET_KEY_WORDS`・`SIMULATION_MAX_CHARS` (chat-ui の試験が harness の Rust と)・`apps/ai-types` の生成物 (Rust の試験が書く)。

**これから生まれる写し** (段 2 以降。D2 の手順の決めること (3)): `rag-core` の基盤 (`env`・`http`・`process`・`scratch`・`converter*`・`ffmpeg`・`media_types`・`language`・`config` ほか) は、移したあと 2 つのリポジトリで別々に直される。上の `http` はその最初の例で、事例を両方の試験に持つ形にした。基盤を写すとき、ずれて困るもの (`converter`・`scratch`・`http`) は、同じ形の試験を 1 つずつ足すか、共通のクレートにする。

