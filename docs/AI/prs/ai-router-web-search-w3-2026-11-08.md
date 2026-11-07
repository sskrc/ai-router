# インストーラが Web 検索の SearXNG を入れる (段 W3、2026-11-08)

方針は [ai-router-web-search-2026-11-07.md](../plan/open/ai-router-web-search-2026-11-07.md) の §4 と W3 (方針と違うところは、同じ文書の「W3 で決めたこと」に書いた)。元の調査は [web-search-for-callers-2026-11-07.md](../research/open/web-search-for-callers-2026-11-07.md) の §4 (RAG-System のインストーラが D2 の段 5 まで入れていた形。手本は RAG-System の `acebccb9^:setup/container/30-support-services.sh`)。先の段は [ai-router-web-search-w1-2026-11-07.md](ai-router-web-search-w1-2026-11-07.md) (`[search]`・死活) と [ai-router-web-search-w2-2026-11-07.md](ai-router-web-search-w2-2026-11-07.md)。Docker を LXD の中に入れる手順と鍵の指紋は [gvisor-in-lxd-2026-11-07.md](../research/open/gvisor-in-lxd-2026-11-07.md)。利用者向けは [docs/setup.md](../../setup.md) の「Web 検索 (SearXNG)」。

AI-Router のインストーラが、既定でコンテナの中に Docker と SearXNG を入れ、`ai-router.toml` の `[search] searxng_url` をそこに向ける。運用者は、スイッチで入れないことも、自分の SearXNG の URL を渡すこともできる。

読むだけの子のレビュー (使い捨ての LXD で実測し、ダイジェストをレジストリと照合し、Valkey の判断を SearXNG の源で確かめた) の指摘を直してからコミットした。直したのは次のとおり:

- `userland-proxy: false` の Docker の道が塞げていなかった (口の規則を nat より先の priority raw の鎖へ。postrouting にも 2 枚目)
- SearXNG の利用者をイメージの 977 で決め打ちしていた (専用のシステムの利用者 `ai-searxng` に)
- AI-Router のユニットから Docker の socket に届いた (`InaccessiblePaths=`。`run_code` を入れたときだけ外す)
- `config_checksums` が、無いパスで `apply-config` ごと落ちていた
- Docker が SearXNG を自分で起こしうる (`restart: "no"`、ユニットだけが起こして見張る)
- ポートの重なりの検査が、埋め込みサーバーの設定の値を見ていなかった
- 文書: ターン API の `web_search` が既定で出ること・Valkey の言い方・`docs/AI_Chat.md` の古い文・K2 と I1 への申し送り・試験の名前

## 何を変えたか

