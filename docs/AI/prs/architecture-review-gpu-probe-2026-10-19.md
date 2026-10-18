# GPU を調べるのを 1 回にし、入れない ONNX の provider を消した (段 O6、2026-10-19)

方針: [architecture-review-2026-10-16.md](../plan/open/architecture-review-2026-10-16.md) の段 O6 (AR-100)。前の段: `architecture-review-assets-dist-2026-10-18.md` (O5)。

GPU を、3 つの言語で 6 か所が別々に調べていた (AR-100)。

- **ホスト**: 送る native の束を、LXD に渡す予定の GPU (CDI の名前) から選んでいた。起動できずに外した GPU の分も送っていた。
- **コンテナのインストーラ**: Ollama の ROCm の runner は `/dev/kfd` と `lspci`、AI ワーカーの torch と onnxruntime は `nvidia-smi` と sysfs の Intel の判定で選んでいた。
- **バックエンド** (`native_binaries.rs`): CUDA はデバイスのノード・`ldconfig`・`nvidia-smi`、CUDA 13 の版の足切りは `nvidia-smi` の compute capability、OpenVINO は sysfs の Intel の判定 (Python と同じ実装の写し)、whisper の ROCm の版は `rocminfo` で決めていた。ffmpeg の VAAPI は `/dev/dri/renderD128` に決め打ちしていた。
- **AI ワーカー**: 顔の ONNX Runtime は CUDA → ROCm → MIGraphX → OpenVINO の provider を順に試していた。ところがインストーラが入れるのは CUDA 版か CPU 版だけで、CUDA 以外の provider には届かない。fp16 を使う規則 (sm 7 以上) は CLIP と OCR に 1 つずつあった。
- 文書 (docs/setup.md) は、今も onnxruntime-openvino を選べると書いていた。

sysfs はコンテナの中でもホストの全部のデバイスを見せるので、sysfs だけで調べると、渡していない GPU まで数えていた。

## 変えたこと

- **調べるのは `scripts/setup/gpu_probe.py` の 1 つ**。NVIDIA は `nvidia-smi` の名前と compute capability を見る。AMD と Intel は、`/dev/dri` にある描画ノードの vendor をノードの名前から sysfs で引く。AMD の gfx は KFD のトポロジー (`gfx_target_version` と `drm_render_minor`) から、Intel の NPU は `/dev/accel` から取る。結果は 1 つの JSON (`nvidia`・`amd`・`intel`・`intel_npu`) で、`write` は 0644 のファイルを丸ごと入れ替え、`kinds` は載っている種類を出す。
- **ホストがコンテナの起動の直後に 1 回流す** (`probe_container_gpus`、`Probing the container's GPUs`)。木がまだ無いので、スクリプトを標準入力で流し込み、`RAG_GPU_FILE` (`/etc/rag-system/gpu.json`、`setup/constants.json`) に書く。native の束を取る段は、この後ろに移した。
- **どこもこのファイルを読む**。
  - ホストの `native_selection` は、ファイルの種類から束を選ぶ (NVIDIA は CUDA、AMD は ROCm、Intel は OpenVINO、GPU があれば Vulkan も)。
  - AI ワーカーのインストーラは `--gpu-file` の NVIDIA の行から torch の wheel と onnxruntime を選ぶ。NVIDIA が無ければ CPU 版で、Intel の判定は消した (OpenVINO 版の onnxruntime には一覧が無く、選べても止まるだけ)。`AI_WORKER_ONNXRUNTIME_PACKAGE=openvino` も消した。venv の印のハッシュにはファイルも入れたので、GPU が変われば venv を作り直す (本番も dev も)。
  - Ollama の ROCm の runner は、ファイルに AMD があるときだけ入れる。
  - バックエンドは `common::gpu_inventory` が 1 回読む (読めなければ GPU は無いものとして警告する)。native の候補は、CUDA の有無・CUDA 13 の版の足切り (compute capability を (major, minor) で比べる)・Intel の有無・whisper の ROCm の版 (gfx から) をここから決める。`nvidia-smi` と `rocminfo` と sysfs の判定は消した。Vulkan のローダーと、束そのものを試しに動かすプローブはそのまま。
  - ffmpeg の加速は、NVIDIA があれば CUDA を試し、AMD と Intel の描画ノードで順に VAAPI を試す。変換は、見つかったノードを `-hwaccel_device` に渡す (`FfmpegHwAccel::Vaapi` がノードを持つ)。
- **顔の ONNX は CUDA → CPU だけ**。ROCm・MIGraphX・OpenVINO の provider と表示の名前を消した。fp16 の規則は `ai_worker_common.cuda_has_fast_fp16` の 1 つにし、CLIP と OCR はそれを呼ぶ。
- 何もしないで「CUDA のランタイムは束のもの」と書くだけだったコンテナの段 (`install_nvidia_cuda_toolkit`) を消した。
- 文書: docs/setup.md の「GPU 対応」(調べるのは 1 回、ファイルを読むもの、AMD と Intel では AI ワーカーは CPU)・docs/ai-features.md の顔の provider と表・docs/native-stack-distribution.md の選び方・設定の表の `AI_WORKER_ONNXRUNTIME_PACKAGE` の説明 (と docs/settings-reference.toml)。

## 確かめたこと

- `gpu_probe.py` をホストと rag-system-dev (標準入力で流し込み) で流し、RTX 2060 (7.5) が載り、種類は `nvidia`、ファイルは 0644 だった。dev の `/etc/rag-system/gpu.json` はこれで書いた。
- 試験: `gpu_probe.py` (5 件: 渡された描画ノードだけを数え、sysfs だけにあるホストの GPU は数えない、KFD に無い AMD の gfx は null、gfx の名前、GPU の無い機械、ファイルの書き方)、AI ワーカー (105 件。インストーラはファイルから GPU を読み、無ければ止まる。入れない provider は頼まない)、バックエンド (1,582 件。インベントリの読み方、`gpu_probe.py` の docstring の例が読めること、gfx から ROCm の版、compute capability の比べ方)。
- clippy・shellcheck (`scripts/check-shell.sh`)・束ねたインストーラの `bash -n`・設定の表の検査・settings-reference の一致・文書のリンクの検査が通った。
- **入れる手順 (コンテナの起動の直後に調べる、それを読む) は、セットアップを通しては流していない。** dev のコンテナに入れるときにまとめて確かめる。

## 残したもの

- LXD に何を渡すかを決めるホストの `gpu_attach_plan.py` (LXD の資源の API の vendor id) は残した。渡す前の判断で、渡した後のコンテナの中を調べる `gpu_probe.py` とは問いが違う。
- AI ワーカーの空きの VRAM で GPU を選ぶ処理 (NVML) と、torch が使えるかの確認は、実行のときの状態なのでそのまま。
- Pascal の NVIDIA の機械 (CUDA 13 の版が動かない) にも CUDA の束を送る。束の足切りはバックエンドが compute capability で行い、Vulkan の束に落ちる。
