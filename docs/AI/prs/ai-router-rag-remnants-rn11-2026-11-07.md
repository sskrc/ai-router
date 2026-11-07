# RN11: `ai-router-dev` を作り直し、今の HEAD のインストーラで入れて確かめた (2026-11-07)

方針: [ai-router-rag-remnants-2026-11-07.md](../plan/open/ai-router-rag-remnants-2026-11-07.md) の RN11。

名前 (環境変数 `AI_ROUTER_*`・置き場 `/etc/ai-router`・`/var/lib/ai-router-state`・利用者 `ai-*`・ユニット・nftables の表・`ai_convert_run`)・ui-kit の取り方 (Release の tarball)・トークンの作り方 (`AI_ROUTER_APP_TOKENS`) が変わったので、古いコンテナの上に入れ直さず、消して作り直した。

## 何をしたか

1. 古い `ai-router-dev` を `lxc delete --force` で消した (`rag-system-dev` は残した)。
2. ビルドの元は、作業ツリーではなく HEAD (a92f9d6) の clean な clone (`~/ai-router-rn11-clean`。`git clone`。worktree は使っていない)。別の子の `apps/backend-rs` の書きかけが入らないようにするため。設定 (`ai-router-dev.toml`、git の外) だけを写した。
3. `DEV_PUBLIC_BIND_ADDRESS=10.172.186.1 ./ai-router-setup.sh --dev` を、`flock /tmp/claude-heavy.lock systemd-run --user --scope -p MemoryMax=9G -p MemorySwapMax=0` で包んで流した。コンテナができた直後に上限を付けた (`limits.memory 12GiB`・`limits.memory.swap false`・`limits.cpu 6`)。
4. `ai-router-dev.toml` (git の外) の `[router]` に `AI_ROUTER_APP_TOKENS = "rag-system:app,rag-index:index"` を書いた (古い `AI_ROUTER_RAG_TOKENS` の注と `RAG_NATIVE_BACKEND` の例も新しい名前にした)。公開 URL は `http://10.172.186.1:28190` (同じホストの別コンテナから届く、`lxdbr0` のゲートウェイ) にした。
5. `./ai-router-setup.sh tokens <名前> --dev` で取り出した 2 つのトークンを、`rag-system-dev` の `/etc/rag-system/backend.env` の `AI_ROUTER_TOKEN`・`AI_ROUTER_WORKER_TOKEN` に入れ直し、`rag-backend`・`rag-index-worker` を再起動した。RAG-System のリポジトリは変えていない。トークンの値は、ログ・この文書・コミットに書いていない。

## 確かめたこと

