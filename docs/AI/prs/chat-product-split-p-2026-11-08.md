# `ai-types` を持ち主で分け、チャットの型を `chat/apps/chat-types` に (段 P1・G2・P4・G4、2026-11-08)

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §6 (木の形・「`ai-types` は持ち主で分ける」)・§7 (G2・G4)・§9。元の調査は [rag-system-remnants-2026-11-07.md](../research/open/rag-system-remnants-2026-11-07.md) の §1。先に済んだ段は [chat-product-split-c0-2026-11-07.md](chat-product-split-c0-2026-11-07.md) (`chat/` の木・番人の一時の例外)・[chat-product-split-c1-2026-11-07.md](chat-product-split-c1-2026-11-07.md) (チャットサーバー)・[ai-router-rag-remnants-rn8-2026-11-07.md](ai-router-rag-remnants-rn8-2026-11-07.md) (`@sskrc/…` の名前)。型の生成の仕組みは [ai-types-package-2026-11-01.md](ai-types-package-2026-11-01.md)・[ai-types-turn-events-2026-11-01.md](ai-types-turn-events-2026-11-01.md)。

サーバーの挙動は変えていない。変えたのは、型の持ち主 (Rust の定義と、書き出す試験と、書き出し先) と、それを読む画面・SDK の import と、番人の例外。

## どの型がどこへ移ったか

チャットの型の置き場は `chat/apps/chat-types` (`@sskrc/chat-types`、`chat/` の pnpm の workspace の一員。`exports` は `./turn`・`./hostTools`・`./chatTools`・`./chatApi`・`./chatJobs`)。

| 型 (TypeScript) | 前 (`apps/ai-types`) | 後 (`chat/apps/chat-types`) | Rust の定義と書く試験 |
| --- | --- | --- | --- |
| ターンの出来事・要求・応答 (`TurnEvent`・`ScreenEvent`・`TurnBody`・`HostResult` ほか) | `turn` | `turn` | チャットサーバー `server/src/turns/{wire,request,api}.rs` の型 (試験でだけ `TS` を付ける) とハーネスの `LoopEvent` 等。書く試験 `the_frontend_types_are_generated_from_the_turn_wire` は `server/src/turns/ts_tests.rs` |
| 呼び手のツール・カード (`HostToolSpec`・`ApprovalCard` ほか) | `hostTools` | `hostTools` | `host-contract/src/contract.rs`。書く試験 `the_frontend_types_are_generated_from_the_card` |
| 組み込みツールの表 (`CHAT_TOOLS`・`ChatToolInfo`) | `chatTools` | `chatTools` | `server/src/turns/ts_tests.rs` の `the_frontend_table_of_the_chat_tools_is_generated` |
| チャットが呼び手から読む答え (`AiStatus`・`ChatModelRow`・`ChatPreferences`・`ChatSession`・`MessageView` ほか) と `ThinkingLevel`・`ThinkingSupport` | `aiApi` (と `aiSettings` の 2 つ) | `chatApi` | **Rust の定義も動かした**: `ai-contract` の `chat_api.rs`・`conversations.rs` を `host-contract` へ (`mv`)。書く試験 `the_frontend_types_are_generated_from_the_chat_host_answers` は `host-contract/src/ts_tests.rs`。`ThinkingLevel`・`ThinkingSupport` の Rust の定義は `ai-contract` に残り (`llm-wire`・`ai-router-client`・`core` が使う)、チャットの TS には同じ型から宣言を書く (AI-Router の `aiSettings` の宣言と同じ型なので、ずれない) |
| ジョブの行 (`ChatJob`・`ChatJobKind`・`ChatJobState`・`ChatJobOutput`) | なし (`userJobs` の `UserJob` ほかを読んでいた) | `chatJobs` | **新しい型**: `host-contract/src/jobs.rs`。形は `userJobs` と同じ。書く試験 `the_frontend_types_are_generated_from_the_chat_jobs` |

AI-Router に残るもの (`apps/ai-types`、`@sskrc/ai-router-types`): `aiSettings`・`arbiter` (管理画面が読む)・`userJobs` (`ai-contract` の `user_jobs.rs`。RAG-System の「利用者が待つジョブ」の型で、チャットはもう読まない)。`aiApi.generated.ts` は消し、`exports` からも外した。

### 生成物と、書く試験・書き出し先の一覧 (`rg settle_generated` の結果)

