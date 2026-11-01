# クレート `ai-harness`: ハーネスを `fs` から分ける (段 B5、2026-11-01、途中)

方針は [ai-router-2026-11-01.md](../plan/open/ai-router-2026-11-01.md) の B5 (設計は §10 のリポジトリ)。
前の段は [turn-loop-and-driver-2026-11-01.md](turn-loop-and-driver-2026-11-01.md) (B4、ループから保存を外す)・
[files-as-host-2026-11-01.md](files-as-host-2026-11-01.md) (B3b、ファイルのツールを `FsHost` に)・
[host-tools-contract-2026-11-01.md](host-tools-contract-2026-11-01.md) (B3a、呼び手のツールの取り決め)。

B5 は大きい。この文書は、済んだ所までの記録で、段階ごとに足す。**B5 はまだ ✅ ではない。**

## 段階 1: クレートと、頼る先を持たない型

`apps/backend-rs/harness/` にクレート `ai-harness` (ライブラリ `ai_harness`) を作り、workspace に足した。頼るのは `rag-core` だけで、`fs` は `ai-harness` に頼る。向きは Cargo が守る。

| 何 | どこ |
| --- | --- |
| 呼び手との取り決め (`HostToolSpec`・`HostToolCall`・`HostToolOutcome`・`ApprovalCard`・trait `HostTools`)。`fs` の `host_tools.rs` の `mod contract` をそのまま移した。ts-rs の派生は feature `ts` の下 (画面の型を書く試験は `fs` の `host_tools.rs` に残り、`fs` の dev-dependencies が feature を付ける。`hostTools.generated.ts` の先頭の「どの試験が作ったか」は変わらない) | `harness/src/contract.rs` |
| ループが頼む口 3 つ (`CurrentSettings`・`PendingStore`・`ChatFiles`) と、その型。B4 の `ports.rs` を移した | `harness/src/ports.rs` |
| 答える言葉・行の切り方 | `harness/src/language.rs`・`lines.rs` |
| 文字を揃える 2 つの関数 (`normalize_whitespace`・`trim_text`)。`fs` の `common::text` はここから再エクスポートする (1 か所に保つため) | `harness/src/text.rs` |
| 番人: 依存に `fs` が無い・`fs` の型の名前 (`AppContext`・`TreeStore`・`FileOps`・`ai_chat_store`・`crate::stores` など) をソースが名指さない・環境変数を自分で読まない | `harness/src/guards.rs` |

## 判断

- **`rag-core` の `source_scan` は `src/` と `core/src/` だけを読む。** `harness/src/` のソースは、`rag-core` にある番人 (`http.rs` の AI クライアントの一覧・`converter.rs` の外部プログラムの一覧・`logging.rs` の `println!` の数) には見えなくなる。`rag-core` は変えない (B5 は ● ではない) ので、`harness/src/guards.rs` に同じ趣旨の検査を足していく (段階が進んで該当のファイルが移ったとき)。

## 段階 2: ループの側に入る部品を、`fs` の中で先にファイルに分ける

クレートへ移す前に、サーバーの側と同居していた部品を、`fs` の中で別のファイルに分けた (動かす先が `ai-harness` に変わるだけで済むように)。どれも振る舞いは変えていない。ループの側のファイルとして番人 `loop_boundary` の `LOOP` に足した。

| 何 | どこ (新しいファイル) |
| --- | --- |
| 道具の結果 (`ToolResult`・`ToolPayload` とその欄・`ToolDef`・`ChatSessionState`)。`mod.rs` から。`ToolResult::err_of_file` は、`fs` の型 `EditError` を知らないように `err_with_file_free` にし、`EditError::result` が呼ぶ。`McpToolMapping` は `mcp.rs` へ | `result.rs` |
| ステップの周りの手 (下書きを取り下げる・閉じる出来事・画面に出す結果の整え・実行中の 1 行・促しの文)。`runtime.rs` から | `loop_support.rs` |
| 引数を読む手 (`field_str`・`as_usize`・`parse_string_list` ほか)・確認待ちのカードを作る `pending_operation`・Web に出る道具の URL の規則 (`parse_http_url`・`refuse_non_public_url`)・上限つきの読み (`read_capped`)。`fs_helpers.rs` から | `args.rs` |
| 確認待ちのカードの登録・取り出し・戻し。`safety.rs` から | `pending.rs` |
| URL を伏せた文 (`shown_error`)。ループの側。`util.rs` から | `error_text.rs` |
| yt-dlp の起動・検索の語・仮想パスの分け方。サーバーの側。`rag-core` の番人 (`only_yt_dlp_keeps_the_network`・`println!` の数) が `src/ai_chat/util.rs` を名指すので、ファイルの名前は `util.rs` のまま | `util.rs` |