| 何 | どこ |
| --- | --- |
| Docker の apt のリポジトリ (鍵の指紋 `DOCKER_REPO_KEY_FINGERPRINT`。ファイルは Docker の文書と同じ `/etc/apt/keyrings/docker.asc`・`/etc/apt/sources.list.d/docker.sources`)。`INSTALL_SEARXNG` のときだけ、基本のパッケージと同じ 1 回の `apt install` で `docker-ce`・`docker-ce-cli`・`containerd.io`・`docker-compose-plugin` を入れる | `setup/container/10-packages.sh` (`ensure_docker_repo`・`install_base_packages`) |
| SearXNG: 固定したイメージ (`SEARXNG_IMAGE`)・`settings.yml`・compose・ユニット `ai-searxng`・Docker の確かめ・pull・起動と `/healthz` の待ち・止めて消す | `setup/container/93-searxng.sh` (新) |
| SearXNG のコンテナが動くシステムの利用者 `ai-searxng` (ログインもホームも無い) | `setup/container/85-users-and-storage.sh` (`ensure_searxng_user`) |
| ループバックの番: SearXNG の口は Docker の nat より先 (output の hook の priority raw) で root だけ・Docker のブリッジ `ai-searxng` は output と postrouting で root だけ・SearXNG のコンテナからこの機械への新しい接続を断る (input)・持ち主の表 `owner-searxng.nft` (Docker の cgroup) | `setup/container/90-loopback-guard.sh` |
| `ai-router.toml` に `[search] searxng_url` と、同じ URL の `[harness] searxng_url` (A1 で消す)。AI-Router のユニットから Docker と containerd の socket を隠す (`InaccessiblePaths=`。`[turns] code_sandbox` を入れたときだけ隠さない) | `setup/container/92-ai-router.sh` |
| 段の順: bootstrap で Docker の確かめ、workers の並列のジョブ `searxng` (pull)、番の後・AI-Router の前に SearXNG の起動。`render_config` (と `apply-config`) が SearXNG の設定を書く。`config_reader` に SearXNG のファイル。`config_checksums` は、あるパスだけを `find` に渡す (下の「範囲の外で直したこと」) | `setup/container/99-main.sh`・`70-phases.sh` |
| 型 `app` のトークンの方針の `services` に `search` (`index` には入れない) | `setup/lib/ai-services.sh` |
| 設定 `INSTALL_SEARXNG` (既定は `AI_ROUTER_SEARXNG_URL` が空なら true)・`SEARXNG_PORT` (既定 8790)・`AI_ROUTER_SEARXNG_URL` の意味 (運用者の SearXNG。書けば入れない)。ホストの確かめ (両方は止める・URL の形・ポートの重なり。埋め込みサーバーは設定の値で見る)。完了の表示に `Web search:` の行 | `setup/host/10-settings.sh`・`20-config.sh`・`70-summary.sh` |
| 試験 | `core/src/setup_script.rs` (`searxng_runs_confined_for_the_router_alone`・`the_router_does_not_see_docker_unless_run_code_is_on`・`the_checksums_of_the_configuration_leave_out_what_is_not_there` を足し、秘密のファイルの一覧と `config_reader` の期待を直した)・`router/src/setup_files.rs` (書き出す `[search]`・`[harness]`・スイッチ・ポート、`impossible_web_search_settings_stop_the_setup` を足し、型 `app` の方針に `search`)・`scripts/tests/test_setup_pins.py` (新。イメージはダイジェストで、鍵は指紋で固定し、`docs/setup.md` の表に載ること) |
| 文書 | `docs/setup.md` (新しい節「Web 検索 (SearXNG)」・入るもの・利用者・流れ・設定・秘密・固定の表と「SearXNG のイメージ」)・`docs/ai-router.md` (設定ファイルの `[search]`・Web 検索の節)・`docs/AI_Chat.md` (ターンの `web_search` の SearXNG)・`README.md`・`ai-router-deploy.toml.example` |

## イメージとパッケージの版

| 何 | 選んだもの | 確かめ方 (2026-11-08) |
| --- | --- | --- |
| SearXNG | `docker.io/searxng/searxng:2026.11.6-ac11e14c5@sha256:c750ee1d859b26d3aeae51c07f6a48c3a0bfbaa9195d71a18b258862d88c4c3c` (amd64・arm64・arm/v7 の索引) | SearXNG は安定版の系列を持たず、main のビルドが日付とコミットのタグになる。調べた日の `latest` が指すタグ (2026-11-06 19:57 UTC の push)。Docker Hub の API の `digest`・`docker buildx imagetools inspect` の `Digest:`・レジストリの API の `Docker-Content-Digest` の 3 つが同じ (レビューも照合した) |
| Valkey | 入れない | 下の「判断」 |
| Docker | 版は固定しない (apt の最新)。入ったのは docker-ce 29.9.3・containerd.io 2.4.2・docker-compose-plugin 5.7.0 | 鍵 `https://download.docker.com/linux/ubuntu/gpg` の主鍵の指紋 `9DC858229FC7DD38854AE2D88D81803C0EBFCD88` (uid `Docker Release (CE deb)`) を、取った鍵から読んで確かめた (K1 と RAG-System の固定値と同じ)。`resolute` の `Packages` の最新の版を読んだ |

## compose と settings.yml の要点

