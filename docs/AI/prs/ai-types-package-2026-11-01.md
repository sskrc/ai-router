# 生成された型の置き場を、AI の取り決めのパッケージ `apps/ai-types/` に分けた (段 F6g、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/done/ai-router-2026-11-01.md) の F6g。見つけたのは [ui-kit-package-2026-11-01.md](ui-kit-package-2026-11-01.md) (F6b) の「残り」。
前の段は [pnpm-workspace-2026-11-01.md](pnpm-workspace-2026-11-01.md) (F6w)・[chat-closure-cut-2026-11-01.md](chat-closure-cut-2026-11-01.md) (F6a)。

**サーバーの挙動は変えていない。** 変わったのは、Rust の試験が型を書き出す先と、その型を TS が読む道。

## 何が問題だったか

`types/*.generated.ts` の書き先が、Rust の試験に `apps/frontend-web/src/types/` の固定のパスで書かれていた (6 つのファイル、書く試験は 6 つ)。チャット・管理画面・ui-kit がパッケージとして frontend-web から離れるとき、型を読むには frontend-web のソースを読むしかない。F6b は、管理画面に `@rag-web` の別名を残し、ui-kit が生成された型を 1 つも読まない形にして、この段を待った。

方針の決め (オーケストレーター): 旧い道に symlink を残す案は採らない。AI の取り決めの型を新しい workspace パッケージ `apps/ai-types/` に置き、Rust の試験がそこへ書く。

## 変えたもの

### 新しいパッケージ `apps/ai-types/` (`@rag-system/ai-types`)

手で書くコードは無い。`src/` は生成された 6 ファイルだけで、`package.json` の `exports` がその 6 つを `@rag-system/ai-types/<名前>` として出す (ui-kit と同じ形)。依存は無く、devDependency は `typescript` (frontend-web・ui-kit と同じ版 `~5.9.3`) だけ。`tsconfig.json` と `typecheck` で、生成された型が単独で通ることを見る。

| 出す名前 | ファイル | 書く試験 | 中身 |
| --- | --- | --- | --- |
| `arbiter` | `arbiter.generated.ts` | `core/src/arbiter/mod.rs` | 順番待ちの snapshot (GPU・メディア)。AI-Router の `GET /admin/arbiter` の形 |
| `chatTools` | `chatTools.generated.ts` | `src/ai_chat/loop_tests/tool_spec.rs` | チャットの組み込みのツールの表 |
| `hostTools` | `hostTools.generated.ts` | `src/ai_chat/loop_tests/host_tools.rs` | 呼び手のツールの取り決め (カード・承認・呼び出し) |
| `aiSettings` | `aiSettings.generated.ts` | `core/src/settings.rs` | AI の設定の型 (`AiEndpoint`・`AiAssignments`・`ModelBundle`・`ToolPolicy`・`Family`・`RowField`・`Purpose`・`ServiceTraits`・`Thinking*`) と、定数 `AI_ENDPOINT_SERVICES`・`AI_SERVICE_TRAITS` |
| `aiApi` | `aiApi.generated.ts` | `src/api/response_types.rs` | AI の側が読む答え: `/ai/status` (`AiStatus` ほか 14)・チャットの指示 (`ChatPreferences`)・AI backend の報告 (`AiBackendsReport` ほか 6)・会話 (`ChatSession`・`MessageView`・`SessionDetailResponse`・`MessageDetails` ほか)・`Reach` |
| `userJobs` | `userJobs.generated.ts` | `src/services/user_jobs/mod.rs` | `JobKind`・`JobState`・`UserJob`・`JobOutput` |

### どの型がどちらか (理由)

測ったのは、Rust の型の持ち主 (rag-core か fs か) と、読み手 (chat-ui になる `AIChat/`・管理画面・ui-kit・frontend-web の残り)。

