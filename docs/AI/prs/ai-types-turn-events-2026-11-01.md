# ターンの出来事と呼び手の本文の型を TS に生成し、チャットの手書きの読みを替えた (段 F6h、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/open/ai-router-2026-11-01.md) の F6h。見つけたのは [ai-types-package-2026-11-01.md](ai-types-package-2026-11-01.md) (F6g) の「残り」。
前の段は F6g と、R6 の [ai-router-turn-api-2026-11-01.md](ai-router-turn-api-2026-11-01.md)。API の使い方は [docs/ai-router.md](../../ai-router.md) の「ターン API」。

**サーバーの挙動は、AI-Router の `host_tool_call` の 1 点を除いて変えていない。** 出来事を `json!` で組んでいた所を、型を作って JSON にする形に替えた。JSON はこれまでと同じ (下の「判断」の 1 点を除く)。

## 何が問題だったか

R6 のターンの出来事 (`turn_end`・`approval_required`・`ask_user`・`host_tool_call`・`files`・`content` ほか) と、呼び手が送る本文 (`POST /v1/turns` の要求・`host-results`・`decisions`・`session-tokens`) は、Rust の側が `json!` で組み、読む側 (チャットの `chatStreamEvents.ts`) は `Record<string, unknown>` を `str()`・`num()`・`bool()` で 1 欄ずつ読んでいた。TS に生成された型が無く、D1 の TS SDK も、読む型が無かった。

画面へ流す出来事 (RAG-System の `TurnDriver`) と AI-Router の出来事は、同じループの出来事 (`thinking`・`tool_start`・`todo` ほか) を別々の名前や形で言っていて、どこが同じでどこが違うかも、どこにも書いていなかった。

## 変えたもの

### Rust

| 何 | どこ |
| --- | --- |
| **ループの出来事の型 `LoopEvent`** (`type` で分かれる enum): `token`・`draft_token`・`thinking`・`tool_draft`・`tool_start`・`assistant_text`・`context`・`todo`・`status`・`subagent_start`・`subagent_done`・`tool_progress`・`session`・`metadata`・`done`。付随の型 `UsageReading`・`CameraWords`。`json_event`・`step_chunk_event`・`context_event` (`events.rs`) は無くなった | `harness/src/wire.rs` |
| **ツールの結果 `ToolResult`** に TS を付けた。`type` は文字列でなく `ToolEventKind` (`tool_result` か `tool_error`)。子のエージェントの印 `agent_id`・`agent_label` を欄にした (`tag_agent` が Value に足していたもの)。結果が運ぶ中身 (`ToolPayload` の 7 つ) の欄は、TS では全部任意の欄として足す | `harness/src/result.rs` |
| 質問の型 `Question`・`QuestionOption`・`Pick`・`QuestionAnswer` に TS を付けた | `harness/src/ask_user.rs` |
| **ルーターの出来事 `TurnEvent`**: `turn_started`・`content`・`host_tool_call`・`approval_required`・`ask_user`・`operation_done`・`files`・`error`・`turn_end`。終わり方 `TurnStatus`・`OperationStatus` | `router/src/turns/wire.rs` |
| 出来事を作る所を、型を通す形にした: ループ側 (`llm_calls`・`agent_step`・`loop_support`・`turn_loop`・`subagent`・`todo_tool`)、ルーター側 (`run.rs`・`remote.rs`・`events.rs` の `card_of` は `ApprovalCard` を返す)、RAG-System の側 (`runtime.rs` の `status`・`token`・`done`、`media.rs` の `tool_progress`・`status`、`persistence.rs` の `session`) | 左のとおり |
| ファイルの JSON に型 `FileObject` (`/v1/files` と `files` の出来事が同じもの) | `router/src/files.rs` |
| 要求・答えの型に TS を付けた: `Input`・`Decision`・`TurnBody` (`request.rs`)、`HostResult` と答え 2 つ `HostResultAnswer`・`StopAnswer` (`api.rs`)、`Narrowing`・`Request`・`Response` (短いトークン。TS の名前は `SessionTokenRequest`・`SessionTokenResponse`) | `router/src/turns/`・`session_tokens.rs` |
| 書き出す試験 `the_frontend_types_are_generated_from_the_turn_wire` が、`settle_generated(GeneratedHome::AiTypes, "turn.generated.ts", …)` で書く。再生成して差が出ないことを同じ試験が見る (`RAG_WRITE_GENERATED=1 cargo test -p ai-router -- the_frontend_types`) | `router/src/turns/wire.rs` |
| `ts-rs` を `ai-router` の dev-dependency に足した (`rag-core`・`ai-harness` と同じ `12.0.1`、feature なし)。`ai-harness` の `ts` feature は、`ai-router` の試験でも付ける | `router/Cargo.toml` |

