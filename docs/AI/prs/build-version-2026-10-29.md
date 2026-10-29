# 版をサーバーのビルドのコミットから出す (2026-10-29)

方針: [build-version-2026-10-29.md](../plan/done/build-version-2026-10-29.md)。調査: [build-version-2026-10-29.md](../research/done/build-version-2026-10-29.md)。

サイドバーの版は直書きの `v0.1.0-alpha` だった。今はサーバーが自分のビルドの版を返し、サイドバーとダッシュボードがそれを `v0.1.0 · 3d1d775 · 10/29 09:36` の形で出す。番号は手で上げ、コミットと日時はビルドが付ける。`-alpha` は消した。

## 変えたこと

- **番号**: `apps/backend-rs/Cargo.toml` の `[workspace.package] version` の 1 か所にした。`fs` と `rag-core` は `version.workspace = true`。
- **コミットを読む**: `scripts/build-info.sh` (新規)。出力は `RAG_BUILD_COMMIT`・`RAG_BUILD_COMMITTED_AT`・`RAG_BUILD_DIRTY` の 3 行。`--watch` を付けると、変わると 3 行が変わるファイルを出す。
  - dirty はサーバーの材料だけで見る。材料は 2 つのクレートと、本番のコードがクレートの外から含める 3 つのファイル。
  - git は `-c safe.directory` と `--no-optional-locks` で呼ぶ。
- **build.rs** (新規、`fs` クレート): `RAG_BUILD_COMMIT` が env にあればそれを使う。無ければ、`.git` のあるツリーでスクリプトを流す。どちらも無ければ値を空にし、cargo の warning を出す。
- **セットアップ**:
  - `setup/host/50-payload.sh` が、スクリプトの出力を `build-info.txt` として tar に足す。
  - `setup/container/60-builds.sh` の `cargo_build` が、それを env にして cargo に渡す。値で比べるので、同じコミットで流し直してもコンパイルし直さない。
  - `/build-info.txt` は `.gitignore` に入れた。
- **サーバー**:
  - `common::build_version` の `BuildVersion` (番号・コミット・日時・dirty) を足した。
  - `GET /api/fs/system/version` (サインインした人なら誰でも読める) で返す。
  - `/system/services` の `core` も同じ型にし、`CoreVersion` を消した。
  - 試験 `the_sources_are_the_crates_and_what_they_include_from_outside` を足した。スクリプトの材料の一覧と、本番のコードの `include_str!` が合わなければ落ちる。
- **画面**:
  - `lib/buildVersion.ts` (新規) が表示の文字列と title を作る。日時は、コミットの文字列にある時刻 (コミットした人の時刻) を切り出す。
  - サイドバーは `/system/version` を読んで出す。ダッシュボードの Core API のチップも同じ文字列になった。
  - ルートの表に `systemVersion` を足し、`api.generated.ts` を生成し直した。

## 確かめたこと

- バックエンドの試験 3 つ (型の生成・`/system/version` の権限・材料の一覧) が dev のコンテナで通る。
- build.rs を単体でコンパイルし、env・git・どちらも無いの 3 つの道の出力を見た。git の道は root と `rag-dev-build` の両方で読めた。
- tar に別のディレクトリのファイルを足せることと、`cargo_build` の env の組み立て (ファイルあり・なし) を試した。インストーラは `bash -n` を通る。
- 画面: vitest (`buildVersion.test.ts` の 4 件・経路の表の契約)・`tsc -p tsconfig.app.json`・eslint (新しい警告なし)。
- dev: release を作り直して `rag-backend.service` を入れ直した。`/system/version` が今のコミットを返した。画面は `/api/*` を手元で答え、版の 2 つの口だけ本物に通して見た。サイドバーとダッシュボードの Core API のチップに `v0.1.0 · 3d1d775-dirty · 10/29 09:36` が出た (コミット前の作業ツリーで作ったので dirty)。
- サイドバーの幅では dirty の文字列が 2 行になる。日時の中で切れていたので、日時の中と「·」の前を改行しない空白にした。今は「·」の後ろで折れる。

## 確かめていないこと

- **shellcheck**: ホストにもコンテナにも無いので流していない。CI の `scripts/check-shell.sh` で見る。
- **セットアップ全体**: dev のコンテナを作り直すので流していない。次にセットアップを流したら、サイドバーにそのコミットが出ること、もう一度流してもサーバーをコンパイルし直さないことを見る。
- **clippy**: `cargo clippy --workspace --all-targets -D warnings` が、今回触っていない 2 か所で落ちる。
  - `common/ani_cursor.rs:70` (`chunks_exact` に定数)
  - `services/subtitle_translate.rs:873`・`880` (await をまたぐ `MutexGuard`、試験)
  - ツールチェーンが 1.99 になり、lint が増えたため。今回のファイルからは出ていない。

## 番号を上げるとき

`[workspace.package] version` を書き換え、`cargo update -w` で `Cargo.lock` の 2 行も直して、一緒にコミットする。lock を直し忘れると、セットアップの `cargo build --locked` が止まる。
