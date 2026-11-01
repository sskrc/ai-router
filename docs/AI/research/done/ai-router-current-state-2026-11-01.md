# AI を RAG-System から分けるための、今の状態 (2026-11-01)

> **2026-11-02 に `done/` へ移した。** この調査は事実だけを書いた文書で、そこから出た修正 (段 A・B・R・C・F・D1・D3) は全部入った。調査の指摘で残るのは、リポジトリを分ける D2 (許可待ち) と、実機でしか確かめられない項目だけで、これらは調査の事実ではなく修正の仕事なので、方針の側 [ai-router-remaining-2026-11-02.md](../../plan/open/ai-router-remaining-2026-11-02.md) が持つ。このため `-remaining` の調査は作らない。行番号と「今の状態」は 2026-11-01 (a2a77156) の時点のもので、いまのコードとは違う。

利用者の問い (11-01):

- AI チャットを複数人が同時に使い、GPU を使うツールを呼んでも正しく動くか。
- LLM の行を束ねて、空いている方を使えるか。
- チャットの添付に、高解像度化・音源の分離・ffmpeg を使えるか。
- 外部の MCP を読めるか。組み込みのツールを MCP と同じように切り替えられるか。
- AI の機能 (チャットのハーネス・LLM の振り分け・GPU の割り振り) を、RAG-System から分けて、ほかのアプリに組み込めるか。

この文書は事実だけを書く。直し方は [ai-router-2026-11-01.md](../../plan/done/ai-router-2026-11-01.md)。
パスは `apps/backend-rs/` からの相対 (違うものは書く)。行番号は 2026-11-01 (a2a77156) の時点の目安。

## 1. チャットの同時実行

- ターンの上限は会話ごとの 1 つだけ。同じ会話の 2 つ目の発言は 409 (`TurnInProgress`) になり、別のタブは走っているターンに合流する (`src/ai_chat/persistence.rs:24-76`・`src/ai_chat/live_turns.rs:135-176`)。
- 全体と利用者ごとの上限は無い。`ActiveTurns` は表だけ (`persistence.rs:40-44`)。`session_id` の無い要求はロックも取らない (`persistence.rs:62-69`)。
- 承認したカードの実行は、会話のロックを取らない (`persistence.rs:78-92`)。カードの実行と新しいターンが、同じ会話で重なりうる。
- LLM の呼び出しは、行ごとの枠 (`max_parallel`、既定 1、最大 64) を取ってから行う (`src/ai_chat/provider.rs:209-226`・`src/services/llm_slots.rs`)。枠は tokio の `Semaphore` で、届いた順。利用者ごとの公平さは無く、待ちの期限も無い (ターンの停止だけが待ちを終える)。
- 添付の画像の説明 (`analyze_image`、`provider.rs:299`) は、行の枠も GPU の確保も取らない。
- 1 段の中のツールは、先頭から 1 つずつ順に走る (`src/ai_chat/agent_step.rs:301-308`)。並列に走るのはサブエージェントだけ。
- サブエージェントは 1 回の `task` で 4 本まで。定数で、設定は無い (`src/ai_chat/subagent.rs:25`)。子は `join_all` で同時に走る (`subagent.rs:637-642`)。利用者ごと・全体の上限は無い。
- `run_code` は、全体 2・1 人 1 の上限を持つ (`FS_CODE_SANDBOX_MAX_CONCURRENT`・`_PER_USER`、`src/common/code_sandbox.rs:91-171`)。実行ごとに新しい作業場所とコンテナを使い、ネットワークは無い。
- 確認待ちのカードは、利用者と会話ごとに SQLite に置く (`src/ai_chat/safety.rs:32-51`)。取り出しは 1 回の書き込みのトランザクションで、二重の実行と他人の実行は防げている (`src/stores/ai_chat_store.rs:1182-1213`)。
- 2 人のターンを同時に流す試験、GPU のツールを 2 つ同時に流す試験は無い。

## 2. GPU の順番待ちとモデルの出し入れ

順番待ちは `core/src/arbiter/` の 1 つ。プロセスの中の static (`core/src/arbiter/mod.rs:33`) で、グループごとの表をメモリに持つ (`core/src/arbiter/gpu.rs:108-113`)。

