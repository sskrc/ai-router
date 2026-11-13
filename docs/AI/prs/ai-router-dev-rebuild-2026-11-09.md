# `ai-router-dev` を作り直した (2026-11-09)

利用者の許可 (「dev を完全に新しく作り直していいよ」) を受けて、開発用の LXD コンテナ `ai-router-dev` を消し、HEAD (`a21a9d7`) のインストーラで入れ直した。データ (router.db・トークン・ログ・docker の像・Ollama のモデル) は捨てた。

手順の元は [RN11](ai-router-rag-remnants-rn11-2026-11-07.md) と [W5](ai-router-web-search-w5-2026-11-08.md)。SearXNG は [W3](ai-router-web-search-w3-2026-11-08.md)。

## なぜ

[K2](chat-product-split-k2-2026-11-08.md) の実機の確かめで、自分で立てた dockerd が機械の `docker0` を消した。K2 はそれを同じ形 (`172.17.0.1/16`・MTU 1500) で手で作り直し、docker は再起動しなかった。手で作ったブリッジを残さず、インストーラが入れた docker の daemon が作った `docker0` に戻すため、コンテナごと作り直した。

## 前の状態 (消す前に撮った)

- コンテナ: Ubuntu 26.04 (イメージ `20261016`)・`limits.memory 12GiB`・`limits.memory.swap false`・`limits.cpu 6`・`security.nesting true`・`security.syscalls.intercept.{mknod,setxattr} true`。
- 機器: proxy `ai_router` (`tcp:10.172.186.1:28190` → `tcp:127.0.0.1:18403`、`proxy_protocol true`)・GPU (`nvidia.com/gpu=all`、CDI)・ソースのマウント `dev-source` (`~/ai-router-w5-clean` → `/opt/ai-router`、`shift=true`)。
- ネットワーク: アドレスは `lxdbr0` の DHCP (`10.172.186.239`)。固定のアドレスの設定は無い。外から使う口は proxy の `10.172.186.1:28190` だけで、コンテナのアドレスは使わない (RAG-System の記録 `ai-router-switch-2026-11-02.md` の「経路の決め」)。
- 動いていたもの: `ai-router`・`ai-searxng`・`ai-embedding`・`ai-whisper`・`ai-yomitoku`・`ai-face`・`ai-clip`・`ai-kokoro`・`ai-separator`・`caddy`・`ollama`・`docker`・`containerd`・`ai-convert.socket`。`systemctl --failed` は空。
- トークン: `admin`・`rag-system`・`rag-index` (生きている) と `w5-admin` (取り消し済み)。Ollama に `qwen3:1.7b`。
- `docker0`: K2 が手で作ったもの (`172.17.0.1/16`)。docker の `bridge` ネットワークは 11-07 の dockerd の起動で作られたもの。
- `rag-system-dev` の AI-Router の設定は、3 か所にある。
  - ホストの `RAG-System-2/rag-dev.toml` (git の外・0600): `AI_ROUTER_URL`・`AI_ROUTER_ALLOW_PLAINTEXT`・`AI_ROUTER_TOKEN`・`AI_ROUTER_WORKER_TOKEN`。`apply-config --dev` がここから `backend.env` を書く。トークンは RN11 より前の古いもの (RN11・W5 の「残したこと」)。
  - コンテナの `/etc/rag-system/backend.env` (root の 0600): 同じ 4 つ。W5 が入れ直したトークン。
  - 設定のデータベース `/srv/rag-data/system/system_config.db` の `settings` の行 `ai_router_url`・`ai_router_token`・`ai_router_worker_token`・`ai_router_allow_plaintext`。バックエンドは起動のとき、`backend.env` の運用者の値 (`FS_ENV_DEFAULTED` に無い名前) を保存した行の上に置いて保存し直す (`apps/backend-rs/src/main.rs`)。だから `backend.env` を直して `rag-backend` を起こし直せば、行も新しくなる。

## 何をしたか

