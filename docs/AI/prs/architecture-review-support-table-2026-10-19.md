# venv の Python をディストリビューションから切り離し、対応の表を 1 か所にした (段 O9a、2026-10-19)

方針: [architecture-review-2026-10-16.md](../plan/done/architecture-review-2026-10-16.md) の段 O9 の前半 (AR-101)。前の段: `architecture-review-uv-lock-2026-10-19.md` (O8)。

どの環境で動くかを部品ごとに決めていて、全体の表が無かった (AR-101)。

- **venv の Python がディストリビューションで決まっていた**。AI ワーカーと yt-dlp の venv は、コンテナの python3 で作っていた。そのため、ディストリビューションの版が Python の版を決め、その版が、ロックの一覧 (3.14 用だけ)、yomitoku、openvino の有無を決めていた。`LXD_IMAGE` は設定なのに、変えると AI ワーカーが入らなかった。
- **高解像度化が機械を見ていなかった**。Real-ESRGAN は ubuntu の zip を 1 つ (x86_64 のバイナリ) だけ固定していた。aarch64 でもそれを入れるので、高解像度化は毎回起動に失敗するはずだった。
- 機械ごとの値は、rustup・Ollama・native の束が別々に持っていた。どの部品がどの機械で動くかを示す表は無かった。

## 変えたこと

- **venv の Python は uv が入れる**。uv は版 (0.13.1) と sha256 (x86_64・aarch64) を固定し、rustup-init と同じ形で入れる (`install_uv`)。sha256 はリリースの `.sha256` と GitHub の API の digest の 2 か所で突き合わせた。
  - `managed_python <プロジェクト>` は、プロジェクトの `pyproject.toml` の `requires-python` (`==3.14.*`) を読み、uv がその Python を `/usr/local/lib/rag-system/python` (root の持ち物、誰でも読める) に入れる。uv は Python の取得を、自分が持つハッシュで照合する。
  - AI ワーカーの venv (dev ではビルド用の利用者が作る) と yt-dlp の venv は、この Python で作る。venv の印には Python の版も入れたので、uv を上げて Python が変われば作り直す。ハッシュ付きの一覧が書かれた版 (requires-python) と、venv の Python は、同じ 1 行から決まる。
  - ディストリビューションの python3 は、セットアップ自身のスクリプト (標準ライブラリと requests) だけが使う。venv のための `python3-venv`・`python3-pip`・`python3-dev` は入れないようにした。
- **高解像度化は版のある機械だけ**。`REALESRGAN_MACHINES` (x86_64) の外では入れない。
  - バックエンドは、realesrgan-ncnn-vulkan が入っているときだけ高解像度化を出す。判定は `Settings::image_upscale_offered` の 1 つ (設定が on で、`image_upscale::installed`)。ジョブの受け付け・機能の一覧 (`/jobs/capabilities`)・チャットのツール・ベンチマーク・画面の公開設定 (`image_upscale_enabled`) が、これを読む。バイナリの場所は `image_upscale::binary_path` の 1 つにした。
  - データディレクトリの古い写しを消す処理 (前のセットアップの片付け) も消した。
- **対応の表は docs/setup.md の「対応する環境」の 1 つ**。部品 (コンテナ・Python・torch・llama.cpp と whisper.cpp・Ollama・高解像度化・rustup・run_code の像) ごとに、x86_64 と aarch64 で何が入るかと、値を固定している場所を並べた。`LXD_IMAGE` の説明も、この表を指すようにした (Ubuntu、systemd 257 以上)。

## 確かめたこと

- dev のコンテナで、新しいインストーラの `install_uv` と `managed_python` を流した。uv 0.13.1 が入り、AI ワーカーと yt-dlp のプロジェクトから Python 3.14.8 が `/usr/local/lib/rag-system/python` に入った (0755、root)。ビルド用の利用者もこの Python を動かせた。手元でも、この Python で venv を作れた (ssl・sqlite3 も入っている)。
- バックエンドの試験 1,583 件 (チャットのツールの表は、高解像度化が入っていない機械では、その行を除いて比べる) と clippy、shellcheck・束ねたインストーラの `bash -n`・設定の表の検査・settings-reference の一致が通った。
- **venv を作り直す手順 (uv の Python で venv を作り、一覧を入れる) は、セットアップを通しては流していない。** dev のコンテナに入れるときにまとめて確かめる。

## 残したもの

- AI ノードの whisper のために Rust のビルドが要ること (AR-105) は、段 O9b に分けた。
- コンテナは Ubuntu だけのまま (apt のリポジトリが Ubuntu 向け)。表にそう書いた。
