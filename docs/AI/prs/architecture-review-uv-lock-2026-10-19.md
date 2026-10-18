# Python のロックを uv のプロジェクト 1 つの形にした (段 O8、2026-10-19)

方針: [architecture-review-2026-10-16.md](../plan/open/architecture-review-2026-10-16.md) の段 O8 (AR-102)。前の段: `architecture-review-dev-profile-2026-10-19.md` (O7)。

ハッシュ付きの一覧の作り方が、ひとつにまとまっていなかった (AR-102)。

- **道具が 2 種類あった**。AI ワーカー・bootstrap・run_code の像の一覧は `scripts/hashed-locks.sh` (uv の `pip compile`)、yt-dlp の一覧は pip-compile で作っていた (見出しは Python 3.12)。
- **`requirements.lock` が循環していた**。見出しは「GENERATED -- 手編集禁止」で、`ai-worker-freeze-lock.sh` (venv の pip freeze) で作るとしていた。ところが、freeze に使う venv は一覧から作られ、一覧は `requirements.lock` を制約にして作られる。だから freeze では版が上がらず、上げるには手で書くしかなかった。
- **表が 2 つの言語に重複していた**。取得先のインデックスの URL、組み合わせの表、sdist の一覧が、`hashed-locks.sh` とインストーラの両方にあった。
- **CI は一覧と入力の食い違いを見ていなかった**。
- **一覧が 7 つあった**。組み合わせ 4 つ (`pypi-cuda`・`cu126`・`pypi-cpu`・`cpu`) と機械 2 つの掛け合わせで、`pypi-cpu` は NVIDIA の無い機械に PyPI の torch (CUDA のライブラリを含む数 GB) を入れていた。

## 変えたこと

- **uv のプロジェクトが 3 つ**: `apps/ai-worker`・`deploy/code-sandbox`・`deploy/yt-dlp`。人が書くのは `pyproject.toml` だけで、`uv.lock` が全部の版を持つ。
  - AI ワーカーの選び方は extra (`cuda`・`cu126`・`cpu`) で表す。互いに conflicts にし、torch と torchvision は extra ごとのインデックス (`[tool.uv.sources]`)、cu126 の onnxruntime-gpu は CUDA 12 のフィードから取る。CUDA 12 のランタイムを上げる指定は `override-dependencies` に置いた。
  - venv の pip・setuptools・wheel と、CI の試験の分は、dependency group (`bootstrap`・`test`) にした。同じ `uv.lock` から出るので、共通の依存の版はどの一覧でも揃う。
  - `environments` は Linux の x86_64 と aarch64 の CPython だけ。yomitoku は 0.4.1 に固定した。ocr_worker.py がその内部 (検出器の前処理、認識器の forward の fp16) を差し替えているので、版は人が確かめてから動かす。
- **一覧は `scripts/hashed-locks.py` が `uv export` で書き出す** (`lock`・`export`・`check`)。どの一覧を書くかは、各 `pyproject.toml` の `[tool.hashed-locks]` に書く。
  - 一覧には、版とハッシュに加えて、その一覧のパッケージが実際に取られるインデックスだけ (`--index-url`・`--extra-index-url`) と、`--only-binary :all:` (プロジェクトが許す sdist だけは `--no-binary`) も書く。インデックスと sdist の表は `pyproject.toml` の 1 つになり、インストーラはそれを知らなくてよい。
  - GPU の一覧からは、insightface と yomitoku が求める CPU の onnxruntime を外す (`--no-emit-package`)。onnxruntime と onnxruntime-gpu は同じモジュールで、片方しか入れられない。
  - wheel の無いパッケージが一覧に入ると、書き出しが止まる。sdist を許すのは人の判断にした。