| 生成物 | 書く試験 (クレート) | 書き出し先 |
| --- | --- | --- |
| `chat-types/src/chatApi.generated.ts` | `host-contract/src/ts_tests.rs` (`ai-host-contract`、feature `ts`) | `chat/apps/chat-types/src/` (`ai_host_contract::testing::chat_types_dir()` の 1 か所) |
| `chat-types/src/chatJobs.generated.ts` | 同上 | 同上 |
| `chat-types/src/hostTools.generated.ts` | `host-contract/src/contract.rs` (`ai-host-contract`) | 同上 (前は `../../../../apps/ai-types/…` の暫定の例外) |
| `chat-types/src/turn.generated.ts`・`chatTools.generated.ts` | `server/src/turns/ts_tests.rs` (`ai-chat-server`。dev-dependency の `ai-harness`・`ai-host-contract` に feature `ts`) | 同上 |
| `ai-types/src/aiSettings.generated.ts` | `core/src/settings.rs` (`ai-router-core`) | `apps/ai-types/src/` (`GeneratedHome::AiTypes`) |
| `ai-types/src/arbiter.generated.ts` | `core/src/arbiter/mod.rs` (`ai-router-core`) | 同上 |
| `ai-types/src/userJobs.generated.ts` | `contract/src/ts_tests.rs` (`ai-contract`) | 同上 (`ai_contract::testing::ai_types_dir()`) |
| `ai-types/src/turn.generated.ts`・`chatTools.generated.ts` | `router/src/turns/wire.rs` (`ai-router`) | 同上。**A1 まで残る AI-Router の `turns` の分** (下の「残したこと」) |

書き込みの手続き (`AI_ROUTER_WRITE_GENERATED=1` で書き、いつもディスクと突き合わせる) は `ai_contract::testing::settle_generated` の 1 か所のまま、チャットの側は `ai_host_contract::testing` が再エクスポートする。作り直しの手順は、チャットの workspace で `AI_ROUTER_WRITE_GENERATED=1 cargo test --all-features -p ai-host-contract -p ai-chat-server -- the_frontend` (生成物の 1 行目にも書いてある)。

作り直した結果は、前の `apps/ai-types` の `turn`・`chatTools`・`hostTools` と、見出しのコメントと import (`LeaseClass` はファイルの中に宣言、`ThinkingLevel` は `./chatApi.generated` から) と、文書コメントの言い回しの 4 か所のほかは**同じ**である (`diff` で確かめた)。短いトークンの 3 つの型 (後述) だけは `turn` に無い。

## G2: chat-ui が RAG-System のジョブの型を読むのをやめた

- チャットの道具の進み (`useJobRows`・`useChatJobs`・`jobState`・`chatHost` の `jobs`・`chatAttachments`) は `@sskrc/chat-types/chatJobs` の `ChatJob`・`ChatJobKind`・`ChatJobState`・`ChatJobOutput` を読む。RAG-System の `userJobs` (`UserJob`・`JobKind`・`JobState`・`JobOutput`) とは**同じ形**なので、RAG-System の画面は自分の行をそのまま `ChatHost.jobs` に渡せる (構造的に同じ。RAG-System の「利用者が待つジョブ」と転送のウィジェットは RAG-System に残る)。
- `ChatModelRow` は `AiStatus` の中の型なので、`aiApi` の 14 ほどの型ごと `chatApi` へ移した (`ChatModelRow` だけを動かすと、AI-Router の `aiApi` が chat-types を import する逆向きの依存になる。`aiApi` を読むのは chat-ui と SDK だけで、AI-Router の管理画面は読まない)。`ThinkingLevel` は `chatApi` に宣言を持つ (`ThinkingSupport` も `ChatModelRow` が使う)。
- `router`・`core`・`llm-wire` を使い手にする型は無かった (`chat_api`・`conversations`・`user_jobs` の使い手は `contract` 自身の試験だけ)。止める条件には当たらなかった。

## P4: `e2e-kit` の写し

`chat/apps/e2e-kit/chrome.mjs` (`apps/e2e-kit/chrome.mjs` の写し。AI-Router の管理画面の e2e が使うので `apps/e2e-kit` は残る)。chat-ui の `examples/check.mjs` と最小の例の `check/check.mjs` が、写しを `../../e2e-kit/chrome.mjs` で読む。パッケージではなく (`package.json` が無い)、pnpm の workspace の外のディレクトリ。ずれを見る試験は、25 個の宣言の同じ指紋 (`ff5345c40dea3a76`) を chat-ui の `src/__tests__/e2eKitCopy.test.ts` に置いた (管理画面の `e2eKitCopy.test.ts`・RAG-System の `e2eLibCopy.test.ts` と同じ形)。[repo-split-2026-11-02.md](repo-split-2026-11-02.md) の「ずれの恐れがある写し」の表に行を足した。

## G4: chat-ui の試験の模擬

