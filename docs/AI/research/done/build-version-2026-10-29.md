# サイドバーの版が変わらない (2026-10-29)

サイドバーの下に出る版が、いつ見ても `v0.1.0-alpha` のまま。どこから来ていて、何が版の材料に使えるかを調べた。

## 版はどこから出ているか

- **サイドバー**: `Sidebar.tsx` が文字列 `v0.1.0-alpha` を直書きしている。何ともつながっていない。
- **ダッシュボード**: `/system/services` の `core.version` をチップに出す。値は `env!("CARGO_PKG_VERSION")` で、`fs` クレートの `version = "0.1.0"`。誰も上げていない。
  - `/system/services` は管理者だけが読める (`require_admin`)。サイドバーは全員に出るので、この口は使えない。
  - `rag-core` (core/) も別に `version = "0.1.0"` を持つ。番号が 2 か所にある。
- 版のタグは無い。タグは資産の束 (`native-stack-20261018`・`web-assets-20261018`) だけで、日付の形。

## 版の材料にできるもの

- **dev**: 作業ツリーが `.git` ごと `/opt/rag-system` にマウントされ、コンテナに git (2.53) もある。ツリーの持ち主は uid 1000 で、ビルドは root か BUILD_USER なので、git は safe.directory を求める。
- **本番**: コンテナの `/opt/rag-system` は、ホストが `git ls-files` の分だけ固めた tar (`setup/host/50-payload.sh`)。`.git` は無い。コミットを知っているのは tar を作るホストだけ。
- 作業ツリーは他のセッションと共有している。ビルドの中で `git status` が index の lock を取ると、横の git の操作とぶつかる。

## ビルドの振る舞い

- **画面**: 本番のセットアップは、画面の材料 (src・index.html・vite.config.ts など) のハッシュが前と同じなら `pnpm build` を飛ばす (`setup/container/60-builds.sh`)。束にコミットを焼くと、飛ばしたときに古いコミットが残る。dev の画面は Vite が作業ツリーをその場で配るので、焼いた値は Vite を起動した時点で止まる。
- **サーバー**: セットアップは毎回 `cargo build --release --locked` を流す。飛ばすかどうかは cargo が決める。tar から展開したファイルは tar の時刻を持つので、変わっていない材料で作り直しは起きない。
  - build.rs が `rerun-if-changed` で見るファイルの時刻が変わると、build.rs が走り直し、そのクレートもコンパイルし直しになる。`rerun-if-env-changed` は値で比べる。
  - `Cargo.lock` はワークスペースの各クレートの版を持つ。番号を上げて lock を直さないと `--locked` で止まる。
- **サーバーの材料**: 2 つのクレート (`apps/backend-rs`) と、本番のコードが `include_str!` でクレートの外から読む 3 つ (`deploy/ai-services.json`・`deploy/content-security-policies.env`・`setup/constants.json`)。試験だけが読むものに `scripts/setup/gpu_probe.py` と画面の試験のデータが 1 つある。

## 版が見えないことで起きたこと

10-28 に dev の画面だけ新しく、サーバーが 17:48 の版のまま試され、「音が出ない・ダウンロードが開く」と報告された。画面は Vite がすぐ新しくするが、サーバーは作り直すまで古い。どちらの版も画面に出ていなかったので、古いサーバーで動いていることに気付けなかった。