- `settings.yml` (`/etc/ai-router/searxng/config/settings.yml`。0600、持ち主 `ai-searxng`、ディレクトリも `ai-searxng` の 0700): `use_default_settings: true` に、`server.secret_key` (最初に 64 桁の 16 進を作り、次のセットアップは同じファイルから読んで保つ)・`server.limiter: false`・`search.formats: [html, json]` だけを足した。エンジン・`safe_search`・`autocomplete`・`outgoing` (直に出る・1 エンジン 3 秒) は SearXNG の既定のまま。3 秒は、AI-Router の `timeout_seconds` (既定 20 秒で最大 3 ページ) に収まる。
- compose (`/etc/ai-router/searxng/compose.yml`、プロジェクト `ai-searxng`): `user: "<ai-searxng の uid>:<gid>"` (イメージは root で始まり、上流のエントリポイントは root のまま granian を起こす。イメージの利用者 977 は使わない)・`restart: "no"`・`cap_drop: [ALL]`・`no-new-privileges:true`・`read_only: true`・tmpfs `/tmp` (128 MiB) と `/var/cache/searxng` (16 MiB。どちらも `ai-searxng` の 0700・`noexec,nosuid,nodev`)・設定は読むだけで bind・`pids_limit: 256`・`mem_limit`/`memswap_limit: 1g`・`ports: "127.0.0.1:<SEARXNG_PORT>:8080"`・`logging: driver: none`・専用のネットワーク (ブリッジの名前 `ai-searxng`)。
- ユニット `ai-searxng.service` (Type=simple・`Restart=always`): `Requires`/`After` は `docker.service` と `ai-loopback-guard.service`、`PartOf=docker.service`。`ExecStartPre=+nft -f owner-searxng.nft`、`ExecStart` は `docker compose … up --detach --wait --remove-orphans` の後に `docker compose … wait searxng` (コンテナが終わるとユニットが終わり、`Restart=` が起こし直す)、`ExecStop` は Docker が動いているときだけ `docker compose … down`。コンテナを起こすのはこのユニットだけで、Docker は自分では起こさない (`restart: "no"`)。
- インストーラは、ユニットを起こしたあと、AI-Router と同じ root から `http://127.0.0.1:<SEARXNG_PORT>/healthz` を 90 秒まで待つ。

## nftables と Docker の公開ポート

`static.nft` (表 `ai_loopback_guard`) の 4 つの鎖と、持ち主の表 `owner-searxng.nft` (表 `ai_own_searxng`)。

| 鎖 (hook・priority) | 規則 | 何を塞ぐか |
| --- | --- | --- |
| `output_before_nat` (output・raw = -300) | `tcp dport <SEARXNG_PORT> fib daddr type local meta skuid != { 0 } reject with tcp reset` | root (AI-Router) でない利用者が、口 (127.0.0.1 のポート) につなぐこと。Docker の nat の output の鎖 (-100) より先に見る |
| `output` (output・filter = 0) | `oifname "ai-searxng" meta skuid != { 0 } reject` | 口を通らずに、コンテナのアドレスへ直につなぐこと (最初の経路がブリッジ) |
| `postrouting` (postrouting・filter) | `oifname "ai-searxng" meta skuid != { 0 } drop` | nat が宛先をコンテナに書き換えた後に、ブリッジから出ていくもの (2 枚目) |
| `input` (input・filter) | `iifname "ai-searxng" ct state new reject` | SearXNG のコンテナから、この機械の待ち受け (ゲートウェイのアドレスの Caddy のポートなど) へ新しくつなぐこと |

- **Docker の既定 (`userland-proxy` が真)**: 127.0.0.1 に公開したポートは Docker の proxy (`docker-proxy`、root、`docker.service` の cgroup) が待ち受け、ループバックの接続を書き換えない。口の規則がそのまま効く。
- **Docker の proxy を切った Docker (`userland-proxy: false`)**: nat の output の鎖 (priority -100) が `127.0.0.1:<port>` をコンテナのアドレスに書き換える (`route_localnet` と masquerade を付けて)。書き換えの後の鎖からは、もう宛先のポートが見えない。また、output の hook のどの鎖でも、出口の機器は最初の経路のもの (`lo`) のままなので、output の鎖の `oifname "ai-searxng"` は、この道では効かない (**最初の版はこれを塞げていなかった。レビューが見つけ、下のとおり再現した**)。口の規則を priority raw の鎖に置くと、書き換えの前に断れる。postrouting の鎖は、本当に出ていく機器を見るので、2 枚目として落とす。
- **Docker の表の accept は reject を越えない。** Docker の規則は Docker の表 (`ip nat`・`ip filter` など。iptables-nft) にあり、別の表の基本の鎖の accept は、その表の中で終わる。どの表の鎖の reject・drop も、そこで終わり。
- **待ち受ける側** (`owner-searxng.nft`): ポートへの新しい接続は、待ち受けが `system.slice/docker.service` の cgroup にあるときだけ通す (`owner-<名前>.nft` の形)。SearXNG か Docker が止まっている間に、ほかの利用者がポートを取って AI-Router の検索を受けることはできない。表は Docker の cgroup を名指すので、`docker.service` が起き直すたびに読み直す必要がある。これは `ai-searxng` の `ExecStartPre` が行い、`PartOf=docker.service` が Docker の起き直し (`systemctl restart` でも、落ちて `Restart=` で戻ったときでも) に合わせて `ai-searxng` を起き直させる。`guard_owner_unit` は `searxng` を `ai-searxng` に写す (変わったら `apply-config` が `ai-searxng` を起こし直す。Docker そのものは起こし直さない)。
- **`ai-loopback-guard` との関係**: 上は `ai-loopback-guard` の表と同じ作り。`ai-loopback-guard.service` は `Before=… ai-searxng.service` で、`ai-searxng` はそれを `Requires` する。Docker は SearXNG を自分では起こさない (`restart: "no"`) ので、起動のときに番と持ち主の表より先に口が開くことは無い。