`testing/fakeChatTransport.ts` の URL を、作り物のアプリの道 (`/api/app/chat/attachments/<id>`・`/api/app/files/<uuid>`) に替え、それを読む試験 5 つ (`chatMessages`・`chatSessionsApi`・`messageAttachments`・`SimulationCard`・`chatImagePolicy`) の期待値も合わせた。`https://rag.example` の起点も `https://app.example` に。`src/` の中に `/api/fs` は無い。

## chat のパッケージの scope

`@rag-system/chat-ui` → `@sskrc/chat-ui` (パッケージ名・`example-minimal-chat` の依存・`bundle.ts`/`register.ts`/`exports.test.ts` の注・README・`docs/AI_Chat.md`・`README.md`・`chat/README.md`)。配る tarball は `sskrc-chat-ui-0.2.0.tgz`、新しく `sskrc-chat-types-0.2.0.tgz` (`scripts/pack-packages.sh` が作る。chat-ui の依存は `@sskrc/chat-types: 0.2.0` と書かれる)。`@rag-system/ai-router-sdk`・`@rag-system/example-minimal-chat` は P2 の分で、替えていない。RN7 の番人 (`router/src/guards.rs`) の例外に `@rag-system/` は残っていなかった (RN8 が外していた。残る例外は G5 の `RAG_MCP_*` と A1 の `rag-mcp`・`rag-code-sandbox` だけ)。`scripts/vendor-packages.py` は、ui-kit の表だけを見ていて、chat-ui の名前を持たない (変更なし。`check` は通る)。

## 番人の一時の例外の更新

| 側 | 例外 | 前の外れる段 | いま |
| --- | --- | --- | --- |
| Rust (`harness/src/guards.rs`) | `apps/ai-types/src/hostTools.generated.ts` への書き出し | P1 | **外した** (書き出し先が `chat/` の中になった。残る例外は `apps/backend-rs/core` の 1 つ、C2・B1) |
| 画面 (`chatWorkspaceBoundary.test.ts`) | `@sskrc/ai-router-types` を `link:../apps/ai-types` で読む | P1 | **SDK だけに絞って残した**: 短いトークンの型 (`Narrowing`・`SessionTokenRequest`・`SessionTokenResponse`) は AI-Router の `turn` にしか無い (チャットサーバーに短いトークンはまだ無い)。`TEMPORARY_PACKAGES` に「SDK だけ・C5 と P2 で外れる」と書き、外れる段が使われなくなったら試験が落ちる形にした。chat-ui は読まない |
| 画面 (同上) | `apps/e2e-kit/chrome.mjs` | P4 | **外した** (`ALLOWED_FILES` は `chat/` の中の写しだけ。`chat/` の外へ出る相対 import は見つかる) |

試験を書き換えた (パッケージが 4 つ (`chat-types` を足した)・`workspace:` で読む・外れる段つきの一覧)。弱めていない。`chat-ui` の `package.json` に `@sskrc/ai-router-types` を足す・`check.mjs` の import を `apps/e2e-kit` に戻す、の 2 つの変更で、それぞれ落ちることを確かめた (戻した)。`packageBoundary.test.ts` と `sourceGraph.ts` は、AI の型の読み先を `chat/apps/chat-types` に替えた。

## 試験の件数 (前 → 後)

| 対象 | 前 | 後 |
| --- | --- | --- |
| chat-ui (vitest) | 314 | 315 (`e2eKitCopy` 1 件) |
| SDK (vitest) | 71 | 71 |
| harness | 187 | 187 |
| host-contract (`--all-features`) | 4 | 6 (チャットの答えの型・ジョブの型を書く試験 2 件) |
| server (チャットサーバー) | 78 | 80 (ターンの型・ツールの表を書く試験 2 件) |
| contract (AI-Router の workspace) | 14 | 13 (`aiApi` を書く試験がチャットの側へ) |
| core・llm-wire・router・ai-router-client | 304・89・361・9 | 同じ (router の 361 は、同じ時間に R5 で足された分を含む。私は router に触れていない) |

## どう確かめたか

