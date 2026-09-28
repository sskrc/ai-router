# Yomitoku の OCR が遅いのは、モデルではなく DataLoader のプロセス起動 (2026-09-21)

**主因 (DataLoader のワーカー 4 本の起動) は 2026-09-21 に直した** (方針 [yomitoku-ocr-speedup-2026-09-21.md](../../plan/done/yomitoku-ocr-speedup-2026-09-21.md) の段 1、記録 [yomitoku-dataloader-workers-2026-09-21.md](../../prs/yomitoku-dataloader-workers-2026-09-21.md))。
まだ効いている事実 (検出器が次の律速・AR デコードが上限まで回る・版が 0.4.1 に張り付く) は [yomitoku-ocr-slow-remaining-2026-09-28.md](../open/yomitoku-ocr-slow-remaining-2026-09-28.md) に移した (2026-09-28)。

画像 1 枚の OCR に 8 秒前後かかっている件の内訳を dev (`rag-system-dev`, RTX 2060 12GB) で実測した。

## 結論

遅いのは認識モデルの推論ではない。**PARSeq 認識器が `__call__` ごとに作り直す
`torch.utils.data.DataLoader` の、ワーカープロセス 4 本の起動コスト**が支配的で、
1 枚あたり約 4.9 秒を占める。推論そのもの (ViT エンコード + AR デコード) は 0.56 秒しかない。

原因は Python 3.14 で `multiprocessing` の既定の開始方式が **fork から forkserver に変わった**こと。
forkserver の子は親のメモリを引き継がないので、ワーカー 4 本がそれぞれ torch を import し直す。
Yomitoku 側は毎回 `DataLoader(..., num_workers=4)` を新規に作るため (`text_recognizer.py:64`)、
この起動費用が**画像ごとに**発生する。`num_workers=0` にすると 1 枚 7.7 秒 → 1.9 秒。

**文字が 1 つも無い写真でも 5.1 秒かかる。** 検出器が 0 箱を返しても DataLoader は作られ、
空のデータセットに対してワーカー 4 本が起動して終わるだけの時間が丸ごと乗る。
`num_workers=0` なら 0.30 秒。写真ライブラリの索引ではここが一番効く。

## 稼働中のサービスの実測 (journalctl -u rag-yomitoku, 14:19 台)

Yomitoku 自身が段ごとの経過時間を INFO で出している。連続 6 枚:

| 段 | 時間 |
| --- | --- |
| LayoutParser | 0.063 – 0.089 s |
| TableStructureRecognizer | 0.0004 – 0.052 s |
| TextDetector (DBNet) | 0.17 – 1.88 s |
| **TextRecognizer (PARSeq)** | **7.72 – 8.24 s** |

デバイスは CPU 縮退ではない。`/api/ai/status` は `"device": "cuda", "actual_device": "cuda"`、
`torch.cuda.is_available()` も True (torch 2.14.0+cu130)。**GPU に載った状態でこの数字**。

## 段の内訳 (A4 150dpi 相当・42 行の日本語ページ、`DocumentAnalyzer` を直接叩いて 3 回の中央値)

| 計測 | 時間 |
| --- | --- |
| `DocumentAnalyzer` 全体 | 7.74 s |
| └ TextDetector | 0.97 s (42 箱) |
| └ TextRecognizer 全体 | 5.64 s |
| 　　└ **DataLoader (num_workers=4)** | **4.95 s** |
| 　　└ DataLoader (num_workers=0) | **0.10 s** |
| 　　└ model forward (encode + AR decode) | 0.56 s |
| 　　　　└ encode (ViT) のみ | 0.33 s |
| 　　└ model forward (autocast fp16) | 0.26 s |

切り出し + リサイズの実処理は 42 箱で 0.10 秒。**並列化して得られる仕事が最初から存在しない**。
4 プロセス起動して 0.10 秒の仕事を配るために 4.9 秒払っている。

## 修正候補を入れた場合の実測 (同じページ、`DocumentAnalyzer` 全体)

| 条件 | 時間 |
| --- | --- |
| 現状 (num_workers=4) | 7.69 s |
| num_workers=0 | **1.92 s** |
| num_workers=0 + refine_iters=0 | 1.40 s |
| num_workers=0 + max_label_length=32 | 1.41 s |

文字の無い写真 (1536x1024、検出 0 箱):

| 条件 | 時間 |
| --- | --- |
| 現状 (num_workers=4) | 5.07 s |
| num_workers=0 | **0.30 s** |

`refine_iters` と `max_label_length` の行は 3 回の振れ幅が 1.2〜3.6 秒と大きく、
num_workers=0 との差は測定ノイズと区別できていない。**効果が確かなのは num_workers=0 だけ。**

## AR デコードは毎回上限まで回っている