- 会話のファイルの一覧の文 (`recent_note`) は、ループが引かず、ドライバーが作ってループに渡す (`TurnInput::files_note`)。前は `attachment_ids` を渡して、ループが `ChatFiles` を引いていた。ループの試験は「渡された文が、ユーザーの文の前の 1 通になる」を見る。一覧の文の中身の試験は `chat_files.rs` のまま。
- 会話のファイルの名前の頭 (`chat:`)・検索のサムネイルの名前の頭・`reference` は、ループも使うので `ports.rs` (クレートの側) に置いた。

## 段階 3: メディアと生成のツールを、呼び手 `MediaHost` にした

ファイルのツール (B3b の `FsHost`) と同じ形で、メディアと生成の 13 個 (`yt_dlp_search`・`yt_dlp_info`・`yt_dlp_download`・`yt_dlp_download_search`・`ffmpeg_convert`・`image_upscale`・`generate_image`・`generate_music`・`generate_music_turbo`・`cover_music`・`separate_audio`・`media_transcript`・`video_frames`) を、組み込みの表 (`Tool`) から外し、`fs` の側の呼び手 `MediaHost` (`media_host.rs`、`HostTools`、`in_process`) のツールにした。ループが動かすのは、表に残った 8 個 (`run_code`・`web_search`・`todo_write`・`ask_user`・`task`・`tool_search`・`http_request`・`create_simulation`) と MCP だけになった。C3 で AI-Router の組み込みに替わるまでの形。

| 何 | どこ |
| --- | --- |
| `MediaTool` (13 個の行。`ToolSpec` と同じ形)・`MediaHost` (`for_turn`・`for_card`)・`execute_media_operation`・`HostSwitch` (メディアの側の入り切り) | `media_host.rs` (新規) |
| `dispatch_tool` の 13 個の腕を `MediaHost::run_tool` へ。押されたカードの実行の腕 (`execute_pending_operation_in`) を `execute_media_operation` へ | `tools.rs`・`operations.rs` |
| 道具の入り切り `Switch` を、列挙から関数の組 (`on`・`off_error`) にした。ハーネスの 5 つ (`ALWAYS`・`CODE_SANDBOX`・`WEB_SEARCH`・`HTTP_REQUEST`・`DELEGATION`) だけが残り、呼び手のは `HostSwitch` から `Switch` に変える | `tool_spec.rs` |
| `Offer` の `liveness` を、`fs` の `Liveness` から、ハーネスが頼む trait `Reachability` (`RowLiveness` + 音楽エンジンの能力) にした。`Liveness` の実装は `server_ports.rs` | `tool_spec.rs`・`server_ports.rs` |
| 結果を呼び手の答えにする `answer_of` が、結果の欄 (`payload`: 仕事のカード・作ったファイル・提示したファイル) も `data` に載せる。カードを作った結果が持つ欄 (要約・仕事の元と倍率) は、カードの欄 `event_fields` に入れ、ターンが結果に戻す | `fs_host.rs`・`host_tools.rs` |
| 外のデータをもたらすカード (`yt_dlp_info`・`yt_dlp_search`) は、カードの欄 `outside_data` で名乗る (前は `Tool` の名前で見分けた) | `followup.rs`・`tools.rs` |
| 進捗を出さず重い行 (`media_transcript`・`video_frames`) は、並列に走らせない印 `ToolSpec::heavy` を持つ (前は `Tool::runs_in_the_conversation` に入っていた) | `tool_spec.rs`・`agent_step.rs` |

### 判断

