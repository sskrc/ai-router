# AI ワーカーの設定の既定を表の 1 か所にした (AR-37、2026-10-30)

方針 [architecture-review-leftovers-2026-10-30.md](../plan/open/architecture-review-leftovers-2026-10-30.md) の AR-37。調査は [architecture-review-remaining-2026-10-26.md](../research/open/architecture-review-remaining-2026-10-26.md) の同じ節。

## 何が違っていたか

設定の表 (`setup/host/10-settings.sh`) の既定が、AI ワーカー (`apps/ai-worker`) の `os.getenv(名前, 既定)` に重ねて書かれていた。10 個ある (`PHOTO_IMAGE_EMBEDDING_MODEL`・`PHOTO_FACE_DET_SIZE`・`PHOTO_AI_DEVICE_POLICY`・`AI_WORKER_*` の 6 つなど)。既定を変えるには、表と Python の両方を探す必要があった。

## どう直したか

- セットアップは、表の `a` の行を、運用者の値か表の既定で `ai-worker.env` に必ず書く (`write_ai_env`)。だから、ワーカーが自分の既定を持つ理由は無い。
- `ai_worker_common.py` の `WorkerSettings` が、環境から 10 個を読む。既定は無い。無い値・読めない値があると `SettingsError` で、1 つの文に全部を挙げる。
- 読むのは最初の `settings()` の呼び出し。サービスは `__main__` で呼ぶので、足りない設定は起動で止まり、最初の要求まで気づかないことは無い。
- 呼び手 (`face_worker.py`・`clip_worker.py`・`photo_input.py`・`main.py`) は `settings().<欄>` を読む。`str_config` などの既定付きの読み口は消した。`main.MAX_INFERENCE_BATCH` は、import で読むのをやめ、`max_inference_batch()` にした。
- `AI_MODEL_DIR` と `AI_WORKER_MODE` は表の行ではない (セットアップが置き場所とユニットから渡す) ので、前のまま。
- `scripts/settings-registry-scan.awk` は、`variable.text("NAME")` などの読み口も「コードが読む名前」に数えるようにした。数えないと、(b) 「表にあるがどこからも参照されない」が 9 件落ちる。

## 番人

- `tests/table_env.py`: 表の行を読み、`ai-worker.env` の中身 (`a` の行の既定) を作る。試験の設定はここから取るので、試験とセットアップは同じ既定を見る。
- `test_worker_settings.py`:
  - 表の既定がそのまま読まれる。
  - 足りない値と読めない値が、名前を挙げて起動を止める。
  - `WorkerSettings.read` が読む名前は、表の `a` の行と同じ集合 (行が増えて読まれない・読まれて行が無い、のどちらも落ちる)。
  - `ai-worker/*.py` に、表の名前の `os.getenv(名前, 既定)` が戻ったら落ちる (戻したものを 1 つ置いて、落ちることを確かめた)。

## 確かめ方

- dev のコンテナの ai-worker の venv で `python -P -m unittest discover -s tests -p "test_*.py"`: 133 件が通る (写しを `/root/ar37` に置き、流してから消した)。
- `bash scripts/check-settings-registry.sh`: (a)(b)(b2)(c)(e)(f) が全部 OK。
- バックエンドと設定の表は変えていないので、dev のバックエンドの作り直しは要らない。ai-worker のコードは、dev のコンテナには次のセットアップで入る。

## 残ったこと

Rust 側の読み (`SettingsStore`) は前から 1 つ。Python は 1 つの `WorkerSettings` になった。