- **インストーラの全部の段がエラー無しで通った** (1 回目 21 分 29 秒。ホスト側の段、コンテナの bootstrap・workers (rust・admin-ui・ai-worker・ollama・realesrgan がすべて rc=0)・dev の段・最初のトークン)。2 回目 (同じ clone に直しを 1 つ足して `--dev` をもう一度) は 2 分 19 秒で通り、管理トークンとアプリのトークンはそのまま残った (作り直されない)。
- 名前の変更で壊れたものは見つからなかった。コンテナの中で確かめた: `/etc/ai-router` (`ai-router.toml`・`ai-router.env`・`ai-worker.env`・`embedding.env`・`whisper.env`・`gpu.json`・`tokens/`)・`/var/lib/ai-router-state`・利用者 `ai-service`・`ai-convert`・`ai-mcp`・`ai-dev-build`・nftables の表 (`ai_loopback_guard`・`ai_guard_*`・`ai_own_*`・`ai_own_router`)・ユニット (`ai-router`・`ai-embedding`・`ai-whisper`・`ai-yomitoku`・`ai-face`・`ai-clip`・`ai-kokoro`・`ai-separator`・`ai-loopback-guard`・`ai-convert.socket`・`caddy`・`ollama`、すべて active。`systemctl --failed` は空)。設定ファイルとユニットの中を `rag` で grep して、残りは `RAG_MCP_*` だけ (チャットの方針の G5 で替わる)。
- **AI-Router**: `GET /healthz` は 200 (トークン無し)・`/v1/capabilities` はトークン無しで 401、`rag-system` のトークンで 200 (`router.version` 0.2.0・`public_url` が dev の設定どおり・11 種のうち `image-gen`・`music` 以外が up)・`/v1/models` 200・管理画面は、公開のポートでは 404 (`AI_ROUTER_ADMIN_PUBLIC` が false のとおり)、コンテナの中の AI-Router のポート (8700) の `/ui/` が 200 で、`assets/index-*.js`・`*.css` も 200 (`@sskrc/ui-kit` の tarball からのビルドが通っている)。
- **RAG-System の dev から AI-Router へ** (`rag-system-dev` の中から、`backend.env` のトークンで): `/v1/capabilities` が両方のトークンで 200 (名前は `rag-system`・`rag-index`)・`POST /v1/embeddings` (bge-m3) が両方で 200 で 1024 次元・`POST /v1/windows` (`rag-index` のトークン、LLM の行) が 200 (`class: batch`・`max_in_flight` 4)・`/renew` が 200 (`state: ok`)・`DELETE` が 204。RAG-System の `GET /api/fs/ai/status` が `status: online` でモデルの行と道具の一覧を返し、`GET /api/fs/system/services` の `ai-router` が `up` (version 0.2.0、`configured: true`、サービスの種類ごとの up)。再起動の前は古いトークンで `refused_token` が出ていたが、入れ直しの後は 0 件。
- **変換の仲介**: 3 秒の音を `POST /v1/audio/transcriptions` に送ると 200 (`duration` 3.0)。コンテナの journal に `ai-convert@…-994.service` (UID 994 = `ai-service`) が起動して成功で終わった記録がある。`ai-convert.socket` は listening。
- `free -m`: 流す前の available は 20〜22 GB、Swap の used は 1.5〜1.6 GB で変わらなかった (古い冷えたページ。available が十分なので流した)。ビルドの後のコンテナ内は、使用 869 MB・available 11.4 GB。`df -h /` は 134〜172 GB 空き。

## 見つけて直したもの

- インストーラの並列の段の tmux の左の表示が `rag async` のままだった (`setup/lib/async-jobs.sh`)。`ai-router async` にした (73bc18e)。RN7 の番人は小文字の `rag ` + 空白を見ない。
- `docs/setup.md`: `--dev` の例の `DEV_PUBLIC_BIND_ADDRESS=127.0.0.1` は、同じホストの別コンテナからは届かない。別コンテナから使うなら `lxdbr0` のゲートウェイにする、と注を足した。dev のコンテナの作り直しの手順 (消す・すぐ上限を付ける) を足した。
- `ai-router-dev.toml` (git の外・古い名前が残っていた) を新しい名前に直した。

## 直せなかった・残したもの

- `rag-system-dev` の設定の写しは RAG-System のリポジトリの `rag-dev.toml` (git の外) にもあり、そこには**古いトークン**が残っている。リポジトリは変えない決まりなので、触っていない。`./async-setup.sh apply-config` を流すと、`backend.env` が古いトークンに戻る。その前に、`rag-dev.toml` の `AI_ROUTER_TOKEN`・`AI_ROUTER_WORKER_TOKEN` を、新しいトークン (`./ai-router-setup.sh tokens <名前> --dev` で取る) に書き換える (RN12 の担当か利用者の仕事)。
- 管理画面のビルドで vite が `<script src="/ui/theme-init.js"> in "/index.html" can't be bundled without type="module" attribute` と警告する (`apps/ai-router-admin` の `index.html`。ビルドは通り、実行時に `/ui/theme-init.js` は配信される)。`apps/` の範囲なので直していない。
- `shellcheck` がこのホストに無く、`scripts/check-shell.sh` は検査できなかった (`bash -n` と `scripts/tests` の 21 件は通った)。
- `docs/setup.md` は `AI_CONTAINER_DATA_DIR` を「root の 0700」と書くが、ホストのマウントが無い dev ではトップが 0755 で、中の `router`・`system`・`logs`・`tmp` が 0700 (`claim_data_mount_root` はマウントのときだけトップを締める)。中身は守られているので、文書の書き方の問題。直していない。
- 管理画面の画面そのもの (CDP) は見ていない (HTTP の 200 と配信物まで)。
- 親の指示の `lxc config set <名前> limits.memory 12GiB limits.memory.swap false limits.cpu 6` は、このホストの LXD 5.21.9 では 1 つずつしか受けない (`Invalid key=value configuration`)。3 回に分けた。