- **進捗の出し先は、呼び手を作るときに渡す。** 会話の本線のターンは、ストリームの送り口を `MediaHost` に渡し、`media_transcript` と `video_frames` は実行中の行をカードに出す。タスクの子には渡さない (前と同じ: 子の道には進捗が無い)。呼び手の取り決め (`contract`) には進捗を足さなかった: 遠隔の呼び手には進捗の口が無い (R6 のターン API には無い)。
- **ツールの並びが変わった: 表 (8 個) → MCP → ファイル → メディア → アプリ。** プロンプトの案内の文は、ファイル → メディア → 表の順になる (前は表の中に `run_code` がメディアの間にあった)。`chatTools.generated.ts` は `run_code` の行が 3 行下がっただけ。
- **旧い形のカードは押せない。** B3b と同じ: `host_call` の無いメディアのカードは「unsupported operation kind」になる (カードの有効期限は 6 時間)。

## 段階 4: ツールの事実の索引 `ToolIndex` とループ守りの台帳

- ループが名前でツールの事実を引く所 (`spec_of`・`class_of`・`is_builtin_name`・`tools_that_ask_first`) は、`FileTool`・`MediaTool` の静的な表を直に引いていた。`ToolIndex` (`tool_index.rs`) に替えた。ハーネスの表 (`Tool`) と、ターンの呼び手の組が持つ「同じプロセスの呼び手の行」(`HostToolSet::with_own(host, specs)`) を引く。ターンの状態 `ChatSessionState::tools` と `ToolSet::index` が持ち、`AgentLoop::with_hosts` が組から作る。名前だけで引く関数 (`call_signature`・`tool_reads`・`reads_storage`・`should_merge_sources`・`event_result_for_user`・`tool_call_detail`・`approval_instruction`・`read_confirmation_card_seen_by` ほか) は索引を第 1 引数に取る。静的な名簿 (OnceLock) は使っていない。
- `HostToolSet::new` が断る名前は、ハーネスの表の名前・`mcp__`・`tool_search` だけになった (`fs` の名前はクレートが知らない)。ファイルやメディアの名前を取る呼び手は、サーバー自身の呼び手と組にするときに `Duplicate` で断られる。このとき、ターンは呼び手のツールを外してサーバー自身のツールだけで進む。
- `FileOperationLedger` (未完了の台帳) は、ファイルの名前を知らない。`ToolSpec::target` (呼び出しの引数から、変える場所を出す関数) の欄を足し、台帳はそれだけを引く。ファイルのツールの行 (`edit_file_*`・`write_file`・`move_file`・`delete_file`・`create_directory`) が、自分の場所の出し方を持つ。
- 前の「残り」の 1・2 はこれで済み、残りは次の 4 つ (下)。

## 残り (次の段階)

B5 はここまで。ループ本体はまだ `fs` の `ai_chat/` にあり、クレートに移ったのは、頼る先を持たない型 (段階 1) だけ。段階 2・3 は、移すための下ごしらえで、`fs` の中で済んでいる。残りは、移す作業と、移すために切る糸 (段階 4 で 2 つ済んだ。下の 3〜6)。糸の調査 (どのファイルが何に頼るか) は済んでいて、次のとおり。

1. **ツールの事実の引き方 (`spec_of`・`class_of`・`is_builtin_name`)**。`FileTool`・`MediaTool` の静的な表を直に引いている (承認・ループ守り・並列・プロンプト・サブエージェント・`runtime` の画面向けの整え)。クレートの側は、呼び手が名乗る事実 (`ToolSpec` から切った表) を引く形にする。案: 呼び手を作るとき `HostToolSet::with_own(host, specs)` で表を渡し、ターンの `ChatSessionState` が索引 (`ToolIndex`) を持つ。名前だけで引く関数 (`tool_reads`・`edits_storage`・`should_merge_sources` など 15 か所ほど) に索引を渡す。
2. **ループ守りの台帳 `FileOperationLedger`**。ファイルの名前 (`FileTool::WriteFile` など) と、引数から行き先を出す関数 (`write_file_destination`・`directory_target`) を知っている。`ToolSpec` に「呼び出しの行き先を引数から出す関数」の欄を足し、台帳はそれだけを使う。
3. **`ChatContext`・`ChatState`・`ChatRequest`**。ループの手 (設定・HTTP・モデルの状態と枠・行の選び方・カードの店・ファイルの店・MCP・読んだ印・トレース・止める印) をクレートの `ChatContext` に、サーバーの手 (`app`・アップロード・音声入力・開始時の測定・呼び手の覚え) を `fs` の側に分ける。`fs` の `ChatContext` はクレートのものに `Deref` する (欄はそのまま `state.settings` と読める)。`Liveness` は `Reachability` (入っている) で渡す。`provider.rs` の「モデルの選択肢の一覧」(`/ai/status` 用) は `fs` に残し、行の選び方と呼び出しをクレートへ。`ApprovalPolicy::from_request`・`request_message_content` (`ChatRequest` を読む) はドライバーの側へ。
4. **呼び手を作る口 `OwnHosts`**。`own_hosts`・`local_host`・`run_in_process` (タスクの子の呼び手・カードを押したときの呼び手・承認された読みのカードの実行) を、クレートが頼む trait にし、`fs` が実装する。
5. **`run_code` の入出力**。入力 (ストレージのファイル・会話のファイル) を読む所と、出力を保存するカード (`code_sandbox_save`、`FileOps`) を、呼び手の口にする。サンドボックス (`common/code_sandbox.rs`、docker) はクレートへ。
6. **止める印 (`persistence.rs` の `TURN_STOP`・`run_turn_bound`・`until_turn_stopped`)** はループが使うので、クレートへ。

