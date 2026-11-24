# ai-router に残る RAG-System の名残 (2026-11-07)

> **2026-11-24: 閉じた。** この調査から出た直しは、済んだもの (RN1〜RN12・RN13 の一部) と、行わないと決めたもの (RN13 の残り・RN14) に分かれた。理由は ai-router-rag-remnants-remaining-2026-11-15.md の冒頭の注。

> 注 (2026-11-15): ui-kit (`sskrc/ui-kit`・`@sskrc/ui-kit`) は **2026-11-14 に解体した** ([ui-kit-dissolution-2026-11-14.md](../../plan/done/ui-kit-dissolution-2026-11-14.md))。ai-chat の chat-ui は自己完結し (`--chat-*` の色と自分のソースだけ)、AI-Router の管理画面・RAG-System も自分の部品を持つ。`sskrc/ui-kit` はアーカイブした (読み取り専用)。以下の ui-kit の記述は、書いた日の決めと事実で、直していない。

利用者の前提 (11-07): チャットは RAG-System 専用でなく、外のプロジェクトで使う。AI-Router も多くの呼び手が使う。RAG-System は、AI を使うシステムの 1 つに過ぎない。

この文書は、その前提から見て、ai-router のリポジトリに残っている RAG-System 由来の名前・言葉・型・部品を、事実として並べる。直し方は方針の文書が持つ。

## 数え方

- `docs/AI` は数えない。RAG-System から引き継いだ記録で、履歴として書き換えない。
- 試験の一時的な名前 (`rag-sd63`・`rag-sr44-*` など、試験 1 つだけの名前) は数えない。
- `node_modules`・`dist`・`target`・`vendor` は数えない。
- 「外から読まれない」の判定は `rag_core::<名前>` の字面で数えた。`rag_core::{a, b}` のまとめた import は拾えないので、候補にとどまる。

## 1. チャットの側 (chat-ui・SDK・ハーネス)

### chat-ui の文 (`apps/chat-ui/src/locales/{ja,en}.json`)

RAG-System の道具と概念 (フォルダ・ファイルの操作・RAG の検索) を、chat-ui が自分の文として持っている。

| キー | 文 (ja) |
| --- | --- |
| `chat.capabilities.sections.rag` | 「RAG検索」「インデックス済みの文書、画像OCR、写真メタデータから関連情報を探して回答できます。」 |
| `chat.capabilities.sections.files` | 「ファイル操作」「ファイル名やパスの検索、本文の grep、行範囲の読み取り、差分付きの部分編集…」 |
| `chat.capabilities.sections.imageGeneration.body`・`musicGeneration.body` | 「…フォルダに保存するか、チャット欄に出せます。」 |
| `chat.attachments.saveToFolder`・`saveTitle` | 「「{{name}}」をフォルダに保存」「「{{name}}」の保存先のフォルダ」 |
| `chat.operations.deleteWarning` | 「削除の操作です。フォルダの場合は中身もすべて削除されます。」 |
| `chat.permission.askHint` | 「ファイルの編集・移動・削除・取得・変換は実行前に確認します。…」 |
| `chat.instructions.hint` | 「…ファイルの書き込みなどの確認待ちは、この指示では省けません。」 |

ハーネスには、アプリの名前と道具の名前を本番のコードに書かせない番人がある (`apps/backend-rs/harness/src/guards.rs:168` の `the_harness_says_nothing_of_the_app`)。chat-ui には、同じ番人が無い。

### chat-ui が読む型 (`@rag-system/ai-types`)

| 型の束 | 読む箇所 | 中身 |
| --- | --- | --- |
| `turn` | 16 | ターンの出来事 |
| `aiApi` | 11 | `ChatModelRow` ほか。生成は `contract` (`contract/src/ts_tests.rs`) |
| `hostTools` | 7 | 呼び手のツール |
| `userJobs` | 6 | `UserJob`・`JobKind` ほか。RAG-System の「利用者が待つジョブ」(`/api/fs/jobs`) の型。生成は `contract` |
| `chatTools` | 5 | 組み込みツールの表 |
| `aiSettings` | 4 | `ThinkingLevel` ほか |

