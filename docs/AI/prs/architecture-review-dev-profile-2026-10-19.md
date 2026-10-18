# dev を本番と同じ手順の一つの形にした (段 O7、2026-10-19)

方針: [architecture-review-2026-10-16.md](../plan/done/architecture-review-2026-10-16.md) の段 O7 (AR-98)。前の段: `architecture-review-gpu-probe-2026-10-19.md` (O6)。

dev は、本番の手順と並ぶもう一つの手順を持っていた (AR-98)。

- dev のビルドは `setup/dev/` の 3 つのスクリプト (ホストが `bash -s` で流し込む) にあった。AI ワーカーの venv の作り方は `install_ai_worker` の写し、pnpm の照合は `install_pinned_pnpm` の写し、cargo は本番の `build_backend` と別の手順だった。本番の側のコメント「The configure_dev_runtime heredoc does the same」が、2 か所を揃えることを人に頼んでいた。O6 で venv の印に GPU のファイルを足したときも、2 か所を直した。
- ユニットの実行ファイルの場所は、dev と本番で `if` に分けて全部書いていた。起動するユニットの一覧は 3 つ (コンテナの `start_app_units`、ホストが渡す `RAG_DEV_UNITS`・`RAG_AI_UNITS_ENABLED`・`RAG_AI_UNITS_DISABLED`) あった。
- 写しの側には、もう要らない処理が残っていた: Docker の `rag-frontend-dev` を消す処理、埋め込みのサーバーの mask を外す処理、root が作った venv の持ち主を替える処理、Vite のキャッシュに移した印を消す処理、Caddy の検証と読み直し (workers の段がもう行っている)。

## 変えたこと

- **違いは「木の出どころ」と「誰がビルドするか」の 2 つの変数だけ** (`setup/container/20-tree-and-data.sh`)。本番は `BUILD_USER=root`、置き場所は `/var/lib/rag-system`。dev は `BUILD_USER=rag-dev-build`、置き場所は `/var/lib/rag-system/dev`。`BACKEND_TARGET_DIR`・`AI_WORKER_VENV`・`AI_WORKER_RUNTIME_DIR`・`BUILD_HOME` は、この置き場所から決まる。
- **`as_build_user` で木を扱う**。本番では root のまま動かす。dev では `setpriv` (`--no-new-privs`) と空の環境で、ビルド用の利用者として動かす (SD-93)。
  - `install_ai_worker` (venv・ハッシュ付きの一覧・インストーラ)、`frontend_pnpm_version`、`cargo_build` が、両方の形で同じ関数を通る。
  - `cargo_build` は、dev のときだけ root の toolchain をビルド用の利用者が読める場所に写す (ハードリンク) 。本番も `--locked` にした。
  - 写しの 3 つのスクリプト (`setup/dev/`) は消した。
- **dev のビルドはインストーラの `dev` の段** (`--phase dev`、`dev_container`)。ホストが木を付けた後に、ホストが送ったインストーラ (`/root`、付けた木のファイルではない) で流す。ビルドのジョブは表 `BUILD_JOBS` (backend・frontend・ai-worker) の 1 つで、本番は workers の段で、dev は dev の段で同じジョブを流す (`run_container_jobs`)。フロントのジョブだけは、形ごとに中身が違う。本番は束を作って公開し、dev は pnpm と node_modules を Vite のために用意する (`prepare_dev_frontend`)。
- **ユニットの一覧は `app_units` の 1 つ** (`setup/lib/ai-services.sh`。変換の仲介のソケット・埋め込みのサーバー・バックエンド・インデックスワーカー、dev の Vite)。インストーラの `start_app_units` が起動し、dev のホストは木を付け替える前にこれ (と AI サービスのユニット) を止める。ユニットの実行ファイルは `$BACKEND_TARGET_DIR` などの変数だけで書く。dev では、ビルドが終わった dev の段の最後に起動する。
- 要らなくなった処理 (上の箇条書きの最後) と、ホストの `ai_units_enabled`・`ai_units_disabled` を消した。
- 文書: docs/setup.md の `setup/` の表と、開発モードの流れの 6。

## 確かめたこと

- dev のコンテナで、新しいインストーラを `--phase dev` で読み込んで部品を動かした。
  - 形の変数は `rag-dev-build` と `/var/lib/rag-system/dev/...` になった。
  - `as_build_user` は `rag-dev-build` で、環境は `HOME`・`TMPDIR`・`PATH`・`LANG` だけだった。
  - pnpm の版 (10.30.1) は、ビルド用の利用者が付けた木から読めた。
  - `prepare_dev_frontend` の後、node_modules と pnpm の store は `rag-frontend-dev` のものになった。
  - `app_units` は 5 つのユニットを出した。
  - `cargo_build --bins` (release) は、ビルド用の利用者で 3 分で通った。toolchain の写し (`/var/lib/rag-system/dev/rust-toolchain`) と cargo の home (`build-home/cargo`) ができ、`backend-target/release/fs` の持ち主は `rag-dev-build` になった (前の root のビルドが残したものは引き渡された)。
- 試験: dev のビルドが自分の利用者で動くこと (書き直し: 形の変数、`as_build_user`、木の Python を読む行が全部それを通ること、cargo の toolchain と `--locked`、node_modules の引き渡し、dev の段がホストの送ったインストーラであること、dev と本番のユニットの実行ファイルの場所) と、ユニットの一覧 (新規: `app_units` の中身、起動と停止が同じ一覧を読むこと)。バックエンドの試験 1,583 件・clippy・shellcheck・束ねたインストーラの `bash -n`・設定の表と中継の経路の検査が通った。
- `cargo_build` の中の `install_rust` が toolchain を 1.99.1 に上げた。その toolchain では `AtomicU64::fetch_update` が非推奨で、警告が 2 件出た (`disk_floor.rs`)。後継の `try_update` は crate の rust-version (1.93) では使えないので、`compare_exchange_weak` のループ (`saturating_sub`) に書き換えた。1.99.1 で clippy と試験が通った。
- **セットアップを通しては流していない** (venv の作り直しを含む dev の段の全体)。dev のコンテナに入れるときにまとめて確かめる。

## 残したもの

- dev でもペイロードを送って展開し、workers の段をその木で流してから、ホストの木を付ける。木を最初から付けると、workers の段で root が木の中のスクリプト (assets-dist.py・gpu_probe.py・configure_authentik.py など) を動かすことになる (SD-93)。
- `DEV_MODE` の分岐は、形の違いそのものだけになった。分岐が残る場所は次のとおり。
  - インストーラ: 形の変数、dev の段の可否、フロントのジョブ、workers の段でビルドとユニットの起動を流すか、dev の利用者を作るか、Vite のユニット、Caddy の Vite への中継、web-assets を木に展開するか。
  - ホスト: 設定ファイルの名前と dev の設定、web-assets をホストの木に展開するか、木を付けるか、完了の表示、`apply-config` の案内。
