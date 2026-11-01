# AI-Router のセットアップ (段 R7、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/open/ai-router-2026-11-01.md) の R7。設計は §10 (別のノードで動かすとき)・§5 (トークン)。前の段は [ai-router-turn-api-2026-11-01.md](ai-router-turn-api-2026-11-01.md) (R6)・[ai-router-admin-2026-11-01.md](ai-router-admin-2026-11-01.md) (F7)・[ai-router-upscale-job-2026-11-01.md](ai-router-upscale-job-2026-11-01.md)・[ai-router-arbiter-windows-2026-11-01.md](ai-router-arbiter-windows-2026-11-01.md) (R3)。利用者向けの文書は [docs/setup.md](../../setup.md) (「AI-Router」の節) と [docs/ai-router.md](../../ai-router.md)。

## 何が起きていたか

AI-Router (R1〜R6) はホストで手で動かすものだった。セットアップは「AI ゲートウェイ」(Caddy が `/ollama/*` などを鍵つきで中継) だけを持ち、AI-Router のユニット・設定・管理画面・最初のトークンは無かった。R3〜R6 から次の持ち越しがあった: ai-worker の VRAM を測れない・変換用の子の置き場・管理画面のデプロイ・`[groups.*]`/`[harness]`/`[turns]` の置き場・実機でない確認 (root の yt-dlp・stdio MCP・本物の realesrgan)。

## 何を変えたか

### AI-Router の中 (`router/`、コミット `6d1444cd`)

- **名前空間の外から VRAM を測る** (`vram.rs` の `Outside`): `vram_bytes` を言えないサービス (`PrivatePIDs` の ai-worker) は、そのユニットの `cgroup.procs` の番号 (AI-Router の側の数え方) を、`nvidia-smi --query-compute-apps` の番号と突き合わせ、合った行の合計を大きさにする。ユニットは `deploy/ai-services.json` の `unit`、行の URL がループバックのものだけ。サービスが自分で言った大きさが先。**AI-Router と `nvidia-smi` が同じ PID 名前空間にあるときだけ合う。LXD のコンテナの中 (セットアップの形、dev も本番も) では、`nvidia-smi` がホストの番号で答えるので合わず、何も言わない** (dev で確かめた。下の「できていないこと」)。**この道は R7b で消し、ai-worker が自分で言う形に置き換えた** ([ai-router-vram-self-report-2026-11-01.md](ai-router-vram-self-report-2026-11-01.md))
- **変換用の子からデータの場所を隠す・変換用の cgroup を分ける** (`server.rs` の `prepare_converters`): `rag_core::converter_sandbox::hide_from_converters` と `converter::prepare_cgroup`。前は呼んでおらず、`Hidden` は空、cgroup は分かれていなかった。`hide_from_converters` はデータの場所を環境変数 `RAG_DATA_DIR` から取るので (`rag-core` を変えない決めのため)、ユニットの環境にセットアップが `data_dir` と同じ値を書く。食い違うと警告を出す
- **高解像度化の大きさと予算** (`[upscale] vram_mb`、既定 1536 の見積もり): 表にこの機械の行が無くても、高解像度化が使えるなら `local` のグループに予算 (量 − 余白) を付け、`upscaler` の大きさとして渡す
- `ai_router endpoints import --if-empty`: セットアップの最初の表を 1 回だけ入れる

### セットアップ (`setup/`、`async-setup.sh`、コミット `ddade019` と続き)