`userJobs` を読む `useJobRows.ts` は、冒頭のコメントで RAG-System の「転送のウィジェット」の一覧を前提に書かれている。

### 試験の模擬

`/api/fs` (RAG-System の API の道) を、chat-ui の試験の模擬が使う。`src/testing/fakeChatTransport.ts` と、`src/__tests__/` の 5 ファイル (`chatSessionsApi`・`messageAttachments`・`SimulationCard`・`chatMessages`・`chatImagePolicy`)。

### ハーネスに残る名前

| 名前 | 場所 |
| --- | --- |
| `CONTAINER_LABEL = "rag-system.run-code=1"` | `harness/src/code_sandbox.rs:611` |
| 環境変数 `RAG_MCP_HIDE`・`RAG_MCP_USER`・`RAG_MCP_HOME` | `harness/src/mcp.rs` ほか (11・8・7 回) |
| 利用者 `rag-mcp`・`rag-code-sandbox`・`rag-yt-dlp`、置き場 `/var/lib/rag-mcp` | ハーネスとインストーラ |

ハーネスの番人の語は大文字の `RAG-System` で、小文字の `rag-system` と `RAG_` は拾わない。

### 組み込みツールの提供元の一覧

`ai-contract` の `ToolProvider` (`contract/src/tool_policy.rs:30`、`ALL` は `:52`) と `router/src/policy.rs:26` の `BUILTIN_PROVIDERS` は、7 つの提供元を持つ: `files`・`photos`・`media`・`web`・`generate`・`code`・`agent`。`ai-types` の `chatTools` の表で組み込みツールを持つのは `media`・`web`・`generate`・`code`・`agent` の 5 つで、`files`・`photos` の下には 1 つも無い。`files`・`photos` は、RAG-System が自分の呼び手のツール (`search_rag` ほか) に付ける分類である (RAG-System の `apps/backend-rs/src/ai_chat/fs_host.rs` の `FileTool::facts`)。RAG-System がターンの `builtin` を組み立てるときは、この 2 つを除いている (同じく `router_turn.rs` の `builtin_of`)。

### 見た目と SDK

- chat-ui は `@rag-system/ui-kit` を 34 種類の道で読む (hooks 23・utils 13・components 13・speech 6 ほか)。`ui-kit` は、RAG-System の画面の部品の集まりである。RAG-System の `apps/frontend-web/src` は 213 ファイルが `ui-kit` を読む。
- サーバー用の SDK は TypeScript だけ (`apps/ai-router-sdk-ts`)。手元のほかのプロジェクトには Python のもの (DiscordMCP・SarashinaAPIWrapper) がある ([harness-placement-2026-11-07.md](../done/harness-placement-2026-11-07.md) の §6)。

## 2. AI-Router の側

### クレートの名前

AI-Router の基盤のクレートの名前は `rag-core` である。`apps/backend-rs` の 87 ファイルが `rag_core::` を 373 回書く。RAG-System のリポジトリにも、別の中身の `rag-core` がある。

### 環境変数 `RAG_*`

| 名前 | 回数 |
| --- | --- |
| `RAG_DATA_DIR` | 22 |
| `RAG_WRITE_GENERATED` (生成物を書き直す試験の旗) | 21 |
| `RAG_GPU_FILE` | 12 |
| `RAG_NATIVE_BINARY_ROOT`・`_PROBE`・`_SELECT`・`_BACKEND`・`_STACK_ROOT`・`_SOURCE_ROOT` | 10・8・7・7・6・4 |
| `RAG_CONVERT_CLIENTS_GROUP`・`_WORKSPACES`・`_USER`・`_SOCKET` | 8・7・7・4 |
| `RAG_SYSTEM_TOKEN_NAMES` | 4 |
| `RAG_BACKEND_ENV`・`RAG_FFMPEG_HWACCEL` | 2・1 |
| `RAG_TEST_*` ほか試験だけの名前 | 約 30 |
| `RAG_MCP_*` (チャットの側、上の表) | 26 |

