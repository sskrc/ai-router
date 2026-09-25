# AI 機能

保存されたファイルに対する自動 AI 処理 (インデックス・OCR・文字起こし・写真解析など) の仕組みを説明します。
AI チャットのツール一覧は [AI_Chat.md](AI_Chat.md) を参照してください。

## RAG インデックスパイプライン

`ai_processing_enabled` が有効な場合、ファイルイベントから SQLite 耐久キューにタスクが積まれます。キューは**モデル単位**に分かれ、各モデルは**独立したプロセス (常駐 Web API サービス)** が担当します:

| キュー | サービス | 既定ポート | 内容 |
| --- | --- | --- | --- |
| `tasks:ollama` | エンドポイント表で **「RAG index に使う」を付けた LLM 行** (ollama / openai。キュー名は歴史的に ollama のまま) | 11434 / 任意 | 画像キャプション / 動画フレームキャプション |
| `tasks:yomitoku` | rag-yomitoku | 8601 | OCR |
| `tasks:face` | rag-face | 8602 | 顔検出 (InsightFace) |
| `tasks:clip` | rag-clip | 8603 | 画像埋め込み + 知覚ハッシュ (CLIP) |
| `tasks:whisper` | rag-whisper | 8604 | 音声・動画の文字起こし (whisper-server を子プロセスとして管理) |
| `tasks:rag_index` | — (rag_index_worker) | — | コーディネータ/仕上げ: 子タスク展開と、完了後のチャンク化・埋め込み・Qdrant 登録 (GPU 不使用) |
| `tasks:photo_index` | — (バックエンド内) | — | 写真解析のコーディネータ/仕上げ (GPU 不使用) |

各サービスの API は常時待機し、`POST /api/ai/load` / `POST /api/ai/unload` でモデルのロード/アンロード命令を受け付けます。リクエストは内部の簡易キューで**1件ずつ**処理されます。unload 後も RSS が閾値 (`AI_WORKER_MAX_IDLE_RSS_MB`, 既定 2048) を超える場合はプロセス自体が再起動して確実にメモリを返します (whisper は子プロセス kill が完全解放の保証)。

#### エンドポイントとグループ

設定 `ai_endpoints` (管理画面「AIサービス エンドポイント」/ env `AI_ENDPOINTS`) は `{service, url, group}` の表で、行の追加・削除ができます。LLM の行 (`ollama` / `openai`) は **1 行 = 1 モデル**で、`model` (この行が出すモデル)、`label` (表示名)、`caption` (RAG index に使う)、`chat_default` (チャットの既定)、`id` (切替用の識別子。無ければ決定的に補完) を持ち、`openai` 行は任意で `api_key` / `temperature` も持ちます。同じ URL にモデルごとの行を並べてよく、本数の上限はありません。**グループ (gpu1, remote1 など管理者が命名) は 1 つの物理リソース**を表し、同じグループのエンドポイントは同時に実行されません。スケジューラはバッチ開始時にグループの排他スロットを取得し、**同グループの他エンドポイントへ unload を送ってから**自分のモデルをロードします (例: remote1 の Yomitoku → Ollama 切替時は Yomitoku を先に追い出す)。同一サービスを複数グループに登録すれば並列化・分散になります。チャットは `chat_default` の行 (チャット画面のヘッダで任意の LLM 行へ切り替え可能。選択はブラウザに残り、リクエストの `model_id` で送られる) を使い、優先制御はその行のグループに対して働きます。キャプションは `caption` を付けた行の中から、到達可能でビジョン対応、かつグループの空いている行をバッチごとに 1 つ選びます。1 行も付いていなければ索引はキャプション無しで完了します。

