# 契約の名前から RAG-System の言い方を外し、戻らない番人を契約・型・SDK に置いた (段 G12、2026-11-08)

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §7 と §9 の G12 (この段で足した)。替える名前と案と手順は [chat-product-split-g3-2026-11-08.md](chat-product-split-g3-2026-11-08.md) の「契約の名前」の表と「替えるときの手順」で、**親が「表の案のとおり、改名と削除をする」と決めた**。先に済んだ段は [chat-product-split-g1-2026-11-08.md](chat-product-split-g1-2026-11-08.md) (chat-ui は `AiStatus.tools` を読まない)・[chat-product-split-c4-2026-11-08.md](chat-product-split-c4-2026-11-08.md) (G11 の TS 側)・[chat-product-split-g5-2026-11-08.md](chat-product-split-g5-2026-11-08.md) (`AI_CHAT_WRITE_GENERATED`)・[chat-product-split-p2-2026-11-08.md](chat-product-split-p2-2026-11-08.md) (`check:example` の流し方)・[chat-product-split-l2b-2026-11-08.md](chat-product-split-l2b-2026-11-08.md)。

変えたのは `chat/` (host-contract・ハーネス・サーバー・生成した型・chat-ui・SDK・最小の例) と、この記録と方針だけ。`apps/` (凍結の写し `router/turns-frozen`・`apps/ai-types`・`ai-contract` の `user_jobs`) と RAG-System は触っていない。今の RAG-System は AI-Router の Release v0.2.0 の写しを読むので、これで壊れない。**古い名前を読む互換は書いていない**: 保存した会話の古い行 (`source_uuid` を持つ trace、`uuid` の `sources`) は読まない。

## 名前の新旧

| 前 | 後 | 場所 |
| --- | --- | --- |
| `ChatTurnRequest.selected_file_uuid` | `selected_file_id` | chat-ui `chatTransport.ts`・`useChatThread.ts` |
| `<ai-chat>` の属性 `selected-file-uuid` | `selected-file-id` | chat-ui `aiChatElement.tsx` (`observedAttributes`)・README |
| `AIChat` の内側の prop `selectedFileUuid` | `selectedFileId` | chat-ui `AIChat.tsx`・`useChatThread.ts` |
| ハーネスの `RequestNote.selected_file_uuid` と trace の `chat_request` の同じ鍵 | 消した | `harness/src/turn_loop.rs`・`testing.rs`・`server/src/turns/run.rs` |
| `JobPayload.source_uuid` (`ToolTraceItem.source_uuid`) | 消した | host-contract `result.rs`・`turn.generated.ts`・chat-ui `chatTypes.ts`・`chatStreamEvents.ts` |
| `JobPayload.source_path` (`ToolTraceItem.source_path`) | 消した | 同上と `ToolTraceView.tsx` |
| `ChatJobOutput.uuid` | `id` | host-contract `jobs.rs`・`chatJobs.generated.ts`・chat-ui `chatAttachments.ts`・`useChatJobs.ts` |
| `JobPayload.save_to_storage`・`CodePayload.save_to_storage`・`ChatJob.save_to_storage` | `save_to_app` | host-contract `result.rs`・`jobs.rs`・生成物 2 つ・ハーネス `run_code.rs` |
| ジョブの行 (アプリのツールの答えの `jobs[]`) の鍵 `save_to_storage` | `save_to_app` | ハーネス `approval.rs` (`lift_operation_outcome`)・chat-ui `ToolJobFields`・`useChatJobs.ts` (`chatJobSeed`)・`useOperationApprovals.ts` |
| 辞書のキー `chat.toolTrace.storage` | `chat.toolTrace.savedInApp` | chat-ui `en.json`・`ja.json` (辞書はこの 2 つだけ)・`ToolTraceView.tsx` |
| chat-ui の `SourceItem` (`uuid`・`source_key`・`unit_*`・`caption_*`・`ocr_*`・`display_role_ja`・`*_score` ほか) と `mergeSources` | 消した。`Message.sources` は `AppFile[]` で、`appFilesOf` で読み `mergeAppFiles` (`id`) でまとめる | chat-ui `chatTypes.ts`・`chatMessages.ts`・`chatStreamEvents.ts`・`useOperationApprovals.ts`・`chatSessionsApi.ts` |
| `ChatModelRow.caption`・`AiModels.caption`・`CaptionModelState`・`CaptionModelRow` | 消した | host-contract `chat_api.rs`・`ts_tests.rs`・`chatApi.generated.ts`・SDK `status.ts`・chat-ui の例 |
| `AiStatus.photo` と、その型 `FeatureState` (ほかに使い手が無い) | 消した | 同上 |
| `AiStatus.tools` | 消した | 同上。SDK の `chatStatus` は書かない |

