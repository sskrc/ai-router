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

## 段階 5: ループ本体を `ai-harness` に移した

ループ・確認待ちの判定・ループ守り・プロンプト・`tool_search`・`todo_write`・`ask_user`・`task`・外部 MCP・`web_search`・`http_request`・`create_simulation`・`run_code` とそのサンドボックス・追い打ちのターン・トレース・出来事・呼び手のツールの組と型を、`harness/src/` に移した (30 ファイル、`ai_chat/` の 30 ファイル余りと `common/code_sandbox.rs` から)。`fs` の `ai_chat/` に残るのは、サーバーの側だけ。

### 切った糸

| 糸 | どう切ったか |
| --- | --- |
| 文脈 | クレートに `ChatContext` (設定・HTTP・モデルの状態と枠・行の選び方・死活 `Reachability`・カードの店・会話のファイルの店・呼び手を作る口・`run_code` の入出力・画像の写し) と `ChatState` (走ったカードの記録・トレース・MCP・呼び手の覚え)。`fs` の側は `ServerChat` (`app` を持ち、`ChatContext` に `Deref`) と `ServerState` (`ChatState` に `Deref`、アップロード・音声入力・走っているターンなど)。ループの関数は `&ChatContext` を取り、`fs` から `&ServerChat` を渡せる |
| 呼び手を作る口 | trait `OwnHosts` (`set_for`・`for_card`・`index`・`run_named`)。`fs` の `ServerHosts` が `FsHost`・`MediaHost` を作る。タスクの子・カードを押したとき・承認された読みのカードが使う |
| `run_code` の入出力 | trait `CodeFiles` (`open_input`・`check_save`・`save`)。`fs` の `ServerCodeFiles` (`code_files.rs`) が、ストレージのファイルの読みと、成果物の保存を持つ。サンドボックス (`code_sandbox.rs`、docker) はクレートへ |
| 画像の写し | trait `ImageCopies` (`copy_bytes`・`copy_thumbnail`)。ImageMagick と HEIC の読みは `fs` の `image_copy.rs` に残し、`ServerImages` が答える。写しの型 `ImageCopy` と、バイト列から種類を見る `sniffed_coder` はクレートへ |
| 道具の振り分け | `dispatch.rs` (`dispatch_tool`・`execute_pending_operation_in`・MCP の確認待ちの実行) をクレートへ。呼び手のツールは `OwnHosts::run_named` に頼む |
| 定義 | `schema.rs` はハーネスの 8 個の定義だけ。ファイルとメディアの定義 `host_defs` は `fs` の `host_schema.rs` |
| `ChatRequest` | ループは読まない。`ApprovalPolicy::asked_for`・`operation_followup` が欄を直に取る。`request_message_content` は `attachments.rs` (サーバー) へ |
| 止める印 | `turn_stop.rs` (task-local) をクレートへ |

### `rag-core` の番人との関係

クレートのソースは `rag-core` の `source_scan` に見えないので、番人が名指すファイルは `fs` に残した。

- `src/ai_chat/provider.rs`: 返事を読む所の一覧 (`http.rs`) が名指す。モデルの選択肢の一覧 (`/ai/status` 用) だけを置き、ターンの行の選び方・呼び出しは `llm_calls.rs` (クレート)。
- `src/ai_chat/util.rs`: yt-dlp を起動する部品 (`converter.rs` の `only_yt_dlp_keeps_the_network`、`logging.rs` の `println!` の数)。
- `src/common/code_sandbox.rs`: 本体はクレートへ移し、コンテナを起動する試験 (`eprintln!` が 1 つ。`logging.rs` の数) だけがここに残る。

`harness/src/guards.rs` に、同じ趣旨の検査を写した: 変わる static は名簿にある (`TURN_STOP`・`GATE`・`ACTIVE`・`STDIO_RUNS` と、試験の 2 つ)・外のプログラムは変換器を通す (docker と `setpriv` を除く)・返事は上限つきの読みで読む (reqwest の `.json()`・`.text()`・`.bytes()` を直に呼ばない)・印字しない。

### 試験

ループのファイルにあった試験は、サーバーの全部の手 (`test_chat()`) を使うものが大半なので、`fs` の `ai_chat/loop_tests/` に移した (`use crate::ai_chat::*` で、クレートの公開の項目を読む)。ループ本体は `pub` にした (試験とサーバーの側から使うため)。試験の補助 (`ReadHook`・`seed_for_test`・`run_turn_stoppable` など) は、feature `test-support` の下に置き、`fs` の dev-dependencies が付ける。