URL にはパス接頭辞を含められます。別ノードに `RAG_NODE_ROLE=ai` で立てた **AI ゲートウェイ** (1 ポート、`/ollama` `/yomitoku` `/face` `/clip` `/whisper` でサービスを振り分け、`X-Internal-Token` 必須) を使う場合は `http://<AIノード>:28090/ollama` のように登録します。バックエンド・ワーカーの AI 向け HTTP クライアントは Ollama 呼び出しを含め常に `X-Internal-Token` を付けるので、ローカル/ゲートウェイ経由の区別なく同じコードで動きます。全サービスがバイト列 (base64 / multipart) で入力を受け取るため、ノード間で共有ファイルシステムは必要ありません。手順は [setup.md](setup.md#ai-専用ノード-ai-サービスの分離ホスティング) を参照。

親タスクは子タスク展開後 `waiting` になり、最後の子が結果を報告すると自動で再アクティブ化されます (子の恒久的失敗はエラー結果として記録され、親は警告付きで仕上げに進みます)。ワーカーは**キュー単位のバッチ** (最大 `AI_INDEX_BATCH_SIZE` 件) で処理します: あるモデルのキューをまとめて claim → そのキューのスロットを取得 → モデル常駐のまま全件処理 → 完全アンロード → 次のキューへ。重い AI モデルは同時に 1 つ (GPU 枚数分) しか載りません。

```
ファイルイベント → SQLite キュー → (バッチ: キャプション→OCR) → 内容抽出 → チャンク化 → BGE-M3 埋め込み → Qdrant 登録
```

### 1. 内容抽出 (ファイル種別ごと)

| 種別 | 抽出方法 |
| --- | --- |
| テキスト | そのまま読み取り |
| PDF | `pdftotext` |
| Office 文書 | `soffice` (LibreOffice) で変換して抽出 |
| 音声 | **whisper.cpp** (`whisper-cli`、モデル `ggml-large-v3-turbo`) で文字起こし (16 kHz にリサンプル) |
| 動画 | whisper.cpp による文字起こし + 一定間隔のフレームをOllamaビジョンモデルでキャプション化 |
| 画像 | 「RAG index に使う」を付けたビジョンモデル (既定はチャットと同じ `gemma4:e4b` の行) によるキャプション + **ai-worker の OCR** |

動画の**内容検索はフレームごとの画像ベクトル**が担います (キーフレームを全部埋め込み、近い連番は cosine 0.90 で間引いて `photo_clip_v1` へ 1 フレーム 1 点。検索は `group_by=ino` で 1 動画 1 件に畳み、当たったフレームの時刻を返します)。

ビジョンモデルによるフレームキャプションは説明文のためのもので、**写真索引が出したシーンの代表フレームだけ**を `AI_INDEX_VIDEO_MAX_CAPTION_FRAMES` (既定 12) 枚まで説明させます。写真索引がまだ届いていない動画では `AI_INDEX_VIDEO_FRAME_INTERVAL_SECONDS` (既定 60 秒) 間隔にこの上限を掛けた位置を使います (以前は上限が無く、3 時間の動画で 180 回キャプションしていました)。最初のフレーム位置は 5 秒以上の動画は 5 秒、5 秒未満は 0 秒です。

**字幕トラックがある動画は文字起こしをしません**。`ffprobe` でテキスト系の字幕を見つけたら `ffmpeg -f webvtt` で取り出してそのまま文字起こしとして扱います (whisper の設定が off でも使います)。抽出間隔は管理画面の「動画フレーム取得間隔（秒）」からも変更できます。

抽出結果 (文字起こし・OCR・リッチメタデータ) は内部 API に書き戻され、プレビューの文字起こしパネルや OCR 領域選択でも使われます。

#### キューの同時実行制御

| 設定 (env / 管理画面) | 既定値 | 内容 |
| --- | --- | --- |
| `AI_INDEX_BATCH_SIZE` | 128 | ステージ主導バッチで一度に処理するファイル数 |

タスクは SQLite (`task_queue` テーブル) に永続化され、クラッシュ時はリース期限切れで自動再配布されます。ステージ切替時のアンロードは**完了確認付き**です: Ollama は全常駐モデル (チャットモデル含む) へ `keep_alive: 0` を送った上で `/api/ps` が空になるまで待機 (最大 30 秒)、AI ワーカーの `POST /api/ai/unload` は解放完了後に応答が返る同期処理です。 `openai` 行にはアンロード命令が無いので何も送りません (llama-server はプロセスの寿命だけモデルを持ち続け、クラウド API はそもそもローカル VRAM を使わない)。次のステージのモデルロードは必ず前のモデルの解放後に始まります。ベクトル埋め込み (llama-server / BGE-M3) だけは常駐のまま対象外です。

#### AI チャットの優先実行

AI チャットは特別扱いです。チャットターンの間、GPU グループに優先クレームが立ち (TTL 30 秒・10 秒ごと更新)、インデックスワーカーは**実行中の 1 アイテムを終えた時点で一時停止**し、常駐モデルを即アンロードしてチャットに GPU を明け渡します。ターン終了後 15 秒 (`AI_CHAT_GPU_PRIORITY_LINGER_SECONDS`) は優先が残るため、連続する会話がバッチ処理と交互になることはありません。優先が解除されるとバッチは中断位置からそのまま再開します (再開時もチャットモデルの完全アンロードを確認してからステージモデルをロードします)。一時停止中のワーカーは「yield マーカー」を公開するため、チャット側の Queue 待機はスロット保有数ではなく実際の GPU 使用状況で解除されます。`AI_CHAT_GPU_PRIORITY=false` で無効化できます。

さらに、**チャット欄への文字入力の時点で** フロントエンドが `POST /ai/chat/activity` を送り (4 秒スロットリング)、GPU グループが先行してスタンバイに入ります。入力が 15 秒 (`AI_CHAT_TYPING_STANDBY_SECONDS`) 途絶えると自動解除されます。送信後の SSE では最初のトークンが届くまで `{"type":"status","stage":...}` イベントで段階が通知されます: `queue_wait` (インデックス処理がアイテム境界に達するのを待機) → `model_loading` (Ollama がモデルをロード中。OpenAI 互換では llama-server の `/health` が 503 の間だけ。クラウド API は出ない) → `inference` (推論開始、最初のトークン待ち)。Ollama の行でモデルがサーバーに無いときは自動で pull が走り、その間は `model_downloading` (`completed` / `total` は取得中のブロブのバイト数。`ollama pull` の表示と同じで、モデル全体ではない) が 500 ms ごとに更新され、チャット画面には「モデルをダウンロード中... 42% (1.1 GB / 2.6 GB)」と出ます。pull は進捗が 5 分止まると失敗にし、全体の時間上限はありません。

#### 複数エンドポイント

`ollama_base_url` と AI ワーカー URL (`ai_worker_urls` / env `AI_WORKER_URLS`) はカンマ区切りで複数指定できます。同時実行スロットの番号 (0..GPU 同時実行数) がエンドポイントを選択します: **チャットは常に Ollama リストの先頭**を使い、バッチ処理はリストの**末尾から**割り当てるため、複数インスタンス構成ではチャットとインデックス処理が自然に別プロセス (別 GPU) に分かれます。AI ワーカーはスロット番号順に割り当てられます。

### 2. チャンク化

行ベースで約 1,800 文字 (OCR は 1,600 文字) ごとに、見出しを考慮して分割します。各チャンクは `filename:` プレフィックス付きの検索テキストを持つ `IndexUnit` になります。

### 3. 埋め込みとベクトル登録

- 埋め込みはネイティブの **llama.cpp** (`llama-embedding`) で生成します。既定モデルは **BGE-M3** (Q8_0 GGUF)、ベクトル次元は 1024
- ベクトルは **Qdrant** (既定 `http://127.0.0.1:6333`) のコレクション `rag_units_v3` に登録されます

### 検索

AI チャットの `search_rag` ツールが同じ埋め込みモデルでクエリをベクトル化し、Qdrant を検索します。複数クエリの any/all マッチや、写真の人物名によるクエリ展開に対応します。

## ai-worker (Python)

[apps/ai-worker/](../apps/ai-worker/) は FastAPI のサービス (既定 `127.0.0.1:8000`) で、すべてのエンドポイントは内部トークン (`X-Internal-Token`) で保護されます。設定はバックエンドの `/config` API から定期取得するため、**管理画面での設定変更が再起動なしで反映**されます。

| エンドポイント | 機能 |
| --- | --- |
| `POST /api/ai/ocr` | **Yomitoku** による日本語対応のドキュメント OCR。段落・表・図のレイアウト座標 (0〜1 正規化) 付き |
| `POST /api/ai/photo/analyze` | CLIP 画像埋め込み + 顔検出/埋め込み + 64bit 知覚ハッシュ (それぞれ個別に有効化可能)。`image_b64` で 1 枚、`images: [{image_b64, frame_ms?}]` で複数枚 (CLIP は 1 回の forward にまとめる)。バッチ応答は `{"results": [...]}` で入力順、失敗した要素だけ `error` を持つ |
| `GET /api/ai/status` / `device-status` | モデル・デバイスの状態。`?ensure_loaded=true` でモデルの強制ロード |

- **顔検出/埋め込み**: InsightFace (`buffalo_l`) を ONNX Runtime で実行。実行プロバイダは CUDA → ROCm/MIGraphX → OpenVINO → CPU の順にフォールバック。InsightFace が使えない場合は OpenCV Haar カスケードにフォールバック
- **画像埋め込み**: transformers の `AutoModel` (既定 `google/siglip2-base-patch16-256`、768 次元)。日本語のクエリをそのまま埋め込めるモデルを選んでいる — 英語専用の CLIP では、同じ画像に対する日英プロンプトの上位ラベル一致率が 26% (実写真 80 枚、2026-09-20 実測) しかなく、日本語の意味検索が成立しない (SigLIP 2 は 57.5%)。CUDA では fp16、エラー時 fp32 にフォールバック。バッチ入力は 1 回の `get_image_features` にまとめる (上限 `AI_WORKER_MAX_INFERENCE_BATCH`、既定 16。超えた分は分割)
- **テキスト埋め込み (画像検索用)**: `POST /api/ai/photo/encode-text` が同じモデルの `get_text_features` で クエリを画像と同じ空間に置く。SigLIP 系はテキスト側に `padding="max_length"` が要るのでモデルで切り替える
- **モデルリーパー**: 30 秒ごとにアイドル状態のモデル (既定 120 秒) をアンロードして VRAM をネイティブスタックに返します。次のリクエストで自動再ロードされます

## 写真 AI (Photo Explorer)

写真ワーカー群がインデックス・プレビュー・類似判定を行い、フロントエンドの Photos タブ (タイムライン / 人物 / 検索 / 類似) に反映されます。

- **顔クラスタリング** — ai-worker の顔埋め込みをもとに人物クラスタを作成。UI からクラスタの統合・分割・顔の割当/除外/確認、人物への名前付けができます
- **類似グループ** — CLIP 埋め込みと知覚ハッシュで類似・重複写真をグループ化し、重複削除に使えます
- **写真プレビュー** — 閲覧用の軽量プレビュー (WebP / WebM / MP4) を生成します
- **統合写真検索** — `photo_search` でRAG画像内容、登録人物、exiftool由来のカメラ・撮影日時、地名・施設名の部分一致を組み合わせ、各カテゴリ内のany/all検索ができます

## その他の AI 処理

- **画像アップスケール** — Real-ESRGAN のネイティブ実装 (`realesrgan-ncnn-vulkan`)。モデルは `realesrgan-x4plus` / `realesrgan-x4plus-anime` / `realesr-animevideov3`
- **AI 要約** — ファイルごとの要約を生成しサイドバーに表示
- **Web 検索** — ローカルの SearXNG を MCP ツール `web_search` として AI チャットに公開

## AI チャット

- モデルはエンドポイント表の **LLM 行 (1 行 = 1 モデル)** から選びます。`chat_default` の行が既定で、チャット画面のヘッダの切替で他の行 (Ollama でも OpenAI 互換でも) に変えられます。native tool calling に対応し、非対応モデルには JSON プロンプト方式でフォールバック
- **OpenAI 互換 API** の行 (`{"service":"openai","url":"<SDK の base_url>","group":"cloud","model":"gpt-5-mini","api_key":"..."}`) は同じ 1 種で
  **llama-server** (`http://host:8080/v1`。Ternary Bonsai 2 など Ollama に無いアーキテクチャはこちら)、**OpenAI** (`https://api.openai.com/v1`)、
  **Gemini** (`https://generativelanguage.googleapis.com/v1beta/openai`)、**Anthropic** (`https://api.anthropic.com/v1`。公式に「比較・テスト用」の互換層で思考テキストは返らない) を賄います。
  思考は `reasoning_content` を返すサーバー (llama-server) でだけ表示されます。鍵は `openai` 行にだけ送り、内部トークンは `openai` 行に送りません。
  画像 (添付・`inspect_file`) は、選んだ行がビジョン対応ならその行、無ければ RAG index の行 → 他の行の順でビジョン対応の行を使います。
  索引のキャプションは「RAG index に使う」を付けた行だけが対象です: 全画像・全動画フレームをバッチで流すので、クラウドの行に付けると全部が外へ出て課金されます (バッチ開始時に WARN ログ)。
  設計と検証の記録は `docs/AI/prs/openai-compatible-chat-provider-2026-09-20.md` と `docs/AI/prs/llm-model-rows-2026-09-20.md`。
- SSE でストリーミング配信され、ツールの実行過程 (トレース) も UI に表示されます
- 破壊的操作 (ダウンロード・変換・編集・削除など) は既定では即時実行せず**承認待ち操作** (`pending_operation`) を作り、ユーザーが UI で承認した時点で実行されます。承認カードには unified diff が付きます。入力欄のチップで**フルアクセス**に切り替えると同じ操作がターン内で即実行され、複数の編集が 1 ターンで完結します (「常に許可」で種別ごとに選ぶこともできます)。SHA-256 照合・編集前 read 強制・バックアップはどちらのモードでも効きます。管理者は「AI チャット › フルアクセスを許可」(`FS_AI_CHAT_FULL_ACCESS_ENABLED`) で全ユーザーを都度確認に固定できます
- 編集は OpenCode 流に一致を自動回復します (完全一致 → インデント → 行 trim → 空白 → 錨)。`read_file` は行範囲を行番号付きで読め、`grep_files` で本文を正規表現検索できます
- LLM 行が 2 本以上あるときは `task` ツールで**サブエージェント**を別の行 (別 GPU / 別 API) に委任でき、最大 4 件を並列に回します。`todo_write` の作業リストがチェックリストとして表示されます
- **MCP ホスト**として外部 MCP サーバー (stdio / streamable HTTP / SSE) にも接続できます
- **音声・動画**: `media_transcript` がインデックス済みの時刻付き文字起こしを範囲・語で絞って読み (無ければ字幕か Whisper でその場で起こし、結果はインデックスと共有)、`video_frames` が指定時刻や「映っている内容」に近い場面のフレームをモデルに見せます。チャットに添付した音声・動画はアップロード時点で文字起こしが始まり、送信時に文字起こしがプロンプトに入ります。チャット中の Whisper も上のグループ規約どおり、同じグループのモデルを降ろしてから動きます

詳細なツール仕様は [AI_Chat.md](AI_Chat.md) を参照してください。

## デバイスポリシーとフォールバック

| コンポーネント | デバイス選択 |
| --- | --- |
| llama.cpp / whisper.cpp | CUDA → ROCm → Vulkan → CPU (プレビルドバイナリを GPU に合わせて選択) |
| ai-worker (ONNX Runtime) | CUDA → ROCm/MIGraphX → OpenVINO → CPU (`PHOTO_AI_DEVICE_POLICY` で制御) |
| Yomitoku OCR | cuda / cpu (`AI_OCR_DEVICE`。ロード失敗時は CPU に自動フォールバック) |
| Real-ESRGAN | Vulkan |

## 起動時ベンチマーク

バックエンド起動時に [benchmarks/](../benchmarks/) のサンプルメディア (OCR 画像・顔画像・アップスケール画像・音声) を使って各モデルのレイテンシを計測し、デバイスが正しく使われているかを確認します。結果はダッシュボードの BenchmarkCard に表示されます (初回ロード時間とウォーム状態の 2 回目を区別して表示)。