### TS (`apps/ai-types`)

`exports` に `./turn` を足した (`turn.generated.ts`)。中身は次の 3 つの群。

- **ループが作るもの**: `LoopEvent`・`ToolResult` (= `ToolResultFields` に、payload の欄を全部任意で足したもの)・`ScreenEvent` (= `LoopEvent | ToolResult`、画面へ流す出来事の全部)・`UsageReading`・`CameraWords`・payload の型。
- **AI-Router が流すもの**: `TurnEvent`・`ToolEnd`・`TurnStreamEvent` (= `TurnEvent | ToolEnd | ループの出来事のうちそのまま流れるもの`、`seq` つき)・`FileObject`・`Question` ほか。
- **呼び手が送るもの**: `TurnBody`・`Input`・`Decision`・`HostResult`・`HostResultAnswer`・`StopAnswer`・`Narrowing`・`SessionTokenRequest`・`SessionTokenResponse`。呼び手のツールとカードの型 (`HostToolSpec`・`ApprovalCard`・`HostToolOutcome`・`HostToolCall`) は `hostTools` から読み、写さない。

### TS (チャット)

- `chatStream.ts` の `readChatEvents` は、出来事を `ScreenEvent` で渡す。
- `chatStreamEvents.ts` は、`Record<string, unknown>` と `str`・`num`・`bool`・`nonEmpty` による欄ごとの読みをやめ、欄を型のとおりに読む。`traceItemFromEvent` は `tool_start` の分 (`traceItemFromStart`) と結果の分 (`traceItemFromResult`) に分けた。`upsertSubagent`・`applyMetadata`・`withToolDraft`・`withStatus`・`withEventFilesAndSources` は、出来事の型を受ける。手書きの `CameraWords` は生成された型に替えた。
- サーバーが開けたままにしている欄 (`unknown`: カードの行・ジョブの行・図・検索の画像・根拠・ファイル) は、チャットが描く形に絞る (`records`・`filesOf`・`searchImageOf`・`simulationOf`・`sourcesOf`・`presentedFilesOf`)。この絞りだけは手書きで残る。
- `useChatThread.ts` の `applyStreamPayload` は `ScreenEvent` を `type` で絞って読む。`tool_start` と `tool_result`・`tool_error` は別の分岐にした (前は 1 つの分岐で、`tool_start` のときだけ下書きを外していた)。
- 試験: `chatStreamEvents.test.ts`・`SimulationCard.test.tsx`・`cameraFrame.test.ts` を、型のある出来事で書き直した (「型の違う欄を捨てる」試験は、型がそれを許さなくなったので外した)。

### Rust のファイルを読む試験

B5 で `mcp.rs`・`simulation.rs` が `harness/` に移り、`cardPreview`・`simulationFrame` が読めなくなっていた。

- `cardPreview`: 読む先を `harness/src/mcp.rs` にし、関数の名前も直した (B5 で `is_secret_key` は `is_secret_mcp_key` になっていた)。
- `simulationFrame`: `harness/src/simulation.rs`。
- **Rust を読む試験の置き場を 1 つにした**: `src/__tests__/backendSource.ts` の `backendSource('harness/src/mcp.rs')` (`apps/backend-rs` からの道)。ファイルが無いとき、または空のとき、**どのファイルがどこへ動いたかを名指して落ちる**。`cardPreview`・`simulationFrame`・`batchCopy`・`serverThumbnailExtensions` が使う (前の 2 つは `readFileSync` を直に書いていた)。`apiRoutes.contract` は `src/` の全部の `.rs` を歩き、`backendRoutes.size > 180` で見ているので、そのまま。

## 判断