- `chat/apps/backend-rs`: `cargo test --workspace --locked --all-features` (失敗 0)・`cargo clippy --workspace --all-targets --all-features --no-deps --locked -- -D warnings` (警告 0)。生成物は、書き直して `git` で見て、書き直さずに流しても通る (試験は毎回ディスクと突き合わせる)。`Cargo.lock` の差は、`ai-chat-server` の依存に `ai-host-contract`・`ts-rs` の 2 行 (新しい版は無い)。
- `apps/backend-rs`: `cargo test --workspace --locked` (失敗 0)・clippy (警告 0)・`scripts/check-pack-crates.sh` (OK)。
- `chat/`: `corepack pnpm install --frozen-lockfile`・chat-types の `tsc`・chat-ui の ESLint・`tsc`・vitest (315)・`build`・`build:bundle`、SDK の ESLint・`tsc`・vitest (71)・`build`、最小の例の ESLint・`tsc`。chat-ui の `check:example` (8 件)、最小の例の `check:example` (15 件。このホストの Node は型を読み飛ばせないので、scratchpad に `typescript` の `transpileModule` の `--import` loader を置いて流し、消した)。
- 直下: `install --frozen-lockfile`・`apps/ai-types` の `tsc`・管理画面の ESLint・`tsc`・vitest (47)・build。
- `scripts/pack-packages.sh` (`sskrc-chat-ui-0.2.0.tgz`・`sskrc-chat-types-0.2.0.tgz`・`sskrc-ai-router-types-0.2.0.tgz`・`rag-system-ai-router-sdk-0.2.0.tgz`・crate の tarball。`package.json` の名前と依存を見た)・`scripts/vendor-packages.py check`・`python3 -m unittest discover -s scripts/tests` (21 件)・`scripts/check-shell.sh` (scratchpad の shellcheck)・`check-doc-links.py`・`check-code-doc-refs.py`。`hashed-locks.py` は、Python の入力を変えていないので流していない。

## 残したこと・決めてほしいこと

- **AI-Router の側の `apps/ai-types` の `turn`・`chatTools`・`hostTools` は、まだ消していない。** `turn.generated.ts`・`chatTools.generated.ts` は `router/src/turns/wire.rs` の試験が今も書いて (ディスクと突き合わせて) いて、`router` はこの束の範囲の外 (R5 の子が同じ時間に変えていた) なので触れなかった。`hostTools.generated.ts` は、`turn.generated.ts` が型を読むので残したが、書く試験が無くなった (チャットの側が書く)。この 3 つは、AI-Router の `turns` が動く間の**凍った写し**で、A1 が `turns` と一緒に消す。`turns` を残したまま先に消すなら、`router/src/turns/wire.rs` の 2 つの書き出しの試験 (`the_frontend_types_are_generated_from_the_turn_wire`・`the_frontend_table_of_the_chat_tools_is_generated`) を、短いトークンの 3 つの型だけを `sessionTokens.generated.ts` に書く 1 つの試験に替えればよい (`router` を触る別の依頼)。
- **短いトークンの型 (`Narrowing`・`SessionTokenRequest`・`SessionTokenResponse`) は、チャットの型にまだ無い。** AI-Router の短いトークンの `Narrowing` は AI-Router の欄 (`models`・`services`・`max_class`・`concurrency` など) を持ち、チャットサーバーの短いトークン (C5) は §3 のとおりチャットの欄だけ (`tools`・`mcp_servers`・`skip_confirmation`・`files_*`・`rate_per_minute`・`cors_origins`) になる。形は C5 が決めるので、P1 で AI-Router の形を写して作ることはしなかった。SDK は、この 3 つだけを `@sskrc/ai-router-types/turn` から読む (`client.ts`・`sessionTokens.ts`・`chat.ts`・`index.ts`・`chat.test.ts`)。C5・P2 で `@sskrc/ai-router-types` への依存と、`chat/package.json` の `link:` が外れる。
- **`docs/ai-router.md` は触っていない** (この束は触らない決めで、変更が拒否された)。直すところ: 28 行と 1108 行の `@rag-system/chat-ui` → `@sskrc/chat-ui`、542 行の `(`apps/ai-types/src/turn.generated.ts`、`@sskrc/ai-router-types/turn`)` に、チャットの側の `chat/apps/chat-types/src/turn.generated.ts` (`@sskrc/chat-types/turn`、書く試験はチャットサーバーの `turns/ts_tests.rs`) を足す。
- **RAG-System (S2・S3) に渡すこと。** v0.2.0 の写しを読む間は壊れない。新しい Release を取るときは、(1) `ai_contract::{chat_api, conversations}` の使い手は `ai_host_contract::{chat_api, conversations}` に替える (`ai-contract` から消えた。`ToolCall`・`ContextUsage` が L1 で動いたのと同じ形)、(2) `@sskrc/ai-router-types/aiApi` の使い手は `@sskrc/chat-types/chatApi` に、`@rag-system/chat-ui` は `@sskrc/chat-ui` に、(3) chat-ui は `@sskrc/chat-types` に依存するので、取る tarball に `sskrc-chat-types-<版>.tgz` を足して `pnpm.overrides` で張る、(4) `ChatHost.jobs` の行は `ChatJob` (RAG-System の `UserJob` と同じ形)。
- 型の生成の試験は、チャットの workspace では `--all-features` で流す (C0 のまま)。付けると、`ai-host-contract` の書き出しの試験 3 件が流れる。