## スイッチ

| 設定 | 何が起きるか |
| --- | --- |
| 何も書かない | `INSTALL_SEARXNG` は true。Docker と SearXNG を入れ、`[search]`・`[harness]` に `http://127.0.0.1:8790` |
| `INSTALL_SEARXNG = false` | 入れない。`[search]` を書かない (`capabilities` の `search` は `unavailable`)。前のセットアップの SearXNG は止めて (`compose down`)、ユニット・設定・持ち主の表を消す。Docker と、取ったイメージと、利用者 `ai-searxng` は残す |
| `AI_ROUTER_SEARXNG_URL = "<URL>"` | `INSTALL_SEARXNG` の既定が false になり、入れない。`[search]`・`[harness]` にその URL。`http`・`https` で、`?`・`#` が無いこと |
| 両方 (`AI_ROUTER_SEARXNG_URL` と `INSTALL_SEARXNG = true`) | ホストが止める |
| `SEARXNG_PORT` | 1〜65535 で、AI-Router の 2 つのポート・Caddy の proxy の口・Ollama・埋め込みサーバー (設定 `LLAMA_CPP_EMBEDDING_SERVER_PORT` の値)・一覧の AI サービスのポートと重ならないこと |

`INSTALL_SEARXNG` は `INSTALL_*` なので、変えたら `apply-config` は止まり、`./ai-router-setup.sh` を流し直す (既存の決まり)。`SEARXNG_PORT` と `AI_ROUTER_SEARXNG_URL` (外の URL どうしの変更) は `apply-config` で当て直せる。`--dev` も同じ (Docker は LXD の中で入れ子で動く。インストーラがコンテナに `security.nesting` を付ける)。Docker が動かないときは、理由と、スイッチと外の URL の案内を書いて止まる (黙って Web 検索なしで進めない)。

## ターン API の `web_search` が既定で出ること

`[harness] searxng_url` を書くので、ターン API の組み込みのツール `web_search` も既定で出る。親の判断で、意図どおり (A1 まで、分ける前の RAG-System と同じ振る舞いを保つ)。

- 対象は、トークンの方針の `tools` で `builtin:web` が許されたトークン (型 `app`)。段 A1 でターン API とともに消える。
- このツールは、画像の結果のサムネイルを取りに行く (`router/turns-frozen/harness/src/searxng.rs` の `attach_thumbnails`。外への通信の中継を通り、公開アドレスだけ)。`POST /v1/search` の「結果の URL には取りに行かない」とは違う。
- 絞るのは方針の `services` の `search` ではなく、`tools` の `builtin:web`。設定の表の `INSTALL_SEARXNG` の説明を、`/v1/search` とサーバー側の `web_search` の話に限って書き直した。

## 利用者と docker のグループ

- SearXNG のコンテナは、専用のシステムの利用者 `ai-searxng` (`useradd --system --user-group --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin`) の uid と gid で動く。uid と gid は、インストーラがその利用者を作って (無ければ) `id -u`・`id -g` で読み、compose の `user`・tmpfs の `uid`/`gid`・設定のディレクトリとファイルの持ち主に使う (render では `rendered_uid` の代わりの値)。最初の版はイメージの利用者 977 を決め打ちしていたが、この機械では 977 がほかのシステムの利用者の番号になりうる (レビューの実測では、新しい 26.04 でインストーラと同じ順に利用者を作ると、gid 977 が `ai-mcp` になった)。その利用者は SearXNG の設定の持ち主になり、`outgoing.proxies` を自分に向けて、すべての検索の語を読める。名前は `setup/constants.json` に置かない (サーバーは読まない。`ai-service` と同じく `85-users-and-storage.sh` の定数)。
- どの利用者も `docker` のグループに入れていない (scratch で `getent group docker` は `docker:x:982:`)。compose を動かすのは、インストーラとユニット `ai-searxng` (どちらも root)。
- AI-Router のユニットは root (uid 0) で、Docker の socket (`/run/docker.sock`、root:docker の 0660) の**持ち主**なので、グループと関係なく届く。そこで、ユニットに `InaccessiblePaths=-/run/docker.sock -/run/containerd` を既定で付け、`After=` に `docker.socket containerd.service` を足した (`-` は、まだ無いパスを飛ばすため)。`AI_ROUTER_EXTRA_TOML` の `[turns] code_sandbox` が `true` のとき (`ai_router_runs_code`。tomllib で読み、TOML でなければ「入っていない」) だけ付けない。ターン API の `run_code` は、ルーターから Docker でコンテナを動かすため。セットアップは `code_sandbox` を自分では書かないので、判定はこの 1 か所で足りる。Docker の socket は `docker.socket` が持ち、dockerd の起き直しでは作り直されない (scratch で inode が変わらないのを見た)。パッケージの更新で socket の単位が起き直したときは、ルーターの次の起動から隠れる。

