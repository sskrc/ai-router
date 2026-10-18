# 設定だけを書き出す・当て直す入口を作り、試験を出力に向け、共有の値を 1 つの表にした (段 O4、2026-10-18)

方針: [architecture-review-2026-10-16.md](../plan/open/architecture-review-2026-10-16.md) の段 O4 (AR-97・AR-106・AR-112)。前の段: `architecture-review-setup-split-2026-10-18.md` (O3)。

セットアップには、設定を 1 つ変えたときの入口が無かった。

- **全工程をやり直していた** (AR-97)。TOML の値を 1 つ変えても、コンテナ・プロキシ・木の tar と push・bootstrap・workers の 9 ジョブ・dev の工程を全部くぐった。設定から作るファイル (env ファイル・Caddyfile・ユニット) を書く関数は、パッケージを入れる手順・利用者を作る手順・サービスの再起動と混ざっていて、それだけを流す方法が無かった。
- **試験は、スクリプトを文字列として読んでいた** (AR-106)。ヒアドキュメントを `cat >/etc/… <<EOF` の綴りで切り出し、部分一致で確かめていたので、シェルの書き方を変えると関係の無い試験が落ち、書き方から外れた値は確かめられなかった。2 つの言語で同じ値 (変換器の利用者とソケット、MCP の利用者、ストレージを隠す道具、Caddy の口) を持ち、試験が突き合わせていた。
- **補助のサービスのポートと名前が直書きだった** (AR-112)。Qdrant の 6333・Collabora の 9980・Authentik の 9000/9443 が compose・Caddy・守り・設定の既定値に散り、Authentik のアプリケーションの slug `rag-system` も 3 か所にあった。SSSD は `SSSD_LDAP_URI` を変えても 127.0.0.1:389 を待ち、Caddy は `FS_COLLABORA_UPSTREAM_URL` を変えても 127.0.0.1:9980 へ中継した。

## 変えたこと

### 設定を書く関数を「書くだけ」にした

- コンテナのインストーラの、設定から作るファイルを書く関数を、書くことだけをするものと、それを読むものを動かすものに分けた。書くのはどれも `emit_file <パス> <モード> [持ち主] [グループ]` (中身の前にモードを付け、一時のファイルから入れ替える)。
  - env ファイル 5 つ、Caddyfile と Caddy のドロップイン (`write_caddyfile`・`write_caddy_admin_socket_dropin`。再読み込みは `reload_caddy`)、アプリのユニット (`write_app_units`。利用者を作る・ストレージを隠す・守りを入れる・起動するのは `write_systemd_services` と `start_app_units`)、Ollama のユニット (`write_ollama_units`)、compose と SearXNG の設定、SSSD (`write_sssd_conf`・`restart_sssd`)、Samba (`write_samba_conf`・`restart_samba`)、tmpfiles、ループバックの守りの表とユニット、ImageMagick の方針。
  - **compose はツリーの外** (`/etc/rag-system/support-services/docker-compose.yml`、0600) にした。秘密を持つのに `/opt/rag-system/deploy/support-services/` にあり、dev ではホストのリポジトリを付けると隠れ、展開のたびに消えていた。
- `render_config` が、そのすべてを順に書く (何も入れず、何も動かさない)。

### 3 つの入口

- **入れる** (今まで通り): 各段で書き、動かす。
- **`./async-setup.sh apply-config`**: ホストが設定とインストーラだけを送り (木も native-stack も送らない)、コンテナで `--phase config` を流す。`render_config` の前と後で、設定のファイルの sha256 を比べ、変わったファイルを読むものだけを動かす (`config_reader`: env ファイルはそのユニット、ユニットとドロップインはそのユニット、Caddyfile は再読み込み、compose は `up -d`、SearXNG の設定はその再起動、sssd.conf は SSSD、smb.conf は smbd、守りの表はその unit、tmpfiles は作り直し、ImageMagick の方針は使うたびに読むので無し)。ユニットのファイルが変われば先に `daemon-reload`。動いていないユニット (設定が入れないもの) は動かさない。何を入れるか (`INSTALL_*`・`RAG_NODE_ROLE`・dev かどうか・AI ゲートウェイ) が前の設定と違えば、入れ直しが要るので止まる。最後に LXD のプロキシを付け直す (ポートが変わりうる)。
- **`./async-setup.sh render <dir>`**: 同じインストーラをホストで `--phase render --root <dir>` で流し、`<dir>` の下に書く (LXD を使わない)。コンテナに聞くもの (利用者の uid・Docker のネットワーク・Caddy のモジュール) は仮の値 (`rendered_uid`・`RENDERED_*`)、まだ無い秘密は `rendered-<名前>`。設定の読み込みはホストの手順をそのまま使う (`write_settings_env` を入れる側と共有)。
- インストーラは、設定のファイルを `RAG_SETTINGS_ENV` (既定 `/root/rag-dev.env`) から、木の中のもの (CSP の正本・AI サービスの一覧) を `RAG_TREE` (既定 `/opt/rag-system`) から読む。