- **役割**: `RAG_NODE_ROLE=ai` は AI-Router のノードになった (後方互換なし)。バックエンド・フロント・認証基盤・Docker・SMB は入らない。入るのは AI-Router・AI サービス・Ollama・**埋め込みサーバー** (AI-Router が出す。前は ai ノードに無かった)・変換の仲介・変換用の利用者と MCP の利用者 (AI-Router が root から各自の利用者にして起こす)
- **設定** (`settings_table`): `INSTALL_AI_ROUTER` (既定 true、ai では常に true)・`AI_ROUTER_PUBLIC` (既定 false。ai では常に true)・`AI_ROUTER_PORT` (28090)・`AI_ROUTER_PUBLIC_URL`・`AI_ROUTER_ADMIN_PUBLIC`・`AI_ROUTER_LISTEN_PORT` (8700)・`AI_ROUTER_DATA_DIR` (`/var/lib/ai-router`)・`AI_ROUTER_SEARXNG_URL`・`AI_ROUTER_YT_DLP`・`AI_ROUTER_EXTRA_TOML`、RAG-System の側の置き場 `AI_ROUTER_URL`・`AI_ROUTER_TOKEN` (段 C1 から読まれる。いまは置き場だけ)。`AI_GATEWAY_*` は消した
- **ユニット** `rag-ai-router` (`setup/container/92-ai-router.sh`): root・`UMask=0077`・`Delegate=yes`・PID 名前空間なし・`LimitCORE=0`。root にしたのは、AI-Router が起こす変換用の子 (ffmpeg・yt-dlp・画像の子・高解像度化) と stdio の MCP が、バックエンドと同じに root から各自の利用者になるため (`Converter` の root の道。非 root では `use_broker` の道になるが、ブローカーは `PROGRAMS` の名前だけを起動し、`with_gpu` と共有の作業場所を通さない: 高解像度化・yt-dlp・MCP が動かない)。そのためユニットの `ProtectSystem` などは付けない (バックエンドと同じ形。試験 `units_that_share_a_user…` に root のユニットとして足した)
- **`ai_router_image`** は `ai_router` の隣 (`$BACKEND_TARGET_DIR/release/`) に入る。ai ノードは `-p rag-core` (`llama-native-launcher`・`whisper_service`・`rag_convert_run`) と `-p ai-router` (`ai_router`・`ai_router_image`) だけを組む。`[upscale] helper` は設定に明示する。realesrgan も AI-Router のために入れる
- **設定ファイル** `/etc/rag-system/ai-router.toml` (0600) と環境 `ai-router.env`: セットアップが `[upscale]`・SearXNG の `[harness]`・yt-dlp の `[turns]` を書き、`AI_ROUTER_EXTRA_TOML` を**表ごと・キーごとに合わせて** (同じキーは EXTRA が勝つ) 書き直す (`tomllib` で読み、小さな書き手で書く。TOML でなければセットアップが止まる)。`[groups.*]` の VRAM は、GPU が 1 枚の機械では自動 (今までどおり)、複数枚や別の機械のグループは EXTRA に書く。`[harness]` の `mcp_servers`・`mcp_roots`・`mcp_timeout_seconds` や `[turns]` の `code_sandbox`・`http_request` も EXTRA に書く
- **ループバックの番**: AI-Router の口 (8700) に繋げるのは root・caddy・rag-index だけ。待ち受けられるのは rag-ai-router.service だけ (`owner-router.nft`、起動のたびに読み直す)。**Caddy は AI サービスの口にも Ollama にも繋げなくなった** (ゲートウェイが無いので。許可の一覧から外した)。ai ノードも埋め込みサーバーの `owner-embedding.nft` を持つ
- **Caddy**: AI-Router を開く 1 つの site (`ai_router_caddy_block`)。`reverse_proxy 127.0.0.1:8700`・`flush_interval -1`・応答を 30 分まで待つ・圧縮しない。鍵は持たない (トークンの検査は AI-Router)。`AI_ROUTER_PUBLIC_URL` が https なら HSTS。`AI_ROUTER_ADMIN_PUBLIC=false` なら `/ui/` と `/admin/` は外から 404。`/ui/` と `/admin/` を別の規則にはしない (どちらも AI-Router が管理トークンを求める)。旧 `ai_gateway_caddy_block` は消した。LXD の proxy の device は `rag_ai_router` (古い `rag_ai` は消す)
- **TLS (§10)**: アプリと同じ書き方に合わせ、Caddy は平文の HTTP だけを話し、**TLS は前に置くプロキシで終端する**。Caddy の自動の TLS は使わない (証明書の取得には公開の名前の 80/443 がコンテナに届く必要があり、LXD の proxy はそこへ繋いでいない)。`http://` の `AI_ROUTER_PUBLIC_URL` では完了の表示が警告する
- **管理画面のデプロイ** (`setup/container/60-builds.sh` の `build_web_apps`): pnpm の workspace のまま、`pnpm install --frozen-lockfile` を、ビルドする app だけに絞って 1 回で行う (`--filter 'ai-router-admin...'`・`--filter 'web_ui...'`。frontend-web の package 名は `web_ui`。ディレクトリの選択子 `{./apps/frontend-web}...` は frontend-web を入れなかった)。管理画面は frontend-web のソースの一部 (エンドポイントの表の行の編集、`@rag-web` の別名) を借りて組むので、**AI-Router のノードも frontend-web の分を入れる** (段 C5 で借りるのをやめたら外す)。RAG-System だけのノードは frontend-web の分だけ。出来た `dist/` は `/var/lib/rag-system/ai-router-admin/site.*` に置いて `current` を付け替え、`admin_ui_dir` が指す。**ルーターは `current` の先を要求ごとに見る** (`admin_ui.rs`。前は起動のときに 1 回解決していたので、ビルドを置き換えると再起動まで 404 だった。dev で見つけた)。dev は、木を root が書かないので、Vite の利用者が外のディレクトリへビルドする (`build_ai_router_admin_dev`)
- **最初の表** (`ai_router_default_endpoints` → `endpoints import --if-empty`): ユニットを起動する前に、入れたサービスと埋め込みサーバーの行を 1 回だけ入れる。行はバックエンドの既定の表と同じ (試験が `default_ai_endpoints` と突き合わせる)。埋め込みの行は `model: bge-m3` と、サーバーの鍵 (環境変数で渡す。コマンドの引数に出さない)
- **最初のトークン** (`setup/host/65-ai-router.sh`、ホスト側): セットアップの終わりに管理トークン (`{"admin": true}` だけの方針) を 1 つ作り、完了の表示に 1 回だけ出す。ファイルにもログにも書かない (AI-Router はハッシュしか持たない)。すでに生きた `admin` があれば作らず、出さない。同じ機械にバックエンドがあれば `rag-system` のトークン (モデル・サービス全部、`files_bytes` 20 GiB、クラス全部) も作り、`/etc/rag-system/ai-router-tokens/rag-system` (0600) に置く (C1 が `AI_ROUTER_TOKEN` の元にする)。生きていてファイルが無いものは取り消して作り直す
- `docs/setup.md`・`docs/ai-router.md`・`docs/ai-features.md`・`docs/ai-service-protocols.md`・`docs/architecture.md`・`rag-deploy.toml.example`・`docs/settings-reference.toml` を直した