1. **ソース**: `~/Desktop/ai-router` の HEAD を `git archive` で `~/ai-router-2026-11-09-clean` に展開した。インストーラは git の作業ツリーから流す決まり (`setup/host/50-payload.sh` が `git rev-parse --git-dir` と `git ls-files` を使う) なので、展開したところで `git init` し、HEAD の木と同じファイルだけを入れて 1 つのコミットにした (`git ls-tree -r` の mode・blob・パスが HEAD と一致)。作業ツリーの他の書きかけは入らない。git の外の `ai-router-dev.toml`・`ai-router-dev.secrets.env`・`vendor/` を `~/ai-router-w5-clean` から写し、`.assets-cache/` (3.6 GB) はハードリンクで写した。設定は何も変えていない。
2. **消す**: `lxc delete --force ai-router-dev` (16:23)。`rag-system-dev` は残した。
3. **入れる**: `DEV_PUBLIC_BIND_ADDRESS=10.172.186.1 ./ai-router-setup.sh --dev` を、flock と `systemd-run --user --scope -p MemoryMax=9G -p MemorySwapMax=0` で包んで流した (`ASYNC_SETUP_TMUX=false`)。
   - 上限: コンテナができるのを待って、`limits.memory 12GiB`・`limits.memory.swap false`・`limits.cpu 6` を 1 つずつ付けた (16:24:04)。`lxc launch` の作成の操作の最中は `Instance is busy running a "create" operation` で断られるので、通るまで繰り返した。ビルドが始まる前に付いている。
   - 1 回目: workers の段の `ollama` が、GitHub の Release の取得で `504` を返されて止まった (下の「動かなかったもの」)。
   - 2 回目 (GitHub が戻ってから): dev の段の `ai-worker` が、spaCy のモデル (GitHub の Release) の取得で `504` を返されて止まった。
   - 3 回目: 全部の段が通った (`rc=0`)。同じコンテナの上で流し直したので、済んだ段はすぐ終わった。
4. **トークン**: インストーラが `admin`・`rag-system` (型 `app`)・`rag-index` (型 `index`) を作った。アプリの 2 つは `./ai-router-setup.sh tokens <名前> --dev` で scratchpad の 0600 のファイルに取った。管理トークンは完了の表示に 1 回出るので、ログから 0600 のファイルに移し、ログの方は消した。値は、この文書・コミット・端末の出力に書いていない。
5. **確かめのための LLM の行** (W5 と同じ): コンテナで `ollama pull qwen3:1.7b` (1.4 GB、67 秒)。管理の API (コンテナの中の `127.0.0.1:8700`) で `GET /admin/endpoints` の行に `{"service": "ollama", "model": "qwen3:1.7b", "group": "gpu1", "id": "dev-qwen3"}` を足して `PUT` した。後で消してよい。

## 新しい状態

- コンテナ `ai-router-dev`: Ubuntu 26.04.1 (イメージ `20261016`、前と同じ)・`limits.memory 12GiB`・`limits.memory.swap false`・`limits.cpu 6`・`security.nesting true`・`security.syscalls.intercept.{mknod,setxattr} true`。機器は前と同じ (`ai_router` の proxy・GPU・`dev-source`)。`dev-source` は `~/ai-router-2026-11-09-clean`。
- アドレス: `eth0` は `10.172.186.98` (DHCP。前は `.239`)。外から使う口は前と同じ `http://10.172.186.1:28190`。
- 版: AI-Router 0.3.0・docker-ce 29.9.3・Docker Compose 5.7.0・Ollama 0.40.12・Caddy 2.11.9。SearXNG は `searxng/searxng:2026.11.6-ac11e14c5`。
- 動いているもの: `ai-router`・`ai-searxng`・`docker`・`containerd`・`ollama`・`caddy`・`ai-embedding`・`ai-whisper`・`ai-yomitoku`・`ai-face`・`ai-clip`・`ai-kokoro`・`ai-separator`・`ai-loopback-guard`・`ai-convert.socket` (全部 active)。`systemctl --failed` は空。gVisor (`runsc`) は入れていない (K2 の続きはチャット側の I2)。
- トークン: `admin`・`rag-system`・`rag-index` (生きている)。
- 大きさ: `/var/lib/ai-router-state` 22 GB (ビルドとモデル)・`/srv/ai-data` 1.3 GB。

