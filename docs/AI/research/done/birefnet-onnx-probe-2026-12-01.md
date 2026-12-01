# BiRefNet の ONNX を dev のコンテナの GPU で動かした実測 (2026-12-01)

画像の背景を消すエンジンとして BiRefNet (ZhengPeng7/BiRefNet、MIT) を ai-worker に足す前に、
`ai-router-dev` の ai-worker の venv (onnxruntime-gpu 1.30.0、Python 3.14) で ONNX の重みを動かして確かめた事実。
直し方 (足し方) は [birefnet-background-removal-2026-12-01.md](../../plan/open/birefnet-background-removal-2026-12-01.md)。

## 機械

- GPU: NVIDIA GeForce RTX 2060 (12 GB、compute capability 7.5)。ai-worker の一覧は `cuda` (PyPI の torch・onnxruntime-gpu 1.30.0)。
- 試したのはビルド用の利用者 `ai-dev-build` で、venv の Python を `-I` で。重みは `/var/tmp/birefnet-probe/` (試しの置き場。セットアップの置き場ではない)。

## 重みの出どころ

作者の GitHub の Release `v1` (`https://github.com/ZhengPeng7/BiRefNet/releases/download/v1/<名前>`) に ONNX が並ぶ。Release の資産には sha256 が付いていないので、取って数えた。

| ファイル | バイト | sha256 | 入力 |
| --- | --- | --- | --- |
| `BiRefNet-general-epoch_244.onnx` | 972,666,916 | `58f621f00f5d756097615970a88a791584600dcf7c45b18a0a6267535a1ebd3c` | 1×3×1024×1024 |
| `BiRefNet-matting-epoch_100.onnx` | 972,667,742 | `6065d27c615ea27308f5b88598dd8db116eb07436c7a323ca40d13b2866c309e` | 1×3×1024×1024 |
| `BiRefNet-general-bb_swin_v1_tiny-epoch_232.onnx` | 224,005,088 | `5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333` | 1×3×1024×1024 |
| `BiRefNet_lite-general-2K-epoch_232.onnx` | 331,082,421 | `6003d2f758bdb4e4802a09e39167529bc2eef9288d5b8fa537331467cbc4759d` | 1×3×2560×1440 (正方形でない) |

- general の sha256 は、Hugging Face の `onnx-community/BiRefNet-ONNX` (MIT、コミット `534d3c82d3bb8b2f0867db6dfbc3a525b8e42f67`) の `onnx/model.onnx` の LFS の sha256 と同じ (同じファイル)。同じリポジトリの `onnx/model_fp16.onnx` は 489,666,272 バイト・`3654c741eb80bd926ada8fed1713b506ccf8d30eb1f6487e87eb9f234f33df09`。
- Release の 1024 の重みの多く (COD・DIS・HRSOD・massive・portrait・general) は同じバイト数 (972,666,916) なので、大きさでは見分けられない。

## 入出力

- 入力の名前 `input_image`、float32 の NCHW。出力 `output_image`、float32 の 1×1×1024×1024 で、**ロジット** (sigmoid の前)。乱数の入力で -18〜-8、物体のある画像で -75〜+21。
- 前処理は 1024×1024 への縮小と ImageNet の平均・分散 (0.485, 0.456, 0.406)・(0.229, 0.224, 0.225)。出力に sigmoid をかけると 0〜1 の前景の確からしさ。
- 1600×1200 の合成画像 (グラデーションと雑音の背景に赤い円) で、general・matting・swin tiny のどれも、円の中が 255・角が 0、0.5 を超える割合 0.148 (円の面積の割合 0.147)。

## 速さと GPU のメモリ

`nvidia-smi` の使用量 (始める前は 738 MiB。その差がこのプロセスの分)。

| 重み | 設定 | 1 回目 | 2 回目から | 使用量 |
| --- | --- | --- | --- | --- |
| general (fp32) | onnxruntime の既定 | 1.56 秒 | 1.12 秒 | 8,026 MiB |
| general (fp32) | `cudnn_conv_algo_search: HEURISTIC`・`arena_extend_strategy: kSameAsRequested` | 1.23 秒 | 1.12 秒 | 9,684 MiB |
| general (fp32) | `enable_mem_pattern = False`・`kSameAsRequested`・実行ごとに `memory.enable_memory_arena_shrinkage = gpu:0` | 1.22 秒 | 1.15 秒 | 1,970 MiB |
| general (fp16、HF) | 同じ (縮める) | 3.0 秒 | 0.90 秒 | 1,410 MiB |
| general (fp16、HF) | 既定 | 1.19 秒 | 0.87〜0.94 秒 | 9,048 MiB |
| swin tiny | HEURISTIC | 0.66 秒 | 0.49〜0.56 秒 | 11,484 MiB |
| swin tiny | 縮める | — | 1.32 秒 (前後処理を含む 1 回) | 1,136 MiB |
| matting (fp32) | 縮める | — | 1.9 秒 (前後処理を含む 1 回) | 1,970 MiB |

- **既定の設定では、onnxruntime の CUDA のアリーナが 7〜11 GB まで育つ**。アリーナを縮める設定 (上の 3 行目) で、general は約 1.2 GB (CUDA の文脈を含む) に収まり、速さはほぼ変わらない。
- セッションの読み込みは general で 4.3〜4.6 秒、swin tiny で 2.1 秒。
- **セッションを `del` しても、プロセスの使用量は減らない** (どの設定でも「after del」が同じ値)。GPU のメモリを返すには、セッションを持つプロセスを終わらせるしかない。
- コンテナの中では、onnxruntime の CPU のスレッドの固定 (`pthread_setaffinity_np`) が `Invalid argument` で失敗するという誤りの記録が出る (推論は続く)。スレッドの数を明示すれば固定しない (onnxruntime の案内)。

## 入れたあとの実測 (2026-12-01、ai-router-dev の `ai-birefnet`)

| 依頼 | 時間 | `vram_bytes` |
| --- | --- | --- |
| general、最初の 1 枚 (640×427。子を起こしモデルを読む) | 11.2 秒 | — |
| general、続く 1 枚 (1280×886) | 1.2〜1.3 秒 | 1,291,845,632 |
| matting に替えた 1 枚 (子を起こし直す) | 6.2〜6.5 秒 | 1,291,845,632 |
| lite に替えた 1 枚 | 3.4 秒 | 417,333,248 |

`POST /api/ai/unload` のあと、`nvidia-smi` にこのサービスのプロセスは残らない。

CPU の道 (`providers(ort, "cpu")`・実行ごとに `cpu:0` のアリーナを縮める) も、入れた重みで 1 度通した (コンテナの 6 コア、1280×886 の写真): セッションの読み込み general 5.0 秒・lite 2.1 秒、1 枚 general 17.8 秒・lite 9.1〜9.3 秒。出力は入力と同じ 1280×886。
