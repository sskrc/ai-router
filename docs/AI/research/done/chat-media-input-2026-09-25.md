# チャットは動画・音声を扱えない — 調査 (2026-09-25)

依頼: 「AI チャットに動画/音声をアップロードしたら Whisper で文字起こしし、特定のフレームを抽出できるように。
既存の動画についても、文字起こしや特定のフレームをモデルの入力にするツールがあってもよい」。
ここでは現状の事実だけを書く。方針は [plan/done/chat-media-input-2026-09-25.md](../../plan/done/chat-media-input-2026-09-25.md)。

## 要点

- **チャット側には動画・音声の経路が 1 本もない。** 添付は弾かれ、既存ファイルを
  `open_original_file` で開くと生バイトを UTF-8 として読んだ文字化けが返る。
  `docs/AI_Chat.md` は「音声/動画は文字起こし結果を返す」と書いているが、
  この実装は最初のコミット (ee739e2) から一度も存在していない。
- **メディア側の部品はほぼ揃っている。** 全音声・動画はインデックス時に自動で文字起こし (既定オン) され、
  時刻付きチャンクが指紋付きで RDB にある。任意時刻の 1 枚抽出、キーフレームごとの SigLIP ベクトル、
  代表シーン、フレームキャプション、埋め込み字幕の読み取りもある。
  モデルに画像を直接渡す口 (`llm_images`) と、画像を会話に残す置き場 (`ai_chat_attachments`、`run_code` の図) もある。
- **繋ぐときの障害は 4 つ。** 添付が data URL で 12MB まで / whisper はマルチパート専用 /
  whisper とチャットモデルが同じ GPU グループにいる / 使いたい関数がどれも `pub(super)`。

---

## 1. チャット側の現状

### 1-1. 添付 (フロント)

- 添付の入口は、ファイル選択・貼り付け・ドロップの 3 つ。どれも `processFiles` (`AIChat.tsx:1115-1239`) に集まる。
  画像と文書は `readAsDataUrl` で base64 の data URL にし、JSON 1 本で `ai/chat` に POST する。
  **先にアップロードする経路はない。**
- 上限 (`chatAttachments.ts:47-51`) は次のとおり。

  | 対象 | 上限 |
  | --- | --- |
  | テキスト | 1 件 512KB / 合計 1MB |
  | バイナリ | 1 件 12MB / 合計 24MB |
  | 画像 | 4 枚まで |
- ファイル選択の `accept` (`AIChat.tsx:3359`) に audio / video は無い。
  ドロップと貼り付けは `accept` を通らないので、実際には次のように弾かれる。
  1. mp4 / mp3 / wav / m4a は画像でも文書でもないので、テキストの経路に落ちる (`:1199-1230`)。
  2. 512KB を超えるか `looksLikeText` に落ちると、`chat.attachments.unsupported`
     (「サポートされていないバイナリファイル」) が出て添付されない。
- 型も `'image' | 'text' | 'document'` しか持たない (`chatTypes.ts:12-39`)。

### 1-2. 添付 (バックエンド)

- `ChatAttachment` (`ai_chat/mod.rs:51-62`) のフィールドは次の 7 つ。

  | フィールド | 型 |
  | --- | --- |
  | `kind` | `String` |
  | `name` | `String` |
  | `mime` | `String` |
  | `size` | `usize` (クライアントの自己申告) |
  | `content` | `Option<String>` (テキスト) |
  | `data` | `Option<String>` |
  | `dataUrl` | `Option<String>` (data URL) |

  12MB 判定 (`attachments.rs:89`) は、この自己申告の `size` で行う。
- ルータ全体に `DefaultBodyLimit::max(1GiB)` がかかっている (`api/mod.rs:891`)。
  body の上限としては 1GiB まで届くが、JSON の中の base64 文字列は serde で丸ごとメモリに載る。
- 保存は `record_attachments` (`persistence.rs:149-184`)。
  - 置き場所は `<pool>/ai-chat-attachments/<session_id>/<attachment_id>`。拡張子は付けない。
  - 行は `ai_chat_attachments` (`0001_init.sql:680-693`) に 1 行。
  - `kind` の CHECK は `('image','text','document')` の 3 つで、audio / video は `document` に落ちる。
  - `message_id` は NOT NULL なので、**メッセージより先に行を作れない**。