PARSeq は `max_label_length=100` で、全系列が EOS を出したら早期に抜ける実装になっている
(`models/parseq.py:188-192`)。しかし 42 行のページで返ってきた logits は `(42, 101, 7310)`、
つまり **101 ステップ全部回っている**。1 箱でも EOS を出さないものがあると打ち切れないため。
上限を下げれば減るはずだが、上表のとおりノイズに埋もれる程度の差しか出ていない
(DataLoader を直したあとに測り直す価値はある)。

## Yomitoku のバージョンが 0.4.1 に張り付いている

`requirements.lock:76` は `yomitoku==0.4.1`。上げられないのは venv の Python が 3.14 だから。

```
$ pip download yomitoku==0.9.3
ERROR: Ignored the following versions that require a different python version:
  0.10.2 … 0.15.0 Requires-Python >=3.10,<3.14
  0.5.2 … 0.9.5   Requires-Python >=3.10,<3.13
ERROR: No matching distribution found (from versions: 0.4.0.post1.dev0, 0.4.1, 0.5.0, 0.5.1)
```

venv は `async-setup.sh:3504` の `python3 -m venv` で作られ、コンテナ (Ubuntu 26.04) には
`/usr/bin/python3.14` しか無い (`apt-cache` にも 3.13 は無い)。結果として **0.4.1 が上限**。

0.4.1 に無くて 0.15.0 にあるもの:

- **軽量モデル (`lite`)** — 上流が速度のために用意した検出器/認識器の小型版
- **ONNX 推論経路** (`onnxruntime` / `onnxscript` を依存に持つ)
- **PDF 入力** (`pypdfium2`)。今はスキャン PDF に OCR がかからない
  (`documents.rs:317` の `pdftotext` のみで、画像化して OCR する経路は無い)

いずれも torch>=2.6 / Python <3.14 が条件。

## その他の事実

- OCR が走るのは**画像ファイルだけ**。PDF は `pdftotext`、動画は whisper で、
  yomitoku キューには入らない (`ingestion.rs:667`)。
- バックエンドが送る画像は `ai_index_max_image_pixels` = 1,572,864 px (約 1536x1024) まで縮小済み
  (`config.rs:30`)。上の計測もその前後の大きさで行っている。
- モデルのロードは 3.2 秒 (4 モデル)。バッチの先頭で 1 回だけで、`process_yomitoku_batch` が
  バッチ末尾でアンロードするので、画像ごとには乗らない (`ocr.rs:183`)。
- `ai-worker` で `DataLoader` を使っているのは Yomitoku の内部だけ。CLIP は transformers を
  直接、顔は onnxruntime で、同じ問題は持たない。

## 追記: サービス越しだともっと遅い (同日、修正の実装時に判明)

上の内訳はベンチスクリプトを直接走らせたもの。**実際の `rag-yomitoku` サービス越しはさらに遅く、
1 枚 8〜10 秒**だった。forkserver の子は main モジュールを import し直すので、
ベンチスクリプトの短い `__main__` ではなく `apps/ai-worker/main.py` (fastapi + torch +
transformers + insightface) を毎回読むことになるため。**ワーカーが重い import を持つほど高くつく。**

dev の実写真 20 枚 (`/srv/rag-data/files/photo-previews/*.webp`、`rag-index-worker` を止めて計測、
`POST /api/ai/ocr` の往復時間):

| 条件 | 20 枚の合計 | 1 枚の中央値 |
| --- | --- | --- |
| num_workers=4 (3 回) | 175.6 / 182.2 / 169.2 s | 8.35 / 8.45 / 8.28 s |
| num_workers=0 (4 回) | 12.5 / 5.7 / 26.1 / 12.8 s | 0.28 / 0.27 / 1.36 / 0.34 s |

修正前は 3 回とも ±4% に収まる。**固定費なので、ホストが空いていようが混んでいようが 8.3 秒払う。**
修正後のばらつきが大きいのは、隠れていた実処理 (検出 + 認識、0.2〜3 秒) が
ホストの負荷変動をそのまま受けるようになったから。

## 追記: 次に効くのは TextDetector

num_workers=0 にしたあとの段別 (実写真での実測):

| 段 | 時間 |
| --- | --- |
| TextRecognizer | 0.0004 – 2.88 s (文字が無い画像では 1 ms 未満) |
| **TextDetector** | **0.44 – 4.70 s** |
| LayoutParser | 0.08 – 0.39 s |
| TableStructureRecognizer | 0.0005 – 0.016 s |

**検出器が新しい律速。** 写真によって 10 倍ぶれるので、DBNet の GPU 推論ではなく
CPU 側の後処理 (pyclipper のポリゴン膨張) が箱の候補数に比例している可能性が高い。未調査。