## 判断

- **root で動かす**: 上のとおり。非 root で動かすなら、変換用の子の道 (ブローカーの `PROGRAMS` に ffmpeg 以外と `with_gpu`・共有の作業場所を足す) と MCP の道を作り直す必要があり、`rag-core` を変える。いまの形は、バックエンドと同じ力を持つ代わりに、ユニットの絞りはバックエンドと同じ程度 (PID 名前空間・`ProtectSystem` なし)。公開の前の見直し (D3) の対象
- **データの場所を `RAG_DATA_DIR` で渡す**: `hide_from_converters` が環境変数からしか取れないため (`rag-core` の変更を避けた)。`rag-core` に「隠す場所を渡す関数」を足せば、環境変数と `data_dir` の食い違いは起きなくなる (決めてほしいこと)
- **既定は RAG-System と同じ機械に入れる (`INSTALL_AI_ROUTER=true`)**。C1〜C5 の前なので、RAG-System は AI-Router を使わず、AI-Router はループバックで待つだけ (メモリは、起動時に Ollama などを呼ぶ巡回の分だけ)。外には開かない
- **`/admin/` と `/ui/` の既定は外に出さない** (`AI_ROUTER_ADMIN_PUBLIC=false`、R7b で true から変えた: [ai-router-vram-self-report-2026-11-01.md](ai-router-vram-self-report-2026-11-01.md))。外から使うなら true を書く。どちらも管理トークンが要る
- **Caddy の許可から外した**: ゲートウェイが無くなったので、Caddy は AI サービスにも Ollama にも用が無い (最小の権限)

## 確かめたこと