## ログ

SearXNG は、エンジンが失敗したときに、検索の語を含む URL をログに書く (`searx/network/network.py` の `HTTP Request failed: {method} {url}`、WARNING)。SearXNG の設定にログの量を変える項目は無い (本番は WARNING 固定。`general.debug` で増えるだけ)。そこで、コンテナのログを残さない (`logging: driver: none`。`docker logs` は「configured logging driver does not support reading」)。エンジンの失敗は SearXNG のメモリにあり、root が `/stats/errors` で読める。起動しないときは、ユニットを止めて `docker compose … up` を前に出すと、出力が端末に出る (残らない。scratch で、版・`Listening at: http://[::]:8080` が端末に出るのを見た)。

## 判断

- **Valkey は入れない** (方針は「SearXNG と Valkey」。レビューも賛成)。固定した版の SearXNG の源 (`ac11e14c5`) で Valkey の口を使うのは、`searx/limiter.py` の `initialize` (bot の判定 `botdetection` の `ip_limit`・`link_token` に渡す。`server.limiter` と `public_instance` が偽なら、要求の処理に入らない)・HTML の画面が読む `/client<token>.css` (`link_token.ping`。Valkey が無いと 500 になる。JSON の API は読まない)・Valkey の中を検索するエンジン (`valkey_server`) だけ。エンジンの結果の覚えは SQLite (`searx/cache.py`、`/tmp`)。Valkey を置くと、使われない常駐と、固定するイメージが 1 つ増える。
- **イメージの固定は、インストーラの定数と `docs/setup.md` の表。** 今の ai-router の版の固定は、どれもインストーラの定数 (`PINNED_OLLAMA_*`・`UV_*`・`RUSTUP_INIT_*`・`REALESRGAN_*`) と、その表である。`scripts/assets-dist.py` と `native-stack.manifest.json` は GitHub の Release の束を取る道具で、レジストリのイメージは扱わない。RAG-System は設定の既定値 (`SEARXNG_VERSION`) で持ち、ダイジェストの無い値も pull して警告していた。ここでは設定にせず、定数だけにした (Ollama の版も、固定の値以外を断る)。形と表への記載は `scripts/tests/test_setup_pins.py` が見る。
- **Docker の版は固定しない** (レビューも賛成)。apt の版を固定すると、チャットのインストーラ (I1) が別の版を固定したとき、流すたびに Docker を上げ下げし、そのたびにコンテナが全部止まる。鍵の指紋を固定し、リポジトリの最新を入れる (Caddy と同じ)。`apt install` は入っているものをリポジトリの最新に上げる (scratch で 2 回目は `0 upgraded, 0 newly installed`)。
- **同じ機械の、Docker を使うほかのインストーラ。** Docker の設定 (`daemon.json`) は書かない (gVisor の `runsc install` が書く)。apt の 2 つのファイルは Docker の文書の形と同じ。ネットワーク・プロジェクト・ブリッジ・ユニット・利用者の名前は `ai-searxng`。**K2 と I1 への申し送り: Docker の apt のソースは `/etc/apt/sources.list.d/docker.sources` (deb822) で、`Signed-By: /etc/apt/keyrings/docker.asc` を使う** (K1 の調査は `docker.list` を書いていた。同じリポジトリを 2 つのファイルで書くと apt が重なりを警告する)。
- **「127.0.0.1 だけで待つ」は compose の公開のポートで** (レビューも賛成)。イメージのサーバーは granian で、待ち受けは `GRANIAN_HOST`・`GRANIAN_PORT` (`::`・8080) で決まる。`settings.yml` の `server.bind_address`・`port` を読むのは SearXNG の開発用のサーバー (`searx/webapp.py` の `run()`) だけなので、書かない (書くと効くように読める)。コンテナの中で 127.0.0.1 にすると、Docker の proxy が届かない。
- **コンテナはユニットだけが起こす。** Docker の再起動の方針 (`unless-stopped`) だと、Docker が起動のときに、番と持ち主の表より先にポートを開きうる。`restart: "no"` にし、ユニットの主のプロセスがコンテナを待つ (`compose wait`) ことで、落ちたコンテナはユニットの `Restart=always` が起こし直す (番を `Requires` し、表を読み直してから)。
- **compose の healthcheck は置かない。** `/healthz` は AI-Router の巡回 (15 秒) とインストーラが見る。healthcheck は、間隔ごとにコンテナの中で Python を起こす。
- **起動の順。** 番 (`write_loopback_guard_early`) の後、Caddy と AI-Router の前。AI-Router が起きたとき、SearXNG はもう答える。
- **`secret_key` はコンテナの中だけ。** ホストの秘密のファイル (`!secret`) にはしない。SearXNG の外で使う人がいないので、コンテナを作り直して新しくなっても失うものが無い。