- クラスは 3 つ: `Interactive` (チャット)・`UserJob` (利用者が待つジョブ)・`Batch` (インデックス) (`gpu.rs:21-32`)。
- チャットのターンはグループを「確保」(claim) するだけで、持たない。確保がある間は、どのクラスにも排他の保持を渡さない (`gpu.rs:75-85`)。バッチは項目の切れ目で道を譲る (`src/workers/stage_batch.rs`)。
- 確保どうしは排他にならない (`gpu.rs:358-373`)。チャットのツール (文字起こし・生成・音楽) も確保で動く (`InteractiveLease::for_tool`、`gpu.rs:469-473`)。
- 文字起こしのツールは、始める前に同じグループのほかのサービスを下ろす (`src/ai_chat/media.rs:686`、`src/common/gpu_group.rs:30-51`)。生成と音楽も同じ (`src/services/user_jobs/remote_ai.rs:208`)。Ollama の行は `unload_all` で全部のモデルが下りる (`core/src/llm.rs:349-354`)。
  - そのため、利用者 B の文字起こしが、利用者 A のターンが使っている LLM を下ろす。A の次の段で LLM が載り直し、Whisper と同時に VRAM に載ろうとする。
  - 終わったら Whisper を下ろす (`media.rs:716`)。別の Whisper の要求が走っていても確かめない。
- チャットの中の音源分離と高解像度化は、`beside_turn` を付けずに `UserJob` の保持を待つ (`src/services/user_jobs/separation.rs:264` → `remote_ai.rs:106-111`、`src/services/user_jobs/upscale.rs:255-257`)。ターン自身の確保が生きている間は保持が通らない (`gpu.rs:79`) ので、エンジンが LLM と同じグループにあると、ターンはジョブを待ち、ジョブはターンの確保が切れるのを待つ。確保は 10 秒ごとに更新され、10 分続いた確保を 60 秒止める規則 (`gpu.rs:575-634`) まで進まない。生成は 10-25 に `beside_turn` で直した (`chat-generation-waits-2026-10-25.md`)。
- ターンは、バッチが道を譲るのを最長 60 秒待ち、その後は黙って横で走る (`src/ai_chat/runtime.rs:771-772`)。ツールは 120 秒。バッチでない保持 (利用者のジョブ) は道を譲らない。
- VRAM の量は知らない。`/etc/rag-system/gpu.json` (`core/src/gpu_inventory.rs`) は名前と compute capability だけを持つ。

## 3. LLM の行の選び方

- チャットは、利用者が選んだ行か既定の 1 行で走る。`row_choice` で選ばない (`docs/AI/prs/ai-chat-default-single-2026-10-26.md`)。10-26 に既定を複数行から 1 行に戻した理由は「画面のモデルと答えるモデルがずれる」。
- 字幕の翻訳・読み上げ・音源分離・生成は、`services::row_choice` で行を選ぶ (`src/services/row_choice.rs`): 死活で落ちている行を後ろへ → グループの混み具合 → 表の順。
- 送る形は `core/src/openai_compat.rs`・`core/src/anthropic_compat.rs`・`core/src/ollama.rs` で、`LlmClient` (`core/src/llm.rs:554`) が 1 つの入口。Anthropic の思考の署名は、前のメッセージ・system・tools に結び付く (`anthropic_compat.rs:187` の `bind_blocks`)。

## 4. 添付とメディアのツール

- 画像・文書・テキストは、チャットの要求に data URL で入る (1 件 12 MB、`src/ai_chat/mod.rs:42-44`)。音声・動画は `POST /api/fs/ai/chat/uploads` に先に送り、`<pool>/ai-chat-uploads/<uid>/<id>` に仮置きして、すぐ文字起こしを始める (`src/ai_chat/uploads.rs`)。
- 送った添付は `<pool>/ai-chat-attachments/<session>/<id>` に置く。チャットの表 (`ai_chat_sessions`・`ai_chat_messages`・`ai_chat_attachments`、`src/stores/schema/metadata.sql:837-941`) は `inodes` を参照しない。フォルダへは `chat_files::save_into` の写しだけで入る。
- **PDF・Office の添付から文字を取り出していない。** バイト列を `String::from_utf8_lossy` で読み、6,000 字まで入れる (`src/ai_chat/attachments.rs:98-101,197-198`)。インデックスには取り出し (`src/workers/rag_index_worker/documents.rs:285` の `extract_document_text`) があるが、チャットは使っていない。
- 添付 (`chat:<id>`) に効くツール:
  - 高解像度化: 確認なしで走り、結果は会話のファイル (`src/ai_chat/tools.rs:844-866`・`src/ai_chat/chat_file_jobs.rs:38-72`)。エンジンはローカルの realesrgan-ncnn-vulkan で、AI サービスの表に無い (`core/src/image_upscale.rs`)。
  - 音源の分離: 同じく会話へ (`src/ai_chat/separation.rs:58-84`)。
  - ffmpeg の変換 (`ffmpeg_convert`): 全部が `chat:<id>` なら会話へ (`tools.rs:738-757`)。自由な引数は受けず、構造化した `advanced` だけ (`src/services/user_jobs/conversion_advanced.rs:5-10`)。
  - 文字起こし・動画のフレーム: `media_transcript`・`video_frames` が `chat:<id>` を受ける (`media.rs:157-213`)。
  - `run_code`: `input_files` に `chat:<id>` を渡せる。イメージに ffmpeg は無い (`deploy/code-sandbox/Dockerfile`)。
