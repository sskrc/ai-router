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
| yt-dlp の起動・検索の語・仮想パスの分け方。`util.rs` から。`util.rs` に残るのは、URL を伏せた文 (`shown_error`) だけ | `ytdlp_util.rs` |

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