移すときに要るもの (調査で分かった):

- **試験の土台**。ループのファイルの試験は 150 件ほどが `api::test_support` (サーバーの全部の手) と `state.app.settings`・`state.app.ai_chat_store` を使っている。クレートの側に、メモリの設定 (`CurrentSettings`)・メモリの `PendingStore`・`ChatFiles` を持つ試験用の `ChatContext` (feature `test-support`) を作り、`state.app.settings.stored()/save()` の組 (35 か所) をそれに替える。`turn_loop` の試験が既に同じ形の偽物を持っている。
- **`rag-core` の番人はクレートのソースを見ない** (段階 1 の判断)。`http.rs` (AI クライアントの一覧と、返事を読む所の上限)・`converter.rs` (外部プログラムの起動: `mcp.rs` の `setpriv`)・`logging.rs` (`println!`)・`fs` の `mutable_statics` (`mcp.rs` の `STDIO_RUNS`) の趣旨を、`harness/src/guards.rs` に写す。`rag-core` を変えない前提のまま。
- ループが使う `fs` 側の共通部品: `common::code_sandbox`・`common::imagemagick`・`common::disk_floor` (`mcp.rs`)・`services::photo_derivatives`・`common::thumbnail` (`image_copy.rs`)・`common::document_text`。クレートへ移すか、口にするかを、ファイルごとに決める (`image_copy.rs` の HEIC の読みは `fs` の側の部品に頼る)。
- 画面の型 `chatTools.generated.ts` を書く試験 (`tool_spec.rs`) は、呼び手の表も含むので `fs` に残る。

## 確かめたこと

- `cargo test -p ai-harness` 4 件 (番人 3・行の切り方 1)。
- `cargo test -p fs --lib`: 1662 件通過・失敗 3 件は前から落ちるもの (`pdftotext_and_soffice…`・`a_job_reserves_the_disk_until_its_work_is_over`・`a_child_cannot_read_the_workers_environment`)。`ai_chat` の 411 件、番人 `loop_boundary`・`layering`・`duplicate_functions` を含む。
- `cargo clippy -p ai-harness --all-targets -- -D warnings`: 0 件。`cargo clippy -p fs --all-targets -- -D warnings`: 前から落ちる `subtitle_translate.rs` の `await_holding_lock` 1 件だけ。
- dev: コミット `bf1b7e61` の `git archive` を別名の clean-src (`clean-src-b5`) に展開し、`fs`・`rag_index_worker`・`rag_parse` を `RAG_BUILD_*` を渡して作り直した (3 分 49 秒)。`rag-backend` と `rag-index-worker` を入れ直し、`/api/fs/system/version` が `bf1b7e61`・`dirty: false`、2 つとも `active`。スキーマは変えていない。`/api/fs/ai/status` の `tools` は前と同じ 28 個 (メディアのツールがファイルのツールの後ろに並ぶ)。セッションなしのターンを実機のモデルで通し、`metadata`・`done` で閉じた。
- **未**: e2e のチャットの台本 (画面は変えていない。F6 が同じ木で画面を書き換え中のため、前後の撮り直しは見送った)。dev でメディアのツールのカード (yt-dlp・変換・高解像度化・生成・分離) を実際に押す確かめ (dev への書き込みを避けて未。道は `media_host.rs` と `generation`・`separation`・`tools` の試験が通している)。