- 配信は `GET /ai/chat/attachments/:id` (`api/ai_chat.rs:214`)。所有者を照合し、ファイル全体をストリームで返す。
  **Range には対応していない** (`<video>` のシークができない)。
- `prepare_attachment_context` (`attachments.rs:45-161`) は、ターンの始めに 1 回だけ次のように動く。
  - テキスト: 本文を 12,000 字まで。
  - 画像: キャプションモデルで説明文にする。
  - 文書: 生バイトの lossy UTF-8 を 6,000 字。PDF / Office の抽出はない。
  - それ以外: 何も出さずに飛ばす (`:134-136`)。

  結果は**ユーザーメッセージの本文**に入り (`runtime.rs:76`)、`model_content` として保存される。
  そのため後続ターンの履歴 (`AI_CHAT_HISTORY_MESSAGES` 既定 8 件、64,000 字で切る) でも毎回送られる。
- 添付画像はビジョン対応モデルにも画像としては渡らない。キャプション文だけが渡る。
  先頭画像は `request.image` と `attachments` の両方から 2 回キャプションされる (`:66-83` と `:113-124`)。

### 1-3. `open_original_file`

`analyze_original_file` (`fs_helpers.rs:1056-1104`) の分岐は次の 2 つだけ。

| 対象 | 動作 |
| --- | --- |
| 画像拡張子 | ビジョン対応なら `llm_images` に base64 を載せる (20MB まで)。非対応ならキャプション |
| それ以外すべて | `read_text_file_blocking` で先頭 16MB まで読み、lossy UTF-8 で返す |

- 動画・音声は後者に落ち、コンテナのバイナリがそのままテキストとして返る。
- `media_transcriptions` もフレームキャプションも読まない。`ai_chat/` 配下にそれらを参照するコードは無い。
- 引数は path だけで、`uuid:` は受けない (`tools.rs:363-398`)。

チャットのモデルが今、動画の中身に触れる唯一の経路は `search_rag` だけ。
Qdrant の `media_transcript` 単位 (1,800 字ごと、**時刻なし**) がヒットしたときに限られる。

### 1-4. `docs/AI_Chat.md` のずれ

| 箇所 | 書いてあること | 実装 |
| --- | --- | --- |
| ツール表の `read_file` / `open_original_file` (`:125-126`) | 音声/動画の文字起こしを読む / 展開する | どちらも無い |
| `open_original_file` 節 (`:277-280`) | 音声/動画は文字起こし、PDF/Office は抽出テキスト、ディレクトリは一覧 | どれも無い |
| `max_chars` の既定 | 8000 | 16000 |
| `AI_AGENT_MAX_STEPS` の既定 | 24 | 40 (`mod.rs:42`) |
| ツール表 | — | `run_code` が載っていない |

### 1-5. 画像をモデルへ渡す口 (既存)

- `ToolResult.llm_images: Vec<String>` は `#[serde(skip)]` 付きで、SSE にも UI にも出ない。
  `tool_result_message` (`prompt.rs:88-224`) が、tool メッセージの `images` に base64 を載せる。
- プロバイダごとの渡し方は次のとおり。

  | プロバイダ | 渡し方 |
  | --- | --- |
  | Ollama | そのまま `/api/chat` に送る |
  | OpenAI 互換 | tool メッセージの直後に、`image_url` 部品を持つ `user` メッセージを 1 通足す (`openai_compat.rs:236-261`) |

  どちらの場合も、同じターンの後続ステップでは毎回再送される。履歴には保存されない。
- 「ビジョン対応か」はモデル行の旗ではなく、実行時に調べて 60 秒キャッシュする (`provider.rs:129-145`)。

  | プロバイダ | 判定 |
  | --- | --- |
  | Ollama | `/api/show` |
  | llama-server | `/props` の `modalities.vision` |
  | それ以外 | モデル名からの推定 |

  非対応のときのキャプションモデルは `resolve_image_model` (`:151-189`) で選ぶ。