注釈も直した: `chat_api.rs` の「Checked for the RAG index's captions」・「The rows checked for the RAG index's captions」・`ChatModelRow` の「(and the dashboard) reads it from `/ai/status`」・`AiStatus` の「`/ai/status`: … the benchmarks and the search for an admin」、`conversations.rs` の `GET /ai/chat/sessions/:id`・`…/details?part=` (`ChatTransport.fetchSession`・`fetchMessageDetails` に)、`chat_files.rs` の「what the photo analysis sends」、`chatImagePolicy.ts` の「the backend has a caption row turn it into words first」、`chatTypes.ts` の「(`chat_job` in operations.rs)」(RAG-System のファイル)、`chatTransport.ts` の `fetchStatus` の「models, tools, voice」、SDK の `chatStatus` の注釈と README、最小の例の `server.ts` の注釈。生成物の注釈は Rust の doc から来るので、`chatApi.generated.ts` の「RAG index's captions」は欄と一緒に消えた。

## 決めたこと・確かめたこと

- **`RequestNote.selected_file_uuid` は欄ごと消した** (名前を替えて残すのでなく)。チャットサーバーはいつも `None` を渡し (`turns/run.rs`)、ハーネスは trace の `chat_request` に書くだけで、ループもプロンプトも読まない。チャットサーバーのターン API (`/v1/turns`) は開いているファイルを運ばない。開いているファイルは、アプリが自分のサーバーで受け (`ChatTurnRequest.selected_file_id`)、要るなら `AppPrompt` か自分の道具でモデルに言う。チャットの側に残しておく理由が無い。
- **`source_uuid`・`source_path` の書き手と読み手**: チャットの Rust で `JobPayload` を作るのは `lift_operation_outcome` だけで、書くのは `jobs`・`job_id`・`output_filename`・`save_to_app` (この 2 つは書き手が無かった)。chat-ui は `source_uuid` を `chatStreamEvents.ts` で写すだけで読まない。`source_path` は `ToolTraceView` が「元ファイル: `source_path || source_label`」として出していた。消した後は `source_label` だけを出す。カードに元を言いたいアプリは、ツールの答えの欄 (`HostToolOutcome::Done.data` が `ToolPayload::Fields` になる) に `source_label` を書く。
- **`sources`**: chat-ui は `sources` を描いていない (`.tsx` に `message.sources` を読む所は無い。持つのは `Message` と保存した会話の読み込みだけ)。行を `AppFile` と同じ形にしたので、`id` の無い行は持たない (`presented_files` と同じ)。ハーネスの `merge_unique_items` (`prompt.rs` の `item_key`: `source_key`・`path`・`uuid`・`id` の最初) は変えていない (C7 で `id` を足してある。下の「残したこと」)。
- **`caption`**: カメラのボタンは `images` だけで決める (`cameraOffered(active)`)。チャットサーバーは、絵を受けるモデルにだけ絵を見せ (`pictures_for_the_model`)、ほかのモデルには「`chat:<id>` を道具に渡せ」と言う。絵を言葉にする行は無い。
- **`AiStatus.tools`**: chat-ui は G1 から読まない (「できること」は `fetchCapabilities`)。SDK の `chatStatus` も書かない。
- **例の状態** (`chat-ui/examples/plain-html/scriptedTransport.js`): `photo`・`tools`・`caption` と一緒に、型に無かった `mcp`・`service` も外した (例の状態を契約の形と同じにした)。

## 番人

### 契約と型 (`host-contract/src/guards.rs`、試験 4)

**読む範囲**: host-contract の `src/*.rs` (コードと注釈。doc の注釈は TypeScript の注釈になる) の試験より前。`lib.rs` が `#[cfg(test)]`・`#[cfg(all(test, …))]` で宣言するモジュール (`guards`・`ts_tests`) のファイルは読まない。ファイルの中の試験は、行頭の最初の `#[cfg(test)]`・`#[cfg(all(test` から後を読まない。それに `chat/apps/chat-types/src` の全部 (生成物 7。host-contract と chat サーバーの試験が書く)。読んだファイルは 26。

**語** (`WORDS`。それぞれ何か、契約は代わりに何と言うか):