1. **型は組む側の型にした (JSON を `json!` で組んで型を後から合わせる形にしない)。** 書き出した TS と、実際に流れる JSON が、ずれようがない。出来事を作る所は harness・ルーター・RAG-System の側に十数か所あったが、どれも組み直しで済んだ (JSON の欄の並びだけが変わる)。
2. **画面の出来事と AI-Router の出来事は、型を共有し、名前の違いは残した。** ループが作る出来事 (`thinking`・`tool_draft`・`tool_start`・`assistant_text`・`context`・`todo`・`status`・`subagent_*`) は `LoopEvent` の同じ変種で、両方が使う。違うのは次の 3 つ。
   - `draft_token`・`token` は、AI-Router では `content`。
   - `tool_result`・`tool_error` は、AI-Router では `tool_end` (`ok` つき、`pending_operation` は外す) で、カードは `approval_required`・`ask_user` の別の出来事にする。画面の側は結果に `pending_operation` を持たせたまま。
   - 会話の行を書く RAG-System が言う `session`・`tool_progress`・`metadata`・`done` は、AI-Router は流さない。`turn_started`・`files`・`error`・`turn_end`・`operation_done`・`host_tool_call` は AI-Router だけ。

   揃えない理由: C3 の決め (画面が受ける出来事の形は今のまま、違いは中継で吸収する) どおり。揃えるなら、`tool_end`・`content` を画面の側へ入れ、C3 で RAG-System の中継が名前を直す手間をやめられるが、チャットの手書きの読みと保存済みのトレース (`tool_result` で保存されている) を一緒に動かすことになる。**fs 側の出来事の名前や形は変えていない。**
3. **`ToolEnd` だけは TS で `Omit<ToolResult, 'type' | 'pending_operation'> & { type: 'tool_end', ok: boolean }` と書いた。** ルーターが結果の JSON の `type` を書き換えて `ok` を足している (`events::to_wire`) ので、Rust の型にすると `ToolResult` の欄を写すことになる。この 1 つだけが、Rust の型の裏づけが無い (`router/src/turns/tests.rs` の `reads_as_the_wire` が、実際の `tool_end` に `ok` があり `pending_operation` が無いことを見る)。
4. **`host_tool_call` の `operation_ref` は、無いときは欄ごと無い (前は `null`)。** `HostToolCall` (呼び手との取り決めの型) をそのまま出来事にしたため。R6 の API で、まだ実機の呼び手は無い。呼び手の側は欄が無いのと `null` を同じに読む (docs/ai-router.md は `operation_ref` を「`preview` の答えのもの」とだけ言う)。
5. **`TurnBody.messages`・`transcript_append` は `Array<unknown>` のまま。** 呼び手は、ターンの終わりが言った中身をそのまま保存し、そのまま送り返す取り決め (モデルの server ごとの形・思考の署名を含む)。型を付けると、呼び手が欄を読む理由を作ってしまう。
6. **`Concurrency`・`ServiceKind` (短いトークンの狭め方) は型の置き場が `rag-core`・`ai-router-client` にある**ので、TS は `{ interactive?: number, … }`・`Array<string>` と書いた (`rag-core` は変えない)。
7. **`context_length`・`error`・`context_usage` のように、欄があって `null` が入るものは、`T | null` で必須の欄にした** (`ts(optional = false)`)。`skip_serializing_if` で欄ごと省くものだけが `?:` になる。

## 確かめたこと