- **持ち主 (rag-core か fs か) は決め手にしなかった。** `/ai/status` の型は fs にあるが、チャットが読む。TS のパッケージの境は、Rust のクレートの境とは別で、**AI の側 (チャット・管理画面・AI-Router の API) が読むか** で決めた。D2 で別のリポジトリへ移るときに、チャットと管理画面と一緒に動くものが ai-types に揃う。
- **ai-types へ**: 上の表の型。チャットと管理画面が読むもの (チャットが読む `AiStatus`・`ChatPreferences`・`MessageView` ほか、管理画面が読む `AiEndpoint`・`GpuGroupSnapshot`)、AI-Router の API の形 (arbiter)、`ChatHost` の取り決め (呼び手のツール・ジョブ)。
  - `Reach` (サービスの到達の状態) は、AI backend の行 (`AiBackendRow`) が持つので、`aiApi` に入れた。ダッシュボードの `ServiceHealth` は ai-types から読む。
  - `UserJob` は RAG-System のジョブ API (`/api/fs/jobs`) の型で、AI-Router の API には出ない。ただし `ChatHost.jobs` の型として、チャットが読む。チャットは frontend-web を読めなくなるので、ai-types に置いた。ジョブの型のうち、動画の変換の詳細 (`AdvancedConversion` ほか 7) は読み手が frontend-web だけなので、`conversionAdvanced.generated.ts` として frontend-web に残した (旧 `userJobs.generated.ts` を 2 つに分けた)。
  - `arbiter.generated.ts` は、メディアの枠の snapshot (`MediaJobSnapshot`) も含む。同じ `ArbiterSnapshot` の一部で、ファイルは割らなかった (メディアの枠は C5 で RAG-System に残る側だが、型は 1 つの `ArbiterSnapshot`)。
- **frontend-web に残す**: `api.generated.ts` (写真・音声・楽譜・共有・ダッシュボードの答え。`ArbiterSnapshot`・`Reach` は ai-types から読む)・`settings.generated.ts` (`Settings` ほか、外部サービス・公開の設定・`EXAMPLE_SETTINGS`。`Settings` の AI の行が持つ型は ai-types から読む)・`conversionAdvanced.generated.ts`。C5 で RAG-System から AI の設定が消えると、`Settings` の AI の行も消える。
- **ui-kit は生成された型を読まない** (F6b の決めのまま。`speechEngine` は ui-kit が自分で持つ)。

### Rust

- `core/src/source_scan.rs` に `settle_generated(GeneratedHome, ファイル名, 中身)` を足した。書き先の道は `GeneratedHome::Web` (`apps/frontend-web/src/types/`) と `GeneratedHome::AiTypes` (`apps/ai-types/src/`) の 2 つで、**ここ 1 か所**。`RAG_WRITE_GENERATED` が付けば書き、いつでも「ディスクの中身が試験の出力と同じか」を確かめる。各試験が持っていた「パスを作る・書く・比べる」の 6 つの写しを、これに置き換えた。
- 試験の名前は変えていない (`the_frontend_types_are_generated_from_…`)。`RAG_WRITE_GENERATED=1 cargo test --lib -- the_frontend_types` で、rag-core の 2 つと fs の 4 つが 9 ファイルを書く。
- `settings.rs` の試験は、AI の部分 (型と 2 つの定数) と残りの 2 ファイルを書く。残りの先頭に `import type { AiAssignments, AiEndpoint, ModelBundle, ToolPolicy } from '@rag-system/ai-types/aiSettings'`。`response_types.rs` の試験は、AI の側の 7 グループを `aiApi.generated.ts` へ、残りの先頭に `ArbiterSnapshot`・`Reach` の import。
- B5 で `harness/` に移った型 (`harness/src/contract.rs` の `ts` feature の型) は、書く試験が fs 側 (`host_tools.rs`) にあるので、書き先はそのまま ai-types。`harness/` と `router/` に書き先は無い。
- `core/src/ai_backends.rs` の文書コメントの `settings.generated.ts` を直した。

### TS (frontend-web・管理画面)