### 試験は出力を読む

- Rust の試験は `common::setup_script::rendered(設定)` (設定ごとに 1 回、空の環境で `render` を流した結果) を読む。秘密を持つファイルのモード (仮の秘密の入ったファイルは、他人が読めない)、compose のネットワークと公開の口、dev の Vite のユニット、Ollama の砂場、守りの表、Caddyfile の PROXY ヘッダの口、変換器のソケットと実行のユニット、smb.conf を、書き出したファイルで確かめる。設定の書き出しが `/etc` の設定の場所へリダイレクトで書かないこと、apply-config が書き出すファイルのそれぞれについて読むものを知っていることも試験にした。
- 書き方の順序 (守りが入ってから起動する、など) を確かめる試験は、関数の本文を読むまま。

### 共有の値は `setup/constants.json`

- 変換器の利用者・ワークスペース・ソケット・クライアントのグループ、MCP の利用者と home、ストレージを隠す道具、Caddy の PROXY ヘッダの口、補助のサービスのポート (Qdrant・Collabora・Authentik)、Authentik のアプリケーションの slug。
- シェルは `setup/lib/constants.sh` で同じ名前の変数にし (ホストは読み込むとき、コンテナのインストーラには束ねるときに値を書く)、シェルの側の定義は消した。バックエンドは `common::setup_constants` (`include_str!`) で読み、`converter`・`convert_broker`・`mcp`・`ai_unit_storage`・`qdrant`・`collabora` の定数を消した (突き合わせの試験も要らなくなった)。`configure_authentik.py` もこのファイルから slug とポートを読む。
- 設定の既定値の `QDRANT_URL`・`FS_COLLABORA_UPSTREAM_URL` は、このポートから作る。Caddy は許した Collabora の要求を `FS_COLLABORA_UPSTREAM_URL` へ中継し (バックエンドが cool.html を取るのと同じ先)、SSSD は `SSSD_LDAP_URI` のホストとポートを待つ。

### 消した移行の処理

- 前の版の残りを片付ける処理を消した (移行は書かない方針): ネットワークの無い LDAP のアウトポストを消す (`remove_outpost_off_its_network`)、`rag-ollama-guard` を消す、AI のモデルのキャッシュを `/root` から移す、1 つだった `rag-ai-worker.service` を消す、前の版の bootstrap のトークンを消す (`configure_authentik.py`)。

## 確かめたこと

- `render` を、テンプレートを写した設定で流し、30 のファイル (env ファイル・Caddyfile・ユニット・compose・守りの表など) が書かれ、モードが合っていることを見た。共有の値を表に移す前と後の書き出しは同一だった。
- clippy・バックエンドの試験 (1,581 件。書き出しを読む試験と、共有の値・apply-config の試験を含む)・フロントの該当の試験・shellcheck (0 件)・設定の表と中継の経路の検査・`docs/settings-reference.toml` の一致が通った。
- **apply-config と入れる手順は、コンテナでは流していない。** dev のコンテナに入れるときにまとめて確かめる (最終の報告に書く)。

## 残したもの

- 木と native-stack を毎回送ること (AR-97 の後半) は段 O5 (配布を 1 本に、ペイロードから native-stack を外す)。
- dev の系統 (venv・pnpm の作り方の写し、`DEV_MODE` の分岐) は段 O7。