### 置き場のパス

`/opt/rag-system` (39)・`/var/lib/rag-system` (31)・`/etc/rag-system` (24)・`/var/lib/rag-convert` (9)・`/run/rag-system` (6)・`/var/lib/rag-mcp` (5)・`/var/lib/rag-index` (4)。数は `docs/AI` を含む。`docs/AI` を除くと、`backend-rs` の 7 ファイル・`ai-worker` の 4 ファイル・`docs` の 2 ファイルに出る。

### 利用者・グループ・プロジェクトの名前

- Python のプロジェクト `rag-ai-worker` (`apps/ai-worker/pyproject.toml`・`uv.lock`。CUDA 別の `rag-ai-worker-cu126`・`-cpu`・`-cuda` は書き出した一覧に出る)
- 変換用の利用者 `rag-convert`
- `rag-data`・`rag-ai`・`rag-native-*`・`rag-music`・`rag-whisper-srv`・`rag-separator-jobs`
- AI サービスのユニットは `deploy/ai-services.json` で `ai-*` (`ai-clip`・`ai-embedding`・`ai-whisper` ほか) と `ollama` で、`rag-` は付かない。

### インストーラが RAG-System を知っている

- `setup/host/65-tokens.sh:14-15` が、RAG-System 用のトークン `rag-system`・`rag-index` を既定で作る (`RAG_SYSTEM_TOKEN_NAMES`)。方針は `setup/lib/ai-services.sh:72`・`:87` の、RAG-System の本体用とインデックスのワーカー用。
- `setup/host/70-summary.sh:35` が「RAG-System をつなぐには」を出す。
- `ai-router-deploy.toml.example:29` が「RAG-System 用のトークンを作るか」を問う。
- `docs/connect-rag-system.md` (69 行) は、RAG-System をつなぐ手順の文書である。

### RAG-System の本体を指すコード

- `rag-backend` (RAG-System のバックエンドのユニット): `core/src/converter.rs`・`backend_runtime.rs`・`logging.rs`・`loopback_owner.rs`
- `RAG_BACKEND_ENV`: `core/src/native_binaries.rs`
- `/etc/rag-system/backend.env`: `harness/src/code_sandbox_tests.rs`
- 試験の持ち主の名前 `rag-index-worker`: `core/src/arbiter/models.rs:1013` ほか

### 外から読まれない `rag-core` の部品 (候補)

`router`・`harness`・`contract`・`host-contract`・`ai-worker` が `rag_core::<名前>` と書かない部品。`core` の中で使われているものもある。

`audit`・`backend_runtime`・`convert_broker`・`external_services`・`gpu_inventory`・`image_upscale`・`inode`・`keyed_locks`・`loopback_owner`・`media_types`・`metadata`・`music_score`・`names`・`native_binaries`・`text_tokens`・`whisper_cpp`・`xml_depth`・`xml_text`・`zip_open`

`music_score`・`gpu_inventory`・`text_tokens` は、RAG-System を分けたときに「router と harness が読まないので RAG-System に残る」と判断された部品である。それでも ai-router にも写しがある。

### パッケージの scope

`@rag-system/*` を読むファイル: chat-ui 63・`ai-router-admin` 26・SDK 16・example 5・ui-kit 4・ai-types 1。パッケージの名前は `@rag-system/ui-kit`・`chat-ui`・`ai-types`・`ai-router-sdk`。

### 文書

`docs/ai-router.md` 43 回・`docs/connect-rag-system.md` 11・`docs/AI_Chat.md` 11・`docs/setup.md` 7・`docs/ai-features.md` 7・`README.md` 6 回、「RAG-System」と書く。