### アプリが言うことば (`AppPrompt`)

ハーネスの文は、アプリの名前・ツールの名前・ファイルの置き場の言葉を持たない。アプリの文は `OwnHosts::prompt()` が答える `AppPrompt` にある。`fs` の `ServerHosts` が RAG-System の文を持つ。

| 欄 | 何を言うか |
| --- | --- |
| `identity` | プロンプトの 1 行目 (誰か)。既定は「あなたはツールを使えるアシスタントです。」 |
| `rules` | ツールの規則の間に入る行 (ファイルの仮想パスと `chat:<id>`、検索・ファイル操作・メディアで結果を見て続けること) |
| `cautions` | 信頼できないデータの警告に足す行 (ファイルとメディアのツールの名前を挙げた警告) |
| `child_rules` | タスクの子のプロンプトに入る行 |
| `substitutions` | ツールの案内の文の中の `{名前}` を替える語 (高解像度化のモデルの一覧) |
| `check_before_change` | フルアクセスで、変える前に何で対象を確かめるか |
| `filed_sound_hint`・`filed_image_hint` | MCP の結果の音・画像を会話に出したとき、モデルに言う使い道 |
| `user_agent` | モデル自身の HTTP 要求の `User-Agent`。既定は `ai-chat/1` で、RAG-System は `RAG-System-chat/1` |

`ToolSet::app` が持ち、`direct_system_prompt`・`approval_instruction`・`tool_guide_lines` にも渡る。画面に出す結果を要約にたたまない印は、ツール名の列でなく `ToolSpec::shown_whole` (`run_code`・`present_files`・`ffmpeg_convert`・`yt_dlp_download*`)。`chat_lookup` の誤りの文からは、ツール名を外した。「ストレージ」と書いていた所 (`run_code` の保存・案内) は「ファイル」と書く。

番人 `harness/src/guards.rs` の `the_harness_says_nothing_of_the_app` が、ハーネスの本番のソース (コメントと `#[cfg(test)]` の後ろを除く) に、ファイルとメディアのツールの名前・`RAG-System`・`RAG/`・「ストレージ」が無いことを見る。

### ハーネス自身の試験

`harness/src/testing.rs` (feature `test-support`、または試験): サーバーの手を持たない `ChatContext` を作る `test_chat()`。設定はメモリ (`MemorySettings::edit`)、カードの店と会話のファイルの店はマップ (`MemoryPending`・`MemoryFiles`)、呼び手・ストレージ・変換器は何も持たない (`NoApp`)、死活は全部応える (`AllUp`)。`turn_loop` の試験 8 件・`tool_index` の 1 件・`todo_tool` 1 件・`trace` 4 件・`subagent` 7 件・`http_request` 12 件 (管理者が入れるまで出ない道具の 1 件は `test_chat()` の設定の編集で通す) は、`fs` を使わずにクレートの中で通る (`cargo test -p ai-harness` 41 件)。

## 残したこと

- ループのファイルの試験のうち、サーバーが要るものは `fs` の `ai_chat/loop_tests/` に残した (ストアとプールとツリーを使う `agent_step`・`approval`・`ask_user`・`followup`・`host_tools`・`llm_calls`・`prompt`・`mcp`・`run_code`・`schema`・`searxng`・`simulation`・`tool_set`・`tool_spec`。ファイルのツールの行を前提にする `loop_guard`)。`mcp` の 27 件のうち 24 件はサーバーを使わないが、同じモジュールの共有の部品 (`ONE_AT_A_TIME`・試験用の MCP サーバーの文) と、プールと ImageMagick を使う 3 件が同居しているので、まだ分けていない。
- `transcript_append` の置き場所 (B4 のまま。C3 の前に利用者が決める)。
- `rag-core` の AI の部分 (`llm`・`openai_compat` など) のクレートへの移動は D2 の範囲。

## 次に確かめること (dev の画面で、使い捨てのフォルダと会話で。共有の dev に書くので、この段では行っていない)