| 語 | 形 | 代わりに |
| --- | --- | --- |
| `name` | `(?i)rag[-_ ]?system` | 「the app」 |
| `prefix` | `\bRAG\b`・`\bRAG_`・`\brag[-_A-Z]`・`Rag[A-Z]` (`drag-and-drop`・`DRAG_START`・`fragment` は見ない) | チャットの名前 |
| `route` | `/api/fs`・`/api/v1/`・`/ai/chat`・`/ai/status`・`/ai/operations` | それを尋ねる `ChatTransport` のメソッド |
| `id` | `(?i)uuid` (`randomUUID` は見ない) | `id` (`AppFile.id`) |
| `caption` | `(?i)caption` | モデルが受けるもの (`images`) |
| `photo` | `(?i)photo` | 無し (アプリのもの) |
| `place` | `_storage` (名前の一部) | アプリ (`save_to_app`) |

親が挙げた語 (`RAG`・`caption`・`photo`・`uuid`・アプリの名前) に、`route` と `place` (`_storage` だけ) を足した。`route` は契約の注釈に RAG-System の道 (`/ai/status`・`/ai/chat/sessions/…`) が残っていたため (chat-ui の番人と同じ語)。`place` は替えた名前 `save_to_storage` が戻るのを見るため。文の `folder`・`storage` は見ない (下の「残したこと」)。

**例外** (`ALLOWED`、理由つき・ファイルつき):

| 語 | 見逃す形 | ファイル | 理由 |
| --- | --- | --- | --- |
| `id` | `use uuid::Uuid;`・`Uuid::new_v4()` | `args.rs` | uuid のクレートがチャット自身の操作の id (`operation_id`) を作る。画面の `randomUUID` と同じで、アプリの id ではない |
| `photo` | `` `builtin:photos` `` | `tool_policy.rs` | チャットが断る AI-Router の `ai-contract` の提供元 (G10) を、方針がその理由を言う所で名指す。A1 で `ai-contract` から消え、この文も消える |

**試験**: 読む範囲が在る (26 ファイル・`chat_api.rs`・`jobs.rs`・`result.rs`・生成物を含み、試験と試験の部分を含まない)・本体 (例外の無い出現が 0)・例外が古くならず理由 (8 語以上) とファイルを持つ・見本 (破る形: 前の欄 `caption`・`photo`・`source_uuid`・`save_to_storage`・`CaptionModelRow`、生成物の `uuid`、`RAG index`、`rag-system`・`RAG_DATA_DIR`・`rag_core`・`ragChatTransport`・`useRagChatHost`・`/ai/status`・`/api/fs`。例外の形を別のファイルで・例外の形の横の語。通る形: `save_to_app`・`id`・`randomUUID`・`onDragStart`・`/v1/capabilities`・`/api/app/…`・`localStorage`。古い例外の数え方・試験の部分を読まないこと)。

chat-types は生成物だけなので、vitest の番人は置かず、この Rust の番人が読む。語が見つかったら、生成物でなくそれを作る Rust を直す。chat-types を SDK の vitest でも読むと、1 つの名前が 2 つの番人の発見になる (G3 の決め)。

### SDK と最小の例 (`chat-sdk-ts/src/appWords.test.ts`、試験 7)

**読む範囲**: SDK が配るもの (`src`・README・`package.json`)、試験の模擬 (`src/testing`)、最小の例のサーバーと画面 (`example-minimal-chat/src`・`public`)。試験 (`*.test.ts`) と、例の `check/` は読まない。語は契約の番人と同じ 7 つ (TypeScript の形は chat-ui と同じ)。例外は無い (表は空で、足すときの形と理由の検査は残す)。試験: 読む範囲・本体・例外が古くならず理由を持つ・見本 4 (アプリの名前と接頭辞と道、前の契約の名前 (`caption: false`・`photo: { status: 'off' }`・`output.uuid`・`selected_file_uuid`・`save_to_storage`・「a photo search」)、作った例外 1 つで「その形の中だけ・そのファイルだけ・古くなると落ちる」、似ているだけのもの)。

### chat-ui (`appWords.test.ts`)

`ALLOWED` の `contract` の行 6 つを消した (残すと「何も見逃していない例外」で落ちる)。`contract` の種類と、替える段 (`until`・`RENAMED_WITH`) の欄もやめた (契約の名前は残っていない)。残る例外は `code` の 2 つ (`'folder'` の値・アイコンの名前) だけ。見本: 前の名前 (`selected_file_uuid`・`selected-file-uuid`・`save_to_storage`・`source_uuid`) を破る形に、新しい名前を通る形に移し、前に許していたファイル (`useChatJobs.ts`・`chatAttachments.ts`・`chatMessages.ts`・`chatImagePolicy.ts`) で `uuid`・`caption` が破ることを見る。