- `run_code` は図を `ai_chat_attachments` に置き、trace には id だけを載せる (`run_code.rs:185-231`)。
  こうするのは、`MAX_JSON_CHARS` (512KB) を超えた JSON 列が**列ごと捨てられる**ため。
  ビジョン対応モデルには、同じ図を `llm_images` でも渡す (`:469-476`)。

### 1-6. 入力の解決と権限

- `run_code` の `resolve_input_inode` (`run_code.rs:95-122`) は、`uuid:<id>` / 素の uuid / path を受ける。
  どれも `check_visible` を通る。新しいツールの `target` はこれに揃えられる。
- 添付の参照は `ai_chat_store.get_attachment(id, uid)` を使う (`ai_chat_store.rs:800-833`)。
  会話の所有者が一致する行しか返らない。

---

## 2. メディア側で使える部品

### 2-1. 文字起こしは、ほぼ全部すでにある

- インデックスは、音声と動画の両方に `tasks:whisper` の子タスクを作る (`rag_index_worker/mod.rs:266-277`)。
- 条件は `ai_processing_enabled` と `whisper_transcription_enabled` (既定 true) と、モデルが設定済みであること。
  **サイズや長さの上限は無い。**
- 保存先は `media_transcriptions(blob_id, transcription_json, source_size, source_mtime)` (`0001_init.sql:203-208`)。
  JSON の形は次のとおり。チャンクは秒単位。

  ```
  {text, language, provider, model, device, mode:"full_file", chunk_count, chunks:[{text,start,end}]}
  ```

- 再利用するときは `get_fresh_transcription_by_uuid` (`media_metadata.rs:341-368`) を使う。
  指紋 `(size, mtime)` が今の inode と一致しないと `None` を返す。
  `get_transcription_by_uuid` は照合しない版で、UI 表示専用。

### 2-2. whisper サービス

- 別プロセス (`rag-whisper`、既定 `127.0.0.1:8604`) で動き、AI ノードに分離できる (gateway の `/whisper`)。
  認証は `X-Internal-Token` (AI ノード用のトークン)。
- `POST /api/ai/transcribe` は **multipart の `file` フィールドだけ**を受け、path 指定の口は無い
  (`whisper_service.rs:123-196`)。ファイル名は拡張子を取るのにしか使わない。
  - 受け取ったものは、ストリームで一時ファイルに書く。
  - 処理は mutex で 1 件ずつ。サーバー (子プロセス) は必要になってから起動する。
- 返り値は `{text, language, provider, model, device, chunks:[{text,start,end}], warnings}` で、秒単位。
  崩壊を検知すると CLI でやり直す仕組みはサービスの中にある (`:203-251`)。
- 言語は `-l auto` 固定、ビームは 5。
- インデックス側のクライアント `transcribe_via_whisper_service` (`rag_index_worker/whisper.rs:872-909`) は、
  **元ファイル全体を送る** (タイムアウト 3,600 秒)。送る前の音声抜き出しはしない。

### 2-3. フレームの抽出

| 関数 | 場所 | 中身 | 可視性 |
| --- | --- | --- | --- |
| `extract_video_frame(path, t, duration)` | `rag_index_worker/video.rs:94-132` | 入力側 `-ss` の高速シーク、PNG 1 枚、`MediaJobClass::Index` | `pub(super)` |
| `extract_video_frame(path, Option<f64>)` | `photo_index_worker.rs:866-894` | 顔用。media_jobs を取らない | private |
| `generate_face_thumbnail_data` | `api/photos/preview.rs:1409-1446` | `frame_ms` へシークして顔を切り抜く | `pub(crate)` |
| `extract_video_keyframes` | `photo_index_worker.rs:1002-1085` | `-skip_frame nokey`、256px、JPEG | private |

- ffmpeg は、どこも `Command::new("ffmpeg")` で PATH から探す。
- 単発フレームはソフトウェアデコードの方が速い (1080p で SW 0.25 秒、CUDA 0.87 秒。既存の計測)。
- media_jobs の優先度は ConvertImage > ConvertMedia > Thumbnail > Preview > Index の順 (`media_jobs.rs:27-39`)。
  このゲートはプロセスごとに 1 つ。

### 2-4. 「動画のどこか」を指せるデータ