- 生成された型の import を機械的に付け替えた (frontend-web 約 45 ファイル・管理画面 6 ファイル)。名前の所属で 2 つに分けた import もある (`api.generated` から AI の名前と RAG-System の名前を同じ import に書いていたもの)。
- `frontend-web`・`ai-router-admin` の `package.json` に `"@rag-system/ai-types": "workspace:*"` を足した。
- **管理画面の `@rag-web/types/*.generated` を外した。** 管理画面の `@rag-web` 別名が今読むのは、行の編集の部品 (`components/Config/AiBackends/`)・`types/config`・訳 (`locales`) だけで、C5 で部品を `mv` するときに別名と `server.fs.allow` を外す。コメント (`vite.config.ts`) を直した。
- 番人: `chatSourceGraph.ts` の `kitFile` を、ui-kit と ai-types の両方の `exports` を引く `workspaceFile` にして、`chatClosure.test.ts` がチャットの閉包の中の ai-types も歩く。新しい `aiTypesPackage.test.ts` が、(1) `exports` の表が `src/` の生成されたファイルと過不足なく一致すること、(2) `src/` に生成されたファイル以外が無いこと、(3) frontend-web の `src/types/` に ai-types と同じ名前の生成された写しが残っていないこと、(4) パッケージを名前の道 (`@rag-system/ai-types/<export>`) だけで読み、パスで読まないこと、を見る。意図的な違反 (写しを 1 つ置く・`../../../ai-types/src/…` を import する) で落ちることを確かめた。

### セットアップ・CI・道具

- `setup/container/95-units.sh`: dev の Vite のユニットの `ReadWritePaths=` に `-/opt/rag-system/apps/ai-types/node_modules`。番人 `the_tree_is_one_pnpm_workspace_that_the_dev_unit_can_install` (apps の全部が lockfile の importer にいて、ユニットが全部の `node_modules` を挙げること) が、新しいパッケージに追随していることを見ている (この行を外すと落ちる形のまま通る)。`prepare_dev_frontend` は `apps/*/package.json` を数えるので、変えずに新しいパッケージを渡す。
- `setup/container/60-builds.sh`: 本番の組み立てを飛ばす印 (frontend・管理画面の 2 つ) に `apps/ai-types/src`・`package.json`・`tsconfig*.json` を足した。`--filter '{./apps/frontend-web}...'` は workspace の依存 (ai-types) を含む。
- `.github/workflows/ci.yml`: `apps/ai-types` の `pnpm typecheck` を足した (CI は止まっているが、足し場所は ui-kit の隣)。
- `apps/frontend-web/e2e/build.sh`: アプリの `node_modules` が無いパッケージ (まだ install していない ai-types) で、`cd` が落ちて止まらないようにした。
- `pnpm-lock.yaml`: importer に `apps/ai-types` (typescript だけ)・frontend-web と管理画面への `link:../ai-types` を足した。**`pnpm install --lockfile-only` に任せると、既存の依存の解決まで動いた** (`@babel/core` 7.29.0 → 7.29.7 など、frontend-web の `@vitejs/plugin-react` の下)。依存の版を動かさない決めなので、旧い lockfile に importer の 12 行だけを足した。`pnpm install --frozen-lockfile --lockfile-only` は通り、lockfile は動かない。
- 文書: `README.md` の構成に `ui-kit/`・`ai-types/`、`apps/frontend-web/README.md` の `types/`、`docs/AI_Chat.md` と `docs/ai-router.md` の書き先、`scripts/settings-registry-allow.txt`。

## 確かめたこと

コンテナ `rag-system-dev` の中で lockfile の検査と install、ほかはホストで。