- 添付に効かないもの: yt-dlp (フォルダに保存するだけ、`src/ai_chat/operations.rs:923-941`)・`cover_music` の元 (フォルダのファイルだけ、`src/ai_chat/music.rs:51-77`)。

## 5. ツールの表と MCP

- 組み込みのツールは 38 個。`src/ai_chat/tool_spec.rs` の `ToolSpec` の行で、分類 (`Read`・`EditText`・`ChangeFiles`・`Outbound`・`Code`・`Bookkeeping`・`Ask`・`Delegate`) とスイッチを持つ。提供元 (どの機能の束か) の欄は無い。
- 出すかどうかは `Offer { settings, liveness, delegable }` で決まる (`tool_spec.rs:150-180`)。スイッチは設定の行に散らばる: `photo_explorer_enabled`・`media_conversion_enabled`・`image_upscale_enabled`・`code_sandbox_enabled`・`ai_chat_ytdlp_enabled`・`ai_chat_http_request_enabled`・`audio_separation_enabled`・`AI_WEB_SEARCH_ENABLED`。利用者や呼び手ごとに変える仕組みは無い (`Offer` は uid を持たない)。
- 外部の MCP はある (`src/ai_chat/mcp.rs`)。
  - 設定は env の `AI_MCP_CONFIG_JSON`・`AI_MCP_CONFIG_PATH` だけ (`mcp.rs:1064-1080`)。`settings!` の行は無い。
  - 対応する通信の方式は stdio・streamable HTTP・SSE (`mcp.rs:195-219`)。サーバーごとに `allowTools`・`denyTools`・`requireApproval` (既定 true)・`autoApprove` がある。
  - つなぎっぱなしにしない。一覧の取得も呼び出しも、毎回クライアントを作って閉じる。stdio ならプロセスを起動して終える (`mcp.rs:1192-1194,1381-1383`)。
  - 結果はテキストのブロックだけを取り込む。画像・音声のブロックは捨てる (`mcp.rs:1397-1403`)。
  - 一覧の取り直しは `refresh_lock` (tokio の Mutex) の中で全部のサーバーを順に回る (`mcp.rs:1146`)。ターンのツールの組み立てがそれを待つ (`src/ai_chat/schema.rs:749`)。
  - ホストはプロセスに 1 つで、uid を持たない。
- MCP のサーバー側は無い。`rust-mcp-sdk` の `server` の feature は有効だが、使っていない (`Cargo.toml:98`)。
- ほかのプログラムがチャットを呼ぶ口は無い。チャットの API はセッションの Cookie だけで認証し (`src/api/middleware.rs:131-170`)、他のサイトからの POST は断る (`middleware.rs:109-125`)。API キーの仕組みは無い。OpenAI 互換の口も出していない。

## 6. 埋め込み (BGE-M3)

- メインノードで `rag-llama-embedding` (llama-server、`--embedding --pooling cls --parallel 1`、`setup/container/95-units.sh:105`) が常駐する。既定のモデルは `ggml-org/bge-m3-Q8_0-GGUF:Q8_0` (`src/common/embedding_native.rs:347`)。
- 場所は env の `LLAMA_CPP_EMBEDDING_SERVER_URL` (`core/src/native_binaries.rs:21`) で、エンドポイントの表の外。GPU の順番待ちにも入っていない。落ちたら手元の `llama-embedding` の CLI で作る (`embedding_native.rs:414-427`)。
- 枠が 1 つなので、インデックスの埋め込みと検索の問い合わせが同じ届いた順の列に並ぶ。09-24 に 16 件ずつに切って和らげた (記憶 `embedding-server-single-slot.md`)。
- AI ノードでは止める (`setup/container/95-units.sh:29`)。
- しきい値とモデルの組は `src/common/embedding_profile.rs` (検索の方針)。

## 7. ノードの分け方