| データ | 場所 | 時刻 | 条件 |
| --- | --- | --- | --- |
| キーフレームごとの SigLIP 2 ベクトル | SQLite `photo_asset_frames(ino, frame_ms, embedding)` + Qdrant | `frame_ms` | 写真機能オン・類似 or 意味検索オン |
| 代表シーン (埋め込み cosine 0.75 で区切る、最大 12) | `GET photos/assets/by-file/:uuid/caption-frames` | ms | 同上 |
| フレームキャプション | `media_frame_captions.units_json` | `frame_ms` | 画像 AI 処理オン |
| 文字起こしチャンク | `media_transcriptions.chunks[]` | `start` / `end` 秒 | 2-1 |

テキストの埋め込みは `common/photo_embedding.rs:54` の `encode_texts` で取れる (ai-worker の `/api/ai/photo/encode-text`)。
1 本の動画の中で「◯◯が映っている時刻」を引く材料は、ここまでの部品で揃う。

### 2-5. 埋め込み字幕

- `subtitles.rs:41-139` の処理は次のとおり。
  1. ffprobe でテキスト字幕トラック (subrip / ass / webvtt / mov_text など) を探す。
  2. `ffmpeg -f webvtt` で取り出す。
  3. `TranscriptionChunk` に変換する。

  タイムアウトは 120 秒で、media_jobs は取らない。
- インデックスが字幕を見るのは、whisper の子タスクが結果を返さなかったときだけ (`ingestion.rs:1117-1147`)。

---

## 3. 制約

### 3-1. GPU

- whisper の既定行はグループ `gpu1` にいる (`common/config.rs:437-453`)。dev では、チャットの gemma4:e4b も `gpu1`。
- インデックスのスケジューラは、whisper のバッチの**前と後にグループの全エンドポイントを降ろす**
  (`scheduler.rs:471`, `:518-525`、`unload_group_endpoints` in `rag_index_worker/ollama.rs:523`)。
  同じ GPU に whisper とチャットモデルを同時に載せない、というのが既存の規約になっている。
- チャットのターン中は `ChatGpuPriorityGuard` (`runtime.rs:919-1004`) がチャットモデルのグループに優先権を立てる。
  インデックスのバッチはそれを見て、次の項目の境目で止まる。
  止まる単位は「1 ファイル」なので、長いファイルを起こしている最中なら、それが終わるまでは止まらない。
  whisper サービスの mutex も同じ理由で待つことになる。
- 次の関数はどれも `pub(super)` で、`rag_index_worker` の外から呼べない。
  - `unload_group_endpoints`
  - `pause_for_interactive_gpu`
  - `transcribe_via_whisper_service`
  - `video::extract_video_frame`

  `TranscriptionResult` / `TranscriptionChunk` も、型は `pub(crate)` だがフィールドは `pub(super)`。

### 3-2. whisper の子タスクは保存済みの文字起こしを見ない

- `process_whisper_batch` (`whisper.rs:914-1011`) は、保存済みを確かめずに毎回ダウンロードして起こす。
  保存済みを再利用するのは finalize 側 (`ingestion.rs:1016-1043`) だけで、それも子タスクが結果を返さなかったときに限る。
- そのため、インデックス待ちのファイルを先にチャットで起こして保存しても、既に作られた子タスクはもう一度起こす。

### 3-3. ツールを 1 本足すときに触る場所

- `ToolKind` (`mod.rs:135-161`)
- `schema.rs` の `base_tool_definitions`
- `tools.rs` の `dispatch_tool`
  - 進捗イベントを出すなら `subagent.rs` の `dispatch_parent_tool`。`tx` を持つのはこちらだけ。
- `runtime.rs` の `event_result_for_user` / `common_tool_call_detail` / `tool_error_hint`
- `subagent.rs` の `EXPLORE_TOOLS` (読み取り専用のサブエージェントに見せるか)
- `prompt.rs` の案内行
- `docs/AI_Chat.md`

フロントにツール名の表は無く、`trace.label || trace.tool` で表示する。
図を出すツールだけが特別扱い (`run_code` の図パネル、`AIChat.tsx:2611`)。

ターン中の進捗は `{"type":"status","stage":...}` イベントで出せる。
既存の例はモデルのダウンロードとロード (`runtime.rs:1120-1180`)。