1. 「/<使い捨て>/memo.txt に『こんにちは』と書いて」: 書き込みのカードに差分が出て、押すとファイルができる (`FsHost` の `Preview` → カード → `Execute`)。
2. 「/<使い捨て>/new を作って」: フォルダを作るカード。押すと作られる。
3. メディアのカード (`MediaHost`): 「この動画を mp4 に変換して」(`ffmpeg_convert` のカード、押すとジョブの進み具合が出る)・「画像を高解像度化して」(`image_upscale`、カードの要約と元・倍率の欄が出る)・「yt-dlp で <URL> の情報を」(`yt_dlp_info` のカード、押した後の結果は、そのカードを出した行にだけ渡る)。
4. 文字起こし・フレーム: 音声か動画を添付して「何を話している?」「何が映っている?」(`media_transcript`・`video_frames`。実行中の 1 行 (進捗) がカードに出る)。
5. 「常に許可」を押した後の同じ種類のカードが、確認なしに実行される。フルアクセスでも通る。
6. サーバーを再起動して、押していないカードを押しても実行される。
7. 会話の続き・停止・つなぎ直し (B4 の「次に確かめること」)。

## 確かめたこと

- `cargo test -p ai-harness` 4 件 (番人 3・行の切り方 1)。
- `cargo test -p fs --lib`: 1662 件通過・失敗 3 件は前から落ちるもの (`pdftotext_and_soffice…`・`a_job_reserves_the_disk_until_its_work_is_over`・`a_child_cannot_read_the_workers_environment`)。`ai_chat` の 411 件、番人 `loop_boundary`・`layering`・`duplicate_functions` を含む。
- `cargo clippy -p ai-harness --all-targets -- -D warnings`: 0 件。`cargo clippy -p fs --all-targets -- -D warnings`: 前から落ちる `subtitle_translate.rs` の `await_holding_lock` 1 件だけ。
- dev: コミット `bf1b7e61` の `git archive` を別名の clean-src (`clean-src-b5`) に展開し、`fs`・`rag_index_worker`・`rag_parse` を `RAG_BUILD_*` を渡して作り直した (3 分 49 秒)。`rag-backend` と `rag-index-worker` を入れ直し、`/api/fs/system/version` が `bf1b7e61`・`dirty: false`、2 つとも `active`。スキーマは変えていない。`/api/fs/ai/status` の `tools` は前と同じ 28 個 (メディアのツールがファイルのツールの後ろに並ぶ)。セッションなしのターンを実機のモデルで通し、`metadata`・`done` で閉じた。
- **未**: e2e のチャットの台本 (画面は変えていない。F6 が同じ木で画面を書き換え中のため、前後の撮り直しは見送った)。dev でメディアのツールのカード (yt-dlp・変換・高解像度化・生成・分離) を実際に押す確かめ (dev への書き込みを避けて未。道は `media_host.rs` と `generation`・`separation`・`tools` の試験が通している)。
- dev (段階 5・6 の後): `git archive` のコミット `fea23f1a` (段 B5 の 8 を含む) を別名の clean-src (`clean-src-b5b`) に展開し、`fs`・`rag_index_worker`・`rag_parse` を `RAG_BUILD_*` を渡して作り直した (2 分 15 秒)。`rag-backend` と `rag-index-worker` を入れ直し、`/api/fs/system/version` が `fea23f1a`・`dirty: false`、2 つとも `active`。スキーマは変えていない。`/api/fs/ai/status` の `tools` は前と同じ 28 個。セッションなしのターンを実機のモデルで通し、`metadata`・`done` で閉じた。展開した木 (`clean-src-b5`・`clean-src-b5b`) とビルドの記録は、削除の安全確認に止められて消せていない (dev の `/var/lib/rag-system/dev/` にある。要らなければ消してよい)。
- e2e の台本 (`e2e/checks.mjs chat`): **未**。コミット `HEAD` の画面のビルド (`e2e/build.sh HEAD`) が、F6 の pnpm の workspace 化の途中で、解決できない import で落ちた。作業ツリーのビルドは、F6 の書きかけが入るので流していない。画面はこの段で変えていない (型の生成物 `chatTools.generated.ts` の 1 行の並びだけ)。F6 が済んだ後に流す。
- dev (最後): コミット `3170318c` を `clean-src-b5c` に展開してビルドし (2 分 39 秒)、`rag-backend`・`rag-index-worker` を入れ直した。`/system/version` が `3170318c`・`dirty: false`、2 つとも `active`、`/ai/status` の `tools` は 28 個、セッションなしのターンは `metadata`・`done` で閉じた。dev の `clean-src-b5`・`b5b`・`b5c` は、削除が安全確認に止められるので残してある。