- `RAG_NODE_ROLE=ai` はセットアップだけのスイッチ。Rust は読まない。AI ノードは `fs` のクレートを作らず、`whisper_service` と `rag_convert_run` だけを作る (`setup/container/60-builds.sh:46-55`)。
- AI ゲートウェイは Caddy のブロック 1 つ (`setup/container/80-caddy.sh:15-67`)。**平文の HTTP** で、`Authorization: Bearer` を `AI_GATEWAY_API_KEYS` と照らす。`docs/setup.md:237` は「Tailscale や閉じた LAN に限る」と書く。
- 順番待ちはメインノードのバックエンドの中にしか無い。HTTP の口は `/api/v1/worker/arbiter/*` で、同じ機械のインデックスのワーカーだけが使う (`src/api/mod.rs:745-754`・`src/workers/rag_index_worker/backend.rs:598-615`)。AI ノードには順番待ちが無い。
- 1 つの AI ノードを複数の RAG-System で使うと起きる 4 件 (呼び出し元をまたぐ優先度・ほかの呼び出し元のモデルを下ろす・分離の 409・鍵ごとのジョブ) は [ai-backend-api-keys-remaining-2026-10-28.md](../done/ai-backend-api-keys-remaining-2026-10-28.md) にある。10-30 に「行わない」と決め、11-01 に覆した。

## 8. チャットがファイル共有の部分に頼っているもの

- `src/ai_chat/` は 48 ファイル、約 33,000 行 (試験を除くと約 20,300 行)。31 ファイルが `ChatContext` か `AppContext` に触れる。`AppContext` (`src/services/context.rs:21-80`) は、ファイルの木 (`TreeStore`)・`FileOps`・SQLite の店・ジョブ・HTTP のクライアントなどを持つ。
- ファイルに触れない (`fs` のクレートの型を使わない) のは、`config`・`edit_match`・`events`・`followup`・`lines`・`loop_guard`・`mcp`・`searxng`・`text_diff`・`todo_tool`・`trace`・`util`・`ytdlp_post` の約 6,700 行。
- ファイルに結び付くツール: `search_rag`・`search_files`・`list_files`・`read_file`・`open_original_file`・`inspect_file`・`grep_files`・`edit_file_*`・`write_file`・`move_file`・`delete_file`・`create_directory`・`photo_search`・`save_chat_files`・`present_files`。書き込みは `FileOps` に `OpCtx::user(uid, Source::Chat)` を渡す (`src/ai_chat/operations.rs:14-15`)。
- ほかに `user_jobs` (生成・分離・変換)・`liveness`・`search::rag`・写真の検索・メディアのメタデータ・`row_choice`・プール (アップロード) に頼る。
- 画面 (`apps/frontend-web/src/components/AIChat/`) は 58 ファイル・約 10,300 行と CSS Modules 23 個。全体の `index.css` にも `.chat-` の規則が 175 個ある。ほかの部分から読むもの:
  - ファイルのプレビュー `FullPreviewOverlay` (`AIChat.tsx:282-294`)
  - フォルダの選択 `PathPickerModal` (`ask_user` の pick と、添付の保存)
  - ファイルのカード `PresentedFiles` (エクスプローラの `Thumbnail`・`explorerLink`・`fs/events` のサムネイルの更新)
  - `UserContext`・`ConfigContext`・`UserJobsContext`
  - ルーター (`navigate`)・`ShortcutModalScope`
- 埋め込み用の入口 (別のビルド) は無い。Caddy は `X-Frame-Options SAMEORIGIN` を送る (`setup/container/80-caddy.sh:443-452`)。

## 9. インデックスの待ち行列

- 待ち行列は SQLite の `task_queue` (`src/stores/schema/metadata.sql:749-774`)。1 行の `payload` は参照 (ファイルの uuid など) の JSON で、画像やファイルの中身は入らない。
- ファイルごとの仕事は id が決まっている (`rag_index:<uuid>`)。同じファイルを何度積んでも 1 件で、走るときに最新の中身を読む (`src/stores/task_queue_store.rs:253-269`)。
- ワーカーは先に GPU のグループを借り、そのあとで段の分をまとめて取る (`src/workers/stage_batch.rs` の `StageRunner`)。グループを空けてから流し、項目の切れ目でチャットに道を譲り、最後にまた空ける。
- 貸し出し (lease) は期限で切れ、行は待ちに戻る (`MAX_LEASE_SECONDS`、`src/services/task_queue/protocol.rs:33`)。
- AI に渡すのは縮めた写し (静止画は長辺 1536、音声は 16 kHz の FLAC。記憶 `ai-analysis-image-is-not-the-original.md`)。
