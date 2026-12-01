# BiRefNet (画像の背景を消す) を ai-worker のモード `birefnet` と新しい API として足す (2026-12-01)

利用者の依頼: 「AI-Router のコンテナの中にある AI 郡に BiRefNet を追加して、画像の背景を削除できるように。AI-Router にも新しいバックエンド/API/ドキュメントを追加する」。
実測の事実は [birefnet-onnx-probe-2026-12-01.md](../../research/done/birefnet-onnx-probe-2026-12-01.md)。

## 決め

| 問い | 決め | 理由 |
| --- | --- | --- |
| どこで動かすか | **ai-worker の 6 つ目のモード** `birefnet` (ユニット `ai-birefnet`、設定 `INSTALL_AI_BIREFNET`、ポート 8607)。コンテナの中の AI と同じく 127.0.0.1 だけで待ち、鍵を持たない | 依頼が「コンテナの中の AI 郡に」。kokoro・separator と同じ足し方 |
| 系統と種類 | 系統 (`family`) も種類 (`ServiceKind`) も新しく **`background-removal`**。`Family::AiWorker` の中の 4 つ目の名前にしない | 話す要求 (`POST /api/ai/remove-background`) が OCR・顔・CLIP と違う。kokoro (`tts`)・separator (`separation`) と同じく、約束ごとに系統を分ける。別のエンジンも同じ約束で話せば行を足すだけで済む |
| PyTorch か ONNX か | **ONNX を、ai-worker の一覧に既にある onnxruntime で**。依存は増やさない (numpy・Pillow・onnxruntime だけ) | PyTorch の道は `trust_remote_code` (重みのリポジトリの Python を実行する) と timm・kornia・einops が要り、`uv.lock` と 3 つの一覧と venv が変わる。ONNX は作者の Release にある |
| モデル | `general` (既定。BiRefNet-general-epoch_244)・`matting` (髪や半透明の縁。BiRefNet-matting-epoch_100)・`lite` (swin v1 tiny の general。速く小さい)。どれも 1024×1024 の入力。lite-2K (2560×1440 の正方形でない入力) と fp16 は入れない | 3 つで約 2.2 GB。general と matting は用途が違い、lite は小さな GPU と CPU のため |
| 重みの取り方 | セットアップが `models.json` の組 `birefnet` を sha256 で固定して取る (`fetch_models.py`)。general は Hugging Face の `onnx-community/BiRefNet-ONNX` のコミットを固定した URL (Release と同じファイル)。ほかの 2 つは作者の GitHub の Release `v1` | 「URL に版を書く」の決まり。Release の資産は差し替えられうるが、sha256 で止まる |
| 推論のプロセス | **子のプロセス** (`birefnet_engine.py`) が onnxruntime のセッションを持つ。下ろす・アイドル・失敗のときは子を止める | 実測: セッションを捨ててもプロセスの GPU のメモリは減らない。separator と同じ形。画像のデコード (信じない入力) も子でする |
| onnxruntime の設定 | `enable_mem_pattern = False`・`arena_extend_strategy: kSameAsRequested`・実行ごとにアリーナを縮める。CPU のスレッドの数は明示する | 実測: 既定ではアリーナが 7〜11 GB に育つ。縮めると general で約 1.2 GB、速さはほぼ同じ |
| 装置 | 写真の AI と同じ `PHOTO_AI_DEVICE_POLICY` (`auto`・`cpu`・`cuda:<n>`)。CUDA の provider が無ければ CPU | ワーカーの設定の行 (`a` の印) を増やさない (RAG-System の写しの指紋が変わる) |
| ルーターの API | **同期の `POST /v1/images/background-removal`** (multipart の `image`、`background_removal_model`・`output`・`model`・`priority`)。答えは `image/png` そのもの | 1 枚 1〜2 秒 (GPU)。OCR と同じ形で、ジョブにするほど長くない。ファイルを預からない決まりにも合う |
| 出力 | `output: rgba` (既定): 元の色に、推論した透明を付けた RGBA の PNG。`mask`: 透明だけの灰色 (L) の PNG。大きさは入力と同じ (EXIF の向きを直した後) | 呼び手が合成し直せるように、マスクも出す |
| 入力の透明 | 元の透明を保つ (出力の alpha = 推論 × 元の alpha) | 元から透明な所が出力で不透明に戻らないように |
| 上限 | 1 枚 64 MiB (OCR と同じ)、画素は 36 メガピクセルまで (`413`)。ルーターはエンジンの答えを 160 MiB まで読み、PNG の署名を確かめる | 36 MP の RGBA は生で 144 MB |
| 既存のトークン | 方針の `services` に `background-removal` が無ければ `403 service_not_allowed`。移す道は書かない。セットアップが作る「全部の系統」の方針には足す | 「移行・後方互換のコードは書かない」 |

## 進捗

| 段 | 中身 | 状態 |
| --- | --- | --- |
| B1 | ai-worker: モード `birefnet` (`birefnet_worker.py`・`birefnet_engine.py`・`main.py` の道)、`models.json` の組、試験 | ✅ 2026-12-01 |
| B2 | 一覧 `deploy/ai-services.json`・contract の `Family`・`ServiceKind`・`ai_backends` | ✅ 2026-12-01 |
| B3 | ルーター: エンジンのクライアント (`AiService::remove_background`・`background_removal`)、`POST /v1/images/background-removal`、`GET /v1/engines`、死活・ベンチマーク、`ai-router-client` | ✅ 2026-12-01 |
| B4 | セットアップ: `INSTALL_AI_BIREFNET`、重みの組、全部の系統の方針、試験の一覧 | ✅ 2026-12-01 |
| B5 | 管理画面: 種類の一覧・ロケール・型 (ベンチマークは段を付けない測定で、画面の表は変えない) | ✅ 2026-12-01 |
| B6 | 文書: `docs/backends/birefnet.md` (新)・`backends/README.md`・`api/reference.md`・`ai-router.md`・`ai-service-protocols.md`・`ai-features.md`・`setup.md`・用語集 | ✅ 2026-12-01 |
| B7 | dev のコンテナに入れる (`./ai-router-setup.sh --dev`)、ルーターを通して本物の画像で切り抜く | ✅ 2026-12-02。ユニット `ai-birefnet` と重みは入り、エンジンに直に本物の写真を送って GPU で切り抜けた (12-01)。行 `birefnet` は利用者が管理画面で足した。RAG-System の dev のコンテナから、型 `app` のトークンで `POST /v1/images/background-removal` に ffmpeg で作った 640×480 の PNG (青地に赤い四角) を送り、`output=rgba` は 200・`image/png`・RGBA (色の型 6)・640×480 (8.0 秒、冷えた状態)、`mask` は 200・灰色 (色の型 0)・640×480 (1.2 秒)。alpha の中身 (どこが抜けたか) は見ていない。`GET /v1/capabilities` の `background-removal` は `up`。取り込み側の記録は RAG-System の `chat-background-removal-2026-12-01.md` |

実装の記録: [birefnet-background-removal-2026-12-01.md](../../prs/birefnet-background-removal-2026-12-01.md)。
