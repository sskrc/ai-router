# HyperFlow H3 Flash on Tesla V100 (16GB)

[HyperFlow H3 Flash](https://huggingface.co/VideoRebirthAI/hyperflow-h3-flash)(MiniMax-H3 の高速・小型版、約13.7B、映像+音声を同時生成)を、
**Tesla V100 16GB** で [stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp) + GGUF(Q4_K_M)で動かすための、
チューニング設定・パッチ・計測メモ・簡易 WebUI です。非公式の個人メモで、MiniMax / Video Rebirth とは無関係です。

## 結果(V100 PCIe 16GB, 864×480, 24fps)

| 長さ | 設定 | 時間 |
|---|---|---|
| 5.2秒(124f) | 最初(6step・素のビルド) | 5分15秒 |
| 5.2秒(124f) | FFN fp16 + VAE flash-attn、6step | **2分52秒**(約1.8倍) |
| 5.2秒(124f) | 同上、4step | **2分17秒**(約2.3倍) |
| 15秒(362f) | 同上、4step | **11分36秒**(拡散 570s / デコード 95s、VRAM 約15.8GB、RAM 最大 約35GB) |
| 2.3秒(56f) | 4step | 約45〜50秒 |

参考: 同じ条件(56f)で MiniMax-H3 pruned(8step)は 3分30秒、H3 Flash(6step)は 2分10秒。
画質を下げない対策(fp16 FFN、VAE flash-attn)で約1.8倍、4step化(画質は少し粗くなる)でさらに約2割です。

## ボトルネックと対策(`nsys` で計測)

1. **FFN が FP32 SGEMM で動いていた(GPU時間の約50%)。** H3 実装の `fc1`/`fc2` が `force_prec_f32=true` で作られ、
   V100 のテンソルコアが使われていない。`H3_FFN_FP16=1` のときだけ fp16 にするパッチ → **拡散が約1.9倍速**。
   (`patches/h3-ffn-fp16-switch.patch`。画質は目視+PSNRで確認。ただし確認したプロンプトは少数。)
2. **VAE の attention が flash 化されていなかった。** `--diffusion-fa` は拡散部だけ。
   `--flash-attn off,diffusion=on,vae=on` で **デコード約3割短縮**(出力は実質同一、PSNR 48.6dB)。
3. **テキストエンコーダ(Qwen3-VL-32B)は Q4_K_M(18GB)を使う。** bf16(48GB)や Q8(27GB)だと RAM 45GB では読み込みが律速/OOM。
4. 残り: 拡散の attention(約26 TFLOPS。同形状の PyTorch 最良 mem_efficient で 31.5 TFLOPS、FA2/cuDNN は sm80 以上が必要)、
   GPU の電力上限 250W(クロック約1200MHz)、デコードのチャンク間の空き(GPU稼働率 約56%)。ここから先は大工事。
5. 効果が小さかったもの: `GGML_CUDA_FORCE_CUBLAS`(数%)、`--conv-direct` の VAE 指定(変化なし)。

## 要件

- Tesla V100 16GB(Volta, sm_70)/ RAM 40GB 以上 / ディスク 約45GB
- CUDA Toolkit 12.x(`nvcc`)、gcc-14(CUDA 12.9 は gcc 15 非対応)、cmake、git、ffmpeg
- **CUDA 12.9.0 + glibc 2.41 以降**だと `cospi/sinpi/rsqrt` の noexcept 不一致でコンパイルが通らない(12.9.1 で修正済み)。
  `scripts/make_cuda_shim.sh` が、システムを変更せず CUDA ツリーをコピーしてコピー側のヘッダーだけ直す。

## セットアップ

動作確認したのは **stable-diffusion.cpp `3be2378` + 公式パッチ + 本リポジトリのパッチ**。

```bash
./scripts/download_models.sh                      # 約33GB。ライセンス(下記)を先に確認
git clone https://github.com/leejet/stable-diffusion.cpp sd.cpp
git clone https://github.com/Video-Rebirth/hyperflow-h3-flash                      # 公式パッチの入手元 (MIT)
git -C sd.cpp checkout 3be2378 && git -C sd.cpp submodule update --init --recursive
git -C sd.cpp apply ../hyperflow-h3-flash/integrations/stable-diffusion.cpp/hyperflow-two-time.patch
git -C sd.cpp apply ../patches/h3-ffn-fp16-switch.patch
./scripts/make_cuda_shim.sh "$PWD/cuda-shim"      # CUDA 12.9.0 + 新しい glibc の場合のみ
export CUDA_HOME="$PWD/cuda-shim"                 # (shim を使わないなら /usr/local/cuda-12.x)
cd sd.cpp
CC=gcc-14 CXX=g++-14 CUDAHOSTCXX=g++-14 cmake -B build -DSD_CUDA=ON -DCMAKE_CUDA_ARCHITECTURES=70 \
  -DCMAKE_BUILD_TYPE=Release -DCMAKE_CUDA_COMPILER="$CUDA_HOME/bin/nvcc" -DCUDAToolkit_ROOT="$CUDA_HOME" \
  -DCMAKE_CUDA_FLAGS=-Wno-deprecated-gpu-targets
cmake --build build -j4                           # -j12 は RAM 45GB で OOM した。初回 約15〜20分
```

※ 上の手順は検証した個別コマンドの転記で、**通しての一括実行は未検証**です。
※ 新しいコミット `32d516c`(H3 Flash 対応が本体に取り込み済み)には `patch -p1 -F3 < patches/h3-ffn-fp16-switch.patch` で当たりますが、そのビルドでの動作は未確認です。

## 使い方

```bash
./scripts/generate_fast.sh "A red fox walks through a snowy forest at dawn" 4 124 864x480 out/fox.webm
#                           プロンプト                                 steps frames 解像度     出力
```

- `steps` は 4 か 6。`frames` は **17の倍数+5**(56, 73, 90, …, 124, …, 243, …, 362 ≈ 15秒)。
- `3be2378` は名前付きシグマ(`hyperflow-h3-flash-4`)非対応のため、4step は数値の `--sigmas` で渡している。
- 環境変数: `H3_MODELS`(モデル置き場)、`SDCLI`(sd-cli のパス)、`SEED`(既定 42)
- 画像・動画入力(任意の環境変数): `INIT_IMG`=最初のフレーム画像(I2V)、`END_IMG`=最後のフレーム画像(+`INIT_IMG` で FLF2V)、
  `REF_VIDEO_DIR`=参照動画の連番フレーム(24fps、ref2va)、`EXTRA_ARGS`=sd-cli への追加フラグ。
  画像は出力解像度に合わせること。実測(864×480, 56f, 4step): T2V 45秒 / I2V 65秒 / FLF2V 74秒。
- **参照動画は小さく・短くする。** 出力と同じ解像度の56フレームだと 269秒(1step約46秒)。
  出力の半分の解像度にすると 24フレームで 60秒、48フレームで 73秒。WebUI は半分の解像度・先頭48フレームを使う。
  参照を小さくしたときの画質への影響は未評価。
- 試したが効かなかったもの: `--sage-attn`(SM80以上が必要でV100は不可)、`--max-vram 0`(`--offload-to-cpu` を外した場合と同じ速度)。

### 簡易 WebUI

```bash
python3 webui.py        # 0.0.0.0:7861(H3UI_PORT で変更)
```

プロンプト、ステップ、長さ、解像度、シードを指定して生成(キュー、進捗、中止、再生)。モードは T2V / I2V(最初の画像)/ FLF2V(最初と最後の画像)/ 参照動画つき(ref2va)。標準ライブラリのみ。
**認証はありません。** 信頼できるネットワーク内だけで使ってください。

### HTTP API

WebUI と同じサーバー(既定 `:7861`)が JSON API を提供します。**認証はありません**(LAN 内限定。`/api/offload` や中止も誰でも叩けます)。

| メソッド/パス | 内容 |
|---|---|
| `POST /api/jobs` | 生成ジョブを投入 → `202 {"id": "…"}`。キューは最大8件 |
| `GET /api/jobs/<id>` | 状態 `queued/running/done/error/cancelled`、進捗、完了時は `url`(`/out/<id>.webm`) |
| `GET /api/jobs` | 直近20件 |
| `POST /api/jobs/<id>/cancel` | 中止(実行中なら sd-cli を終了) |
| `GET /api/status` | 実行中ジョブ、キュー長、GPU(VRAM・使用プロセス)、RAM(空き・モデルのキャッシュ量) |
| `POST /api/offload` | モデルを GPU / RAM から降ろす(下記) |

`POST /api/jobs` の本文(JSON):

| キー | 値 |
|---|---|
| `prompt` | 必須(2000文字まで) |
| `mode` | `t2v`(既定)/ `i2v` / `flf2v` / `ref` |
| `steps` | 4 または 6 |
| `frames` | 56, 73, 90, 107, 124 |
| `res` | `640x352` `704x384` `864x480` `1056x576` `1344x768` |
| `seed` | 0〜2147483647(省略で 42) |
| `first` / `last` | base64 の画像(`i2v`/`flf2v` は `first`、`flf2v` は `last` も) |
| `ref` | base64 の参照動画(`ref`。先頭48フレーム、出力の半分の解像度で使う) |

```bash
curl -s -XPOST localhost:7861/api/jobs -d '{"prompt":"A red fox in snow","steps":4,"frames":56,"res":"864x480"}'
# → {"id":"1a2b3c4d5e6f"}   完了まで GET /api/jobs/<id> をポーリング → "url" を取得
curl -s -XPOST localhost:7861/api/jobs -d "{\"mode\":\"i2v\",\"prompt\":\"gentle motion\",\"first\":\"$(base64 -w0 first.png)\"}"
```

**オフロード(`POST /api/offload`、本文 `{"target":"gpu|ram|all","force":false}`)**
生成は1ジョブ=1 `sd-cli` プロセスで、モデルはそのプロセス内にしか存在しません(常駐しない)。そのため:
- **GPU**: VRAM を使うのは実行中のジョブだけ。ジョブが無ければ既に 0。実行中は `409` を返し、`force:true` なら中止して VRAM を解放。
- **RAM**: mmap したモデルファイル(約31GB)のページキャッシュを破棄する。次のジョブは初回だけディスクから読み直す(遅くなる)。
- 他のプロセス(ComfyUI など)の VRAM は触らない。`GET /api/status` の `gpu.processes` で確認できる。

## 注意

- fp16 FFN は、数本のプロンプトで目視+PSNR確認しただけ。崩れが出たら `H3_FFN_FP16` を外して比較してください。
- 1344×768 の長尺は未測定(VRAM 不足の可能性)。
- モデルの重みは含みません。**MiniMax H3 Community License**(米国・EU・英国・韓国での利用制限、AI生成の明示、年商 $20M 超は許諾が必要、など)を各配布元で確認してください。
- 本リポジトリのコードにはライセンスを付けていません。

## API サーバー(APIキー)

`./serve.sh {start|stop|restart|status|key}` で `0.0.0.0:7861` に WebUI + API を起動します。

- **APIキー必須**(`webui.py` に内蔵)。環境変数 `H3UI_API_KEY`、無ければ `.api_key`(初回に自動生成、chmod 600)。
  `Authorization: Bearer <key>` / `X-API-Key: <key>` / HTTP Basic(パスワード=キー、ブラウザ用)。無し・不正は `401`。キーが無いと起動しません(`H3UI_NO_AUTH=1` で認証なし)。
- 待機中は WebUI(約20MB)だけで GPU は使いません。モデルはジョブごとに起動する `sd-cli` の中にだけ存在します。
- **オフロード**: `POST /api/offload` `{"target":"gpu|ram|all","force":false}`(実行中ジョブは `force:true` で中止)。

| エンドポイント | 内容 |
|---|---|
| `POST /api/jobs` | `{"prompt","mode":"t2v|i2v|flf2v|ref","steps":4\|6,"frames":56..124,"res":"864x480","seed",("first"/"last"/"ref": base64)}` → `202 {"id"}`(キュー最大8) |
| `GET /api/jobs` | ジョブ一覧・進捗 |
| `POST /api/jobs/<id>/cancel` | キャンセル |
| `GET /api/status` | GPU/RAM/キュー状態 |
| `GET /api/files` | 出力ファイル |
| `POST /api/offload` | VRAM/RAM の解放 |