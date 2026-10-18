# async-setup.sh を setup/ のファイルに分け、写しの関数を 1 つにした (段 O3、2026-10-18)

方針: [architecture-review-2026-10-16.md](../plan/open/architecture-review-2026-10-16.md) の段 O3 (AR-96)。前の段: `architecture-review-ci-2026-10-18.md` (O2)。

`async-setup.sh` は 6,200 行の 1 つのファイルで、その中にコンテナの側のインストーラが 3,850 行の引用ヒアドキュメント (`<<'INSTALL'`) として入っていた。

- コンテナの側はホストの関数を参照できないので、写しを持っていた。非同期のジョブの基盤 (258 行) はホストとコンテナで同じものが 2 つ、dev の手順に機能を減らした 3 つ目があり、ログと計時の関数も 2 つずつあった。
- dev の手順の 3 つ (`<<'CONTAINER'`) も、ホストの関数の中のヒアドキュメントだった。
- どの検査も、ヒアドキュメントの中を構文の検査 (`bash -n`) より先は見ていなかった。

## 変えたこと

- **`setup/` に分けた**。`async-setup.sh` は引数と設定ファイルを決め、`setup/` を読み込んで `main` を流す入口だけになった (76 行)。

  | 置き場所 | 中身 |
  | --- | --- |
  | `setup/lib/` | ホストとコンテナの両方が使う部品: ログと計時 (`common.sh`)、AI サービスの一覧 (`ai-services.sh`)、並列のジョブ (`async-jobs.sh`) |
  | `setup/host/` | ホストの手順を、`main` が流す順の番号で: 設定の表・設定の読み込み・秘密・LXD・送るもの・dev・完了の表示 |
  | `setup/container/` | コンテナのインストーラを 13 の部分に (前置き・パッケージ・木とデータ・補助のサービス・env ファイル・SSSD と Samba・ビルド・並列の段・Caddy・利用者と見せる範囲・ループバックの守り・ユニット・main) |
  | `setup/dev/` | dev のときにコンテナで動かす 3 つの手順 |

- **コンテナのインストーラは、ホストが 1 つのファイルに束ねて送る** (`setup/bundle-container.sh`: `setup/lib/` の 3 つと `setup/container/*.sh` を名前の順に)。bootstrap の段は、木を詰めて送っている間に走るので、インストーラは木より先に届く必要がある (前と同じ)。AI サービスの関数を `declare -f` で書き出していたのも、ライブラリのファイルを入れることにした。コンテナのログの行の `container` は、束ねたファイルが `LOG_PREFIX` で付ける。
- **dev の手順はホストの写しを流し込む** (`lxc exec … bash -s <setup/dev/…`)。コンテナに付けたホストの木からは動かさない (その木はコンテナの uid 1000 が書けるので、root で動かせば、木に書かれたものを root が動かすことになる。SD-93)。
- **写しを消した**: 非同期のジョブの基盤は `setup/lib/async-jobs.sh` の 1 つ (dev の手順の段も同じものを使い、ログの場所の名前だけを渡す)。ログと計時は `setup/lib/common.sh` の 1 つ。合わせて約 330 行が減った。
- **分けていて見つけた不具合を直した**: 10-17 の段 H4 で、コンテナのインストーラが CSP の正本を `source "$SCRIPT_DIR/deploy/content-security-policies.env"` で読み込むようになっていた。インストーラに `SCRIPT_DIR` は無く (`set -u`)、読み込んだ時点で止まるので、次にセットアップを流すと、コンテナの側は何もせずに終わるところだった (dev のコンテナのインストーラは 9 月のもので、まだ流していなかった)。また bootstrap の段では木がまだ無い。`write_caddyfile` が、展開した木の `/opt/rag-system/deploy/content-security-policies.env` を読むようにした。これを文字列で確かめていた試験 (Rust・TS) は、壊れた行があることを確かめていた。
- **試験と検査を新しい置き場所に向けた**:
  - Rust の試験は `common::setup_script::setup_sources()` (入口と `setup/` の全部を 1 つの文字列に) を読む。dev の手順の試験は `setup/dev/` のファイルを読み、ホストがそれを流し込むことも確かめる。AI サービスの関数の試験は、束ねる側がライブラリを入れることを確かめる。
  - TS の試験 (Caddy が配るフロントの方針、SWF・STEP・Netron の方針) は `setup/container/80-caddy.sh` を読む。
  - `scripts/check-settings-registry.sh` と `scripts/check-proxy-routes.sh` は、入口と `setup/` を 1 つにして読む。
  - `scripts/check-shell.sh` は、`async-setup.sh` を読み込むファイルごと (`-x`) と、束ねたインストーラに shellcheck を掛ける (ヒアドキュメントを書き出す処理は要らなくなった)。束ねて初めて見えた、使わない欄 (`model`) を直した。CI の構文の検査も、全部のファイルと束ねたインストーラに掛ける。
- README・docs/setup.md (ファイルの構成の表、設定の表・関数・固定した版の置き場所)・docs/architecture.md (CSP の値の置き場所。段 H4 から古かった) を直した。

## 確かめたこと

- 前後の比較: 分ける前と後の `async-setup.sh` を読み込んで `declare -f` を比べ、違うのは意図した関数だけだった (dev のジョブの 5 つが消え、`async_prepare_logs` が名前を受け、dev の 3 つの手順がファイルを流し込み、`write_container_install_script` が束ねる側を呼び、`log` が接頭辞の変数を読む)。コンテナのインストーラも、前の版のヒアドキュメントと束ねた後のものを読み込んで比べ、違いは同じ意図の分 (と、使われない `rand_b64`・`shell_quote` が入ったこと、CSP の読み込みが `write_caddyfile` に移ったこと) だけだった。dev の 3 つの手順は、ヒアドキュメントの中身と同じ (説明の行を除く)。
- `bash -n` (全部のファイルと束ねたインストーラ)・shellcheck (0 件)・設定の表の検査・中継の経路の検査・`docs/settings-reference.toml` の一致 (`./async-setup.sh settings --toml` が前と同じ出力) が通った。
- 設定を読む部分を、一時のディレクトリで分けた後の入口から動かした (段 O1 と同じ確かめ方): 公開の URL の既定、dev の設定の作成。
- clippy・バックエンドの試験 (1,578 件)・フロントの該当の試験 (21 件) が通った。

## 残したもの

- 試験がスクリプトを文字列として読んで不変条件を確かめる作り (AR-106) と、設定を 1 つ変えても全工程をやり直す作り (AR-97) は段 O4 (`render` と `apply-config`)。dev の系統の写し (venv・pnpm の作り方) は段 O7。
- 実際のセットアップは流していない (dev のコンテナに入れる時にまとめて確かめる)。