## 確かめたこと

### `docker0`

- `docker0` は、インストーラが bootstrap の段で入れた docker の daemon が、最初の起動 (16:26:08) で作った。docker の `bridge` ネットワークの `Created` が、dockerd の `Starting up` と同じ時刻だった。誰も手で作っていない。
- 3 回目のインストーラはコンテナを起こし直した (GPU の機器を付け直すため)。dockerd は起動 (16:47:55) で既定のブリッジを作り直し、`bridge` の `Created` は 16:47:54 になった。
- `ip -d link show docker0` は bridge で、`172.17.0.1/16`・MTU 1500。`docker network inspect bridge`: サブネット `172.17.0.0/16`・ゲートウェイ `172.17.0.1`・`com.docker.network.bridge.name` は `docker0`・`default_bridge` は true。
- `nft -s list ruleset` の `docker0` の規則は 5 つ (K2 で見た数と同じ)。

### AI-Router の API (ホストから `http://10.172.186.1:28190`、`rag-system` のトークン)

| 確かめたこと | 結果 |
| --- | --- |
| `GET /healthz` (トークン無し) | 200 |
| `GET /v1/capabilities` | トークン無しは 401。`rag-system` は 200 (`router.version` 0.3.0・`public_url` は `http://10.172.186.1:28190`)。サービスは `image-gen`・`music` が `unavailable` で、ほかの 10 種 (`search` を含む) は `up`。`rag-index` も 200 |
| `GET /v1/models` | 200。行 `6600b5867acd` (既定の `gemma4:e4b`) と `dev-qwen3`。`dev-qwen3` は `context_length` 32768 |
| `POST /v1/search` (SearXNG 経由) | 200・5 件・`engine` は `brave`・`google cse`・欄は `engine`・`published`・`snippet`・`title`・`url`・`url` は全部 http(s)。`rag-index` のトークンは `403 service_not_allowed` |
| `POST /v1/messages` (Anthropic の形、`dev-qwen3`) | 200・`type: message`・`stop_reason: end_turn`・`text` ブロック 1 つで、答えは頼んだ語 |
| `POST /v1/chat/completions` (OpenAI の形、`dev-qwen3`) | 200・`chat.completion`。`max_tokens` 64 では考える部分で使い切って `finish_reason: length` で本文が空。`reasoning_effort: "none"` か `max_tokens` 600 で `stop` と頼んだ語。`system` と `user` の組も 200 |
| 既定の行 `gemma4:e4b` (`/v1/messages`) | `502 upstream_error` (モデルを取り込んでいない。下の「動かなかったもの」) |

### 単位とログ

- 上の単位は全部 active。journal の `-p err` は、どの単位も 0 件。
- 本文の `ERROR` (`level=error`) は 2 種だけで、どちらも入れる途中のものだった。
  - Caddy の `dial tcp 127.0.0.1:8700: connect: connection refused` (16:47:54〜16:48:54)。AI-Router が起きる (16:49:06) 前に `rag-system-dev` が聞いてきたもの。AI-Router が起きた後は 0 件。
  - docker の `error unmounting container … layer not mounted` (16:47:54、1 件)。インストーラがコンテナを止めた (`lxc stop --force`) ときに走っていた SearXNG の入れ物を、次の起動の dockerd が片付けたときのもの。SearXNG はその後に作り直され、動いている。
- 2 回目の workers の段の `Job for caddy.service failed` (`Reload failed`) は、`setup/container/80-caddy.sh` の `reload_caddy` の注釈どおり。最初の入れ方では reload が失敗し、続く restart で起きる。

### 資源

