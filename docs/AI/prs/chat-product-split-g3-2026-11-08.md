# chat-ui とハーネスの番人で、RAG-System の言葉が戻らないことを見る (段 G3、2026-11-08)

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §7 の G3 と、§9 の G3 の行 (G1・G9 の注記)。元の調査は [rag-system-remnants-2026-11-07.md](../research/done/rag-system-remnants-2026-11-07.md) の §1。先に済んだ段は [chat-product-split-g1-2026-11-08.md](chat-product-split-g1-2026-11-08.md) (「直さず G3 に残したもの」)・[chat-product-split-g9-2026-11-08.md](chat-product-split-g9-2026-11-08.md)・[chat-product-split-g5-2026-11-08.md](chat-product-split-g5-2026-11-08.md) (ハーネスの名前の番人と、範囲外の気づき)・[chat-product-split-p2-2026-11-08.md](chat-product-split-p2-2026-11-08.md)。

変えたのは `chat/apps/chat-ui` (番人の試験・注釈・README・辞書のキー 1 つ) とハーネス (`guards.rs`・`deployment.rs` の注釈・`mcp.rs` の使われていない関数 1 つ)、この記録と方針だけ。**契約の名前 (線の上の欄・属性・型) は替えていない** (下の「契約の名前」。替えるかは親が利用者に確かめる)。振る舞いは変えていない。`apps/` と RAG-System は触っていない。

## chat-ui の番人 (`src/__tests__/appWords.test.ts`)