- **生成**: 旧い 4 ファイルを消して `RAG_WRITE_GENERATED=1` で試験を流し、新しい置き場に 6 ファイル (ai-types) と 3 ファイル (frontend-web) ができた。書かずに流す (`cargo test -p rag-core --lib` と `-p fs --lib`) とどれも通る = 再生成して差が無い。旧い置き場 (`frontend-web/src/types/`) に `arbiter`・`chatTools`・`hostTools`・`userJobs` の `.generated.ts` は無い (番人が見る)。
- **Rust**: `cargo test -p rag-core --lib` 519 件が通り、前から落ちる `converter_sandbox` の 1 件だけ失敗 (`source_scan.rs` に足した `settle_generated` が、`std::env::var` を production code の外に置く番人 `nothing_outside_startup_calls_std_env_var` に一度落ちたので、`test-support` の印を付けた)。`cargo test -p fs --lib` は 1,631 件が通り、前から落ちる 3 件 (`a_job_reserves_the_disk…`・`pdftotext_and_soffice…`・`a_child_cannot_read_the_workers_environment`) だけ失敗。`cargo test -p ai-harness -p ai-router` 全部通る。`cargo clippy --workspace --all-targets -- -D warnings` は前からの `subtitle_translate.rs` の 1 件だけ。
- **TS**: `ai-types` の `tsc` 0 件。frontend-web の `tsc -p tsconfig.app.json` 0 件・ESLint エラー 0 (警告 103 は前から)・vitest は、前から落ちる `styleConventions` (`PersonDetailView`) と、B5 で `mcp.rs` が動いて読めなくなっている `cardPreview`・`simulationFrame` の 2 つのファイルのほか全部通る。新しい `aiTypesPackage` の 4 件と `chatClosure`・`chatHostBoundary`・`unusedExports` が通る。管理画面の `tsc`・ESLint 0 件・vitest 27 件。ui-kit の `tsc`・ESLint・vitest 202 件。
- **ビルド**: `e2e/build.sh WORKTREE` (frontend-web の `vite build`) と、管理画面の `vite build` が通る。dev の Vite (`:5173`) が `kinds.ts` の `@rag-system/ai-types/aiSettings` を `/@fs/opt/rag-system/apps/ai-types/src/…` に解き、200 を返す。
- **台本**: `checks.mjs chat` は全部通る。管理画面の台本 (本物の `ai_router`) は 16 場面が最後まで走る。画面の前後の比較 (`dashboard` と `settings-ai-*` の 7 場面、暗い) は差 0。
- **セットアップ**: 番人 `the_tree_is_one_pnpm_workspace_that_the_dev_unit_can_install` が通る。`bash -n` で `60-builds.sh`・`95-units.sh`・`e2e/build.sh` が通る。

## 残したこと・決めてほしいこと

- **管理画面の `@rag-web` 別名と `server.fs.allow: ['..']` は C5 まで残る。** 外した型の分のあと、残りは行の編集の部品 (`components/Config/AiBackends/`)・`types/config`・訳で、C5 で `mv` するときに一緒に外す (方針の F6b の行のとおり)。
- **ターンの出来事 (`turn_end`・`approval_required` ほか、R6) の型は、TS に生成された型が無い。** チャット側の `chatStreamEvents.ts` が手で読み、サーバーは JSON の出来事を書いている。これも AI の取り決めなので、ai-types に生成された型として持つ価値がある (R6 の `turns/events.rs` の名前の表から ts-rs で)。この段では足していない (範囲外。決めてほしい: 足すなら F6c の前に 1 段)。
- インストーラの全体 (`./async-setup.sh --dev` でコンテナを作り直す道・本番の `build_frontend`) は流していない。`prepare_dev_frontend` が `apps/ai-types/node_modules` を作って渡すこと (パッケージの依存は `typescript` だけで、`node_modules` は `typescript` へのリンク 1 つ) は、手で同じ手順を流して確かめた。
- `conversionAdvanced` の置き場は frontend-web だが、書いているのは `user_jobs/mod.rs` の同じ試験。C5 で RAG-System の側に残るので問題は無い。
- 実機 (dev の画面を人が操作する) は未。

## コミットと dev

- コミット: `7311cd93` `refactor(ai-types): 生成された型の置き場を AI の取り決めのパッケージ apps/ai-types に分けた (段 F6g)` (本文書・進捗表と同じコミット)。
- dev への反映: 済み。サーバーの挙動は変わらない (試験の書き先と文書コメントだけ) が、版を揃えるため、HEAD を `git archive` して dev の `clean-src` で `fs`・`rag_index_worker` の release を作り直し (2 分 24 秒)、`rag-backend`・`rag-index-worker` を入れ直した。`/api/fs/system/version` は `7311cd93…`・`dirty: false`。スキーマは変えていない。画面 (Vite) は作業ツリーのままで、`kinds.ts` の `@rag-system/ai-types/aiSettings` を 200 で返す。`apply-config --dev` は「設定は変わっていない」で、ユニットの `ReadWritePaths=` に `apps/ai-types/node_modules` が入っている。`apps/ai-types/node_modules` は、`prepare_dev_frontend` と同じ手順を手で流して (作って Vite の利用者に渡し、その利用者で `pnpm install --frozen-lockfile`) 作った。実機の操作は未。