- コンテナ: `memory.max` は 12 GiB、`memory.swap.max` は 0。最後の起動からの `memory.peak` は 6.1 GiB。`memory.events` の `oom`・`oom_kill` は 0。入れ終わった後の使用は 1 GB、available は 11.2 GB。
- ホスト: 流す前の available は 16.7 GB、Swap の used は 1.9 GB (冷えたページ)。流している間の available は 17.5〜18.6 GB。終わった後の Swap の used は 2.0 GB。カーネルのログに OOM は無い。`df -h /` は 106 GB 空き。

## `rag-system-dev` の設定

- URL は変えていない。proxy の口 `http://10.172.186.1:28190` は前と同じ。
- 変えたのはトークンの 2 つだけ。新しい `rag-system` を `AI_ROUTER_TOKEN` に、`rag-index` を `AI_ROUTER_WORKER_TOKEN` に入れた。
  - コンテナの `/etc/rag-system/backend.env`: その 2 行だけを置き換え、ほかの 138 行・持ち主・0600 はそのまま。
  - ホストの `rag-dev.toml` (git の外): 同じ 2 行。古いトークンのまま残っていて、`apply-config --dev` を流すと `backend.env` が古いトークンに戻るところだった (RN11・W5 の「残したこと」)。
  - 3 か所のトークンが同じ値であることは、値を出さずに指紋で比べた。
- `rag-backend` だけを起こし直した。起動のログに `the environment overrides the value saved in the settings` が `ai_router_token`・`ai_router_worker_token` の 2 つに出て、設定のデータベースの行も新しくなった。
  - `rag-index-worker` は起こし直していない。ワーカーはトークンをバックエンドの `/api/v1/worker/config` から 30 秒ごとに受け取る。
  - RAG-System のデータ (利用者・ファイル・写真) と、ほかのサービスには触れていない。
- 前: 古いトークンで、AI-Router の journal に `refused_token` が 21 件 (16:49〜16:53)。`GET /api/fs/system/services` の `ai-router` は `down` (`AI-Router answered HTTP 401 (invalid_token)`)。
- 後: 起こし直した後の `refused_token` は 0 件。`rag-system-dev` の中から、`backend.env` のトークンで次が通った。
  - `GET /v1/capabilities`: 両方 200 (名前は `rag-system`・`rag-index`)。
  - `POST /v1/embeddings` (`bge-m3`): 両方 200・1024 次元。
  - `POST /v1/windows` (`rag-index`、`work.model` は `dev-qwen3`): 200 (`class: batch`・`max_in_flight` 1)。`/renew` は 200 (`state: ok`)、`DELETE` は 204。
- **通らなかったこと**: RAG-System の `GET /api/fs/system/services` の `ai-router` は、トークンを入れ直した後も `down` のまま。理由は `AI-Router's answer could not be read: unknown variant 'search', expected one of 'llm', … 'music'`。
  - RAG-System (dev の版は `c44a0dd2`) は、AI-Router の Release `v0.2.0` の crate を読む。その `contract` の `ServiceKind` に `search` が無い。`search` は W1 (`6163ecf`、11-07) で足され、`v0.3.0` から入った。
  - `ServiceKind` は知らない名前を断る形 (`#[serde(other)]` が無い) なので、`rag-system` のトークンの `/v1/capabilities` の答え (`services` に `search` がある) を読めない。`rag-index` のトークンの答えには `search` が無い。
  - `GET /api/fs/ai/status` は 200 で `status: online` を返すが、`voice_input`・`speech_output` は false だった。トークンが古かった間も `online` だったので、`status` はつながっているかの目印にならない。
  - 前の dev (W5、`461348f`) も `search` を答えていたので、作り直す前から同じだったと見られる (W5 は `/system/services` を見ていない)。作り直しのせいではない。RAG-System が Release `v0.3.0` を取れば読めるはず (未確認)。RAG-System の側の仕事なので、触っていない。

## 消したもの