- `cargo test -p ai-router` 279 件 (新規: `vram` 3・`cli` の `--if-empty`・`config` の `vram_mb`・`admin_ui` のリンクの付け替え・`setup_files` 5 = 描いた toml がルーターの読めるもの・EXTRA の合わせ方・TOML でない EXTRA でセットアップが止まる・`rag-system` の方針がルーターの読めるもの・最初の表がルーターの読めるもの)。`cargo clippy -p ai-router -p rag-core --all-targets -- -D warnings` 0 件
- `cargo test -p rag-core --lib setup_script` 32 件 (AI-Router の site・ループバックの番・`app_units`・`config_reader`・最初の表がバックエンドの既定の表と同じ・AI ゲートウェイが残っていない)。`rag-core --lib` の全体は、前から落ちる `converter_sandbox` の 1 件のほかに `env::nothing_outside_startup_calls_std_env_var` が落ちる (**ほかの列が書きかけの `core/src/source_scan.rs` の `std::env::var_os`**。この段の外)
- `bash -n` (`async-setup.sh`・`setup/*/*.sh`・束ねたインストーラ)・`shellcheck` (`SHELLCHECK=… scripts/check-shell.sh`。このホストには無いので venv に入れた 0.11.0。この段の分は 0 件、前からの `start_loopback_guard` の SC2015 (info) 1 件だけ)・`scripts/check-settings-registry.sh` (a・b・b2・e・f が OK、c は前からの 14 件)・`scripts/check-doc-links.py` (この段の分は 0 件、前からの `#高解像度化-upscale` 2 件)
- **dev に入れた** (`./async-setup.sh --dev`、9 分 51 秒、終了コード 0。コンテナは作り直さず、既存の dev に流した)。`rag-ai-router` が起動し、`converters run in a cgroup of their own` と `the AI-Router is up listen=127.0.0.1:8700`、データの場所の警告なし。
  - `GET /healthz` 200。`GET /v1/capabilities` が `rag-system` のトークンで 11 系統 (`image-gen`・`music` を除いて `up`、`upscale` も `up` = プログラムと画像の子が見つかった) を返す。トークン無しは 401。管理トークンは `/admin/tokens` で 200、`rag-system` のトークンは 403
  - 実の Ollama (gemma4:e4b): `POST /v1/chat/completions` が `OK` を返し (`X-AI-Row`・`X-AI-Class`)、`POST /v1/turns` が `turn_started` → `content` → `turn_end` (`done`、答え `2`) を流した。埋め込み `POST /v1/embeddings` が `bge-m3`・1024 次元を返した (行の鍵がセットアップから渡った)
  - **root の yt-dlp (`setpriv` の道と中継 `EgressProxy`)**: ターンの `yt_dlp_info` が実の YouTube の動画のタイトル (`Me at the zoo`) を返し、`yt_dlp_download` が 252 KB の `download.webm` をトークンのファイルにした (ネットワークを持つ唯一の変換用の子が、公開アドレスの 80/443 だけを通す中継で動く)
  - **stdio MCP**: dev の `AI_ROUTER_EXTRA_TOML` に 1 つ書き (`apply-config --dev` で当てた)、ターンの `mcp__r7__who` が `uid=991 (rag-mcp) cwd=/var/lib/rag-mcp` を返した。root でなく MCP の利用者として起動する
  - **本物の `realesrgan-ncnn-vulkan`**: 96×64 の PNG を預け、`POST /v1/jobs` の `upscale` が `done`、出力は 192×128 の PNG (変換用の利用者・`with_gpu`・画像の子・データの場所を隠した状態で動いた)
  - **ループバックの番**: rag-ai から 8700 は繋がらず (`000`)、root からは繋がる。AI-Router が止まっているとき、別のプロセスが 8700 で待ち受けても、接続は拒まれる (`owner-router.nft`)。停止は 0.17 秒 (SIGTERM を受ける)
  - **Caddy の site**: dev は開かない形なので、描いた site の部分を、コンテナの一時の Caddy (別のポート、`admin off`) で動かした。トークン無しは 401、あれば 200、`/ui/` は 200、`AI_ROUTER_ADMIN_PUBLIC=false` では `/ui/`・`/admin/tokens` が 404 で `/healthz` は 200、https の URL では `Strict-Transport-Security`。ターンの流れが Caddy を通って溜まらず届く (content の出来事 31 個が 0.24 秒に分かれて届いた)
  - **最初のトークンの出し方**: 管理トークンは完了の表示に 1 回 (この確かめでは、表示を捨てたログのファイルを、使い終わってから消した)。ホストの `make_first_ai_router_tokens` をもう一度流すと、何も作らず、何も出さない。`rag-system` のトークンのファイルを消して流すと、取り消して作り直し、新しいトークンが 200 を返す
  - **本番の管理画面のビルド (root、`build_web_apps`)**: dev のコンテナに HEAD の木の写しを作り、`unshare -m` で `/opt/rag-system` に重ねて、束ねた関数を本番の設定 (`DEV_MODE=false`・`INSTALL_FRONTEND=false`) で流した。`ai-router-admin` と `web_ui` の分だけの install (`Scope: 2 of 4`) の後に `vite build` が通り、`current` が付いた。**この確かめで、filter の名前の間違い (`frontend-web`) と、frontend-web の分を入れない install では管理画面が組めないことが分かり、直した** (上)。ビルドした画面を動いているルーターに置き換えても、再起動なしで 200 (`admin_ui` の直し)
  - dev の後片付け: 確かめ用のトークン 3 つは取り消し、MCP の試験の script は消した。`rag-dev.toml` (gitignored) には `AI_ROUTER_YT_DLP = true` を足した (試験の MCP の `AI_ROUTER_EXTRA_TOML` は確かめたあと消して、`apply-config --dev` で当て直した)