- **生成**: 試験を `RAG_WRITE_GENERATED=1` で流して `turn.generated.ts` を作り、そのあと書かずに流すと通る (再生成して差が無い)。`ai-types` の `tsc` 0 件。
- `cargo test -p ai-harness`: 42 件通過 (新規 1: 出来事が画面の読む JSON になる)。
- `cargo test -p ai-router`: 全部通過 (新規 2: `the_events_are_the_json_the_callers_read`・`the_frontend_types_are_generated_from_the_turn_wire`)。実際のターンの試験の出来事が、全部 `TurnEvent` か `LoopEvent` として読めることを、`reads_as_the_wire` が見る (`tool_end` は `ok` と `pending_operation` の有無)。
- `cargo test -p fs --lib ai_chat`: 379 件通過。`TurnDriver` の試験 (`run`) が、画面へ流す出来事を全部 `LoopEvent` として読めることを見る。`cargo test -p fs --lib` の全件は、1,628 件通過・失敗 6 件。前から落ちる 3 件 (`a_job_reserves_the_disk…`・`pdftotext_and_soffice…`・`a_child_cannot_read_the_workers_environment`) のほかの 3 件 (`a_row_for_a_stage_none_served_brings_the_files_back`・`the_frontend_types_are_generated_from_the_answers` の `aiApi.generated.ts`・`a_video_without_a_whisper_row_is_not_failed`) は、そのとき並行して動いていた C1 の、まだコミットされていなかった変更の分 (設定・`response_types.rs`・`stages.rs`)。そのあと C1 がコミットし、次の段 (C2) の書きかけが `stage_batch` に入って `fs` が組めない時間があるので、この 3 件の流し直しはできていない (**未**)。
- `cargo clippy -p ai-harness -p ai-router --all-targets -- -D warnings`・`-p fs --lib --bins`: 0 件 (全体 `--all-targets` は前からの `subtitle_translate.rs` の 1 件で止まる)。
- TS: frontend-web の `tsc -p tsconfig.app.json` 0 件、ESLint (`AIChat`・触った試験) 0 件、vitest は `AIChat` と `src/__tests__` が、前から落ちる `styleConventions` の `PersonDetailView` 以外全部通る。`cardPreview`・`simulationFrame` は通る。
- 画面: `e2e/build.sh` で前 (HEAD、`1f7d2907`) と後 (作業ツリー) を作り、ポート 28896・28897 で配った。
  - 台本 `checks.mjs chat` は後の版で 23 件全部通る。前の版は、前から揺れる `thinking-window-shows-finished-row` が 1 回落ちた (後は通る)。最初に流したときは自分で付けた時間切れ (580 秒) で最後の 1 件が出ず、`file-saves-into-a-folder` を単独で流して通り、全件を流し直して 23 件通った (全件に 10 分かかる)。
  - 比較: チャットの場面 23 件 (`ch-*`、スマホの幅 6 件を含む) を**暗い方だけ**撮り、`compare.mjs` で比べた。要素の数は 23 組とも同じ。差は `ch-embedded` の `ui-oscroll-thumb` と `ui-oscroll-thumb-bar`、`ch-question` の `ui-oscroll-thumb` (オーバーレイのスクロールバーの位置・長さ、数 px) の 3 要素だけで、F1〜F6b でも同じ揺れが出た。ほかの 21 組は差 0。明るい方は撮っていない (**未**)。
- 管理画面 (`ai-router-admin`) の `tsc`・ESLint は 0 件。vitest は 26 件通り、1 件落ちる: `contract.test.ts` の `has the kinds of service the screen offers` が、`router/src/policy.rs` の `pub enum ServiceKind` を読む試験で、C1 が `ServiceKind` を `rag-core` (`ai_services.rs`) に移したために読めなくなった。この段の外 (下)。ui-kit は `tsc`・ESLint 0 件・vitest 202 件。

## 残したこと・気づいたこと

- **管理画面の `contract.test.ts` (範囲外、C1 の移動で落ちる)**: `ServiceKind` の列挙を `router/src/policy.rs` から読んでいる。`core/src/ai_services.rs` を読むように直す必要がある (F6h の `backendSource` と同じ形で、動いた先を名指して落とすとよい)。
- **`ToolEnd` の TS だけは Rust の型の裏づけが無い** (判断 3)。
- **`host_tool_call` の `operation_ref` の `null` が無くなった** (判断 4)。R7 で dev に入れて実機の呼び手をつなぐ前に決めてほしい: 呼び手が `null` を期待していたら、`HostToolCall` に `null` を書かせる形に戻す。
- ループの出来事のうち、まだ型を通していない `json!` が RAG-System の側に残るかを `grep` した: `"type": "status"` は 3 か所 (`runtime.rs`・`media.rs`) とも型を通した。`"type": "tool_result"` を `json!` で組むのは試験だけ。
- 実機 (dev の画面でチャットを操作する) は**未**。dev の画面 (Vite) は作業ツリーのままなので、チャットの出来事を読む部分は、すでに新しい。

## コミットと dev

- コミット: `8bb17dff` `feat(ai-types): ターンの出来事と呼び手の本文の型を TS に生成し、チャットの手書きの読みを型のとおりに替えた (段 F6h)` (本文書・進捗表と同じコミット)。なお、`docs/ai-router.md` と `docs/AI_Chat.md` の この段の追記 (型の置き場・画面の出来事との違い) は、並行していた C1 のコミット `f535ef0b` に、作業ツリーのまま入っていた (文書だけ。コードより先に履歴に出る)。
- dev への反映: 済み。HEAD (`8bb17dff`) を `git archive` して dev の `clean-src` で `fs`・`rag_index_worker` の release を作り (2 分 37 秒)、`rag-backend`・`rag-index-worker` を入れ直した。`/api/fs/system/version` は `8bb17dff…`・`dirty: false`。スキーマ・設定は変えていない。実機でチャットを動かす確かめ (モデルに聞く・カード・つなぎ直し) は**未**。
