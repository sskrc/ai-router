# ai-worker を「1 プロセス 1 モデル群」のアプリにし、AI サービスのクライアントを 1 つにした (段 L1、2026-10-18)

方針: [architecture-review-2026-10-16.md](../plan/open/architecture-review-2026-10-16.md) の段 L1 (AR-104・AR-108)。前の段: `architecture-review-user-jobs-2026-10-18.md`。

ai-worker は 3 つのプロセス (yomitoku・face・clip) で動く。それぞれが全部のルートを持つ 1 つのアプリで、「1 プロセスは 1 つのモデル群だけ」という決まりを、ハンドラごとの `if mode_allows(...)` の 9 か所で守っていた。

- 既定のモードは本番で使わない `all` で、試験もそれで回っていた。
- face_worker.py は顔 (InsightFace) と画像の埋め込み (SigLIP) の 2 群を持ち、ファイルの分け方とモードが合っていなかった。
- 画像は base64 の JSON と multipart の 2 系統で受けていた。Rust の側は、写真のインデックスと RAG の OCR が、それぞれ別の「415 なら JSON に落とす」を持っていた。起動時の計測は JSON だけで送っていた。
- AI サービスへの要求の組み立ては、写真のインデックス・RAG の OCR・起動時の計測・写真の検索の言葉・文字起こし・死活の調べに散っていた。

## 変えたこと

### ai-worker (Python)

- `main.create_app(family)` にした。family は yomitoku・face・clip のどれか。
  - アプリはそのモデル群のルートと、状態・ロード・アンロード・アイドルの見回りだけを持つ。モデル群のランタイムは同じ形 (`status`・`load`・`unload`・`unload_idle`・`loaded`・`loaded_once`) で、`all` は無い (知らない名前は起動で断る)。
  - 起動は `python main.py` (`AI_WORKER_MODE` で family を選ぶ)。
- モデルは 1 つのファイルに 1 つずつ置いた。
  - `ocr_worker.py`: Yomitoku。
  - `face_worker.py`: InsightFace と OpenCV の代わり。
  - `clip_worker.py`: 画像の埋め込みと言葉の埋め込み、知覚ハッシュ。
  - 共有するもの (画像の読み込みと縮小、写真のデバイスの選び方) は `photo_input.py`。
- ルートは機能ごとに分けた。

  | ルート | サービス |
  | --- | --- |
  | `POST /api/ai/ocr` (`image` パート) | yomitoku |
  | `POST /api/ai/faces` | face |
  | `POST /api/ai/embed` (埋め込みと知覚ハッシュ) | clip |
  | `POST /api/ai/encode-text` | clip |
  | `GET /api/ai/status`・`POST /api/ai/load`・`POST /api/ai/unload` | 全部 |

  - `/api/ai/photo/analyze` (include の旗で顔と埋め込みを選んでいた) と `/api/ai/photo/encode-text` は消した。
- 画像は multipart だけで受ける。`images` パートを入力順に並べ、`options` パートに `frame_ms`。base64 の JSON と、415 の印 (`MULTIPART_UNSUPPORTED_DETAIL`) は消した。
- 言葉の埋め込みが、ロードと使う間のアンロードでモデルを失ったとき、`None` を呼んで 500 になっていた (dev の起動時の計測で見つけた。写真のバッチが同じグループを空けた瞬間に重なった)。ロックの中で確かめ、1 回だけロードし直すようにした。もう一度失えば、ヌルの答えを返す。

### Rust (`common::ai_service_client::AiService`)

- AI サービスへの要求は `AiService` の 1 つにした (ai-worker の 3 サービスと whisper サービス)。
  - メソッド: `status`・`probe`/`probe_with`・`reachable`・`load`・`unload`・`ocr`・`faces`・`embed`・`encode_text`・`transcribe`。
  - 画像は multipart だけで送る。答えは上限まで読む (SD-28・SE-60・SE-62)。
- 呼び手を移した。
  - 写真のインデックス: 段で `faces` か `embed` を呼ぶ。消したもの: JSON の形、415 の印、バッチを解さない旧版への 1 枚ずつの切り替え (`PhotoBatchError::Unsupported`)。サービスを落とす入力を見つける 1 枚ずつの送り直し (SE-56) は残した。
  - RAG の OCR (`AiService::ocr`): `BackendClient::post_multipart_value` と 415 の印を消した。
  - 起動時の計測 (OCR・顔・言葉の埋め込み・状態の読み取り): 状態の読めない答えは待たずに断る (SE-60)。
  - 写真の検索の言葉 (`services::clip`)。
  - 文字起こし (`common::transcription`)。
  - グループを空けるアンロード (`gpu_group::unload_service`)。
  - 死活の調べ: 管理画面のサービスの一覧、チャットの状態、RAG のインデックスの到達確認、whisper の混み具合。
- 番人の試験 `the_ai_services_paths_are_written_here_only`: `api/ai/` の道を、このファイルと whisper サービス (道を受ける側) の外に書くと落ちる。

## 確かめたこと

- 全体の試験 (Rust 1551 件、ai-worker 102 件)・clippy が通った。足したり直したりした試験は次のとおり。
  - ai-worker:
    - family ごとに、自分のモデル群だけを報告しロードする。ロードとアンロードは自分のランタイムだけに届き、`all` は断る。
    - face のアプリには clip と OCR のルートが無く、clip のアプリには face のルートが無い。
    - 顔と埋め込みは入力順に答え、壊れた 1 枚は隣を巻き込まない。埋め込みは 1 回の forward で、失敗したら 1 枚ずつ。大きなバッチは分ける。
    - base64 の JSON は受けない。
    - アンロードと重なった言葉と画像の埋め込みは、1 回だけロードし直す。
    - 写真の顔と埋め込みの試験は、clip のファイルの試験 (`test_clip_worker_precision.py`) に移した。
  - Rust:
    - `AiService` は、画像を入力順のパートと `frame_ms` で送る。OCR は `image` パートと `device` を送る。断られたら理由を返す。
    - 終わらない答えと終わらないエラーの本文は上限で切る。OCR を `AiService` で確かめるようにした。
    - SE-56 の偽のサービスは、いつも `results` で答える。
- dev に入れて確かめた (Python は `/opt/rag-system` を読むのでサービスの再起動、バックエンドと索引ワーカーは入れ直し)。
  - 3 つのサービスが新しいアプリで起動した。ログは `AI worker (clip) ready`。
  - `benchmarks/Face.jpg` を置いた。
    - 写真の顔の段 (8602) と CLIP の段 (8603) が走り、写真は `ready`・顔 8 件・`phash64:…`・768 次元の埋め込みになった。
    - RAG の OCR の段 (8601) は yomitoku の cuda で走り、インデックスは `ok`。
  - 起動時の計測: OCR・顔・言葉の埋め込み (768 次元・8 語)・高解像度化・文字起こしが通った。
    - 言葉の埋め込みは初め 500 で落ちた (上の競合)。直した後に通った。
  - 写真の意味の検索 (`POST /api/fs/photos/search`) が結果を返した。
- AI ノードを別に立てた構成 (Caddy の 1 ポートの振り分け) では、dev で確かめていない。振り分けはサービス名の前置き (`/face/*` など) で、その下の道は全部通すので、道が変わっても設定は変わらない。