## 範囲の外で直したこと

- **`config_checksums` (`setup/container/99-main.sh`)。** 並べたパスの 1 つが無いと `find` が 1 を返し、`set -Eeuo pipefail` で段ごと終わっていた。`INSTALL_OLLAMA = false` の機械では `/etc/systemd/system/ollama.service` が無いので、`apply-config` は何も書かずに毎回落ちていた (最初の scratch で、`ollama.service` が無いときに `--phase config` が `find` の直後に rc 1 で終わるのを見た)。あるパスだけを `find` に渡し、`find` の失敗も並びを止めないようにした。試験 `the_checksums_of_the_configuration_leave_out_what_is_not_there` は、`set -Eeuo pipefail` の下で関数を呼ぶ (このホストには `/etc/ai-router` が無いので、元の関数は rc 1 で落ち、直した関数は通るのを見た)。

## 確かめたこと

### 使い捨てのコンテナ 1 (`w3-scratch`、レビューの前)

`lxc launch ubuntu:26.04 w3-scratch` (インストーラと同じ `security.nesting`・`security.syscalls.intercept.mknod`・`setxattr`)、作ってすぐ `limits.memory 8GiB`・`limits.memory.swap false`・`limits.cpu 4` を 1 つずつ。Ubuntu 26.04 (resolute)・systemd 259・nftables 1.1.6。インストーラ (`setup/bundle-container.sh` の出力) と、ホストの `write_settings_env` が書いた設定をコンテナに入れ、インストーラの関数をそのまま流した (bootstrap の `install_base_packages`・`check_docker`、workers の `pull_searxng_image`・`write_loopback_guard_early`・`setup_searxng`)。`ai-router-dev` と `rag-system-dev` は触っていない。