- **AI ワーカーの一覧は 3 つ** (`locks/cuda.txt`・`cu126.txt`・`cpu.txt`)。機械ごとのファイルは無くなり、マーカーで分ける。
  - NVIDIA の無い機械は `cpu` (CPU 版の torch) にした。`pypi-cpu` は無くした。
  - インストーラは GPU のインベントリから選び方を決め、一覧 1 つを `pip install --require-hashes --no-deps --no-build-isolation -r` で入れるだけになった。cu126 は x86_64 だけで、ほかの機械では止まる。
  - 上書きの設定は `AI_WORKER_LOCK` (auto・cuda・cu126・cpu) の 1 つにした。前は `AI_WORKER_TORCH_INDEX_URL`・`AI_WORKER_ONNXRUNTIME_PACKAGE`・`AI_WORKER_ONNXRUNTIME_INDEX_URL` の 3 つで、組み合わせの多くは一覧が無く止まるだけだった。インストーラには引数で渡すので、dev の空の環境でも届く。venv の印のハッシュにも入れた。
- **消したもの**: `requirements.txt`・`requirements.lock`・`requirements-torch-*.txt`・`*.in`・`scripts/hashed-locks.sh`・`scripts/ai-worker-freeze-lock.sh`・pip-compile の yt-dlp の一覧。yt-dlp の一覧は `deploy/yt-dlp/requirements.txt` に移した。install_yt_dlp に残っていた古いセットアップの片付け (apt の yt-dlp、毎日の更新のタイマー) も消した。
- **CI**: `registry` のジョブで `scripts/hashed-locks.py check` を流す。`uv.lock` が `pyproject.toml` に合わないか (`uv lock --check`)、一覧が書き出しと違えば落ちる。
- 文書: docs/setup.md の「固定した版とハッシュの更新」、docs/architecture.md と docs/AI_Chat.md の yt-dlp の一覧の場所、設定の表 (と docs/settings-reference.toml)。

## 確かめたこと

- 最初の `uv lock` は、前の一覧の版を制約にして作り、制約を外して作り直しても版が保たれることを確かめた。
- 書き出した一覧を、前の一覧と機械ごとに突き合わせた。
  - 同じ版だったもの: `cuda` (前の `pypi-cuda`)・`cu126`・`cpu`、bootstrap・test・run_code の像・yt-dlp の一覧。
  - 違いは 2 つだけ: `cuda-bindings` のパッチ版 (cuda は 13.4.3 から 13.4.4、cu126 は 12.9.7 から 12.9.10)。
  - cu126 の一覧には aarch64 の行が残る (yomitoku が求める torch が PyPI から入る分)。cu126 は x86_64 だけで、インストーラがほかの機械を止めるので、使われない。
- Python 3.14 の新しい venv に、bootstrap と test の一覧が `--require-hashes --no-deps` で入った。`cpu` の一覧は `pip install --dry-run` で、sdist の antlr4 と CPU 版の torch (pytorch のインデックス) を含めて全部が解決した。
- dev のコンテナ (RTX 2060) で、ビルド用の利用者がインストーラを流し、一時の venv に `cuda` の一覧を入れた (GPU のインベントリから `cuda` を選んだ)。7 分 21 秒で全部が入った (antlr4 は sdist から組んだ)。torch 2.14.0+cu130 は `torch.cuda.is_available()` が真で、onnxruntime-gpu 1.30.0 は CUDA の provider を出した。yomitoku・insightface・transformers も import できた。`pip check` が出したのは、外した CPU の onnxruntime を insightface が求めることだけだった (前の一覧と同じ)。
- cu126 の onnxruntime-gpu は、PyPI と CUDA 12 のフィードに同じ名前のファイルがある。どちらの索引もリンクに `#sha256=` が付いているので、pip はハッシュの合うフィードのファイルを選べる。
- 試験: インストーラ (12 件。GPU からの選び方、cu126 は x86_64 だけ、一覧の無い指定は止まる、pip の引数、書き出した一覧の形 (wheel だけ・sdist・インデックス・onnxruntime の種類・ハッシュ)、Python の版の照合)。AI ワーカーの試験全部・`scripts/hashed-locks.py check`・shellcheck・設定の表の検査が通った。

## 残したもの

- run_code の像の一覧は、像の Python (3.13) のプロジェクトとして分けたまま。
- cu126 の一覧は、Pascal の実機では確かめていない (前の一覧と同じ)。