## できていないこと・決めてほしいこと

- **(解決済み: [ai-router-vram-self-report-2026-11-01.md](ai-router-vram-self-report-2026-11-01.md))** ai-worker が自分で言う形に置き換え、`Outside` は消した。以下は、そのときの記録。
- **LXD の中では ai-worker の VRAM が測れない**: 上のとおり、コンテナの中の `nvidia-smi` はホストの番号で答え、ユニットの cgroup の番号 (コンテナの番号) と合わない (dev で、yomitoku の `vram_bytes` は `null`、cgroup の番号 27346 と `nvidia-smi` の番号 1978410 ほかが合わないことを確かめた)。実装は、AI-Router を `nvidia-smi` と同じ名前空間 (LXD の外のホスト) で動かすときに効く。コンテナの中で測るには、(a) ai-worker が、モデルを載せる前後の `nvidia-smi` の番号の差で自分の番号を知る (whisper がしている形。載せる所が系統ごとに散らばっているので 1 か所にまとめる)、(b) AI-Router が、サービスに載せさせる前後の差で知る、のどちらかが要る。どちらも `rag-core`・`apps/ai-worker` を変える。**決めてほしい**。それまでは、ai-worker のモデルは大きさ不明 = 1 つずつ載る (止まらない)
- **`RAG_NODE_ROLE=ai` の実インストールは流していない** (コンテナを作り直す道)。読んだ範囲: `render` が全部のファイルを書き (Caddyfile・ユニット・番・環境・toml)、試験が `app_units`・ビルドの選び方・番を確かめ、`cargo check -p rag-core -p ai-router --bin …` で単体のビルドの指定が通り、本番の管理画面のビルドは上のとおり確かめた。ホストで次を流して確かめてほしい: `RAG_NODE_ROLE = "ai"` と `PUBLIC_BIND_ADDRESS` を書いた別の設定ファイルで `./async-setup.sh <設定>`。終わりに管理トークンが 1 回出る。`curl -fsS http://<アドレス>:28090/healthz` と `curl -H "Authorization: Bearer <トークン>" …/v1/capabilities`
- **公開のポート (LXD の proxy → Caddy の 18403 → AI-Router) は dev では開かなかった** (`AI_ROUTER_PUBLIC=false`)。site の中身は一時の Caddy で確かめたが、PROXY ヘッダの道は実機で見ていない
- `AI_ROUTER_EXTRA_TOML` に書いた MCP の `command` は、`rag-mcp` が実行できる場所にあること (root の 0700 の下は不可)
- RAG-System の側のつなぎ (`AI_ROUTER_URL`・`AI_ROUTER_TOKEN` を読む) は段 C1。いまの RAG-System は AI サービスを今までどおり直に呼ぶ
- `rag-core` に「隠す場所を渡す関数」を足す案 (環境変数 `RAG_DATA_DIR` を通さない) は、`rag-core` を変える段に任せる

## 範囲外で気づいたこと

- `apps/frontend-web/src/locales/*/translation.json` と `apps/ai-router-admin/src/locales/*.json` の、エンドポイントの行の API キーの説明に「AI ノードのゲートウェイ (`AI_GATEWAY_API_KEYS`)」が残っている (F6b の列の持ち物。ゲートウェイは無くなったので、行の鍵は「その行のサーバーが求める鍵」とだけ書けばよい)
- `docs/architecture.md` は F6b の書きかけがあるので、私の分 (AI ゲートウェイの 3 か所) だけを一時の index で commit した
- 記憶 `ai-node-gateway.md` は、このコミットで古くなった (ゲートウェイ・`AI_GATEWAY_API_KEYS` は無い)
- `scripts/check-shell.sh` は、前から `start_loopback_guard` の SC2015 (info) で落ちる。`check-settings-registry.sh` の (c) 14 件も前から

## コミット

- `6d1444cd` (AI-Router の中)・`ddade019` (セットアップ)・この文書と続きのコミット (管理画面のビルドの filter・リンクの付け替え・EXTRA の合わせ方)。