- Docker が LXD の中に入って動いた (docker-ce 29.9.3・compose 5.7.0。`daemon.json` は無い)。基本のパッケージと一緒の 1 回目は 5 分 38 秒。
- SearXNG が起き、`curl 'http://127.0.0.1:8790/search?q=test&format=json'` が `200 application/json` で 46 件 (`unresponsive_engines` は duckduckgo の CAPTCHA だけ)。`/healthz` は `OK`。待ち受けは `127.0.0.1:8790` の `docker-proxy` だけ (`ss -ltnp`)。
- 封じ込め (`docker inspect` とコンテナの中): uid 977・`CapEff`/`CapPrm`/`CapBnd` が 0・`NoNewPrivs: 1`・`/etc` と `/usr/local/searxng` に書くと `Read-only file system`・tmpfs 2 つ・`/etc/searxng` は読むだけ・PIDs 256・メモリ 1 GiB・ログ `none`・ネットワークのブリッジ `ai-searxng`。
- 資源: 待っているとき 99 MiB・8 タスク。12 件の検索を同時に 3 回で、ピークは 168 MiB (`memory.peak` 175,849,472)・31 タスク (`pids.peak`)。上限は 1 GiB と 256。
- 番: root から `127.0.0.1:8790` は 200。`nobody` からは `127.0.0.1:8790`・LXD のアドレス `:8790`・コンテナのアドレス `172.18.0.2:8080` のどれも接続を断られる。規則を 1 つずつ外すと、`nobody` から `172.18.0.2:8080` が 200 (ブリッジの規則が塞いでいた)、`127.0.0.1:8790` が 200 (ポートの規則が塞いでいた) になり、`static.nft` を読み直すと、また断られた。
- コンテナからこの機械へ: root の `0.0.0.0:9999` の待ち受けに、SearXNG のコンテナからゲートウェイ (172.18.0.1) と LXD のアドレスの両方で `ConnectionRefusedError`。input の規則を外すと `connected`。外 (1.1.1.1:443) へは `connected`。
- 持ち主の表: `docker-proxy` と `dockerd` の cgroup は `0::/system.slice/docker.service`。`ai-searxng` を止め、`nobody` が `127.0.0.1:8790` で待ち受けると、root の接続は断られた。表を消すと root が `nobody` の待ち受けにつながった (404)。`ai-searxng` を起こすと、表は戻り、検索は 200。
- Docker の起き直し: `systemctl restart docker` で `docker.service` の cgroup は新しくなり (inode 2050580 → 2055173)、`ai-searxng` も起き直して検索は 200。`kill -9` で dockerd を落とすと、`Restart=` の起き直しが `ai-searxng` にも伝わった。ただし最初の形では、`ai-searxng` の `ExecStop` (`docker compose down`) が `docker.socket` に並んで dockerd を待ち、dockerd の起き直しは `ai-searxng` の停止を待って、90 秒の時間切れまで止まった。`ExecStop` を Docker が動いているときだけにして、落としてから 4 秒で検索が 200 に戻った (持ち主の表も新しい cgroup で読み直された)。
- 2 回目のセットアップ (bootstrap と workers): パッケージは何も入らず (`0 upgraded, 0 newly installed`)、`settings.yml` は 1 バイトも変わらず (`secret_key` を保つ)、`daemon.json` に runsc の行を書いておいても、それと apt の 2 つのファイルは変わらなかった。
- スイッチ: `AI_ROUTER_SEARXNG_URL` を書いた設定 (`INSTALL_SEARXNG` は false に) で workers を流すと、コンテナとネットワークが消え、`/etc/ai-router/searxng`・`owner-searxng.nft`・ユニット・表 `ai_own_searxng`・`static.nft` の SearXNG の規則が無くなった (イメージは残る)。元の設定で流し直すと、また起きて検索は 200。
- `apply-config` の段 (`--phase config`): `SEARXNG_PORT` を 8791 にすると、`compose.yml`・`owner-searxng.nft`・`static.nft`・`ai-router.toml` が変わり、`ai-loopback-guard`・`ai-searxng` が起き直して、8791 で 200・`nobody` は断られた。
- AI-Router から: ホストで作った `ai_router` (debug) をコンテナで root のユニットとして起こし、`[search] searxng_url = "http://127.0.0.1:8790"` と、方針 `services: ["search"]` のトークンで、`POST /v1/search` が 200 で 3 件 (google cse)・`/v1/capabilities` の `search` が `state: up`。
- 終わってから `lxc delete --force w3-scratch` で消した。


最初の版 (イメージの利用者 977・`restart: unless-stopped`・oneshot のユニット・口の規則は output の鎖) で確かめたこと。レビューの後に変えたところは、下の 2 で確かめ直した。

### 使い捨てのコンテナ 2 (`w3-scratch2`、レビューの後)

前と同じ作り (Ubuntu 26.04・`security.nesting`・作ってすぐ limits を 1 つずつ)。直したインストーラで bootstrap・pull・workers を流した。`ai-router-dev` と `rag-system-dev` は触っていない。終わってから `lxc delete --force w3-scratch2` で消した。

- **利用者**: `ai-searxng` は uid 994・gid 979。設定のディレクトリとファイルは `ai-searxng` の 0700 と 0600。SearXNG のプロセスは uid 994 で動き、`format=json` が 200 (21 件)。イメージのファイルは、ほかの利用者にも読める (`find /usr/local/searxng ! -perm -o=r` は何も出さない)。書くのは tmpfs だけで、`/tmp` に SearXNG の覚え (`sxng_cache_DATA_CACHE.db`) が uid 994 で作られた。`HOME=/` でも動く。
- **`userland-proxy: false` の道** (この LXD の中では、本物の Docker をそのまま動かせなかった。レビューの再現の形で、nat の output の鎖 priority -100 に `ip daddr 127.0.0.1 tcp dport 8790 dnat to 172.18.0.2:8080`、postrouting に `ip saddr 127.0.0.0/8 oifname "ai-searxng" masquerade`、ブリッジに `route_localnet=1` を手で作った):
  - root は 200 (dnat と masquerade の数が 1 ずつ増えた。nat を通っている)。`nobody` は断られた。
  - priority raw の口の規則を外すと、`nobody` は postrouting の drop で時間切れ (000)。
  - postrouting の規則も外すと、`nobody` は 200。output の鎖のブリッジの規則だけでは塞げないこと (レビューの所見) を再現した。
  - 番を読み直すと、`nobody` は断られ、root は 200。nat を消しても同じ。