## 試験の件数

| 対象 | 前 | 後 | 差の理由 |
| --- | --- | --- | --- |
| `ai-host-contract` | 17 | 21 | 番人 4 |
| `ai-harness` | 229 (ignore 1) | 229 (ignore 1) | |
| `ai-chat-server`・`ai-chat-base` | 221・75 | 221・75 | |
| SDK (vitest) | 95 | 102 | 番人 7 |
| chat-ui (vitest) | 381 | 380 | `cameraOffered` の「caption の行があればモデルが絵を受けなくても出す」の 1 つ (消した欄の試験)。残り 2 つは `images` だけで |

## 確かめたこと

重いコマンドは、どれも `flock /tmp/claude-heavy.lock systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0` で包み、流す前に `free -m` を見た (available 約 19〜20 GB。Swap の used は始めから 1.7 GB のまま動かず、前の段と同じく `MemorySwapMax=0` で包んだ)。

- 生成: `AI_CHAT_WRITE_GENERATED=1 cargo test --workspace --locked --all-features -- the_frontend` で `chatApi`・`chatJobs`・`turn` の 3 つが替わった (ほかの 4 つは同じ)。
- `cd chat/apps/backend-rs && cargo test --workspace --locked --all-features --no-fail-fast`: base 75・server 221・harness 229 (ignore 1)・host-contract 21、失敗 0 (変異の後にもう一度)。
- `cargo clippy --workspace --all-targets --no-deps --locked --all-features -- -D warnings`: 警告 0。`cargo check -p <各クレート> --locked` (feature なし) 4 つ。`cargo build -p ai-chat-server --release --locked`。
- `cd apps/backend-rs && cargo check --workspace --locked --all-targets`: 通過 (`apps/` は chat のクレートを読まない)。
- chat-types・SDK・例・chat-ui の `tsc --noEmit`、SDK・例・chat-ui の `eslint .`: 0。SDK vitest 102・chat-ui vitest 380 (`--configLoader runner`)。
- `check:example`: chat-ui の例 10 件、最小の例 18 件とも通過。最小の例の `ai_chat` は、作業ツリー (この段の変更だけ。`git status` で確かめた) で最後の Rust の変更の後に組んだ release を `AI_CHAT_BIN` で渡した (HEAD にはこの段の変更が無いので、HEAD の `git archive` では確かめにならない)。Node 22.22.1 は型を読み飛ばせないので、P2 と同じく scratchpad に `typescript` の `transpileModule` の `--import` loader を置いた。
- `scripts/check-pack-crates.sh`: 通過。`scripts/pack-packages.sh` (scratchpad へ): P2 の検査 (`exports` の行が tarball にある) が通る。SDK の tarball に試験 (`appWords.test.ts` も) は入らない。chat-types の tarball の `chatApi.generated.ts` に `caption`・`photo` は無い。
- `python3 -P scripts/check-doc-links.py`・`python3 -P scripts/check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests` (24): 通過。

**変異** (1 つずつ入れて流し、戻して `touch`。どれも落ちる):

| 変異 | 落ちた試験 |
| --- | --- |
| R1: `JobPayload` に `source_uuid` を戻す | `the_contract_says_nothing_of_the_app_it_was_first_made_for` |
| R2: `ChatJob.save_to_app` を `save_to_storage` に戻す | 同上と `the_frontend_types_are_generated_from_the_chat_jobs` |
| R3: 生成物 `chatJobs.generated.ts` を前のままにする | 同上の 2 つ (生成の試験と、型の `uuid`・`save_to_storage`) |
| R4: 契約の番人に、何も見逃さない例外 (`caption`) を足す | `each_word_let_through_is_there_and_says_why` (と、見本の「古い例外」の数え方) |
| R5: `builtin:photos` の例外の形を別の形にする | 本体・例外の検査・見本 |
| R6: `ChatModelRow` に `caption` と「RAG index's captions」の注釈を戻す | 本体と `the_frontend_types_are_generated_from_the_chat_host_answers` |
| H1: ハーネスがジョブの行の `save_to_storage` を読む | `outcome_fields_reach_the_tool_event` |
| U1: chat-ui が `ChatJobOutput` の `uuid` を読む (`chatAttachments.ts`) | `names none of it, but what the list lets through` |
| U2: chat-ui の番人に `source.uuid` の例外を戻す | 「例外が古くならない」と見本の「前に許していたファイルでも破る」 |
| U3: `<ai-chat>` の属性を `selected-file-uuid` に戻す | `names none of it, but what the list lets through` |
| S1: SDK の `chatStatus` に `photo` を戻す | SDK の番人の本体 |
| S2: 最小の例の画面が `/ai/status` を読む | SDK の番人の本体 |
| S3: SDK の番人に何も見逃さない例外を足す | 「例外が古くならず理由を持つ」 |