**読む範囲**: パッケージが配るもの (`package.json` の `files`: `src`・`assets`・`README.md`) と、例のページ (`examples/plain-html`)。コメント・文字列・CSS・HTML・辞書の JSON (キーも) を読む。試験 (`__tests__/`・`*.test.ts(x)`) と、ビルドが書くもの (`dist`・`out`・`node_modules`) は読まない。配る試験の道具 (`src/testing/`) は読む (アプリの試験が使う作り物のアプリなので、RAG-System を名指さない)。読んだファイルは 137。設定のファイル (`eslint.config.js`・`vite*.config.ts`) は配らないので読まない (`eslint.config.js` の注釈に「RAG-System's web app has them」が残る。下の「残したこと」)。

**語** (`WORDS`。それぞれ何か、チャットは代わりに何と言うか):

| 語 | 形 | 代わりに |
| --- | --- | --- |
| `name` (アプリの名前) | `rag[-_ ]?system` (大文字小文字を問わない: `RAG-System`・`rag-system`・`RagSystem`・`rag_system`) | 「the app」 |
| `prefix` (RAG とアプリの接頭辞) | `\bRAG\b`・`RAG_` (変数)・`rag-`/`rag_` (クレート・ユニット・出来事)・`ragChat…`/`…Rag…` (アプリのソースの名前)。前に英字があるもの (`drag-and-drop`・`DRAG_START`・`onDragStart`) は見ない | チャットの名前 |
| `tool` (アプリの道具) | RAG-System の分けた時点の道具 17 (`search_rag`・`search_files`・`list_files`・`list_chat_files`・`read_file`・`open_original_file`・`inspect_file`・`grep_files`・`edit_file_replace`・`edit_file_lines`・`write_file`・`move_file`・`delete_file`・`create_directory`・`photo_search`・`save_chat_files`・`present_files`。RAG-System の `fileTools.generated.ts`) | アプリが `ChatHost.tools` で名乗る |
| `route` (アプリのサーバーの道) | `/api/fs`・`/api/v1/`・`/ai/chat`・`/ai/status`・`/ai/operations` | `ChatTransport` のメソッド |
| `place` (アプリの置き場の言葉) | `folder`・`フォルダ`・`explorer`・`エクスプローラ`・`ストレージ`・`_storage` (名前の一部の storage。ブラウザの `localStorage` と、文の「blocked storage」は見ない) | `AppFile.place`・`ChatHost.showInApp`・`ChatHost.words` |
| `id` (アプリのファイルの id) | `uuid` (大文字小文字を問わない。`randomUUID` は見ない) | id (`AppFile.id`) |
| `caption` (索引の説明の行) | `caption row`・`for captions`・`caption: `・`row.caption`・`CaptionModel` (映像の字幕や絵の下の文の caption は見ない) | モデルが受けるもの (`images`) |

`tool` の 17 は、チャットの組み込みツール (`CHAT_TOOLS`) と重ならないことも試験で見る (チャット自身の道具を禁じない)。

**例外** (`ALLOWED`)。それぞれ、語・見逃す形 (`text`: 見つかった語がその形の一致の中にあれば見逃す)・ファイル (書けばそのファイルだけ)・理由。種類は `code` (コードの値・名前で、利用者が読む文ではない) と `contract` (線の上の契約の名前。S3 と一緒に替える。替えるなら付ける名前はこの記録)。

| 語 | 見逃す形 | ファイル | 種類 | 理由 |
| --- | --- | --- | --- | --- |
| `place` | `'folder'`・`"folder"` | どこでも | code | `FileKind` の値 (ほかのファイルを持つもの) と、`ask_user` の `pick` (チャットサーバーの道具の引数) の値。画面の文はチャットのもの (`chat.question.pickPlace`) かアプリのもの (`ChatHost.words`) |
| `place` | `Folder`・`FolderInput`・`FolderOpen`・`folder: Folder` | どこでも | code | lucide-react のアイコンの名前と、`KIND_ICONS` の種類 `'folder'` の鍵 |
| `place` | `save_to_storage` | どこでも | contract | `JobPayload`・`CodePayload`・`ChatJob` の欄 |
| `id` | `selected_file_uuid`・`selected-file-uuid`・`selectedFileUuid` | どこでも | contract | `ChatTurnRequest.selected_file_uuid` と `<ai-chat>` の属性 (と、それを運ぶ prop) |
| `id` | `source_uuid` | どこでも | contract | ジョブのカードの `JobPayload.source_uuid` (`ToolTraceItem` が写す) |
| `id` | `ChatJobOutput.uuid`・`output.uuid`・`uuid: null` | `chatAttachments.ts`・`useChatJobs.ts` | contract | `ChatJobOutput.uuid` |
| `id` | `source.uuid`・`uuid: string;` の行 | `chatMessages.ts`・`chatTypes.ts` | contract | 答えの `sources` の行の `uuid` (`SourceItem`) |
| `caption` | (語の全部) | `chatImagePolicy.ts`・`examples/plain-html/scriptedTransport.js` | contract | `ChatModelRow.caption` (カメラのボタンが読む `cameraOffered`・例の状態の行) |

**試験** (10 件):

- 読む範囲が在る (根が 1 つでも無ければ失敗・100 ファイルより多い・README・辞書・CSS・`assets`・例のファイルを含み、試験を含まない)。
- 本体: 例外の無い出現が 0。
- 例外が古くならない: どの例外も 1 つ以上を見逃し、ファイルを書いた例外は、そのどのファイルでも 1 つ以上を見逃す (契約の名前を替えたら、例外も一緒に消すことになる)。
- 理由: どの例外も 8 語以上の理由を持ち、`contract` は替える段 (`S3 (chat-product-split-g3-2026-11-08.md)`) を持ち、形を書かない例外はファイルを書く。
- `tool` の語がチャットの組み込みツールと重ならない。
- 見本 (5 件): 破る形 (コメントの `RagSystemChat`・文字列の `rag-system`・`RAG_DATA_DIR`・`rag-mini-audio-started`・`useRagChatHost`・`ragChatTransport.ts`・`RAG検索`・`search_rag`・`write_file`・`/api/fs/files/…`・`/api/v1/worker/…`・`GET /ai/status`・`POST /ai/chat`・文の folder・`フォルダに保存`・`Open in Explorer`・`ストレージ`・`user_storage`・`file.uuid`・`fileUuid`)、許したファイルの外では見逃さない (`uuid: null`・`output.uuid`・`source.uuid`・`row.caption`)、同じ行に例外の形があっても語がその中に無ければ見逃さない (`'folder'; // the user's folder`)、似ているだけのものは通る (`onDragStart`・`DRAG_START`・`drag-and-drop`・`fragment`・`paragraph`・「blocked storage」・`localStorage`・`randomUUID()`・`presented_files`・`/v1/capabilities`・`/api/app/…`・`'folder'`・`FolderOpen`・契約の名前・`styles.caption`・「the caption」・文書の名前の `-storage-`)。

辞書の文の検査 (`locales.test.ts` の `say nothing of the file server a chat was first made for`、G1 の前段) はそのまま残した: あちらは辞書の文だけを、画面の言葉 (`インデックス`・`index`・`写真メタデータ`) まで見る。この番人は配るもの全部を、名前とコードの言葉で見る。辞書の文の語が両方に当たることはあるが、見るものが違う (文の言い回しと、アプリの名前・道具・道・id) ので、片方に寄せていない。

## 番人に合わせて直したもの (chat-ui)

| 場所 | 前 | 後 |
| --- | --- | --- |
| 注釈 12 か所 (`chatTransport.ts`・`chatTypes.ts` 2・`operationFollowUp.ts`・`useChatComposer.ts`・`chatStream.ts`・`chatAttachments.ts`・`ComposerSendButton.tsx`・`useChatAgentSettings.ts`・`ChatComposer.tsx` 2・`chatSessionsApi.ts`) | RAG-System のサーバーの道 (`POST /ai/chat`・`/ai/chat/uploads`・`GET /ai/chat/sessions/:id/stream`・`/ai/status`) | `ChatTransport` のメソッド (`startTurn`・`ChatTurnRequest`・`uploadMedia`・`followTurn`・`fetchStatus`) |
| 注釈 5 か所 (`chatTypes.ts`・`presentedThumbnails.ts`・`chatHost.ts` 2・`chatMessages.ts`) | 文の「folder」「folders left out」 | 種類 `'folder'` |
| 辞書のキー `chat.question.pickFolder` (`QuestionCard.tsx`・`en.json`・`ja.json`・`questionCard.test.tsx`) | キーの名前が folder (文は G1 で「場所を選ぶ」) | `chat.question.pickPlace` |
| `README.md` 11 行 | 「RAG-System の `RagSystemChat/` がその例」 | 最小の形は試験の道具の `@sskrc/chat-ui/testing/WithChatHost` |
| `README.md` 138 行 | 「RAG-System の `i18n.ts`」 | 書き方は `src/locales/index.ts` の注釈 |
| `README.md` 145 行 | 「RAG-System の frontend-web がそう」 | パッケージのソースをそのまま束ねるアプリのビルド |
| `README.md` 185〜191 行 | 方針は RAG-System の `deploy/content-security-policies.env` の変数の名前で | 方針の中身だけ (sandbox・`frame-src 'self'` ほか。表の中身は前と同じ) |
| `README.md` 195〜198 行 | RAG-System の組み立て方 (`chatSimulationPagesPlugin`・Caddy・RAG-System の試験の名前) | 配り方の一つ (ビルドの道具のプラグイン・前に立つ HTTP のサーバー・アプリの試験) |
| `README.md` 85・89・97 行 | 「フォルダに保存」・「フォルダは除く」・`` `folder` `` | 「ノートに保存」・種類 `'folder'`・`'folder'` (値として) |

方針の行の「chat-ui のコメントに `RagSystemChat` が残る」(G9 の注記) は、G1 が `chatTransport.ts`・`chatTheme.skin.css` の注釈を直していて、chat-ui の `src` には残っていなかった。残っていたのは README の 11 行で、上で直した。README の RAG-System の 5 か所 (G1 の記録の「直さず G3 に残したもの」) は、どれもチャットの側で言えることに替えた。RAG-System の側の具体 (`chatSimulationPagesPlugin`・Caddy の方針・RAG-System の試験の名前) は RAG-System の文書のもので、S3 で RAG-System が自分の文書に書く。

## ハーネスの番人

`the_harness_says_nothing_of_the_app` の読み方を `app_word_findings` に出し、語の `RAG-System` を `(?i:rag[-_ ]?system)` (`rag-system`・`RagSystem`・`rag_system` も) にした。1 行に 2 つあれば 2 つとも言う (前は最初の 1 つ)。見本の試験 `the_app_words_guard_finds_what_it_looks_for` を足した。

**G5 の番人と重ねないために**:

- **`RAG_` は足していない。** G5 の `the_chat_goes_by_names_of_its_own` が、チャットの全部のクレート (ハーネスを含む) の製品のコードと文字列から、ほかのプログラムの変数 (`\bRAG_…`・`FS_`・`AI_ROUTER_`・`AI_MCP_`・`RUST_LOG`) を見つける (`foreign_variable_findings`)。ハーネスの番人が `RAG_` を見ると、同じ 1 つの変数で 2 つの番人が落ちる。ハーネスの番人だけが見る分は、行の後ろのコメント (`foo(); // RAG_X`。G5 は「コメントで前のものを言うのはよい」と決めている) と、語の途中の `…_RAG_…` (RAG-System の変数ではない) で、どちらも見るべきものではない。見本の試験で、`"RAG_DATA_DIR"` はハーネスの番人には見えず、G5 の読み手には見えることを確かめている。
- **`rag-system` は足したが、`GONE` の名前は G5 に任せる。** G5 の `GONE` は `rag-system.run-code` (前の入れ物のラベル) を、チャットの全部のクレートの全部の行 (試験とコメントも) で見る。`(?i:rag[-_ ]?system)` はその頭に当たるので、`GONE` の名前で始まる一致は飛ばす (1 つの名前は 1 つの番人の発見)。見本の試験で、`"rag-system.run-code=1"` はハーネスの番人に見えないことを確かめている (変異 H4: G5 の番人だけが落ちる)。

## `deployment.rs` の注釈と `roots_from_text`

- `deployment.rs` の冒頭の注釈は「RAG-System が環境から (`deployment_env.rs`)、AI-Router が自分のファイルから答える」と言っていた。今は、チャットサーバーが設定の TOML の `[harness]` から `HarnessConfig::deployment` で `FixedDeployment` を作り、試験は自分の `FixedDeployment` を使う。AI-Router が出すもの (検索・サービス) は機械の答えではなく、チャットサーバーがターンのトークンで AI-Router の `GET /v1/capabilities` から読む (`Reachability::router_service`) と書いた。`FixedDeployment` の注釈 (「AI-Router builds from its file」) も「the chat server builds from its configuration file」に。
- `mcp.rs` の `roots_from_text` は消した。呼び手は無い (チャットの全部のクレート・試験・番人に名前が無く、チャットサーバーは `[harness] mcp_roots` のパスを `path_to_file_uri` で読む)。RAG-System が環境変数の根の一覧 (`AI_MCP_ROOTS_JSON`) を読むための関数だった。AI-Router の凍結の写し (`router/turns-frozen/harness/src/mcp.rs`) にも同じ関数があるが、写しは直さない (A1 で消える)。RAG-System はチャットのハーネスを読まない。

## 契約の名前 (替えていない。親が利用者に確かめる)

どれも RAG-System の言い方 (ファイルの id を `uuid`、置き場を storage、索引の説明の行を caption、写真の検索を photo) が線の上の名前に残ったもの。今の RAG-System は AI-Router の Release v0.2.0 の写し (`@rag-system/chat-ui`・`@rag-system/ai-types`・クレート) を読むので、チャットの側で替えても今の RAG-System は壊れない。RAG-System が新しいチャットを読む S2/S3 で、RAG-System の側も同じ名前に替える。

| 今の名前 | チャットの中で読む・書く所 | RAG-System の読み手・書き手 (S3 で替える所) | 案 | 理由 |
| --- | --- | --- | --- | --- |
| `ChatTurnRequest.selected_file_uuid`・`<ai-chat>` の属性 `selected-file-uuid`・`AIChat` の prop `selectedFileUuid` | chat-ui (`chatTransport.ts`・`aiChatElement.tsx`・`AIChat.tsx`・`useChatThread.ts`・README)。ハーネスの `RequestNote.selected_file_uuid` は trace に書くだけで、チャットサーバーはいつも `None` (`server/src/turns/run.rs`)。SDK は運ばない | `ai_chat/mod.rs` (要求の型)・`turn_context.rs` (モデルに開いているファイルを言う)・画面の `PreviewAiChatPanel.tsx` | `selected_file_id`・`selected-file-id`・`selectedFileId`。ハーネスの `RequestNote` からは消す (チャットサーバーの `/v1/turns` は運ばない。アプリが自分のサーバーで `AppPrompt` か道具に渡す) | アプリの id (`AppFile.id` と同じ)。uuid である必要は無い |
| `JobPayload.source_uuid` (`ToolTraceItem.source_uuid`) | host-contract `result.rs`・`turn.generated.ts`・chat-ui `chatTypes.ts`・`chatStreamEvents.ts` (写すだけで読まない)。チャットの Rust に書き手は無い | `ai_chat/host_schema.rs` のジョブのカード | 消す。ジョブのカードが元のファイルを指す要があれば `source_id` | 誰も読まない。`source_path` (`ToolTraceView` が「元」として出す) も同じく書き手がチャットに無く、RAG-System のパス |
| `ChatJobOutput.uuid` | host-contract `jobs.rs`・`chatJobs.generated.ts`・chat-ui `chatAttachments.ts`・`useChatJobs.ts` (と試験 2 つ) | `services/user_jobs` の `JobOutput.uuid` を `ChatHost.jobs` (`useRagChatHost`) が写す | `id` (取り込んだ後のアプリの id。`Option`) | `fileUrl(id)` で読むアプリの id。`AppFile.id` と同じ言い方 |
| `save_to_storage` (`JobPayload`・`CodePayload`・`ChatJob`) と、辞書のキー `chat.toolTrace.storage` (文は「アプリに保存」) | host-contract `result.rs`・`jobs.rs`・ハーネス `approval.rs` (`lift_operation_outcome`)・`run_code.rs`・生成物 2 つ・chat-ui `chatTypes.ts`・`chatStreamEvents.ts`・`useChatJobs.ts`・`useOperationApprovals.ts`・`ToolTraceView.tsx` (と試験 2 つ) | `services/user_jobs` (変換・分離・吹き替え)・`ai_chat/persistence.rs`・画面の `UserJobsProvider.tsx` | `save_to_app` (`ChatJob.save_to_app: bool` も)、キーは `chat.toolTrace.savedInApp` | 置き場の名前は storage でなくアプリ。`CodePayload` の方は、チャットサーバーの `SandboxSettings.save_enabled` がいつも `false` で、`Some(false)` しか出ない |
| 答えの `sources` の行の `uuid` (`source.uuid`) と、chat-ui の `SourceItem` | chat-ui `chatMessages.ts` (`mergeSources` の鍵: `source_key`、無ければ `uuid`・`unit_index`・`unit_type`)・`chatTypes.ts` (`SourceItem` は ほかに `caption_provider`・`ocr_provider`・`display_role_ja`・`dense_score` ほか、索引の当たりの欄を持つが、chat-ui は読まない)。ハーネスの `merge_unique_items` (`prompt.rs`) が `source_key`・`path`・`uuid`・`id` でまとめる。線の上は `Array<unknown>` | `search_rag` の当たり (`rag_search.rs`) | 行を `AppFile` と同じ形 (`id`・`name`、アプリのほかの欄はそのまま) にし、`id` でまとめる。`SourceItem` から索引の欄を外す。chat-ui は `sources` を描かないので、描かないなら持たない手もある | 索引の単位 (`unit_index`・`unit_type`) はアプリの概念 |
| `ChatModelRow.caption`・`AiModels.caption`・`CaptionModelState`・`CaptionModelRow` | host-contract `chat_api.rs` (と `ts_tests.rs`)・`chatApi.generated.ts` (注釈「Checked for the RAG index's captions」)・SDK `status.ts` (いつも `false` を書く)・chat-ui `chatImagePolicy.ts` (`cameraOffered`)・例の `scriptedTransport.js` | `ai_chat/status_payload.rs` (索引の説明の行の割り当てから)・`provider.rs` | 消す。カメラのボタンは `images` だけで決める | チャットサーバーに「絵を言葉にする行」は無い (SDK は `false` を書く)。要るなら行ごとでなくサーバーの能力 (`describes_images` のような 1 つ) にする |
| `AiStatus.photo` (と `AiStatus.tools`) | host-contract `chat_api.rs`・生成物・SDK `status.ts`・例の `scriptedTransport.js`。chat-ui は読まない (`tools` は G1 から読まない) | `status_payload.rs` (写真の検索の切り替え) | 消す | 写真の検索は RAG-System の機能。G1 の記録の「B1 / 型」にもある |

**替えるときの手順** (1 つの段で、チャットの側を全部):

1. Rust: host-contract (`jobs.rs`・`result.rs`・`chat_api.rs`・`ts_tests.rs`)、ハーネス (`turn_loop.rs` の `RequestNote`・`approval.rs`・`run_code.rs`・`prompt.rs` の `merge_unique_items`)、サーバー (`turns/run.rs`)。`AI_CHAT_WRITE_GENERATED=1 cargo test --workspace --locked --all-features -- the_frontend` で生成物 (`turn.generated.ts`・`chatJobs.generated.ts`・`chatApi.generated.ts`) を作り直す。
2. chat-ui: `chatTypes.ts`・`chatTransport.ts`・`aiChatElement.tsx` (`observedAttributes`)・`AIChat.tsx`・`useChatThread.ts`・`chatStreamEvents.ts`・`useChatJobs.ts`・`chatAttachments.ts`・`useOperationApprovals.ts`・`ToolTraceView.tsx`・`chatImagePolicy.ts`・`chatMessages.ts`・辞書のキー・README・例と試験。**この番人の `ALLOWED` の `contract` の行を消す** (替えた名前の行は何も見逃さなくなり、「例外が古くならない」の試験が落ちるので、消し忘れない)。
3. SDK: `status.ts` (`caption`・`photo`)・README。
4. 古い名前を読む互換は書かない。保存した会話の古い行 (`source_uuid` を持つ trace など) は読まない (dev の会話は作り直す)。
5. 時期: D1 の最初の Release (ai-chat v0.1.0) の前に替えると、RAG-System は S2/S3 で 1 つの形だけを取り込めばよい。RAG-System の側 (上の表の 3 列目) は S3 で、`ChatHost.jobs` の写し (`uuid` → `id`・`save_to_storage` → `save_to_app`)・要求の `selected_file_id`・`PreviewAiChatPanel` の prop・ジョブのカードの `source_uuid`・`/ai/status` の `caption`・`photo` を替える。

## 試験の件数

| 対象 | 前 | 後 |
| --- | --- | --- |
| chat-ui (vitest) | 371 (50 ファイル) | 381 (51 ファイル。`appWords.test.ts` の 10) |
| `ai-harness` | 228 (ignore 1) | 229 (ignore 1。`the_app_words_guard_finds_what_it_looks_for`) |
| `ai-chat-base`・`ai-chat-server`・`ai-host-contract` | 75・221・17 | 同じ |

## 確かめたこと

重いコマンドは、どれも `flock /tmp/claude-heavy.lock systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0` で包み、流す前に `free -m` を見た (available 約 20 GB。Swap の used は始めから 1.7 GB のまま動かず、G5 と同じく `MemorySwapMax=0` で包んだ)。vitest と tsc は `NODE_OPTIONS=--max-old-space-size=…` を付けた。

- chat-ui: `tsc -p tsconfig.json --noEmit` (0)・`eslint .` (0)・`vitest run --configLoader runner` (381 件、失敗 0)。
- `cd chat/apps/backend-rs && cargo test --workspace --locked --all-features --no-fail-fast`: base 75・server 221・harness 229 (ignore 1)・host-contract 17、失敗 0。
- `cargo clippy --workspace --all-targets --no-deps --locked --all-features -- -D warnings`: 警告 0。`cargo check -p <各クレート> --locked` (feature なし) 4 つ。`cargo build -p ai-chat-server --release --locked`。
- `cd apps/backend-rs && cargo check --workspace --locked --all-targets`: 通過。
- `scripts/check-pack-crates.sh`・`python3 -P scripts/check-doc-links.py`・`python3 -P scripts/check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests`: 通過。

**変異** (1 つずつ入れて流し、戻して `touch`。どれも落ちる):

| 変異 | 落ちた試験 |
| --- | --- |
| M1: chat-ui の `chatTransport.ts` の注釈に `RagSystemChat` を戻す | `names none of it, but what the list lets through` (`name` と `prefix` の 2 つ) |
| M2: 例外の 1 つ (アイコンの名前) の理由を空にする | `says why each word stays, and when a name of the contract goes` |
| M3: 例外 (`ChatJobOutput.uuid`) のファイルに、当たりの無い `chatTypes.ts` を足す | `lets through only what is there: each entry, in each of its files` |
| M4: `'folder'` の例外の形を、何にも当たらない形にする | 本体 (値の `'folder'` が全部出る)・例外が古い・見本の「似ているだけのもの」 |
| M5: 契約の例外の替える段を `later` にする | 理由の試験 |
| M6: 配る試験の道具 (`fakeChatTransport.ts`) の `fileUrl` を `/api/fs/files/…` に | 本体 |
| M7: README の例を「フォルダに保存」に戻す | 本体 |
| M8: `PresentedFiles.tsx` に `file.uuid ?? 'search_rag'` | 本体 (`id`・`tool`) |
| H1: ハーネスの製品のコードの文字列を `"rag-system-search/1"` に (`deployment.rs`) | `the_harness_says_nothing_of_the_app` だけ |
| H2: 同じ所を `"RagSystem/1"` に | `the_harness_says_nothing_of_the_app` だけ |
| H3: 同じ所を `"RAG_SEARCH_AGENT"` に | `the_chat_goes_by_names_of_its_own` だけ (G5 の番人。G3 の番人は重ねない) |
| H4: 同じ所を `"rag-system.run-code=1"` に | `the_chat_goes_by_names_of_its_own` だけ (`GONE`。G3 の番人は飛ばす) |

## 残したこと・範囲外の気づき

- **契約の名前** (上の表): 替えるかと時期を親が利用者に確かめる。替えるまで、chat-ui の番人の例外に `contract` として載る。
- **chat-types と host-contract と SDK には、この番人が無い**: `chatApi.generated.ts` と `host-contract/src/chat_api.rs` の注釈「Checked for the RAG index's captions」「The rows checked for the RAG index's captions」が残る (契約の `caption` の説明なので、契約と一緒に消える)。SDK は `package.test.ts` が前の名前 (`@rag-system/` ほか) を見るだけ。サーバーは `the_server_says_nothing_of_the_app_that_calls_it` がある。生成物の注釈は Rust の doc から来るので、置くなら host-contract の側 (D1 の前か、契約の名前を替える段で)。
- **`chatImagePolicy.ts` の注釈** (「the backend has a caption row turn it into words first」) は前の裏側 (RAG-System・AI-Router のターン) の話で、チャットサーバーには当たらない。`caption` を消す段で直す。
- **chat-ui の `eslint.config.js` の注釈** (「as RAG-System's web app has them」) は、規則の出どころの話で、配らない設定のファイルなので番人は読まない。直していない。
- **ハーネスの注釈の RAG-System** (`code_sandbox.rs`・`host_tools.rs`・`loop_guard.rs`・`loop_context.rs`・`code_sandbox_tests.rs`) は、出どころ・例 (「the files of RAG-System, the notes of a note app」) の話で、ハーネスの番人はコメントの行を読まない (G5 と同じ決め)。直していない。
- `JobPayload.source_path` も、チャットの Rust に書き手が無く、RAG-System のパスを運ぶ欄 (`ToolTraceView` が出す)。`source_uuid` と同じ段で扱う候補。