- **AI-Router のユニット**: セットアップが書いた `ai-router.service` の `ExecStart` だけを、`/run/docker.sock` と `/run/containerd` を見て `docker info` を呼ぶものに替えて流した。`InaccessiblePaths=` のあるユニットでは socket が `s---------`・ディレクトリが空の `d---------` で、Docker に届かない。その行を除いたユニットでは `srw-rw---- root docker` が見え、Docker に届いた (`ReadWritePaths=` の `/run` の下でも効く)。
- **コンテナを起こすのはユニットだけ**: `docker inspect` の再起動の方針は `no`。`systemctl restart docker` の後 2 秒で検索が 200 (`/run/docker.sock` の inode は 548 のまま)。`kill -9` で dockerd を落とすと 5 秒で 200。`docker kill` でコンテナを落とすと、ユニットが起こし直して 6 秒で 200 (`NRestarts=1`)。ユニットを止めて Docker を起き直させると、コンテナは 0 で、口は閉じたまま。どの後も、`nobody` は断られ、持ち主の表は新しい cgroup で読み直されていた (root は 200)。
- **`apply-config` の段**: `ollama.service` の無いコンテナで `--phase config` が rc 0 で終わり (直す前は落ちた)、2 回目は「nothing to restart」。
- **スイッチ**: 外の URL の設定で workers を流すと、コンテナ・ユニット・`/etc/ai-router/searxng`・表 `ai_own_searxng` が無くなり、元に戻すとまた 200。

### 試験

- `cargo test --workspace --locked` (`apps/backend-rs`、レビューの後に流し直した): 全部通る。router 384 (`setup_files` の新しい 1 件と、直した 3 件を含む。RN7 の番人 `guards` も)・core 307 (`setup_script` の新しい 3 件と、直した 2 件)・llm-wire 89・host-contract 186・client 9・contract 13 ほか。
- `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0。
- `scripts/check-shell.sh` (scratchpad の venv の shellcheck-py 0.11.0): OK。
- `python3 -m unittest discover -s scripts/tests`: 24 件 OK (足したのは `test_setup_pins.py` の 3 件。表に載せる前は、表の試験が落ちるのを見た)。
- `python3 -P scripts/check-settings-example.py`: OK (77 の設定)。`check-doc-links.py`: 0 件の切れ。`check-code-doc-refs.py`: OK。`scripts/assets-dist.py verify ui-kit-assets.manifest.json`: OK (manifest は変えていない。イメージは manifest に載せていない)。
- ホストの確かめは `render` で: 両方を書くと「一緒に書けません」・`?q=1` の URL・スキームの無い URL・`SEARXNG_PORT` が 11434・8601・0 のときに止まり、埋め込みサーバーを 6950 に動かすと 6950 で止まって 6900 は通り、外の URL だけなら `[search]` がその URL、`INSTALL_SEARXNG = false` なら SearXNG の行が無い。`[turns] code_sandbox = true` を書くと AI-Router のユニットに `InaccessiblePaths=` が無い。

## できなかったこと・残したこと

- **実機 (`ai-router-dev` の作り直し) は W5。** 使い捨てのコンテナでは、インストーラの関数を個別に流した (ホストの段、ビルド、AI サービス、Caddy は流していない)。ホストの `main` の全部を通すのは W5。
- **本物の Docker を `userland-proxy: false` で動かすことはできなかった** (この LXD の中では、その設定の dockerd が起動しない)。Docker が書くのと同じ形の nat を手で作って確かめた。
- **SearXNG の外への通信は、宛先を絞っていない** (レビューも、今は受け入れると判断)。レビューの実測: 乗っ取られた SearXNG は、LXD のホストのゲートウェイの `:53`・隣のコンテナの `:22`・`1.1.1.1:443` に届き、この機械への接続は断られた。呼び手から SSRF に使える道は見つからなかった (AI-Router は確かめた引数だけを渡し、リダイレクトをたどらない。`image_proxy` は偽、`favicon_resolver` は空、ローカルを向くエンジンは全部 `inactive`)。害は、乗っ取られた後に横へ動くことだけ。方針の「W3 で決めたこと」に「W3 の残り: 外向きを公開アドレスに限る (forward の鎖で DNS を除く)」を書いた。