## RAG-System が取り込むとき (S2・S3)

RAG-System は新しい ai-chat の Release (D1 の後) を取り込むときに、次を一度に替える (古い名前を読む互換は書かない)。読み手のファイルは G3 の記録の表の 3 列目。

| 前 | 後 | RAG-System の読み手・書き手 |
| --- | --- | --- |
| 要求の `selected_file_uuid`・`<ai-chat>` の `selected-file-uuid`・prop `selectedFileUuid` | `selected_file_id`・`selected-file-id`・`selectedFileId` | `ai_chat/mod.rs` (要求の型)・`turn_context.rs`・画面の `PreviewAiChatPanel.tsx` |
| ジョブのカードの `source_uuid`・`source_path` | 無い。元を言うなら `source_label` (ツールの答えの欄) | `ai_chat/host_schema.rs` |
| `ChatJobOutput.uuid` | `id` | `services/user_jobs` の `JobOutput.uuid` を写す `ChatHost.jobs` (`useRagChatHost`) |
| `save_to_storage` (カード・`CodePayload`・`ChatJob`・ジョブの行の鍵) | `save_to_app` | `services/user_jobs`・`ai_chat/persistence.rs`・`UserJobsProvider.tsx` |
| `sources` の行 (`uuid`・`source_key`・索引の欄) | `AppFile` の形 (`id`・`name`、ほかはアプリのもの)。`id` の無い行は chat-ui が持たない | `search_rag` の当たり (`rag_search.rs`) |
| `/ai/status` の `models.chat.available[].caption`・`models.caption`・`photo`・`tools` | 無い | `ai_chat/status_payload.rs`・`provider.rs` |

## 残したこと・範囲外の気づき

- **ハーネスがモデルに見せない鍵** (`prompt.rs` の `is_internal_id_key`: `uuid`・`*_uuid`・`ino`・`inode`・`source_key` ほか) と、その試験の `source_uuid`・`FILE_UUID` (`prompt.rs`・`approval.rs`) は残した。契約の名前でなく、アプリの行に何が来ても id をモデルに見せない守りで、外すと守りが弱くなる。ハーネスの `item_key` の順 (`source_key`・`path`・`uuid`・`id`) も変えていない: `id` だけにすると、RAG-System の `search_rag` の当たり (同じファイルの別の塊が同じ id) が 1 つにまとまり、モデルが読む `sources` が減る。chat-ui は `id` でまとめるので、ハーネスの方が多く持つことはあるが、chat-ui は `sources` を描かないので見た目は変わらない。
- **`JobPayload` のほかの欄** (`source_label`・`model_id`・`scale`・`target_format`) も、チャットの Rust に書き手が無い (`lift_operation_outcome` は書かない)。アプリがツールの答えの欄で書けば `ToolTraceView` が出すので、名前は汎用で残した。型の上で `JobPayload` に置くか、アプリの欄 (`Fields`) だけにするかは親に聞く。
- **契約の注釈の `folder`・`storage`**: `answers.rs` の「The answer is a place in storage, chosen from the folder tree」(生成物 `turn.generated.ts` の `Pick` の注釈)・`Pick::Folder` の値 `"folder"` (G3 はコードの値として許した)・`contract.rs` の「(the folder is there already)」。契約の番人は文の `folder`・`storage` を見ない (語は `_storage` だけ)。直すなら次の段で。
- chat-ui の試験のデータ (`chatMessages.test.ts`・`chatHostPieces.test.tsx`・`chatStreamEvents.test.ts`) は、アプリのほかの欄の例・`id` の無い行の例として `uuid` を使う。試験は番人が読まないので残した。
- 凍結の写し (`apps/backend-rs/router/turns-frozen`)・`apps/ai-types` の `turn`・`ai-contract` の `user_jobs` (`save_to_storage`) は、前の名前のまま A1 まで残る (直さない)。