- 古い `ai-router-dev` のコンテナとデータの全部: router.db・トークン (`admin`・`rag-system`・`rag-index`・`w5-admin`)・ログ・docker の像と入れ物・SearXNG・Ollama の `qwen3:1.7b`・K2 の残り (`/run/containerd/runsc/moby/…`) と手で作った `docker0`。
- `~/ai-router-w5-clean`: W5 の clone で、新しいコンテナはもう使わない。消す前に、その HEAD が main の祖先であること (手元だけのコミットが無い) と、git の外のファイルが新しい木に同じ中身で写っていることを確かめた。`.assets-cache/` は新しい木にハードリンクで残っている。
- 残したもの: `~/ai-router-rn11-clean` (RN11 の clone。W5 も残した。どのコンテナも使っていない。`.assets-cache/` 3.6 GB を持つ)。

## 動かなかったもの・気づいたこと

- **GitHub の Release の取得の `504`** (16:26〜16:30 と 16:37〜16:47)。Ollama の tarball と spaCy のモデルで起きた。`github.com/…/releases/download/…` の最初の応答が 504 で、同じリポジトリの Release のページと API は 200 だった。
  - インストーラの `curl --retry 3` (Ollama) と `fetch_models.py` (モデル) は、数秒で再試行を使い切る。
  - 取れるまで待って `--dev` を流し直せば、済んだ段は飛ばして続きから通った。インストーラの直しは要らないと判断した (一時的な障害)。
- **既定の行 `gemma4:e4b` は動かない**。インストーラはモデルを取り込まないので、行は `up` でも呼ぶと `502 upstream_error` (W5 で見たのと同じ。`docs/setup.md` に書いてある)。
  - ホストの Ollama には `gemma4:e4b` (9.6 GB) と `bge-m3` がある。
  - RN11 にホストのモデルを共有する手順は無いので、写していない。
  - 確かめは、W5 と同じく `qwen3:1.7b` を取り込んで行を足して行った。
- **RAG-System が `/v1/capabilities` を読めない** (上の「通らなかったこと」)。AI-Router の `ServiceKind` に、知らない種類を受ける道が無いので、AI-Router にサービスの種類を足すたびに、古い版の呼び手が `capabilities` を丸ごと読めなくなる。これは HEAD でも同じ。直すかどうかは、方針を持つ親が決める。
- 気づいたこと (範囲の外・触っていない): `rag-system-dev` の設定のデータベースに、もう設定に無い鍵 `ai_endpoints` の行が残っている。その中に外部 API の鍵がある。今のコードは読まない (`from_rows` は知らない鍵を読まない)。保存 (`save`) も知らない鍵の行は消さない。

## かかった時間

- 前の状態を撮り始めてから確かめの終わりまで、約 35 分 (16:22〜16:57)。
- インストーラは 3 回で計 12 分 11 秒 (201 秒で失敗・436 秒で失敗・94 秒で通った)。
- GitHub を待った時間は計約 13 分。モデルの取り込みは 67 秒。

## 追記 (2026-11-14): チャットサーバーの dev のトークン

チャットサーバーの dev のコンテナ `ai-chat-dev` を作った段 (ai-chat のリポジトリの `chat-product-split-i2-2026-11-14.md`) で、このコンテナに次の 1 つを足した。

- トークン `ai-chat-dev` (`ai_router token create`。生きているトークンは `admin`・`rag-system`・`rag-index`・`ai-chat-dev`)。`ai-chat-dev` のアプリのトークンに結び付ける AI-Router のトークンで、方針は型 `app` (`ai_router_app_policy`) から `tools` と `skip_confirmation` を外したもの (`models: ["*"]`・サービス 12 種・`max_class: interactive`・`concurrency` 8/4/4・`files_bytes` 10 GiB・`files_ttl_seconds` 3600・`rate_per_minute` 6000)。インストーラの `AI_ROUTER_APP_TOKENS` には無い名前なので、インストーラを流し直しても方針は当て直されず、`./ai-router-setup.sh tokens` でも取れない。
- 機器・設定・ユニットは変えていない。`ai-chat-dev` は、前からある proxy の口 `http://10.172.186.1:28190` で届く。
