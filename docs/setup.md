# セットアップ

AI-Router を 1 台の機械に入れる手順です。インストーラ `ai-router-setup.sh` は、**AI-Router だけ**を入れます。ホストで LXD のコンテナを作り、その中に AI-Router・AI サービス (Ollama・埋め込みサーバー・Whisper・OCR・顔・CLIP・読み上げ・音源の分離)・Web 検索の SearXNG (Docker の compose)・Caddy・ループバックの番を入れて、1 つのポートだけを外に開きます。つなぐアプリのファイル共有・認証基盤などは入りません。アプリは別の機械 (別のコンテナ) に入れ、URL とトークンで AI-Router につなぎます ([docs/connect-apps.md](connect-apps.md))。同じ機械に両方を置くときも、コンテナは別です。

## 使い方

```bash
git clone https://github.com/sskrc/ai-router.git && cd ai-router

# 設定ファイルを作る (無ければひな形から写して止まる)
./ai-router-setup.sh                      # ai-router-deploy.toml ができる。PUBLIC_BIND_ADDRESS を書く
$EDITOR ai-router-deploy.toml
./ai-router-setup.sh                      # 本番: コンテナ ai-router に入れる

# 開発モード: コンテナ ai-router-dev に、ホストのこのリポジトリをマウントして入れる
DEV_PUBLIC_BIND_ADDRESS=127.0.0.1 ./ai-router-setup.sh --dev   # 設定は ai-router-dev.toml (本番の設定から作る)
# 同じホストの別のコンテナ (アプリの dev) から使うなら、127.0.0.1 でなく LXD のブリッジのゲートウェイ (lxdbr0 の 10.x.x.1) にする

# 設定ファイルを明示する (TOML)
./ai-router-setup.sh my-config.toml

# 全設定の一覧と説明
./ai-router-setup.sh settings
./ai-router-setup.sh settings --toml      # コメント付きの TOML リファレンス

# 設定を書き換えたあと、設定だけを当て直す (入れ直さない。変わったファイルを読むものだけ再起動)
./ai-router-setup.sh apply-config [--dev] [設定ファイル]

# コンテナに書く設定ファイルを、LXD を使わずにディレクトリへ書き出す (中身の確認に)
./ai-router-setup.sh render /tmp/out [--dev] [設定ファイル]

# アプリ用に作ったトークンの名前の一覧と、1 つの表示 (docs/connect-apps.md)
./ai-router-setup.sh tokens [<名前>] [--dev]
```

設定ファイル (`ai-router-deploy.toml`・`ai-router-dev.toml`) は git に入れません。置くのは、リポジトリ直下だけです。流すのは **git の作業ツリー**で、コンテナに送るのは git が追うファイルだけです (`git ls-files`)。

`apply-config` は、入れるもの (`INSTALL_*`) が変わっていれば止まります。そのときは、`./ai-router-setup.sh` を流し直します。

## 対応する環境

ホストには LXD (snap でも apt でもよい) と、`python3`・`curl`・`tar`・`git` が要ります。コンテナの中では、次のものが動きます。値を固定している場所は、右の列のとおり部品ごとにあります (版とハッシュは下の「固定した版とハッシュの更新」)。

| 部品 | x86_64 | aarch64 | 決めているところ |
| --- | --- | --- | --- |
| コンテナ | Ubuntu (`LXD_IMAGE` は `ubuntu:X.Y`)。apt のリポジトリが Ubuntu 向けで、systemd 257 以上が要る (`ai-convert@` の `PrivatePIDs=`)。確かめたのは 26.04 | 同じ | `setup/host/40-lxd.sh`・`setup/container/95-units.sh` |
| AI ワーカーの Python | プロジェクトの `requires-python` (3.14) を、版を固定した uv が入れる。ディストリビューションの python3 には依らない | 同じ | `apps/ai-worker/pyproject.toml`・`setup/container/10-packages.sh` (`UV_SHA256`) |
| AI ワーカーの torch・onnxruntime | `cuda`・`cu126`・`cpu` | `cuda`・`cpu` (`cu126` は x86_64 だけ) | `apps/ai-worker/pyproject.toml` の extra |
| llama.cpp・whisper.cpp | CPU・CUDA・ROCm・OpenVINO・Vulkan | CPU・Vulkan | `native-stack.manifest.json` |
| Ollama | amd64 (AMD の GPU があれば ROCm の runner も) | arm64 | `PINNED_OLLAMA_SHA256` |
| 高解像度化 (Real-ESRGAN) | 入る | 入らない (リリースに版が無い)。高解像度化は出ない | `REALESRGAN_MACHINES` |
| rustup | 入る | 入る | `RUSTUP_INIT_SHA256` |
| Web 検索の SearXNG | Docker (Docker の apt のリポジトリ) の compose。イメージは各アーキテクチャの像を束ねた索引のダイジェストで固定 | 同じ | `setup/container/93-searxng.sh` (`SEARXNG_IMAGE`)・`setup/container/10-packages.sh` (`DOCKER_REPO_KEY_FINGERPRINT`) |

入れない・動かないものがあります。**`run_code` (コードの実行環境) と yt-dlp は入れません。** どちらもチャットのもので、RAG-System (`sskrc/RAG-System-2`) のインストーラが入れます。Docker は Web 検索の SearXNG のためだけに入ります (`INSTALL_SEARXNG`)。Office の文書を PDF にする LibreOffice も入れません。

## セットアップの流れ

### ホスト側

1. 設定を読み、検査する (`PUBLIC_BIND_ADDRESS` は必須。ポート・URL・データの場所)
2. LXD のコンテナ (`ai-router`、dev は `ai-router-dev`) を起こすか、あるものを使う。GPU (`ENABLE_GPU = auto`) を CDI のデバイスとして渡す。起動できない GPU があれば、GPU 無しで起動し直す
3. コンテナの GPU を **1 回だけ**調べて `/etc/ai-router/gpu.json` に書く ([gpu_probe.py](../scripts/setup/gpu_probe.py))。以降の選びは、すべてこのファイルを読む
4. native-stack の束 (llama.cpp・whisper.cpp のプレビルドとソース) のうち、この機械の GPU に合うものを、このリポジトリの Release から取る (`.assets-cache/`。`AI_ROUTER_ASSETS_CACHE` で場所を変えられる)。非公開のリポジトリなので、ホストに `gh` の認証か `GITHUB_TOKEN`・`GH_TOKEN` が要る。コンテナはトークンを持たず、ホストが送ったものを使う
5. データのマウント (`AI_DATA_DIR` を書いたとき)、LXD の proxy デバイス (`PUBLIC_BIND_ADDRESS:AI_ROUTER_PORT` → コンテナの Caddy)
6. コンテナのインストーラ (`setup/bundle-container.sh` が 1 つに束ねる) と、git が追うファイルの tar を送り、コンテナの中で `--phase bootstrap`・`--phase workers` を流す

### コンテナの中

- `bootstrap`: apt のパッケージ (ffmpeg・ImageMagick・Vulkan・Caddy ほか。`INSTALL_SEARXNG` なら Docker も。apt-fast を入れて並列で取る)、ImageMagick の方針、データのディレクトリ
- `workers` (並列のジョブ): `rust` (cargo build --release: `ai_router`・`ai_router_image`・`embedding_service`・`whisper_service`・`ai_convert_run`)、`admin-ui` (管理画面の pnpm build)、`ai-worker` (Python の venv とモデル)、`ollama`、`realesrgan`、`searxng` (SearXNG のイメージの pull)
- 設定ファイルと env ファイル (`/etc/ai-router/`)、ループバックの番 (nftables)、SearXNG の起動 (番を読み込んだ後、AI-Router より前)、Caddy の設定、systemd のユニット、サービスの起動
- `--dev` では、`workers` のあと、ホストがこのリポジトリを `/opt/ai-router` にマウントして、`--phase dev` が**同じビルド**をそこから流します (ビルドは `ai-dev-build` という利用者で。ツリーは読むだけ)

ホスト側の `main` を最後まで流すと、最初の管理トークン (完了の表示に 1 回だけ) と、`AI_ROUTER_APP_TOKENS` に書いたアプリのトークンが作られます。

### 入るもの

| ユニット | 何か |
| --- | --- |
| `ai-router` | AI-Router (root。`ai_router --config /etc/ai-router/ai-router.toml serve`) |
| `caddy` | 1 つのサイト (`AI_ROUTER_PORT`) だけを開く。トークンの検査は AI-Router で、Caddy は鍵を持たない |
| `ai-embedding` | 埋め込みのサービス (`embedding_service`。bge-m3 を読む llama.cpp の `llama-server` を、最初の要求で子として起こし、`/api/ai/unload` か `AI_EMBEDDING_MODEL_IDLE_TIMEOUT` 秒 (既定 600) 使われないときに下ろす。AI-Router の表の 1 行として出る。鍵は持たず、守りはループバックの番だけ) |
| `ollama` | LLM (`INSTALL_OLLAMA`) |
| `ai-whisper` | 文字起こし (`INSTALL_AI_WHISPER`) |
| `ai-yomitoku`・`ai-face`・`ai-clip`・`ai-kokoro`・`ai-separator`・`ai-birefnet` | OCR・顔・画像埋め込み・読み上げ・音源の分離・画像の背景を消す (ai-worker の各モード。`INSTALL_AI_*`。`ai-birefnet` は BiRefNet の重み約 2.2 GB を取る) |
| `ai-convert.socket` / `ai-convert@.service` | 変換の仲介 (Whisper の ffmpeg が使う。接続ごとに空の環境で動く) |
| `ai-loopback-guard` | ループバックで、どの利用者がどのポートに入れるかの規則 (nftables) |
| `ai-searxng` (と `docker`) | Web 検索の SearXNG (`INSTALL_SEARXNG`)。Docker の compose のプロジェクト `ai-searxng` を起こし・止める ([Web 検索 (SearXNG)](#web-検索-searxng)) |

AI サービスの一覧 (名前・系統・ユニット・ポート・入れる設定) は [deploy/ai-services.json](../deploy/ai-services.json) の 1 つです。

### 利用者とデータ

- `ai-service`: AI サービスと埋め込みのサービスと Whisper が動く利用者 (ファイルを読むので root では動かさない。ユニットごとに PID 名前空間とシステムコールの絞りがあり、データディレクトリは空に見える)
- `ai-convert`: AI-Router が root から変換の子 (ffmpeg・画像の子・高解像度化など) を動かすときの利用者 (名前は [setup/constants.json](../setup/constants.json)。サーバーも同じファイルを読む)。実際の子は、作業場所ごとに uid の束 3,000,000〜3,004,095 の 1 つで動く。MCP サーバーの利用者 `ai-mcp` とその家 `/var/lib/ai-mcp` は A3 で無くなった (MCP はチャットのもので、チャットは RAG-System (`sskrc/RAG-System-2`) のもの)。前の版が作ったものは、運用者が消す (`userdel ai-mcp`・`rm -r /var/lib/ai-mcp`)
- `ai-searxng`: Web 検索の SearXNG のコンテナが動く利用者 (`INSTALL_SEARXNG`。ログインもホームも無い。SearXNG の設定の持ち主)
- データ: `AI_CONTAINER_DATA_DIR` (既定 `/srv/ai-data`) に、AI-Router のデータベース (`router/`)・Ollama のモデル・ログが入る。中の `router`・`system`・`logs`・`tmp` は root の 0700。トップは、ホストのマウント (`AI_DATA_DIR`) があるときは root だけが入れるようにし (`claim_data_mount_root`)、マウントの無い dev では 0755 のまま。ビルドの成果物とモデルは `/var/lib/ai-router-state/` (木を入れ替えても残る)。**`AI_DATA_DIR` にホストのディレクトリを書くと、コンテナを作り直してもデータが残る**。外す・差し替えるのは `ALLOW_DATA_MOUNT_CHANGE = true` のときだけ

### 変換の子が見るもの

AI-Router は **root** で動き (変換の子を専用の uid・空のネットワーク・自分のマウントの名前空間に落とすのは、root からしかできない)、ffmpeg・ImageMagick・画像の子・高解像度化などを、呼び手が預けたファイルに対して起こします。子が見えないもの・できないことは、次のとおりです (`core/src/converter.rs`・`converter_sandbox.rs`。root で動く試験が見ます)。

| 見えない・できない | 仕組み |
| --- | --- |
| データの置き場 (`router.db`・預かったファイル)・`hide_paths` | 子のマウントの名前空間で、空の読み取り専用の tmpfs に覆う |
| `/run` の中身 (名前解決の varlink・D-Bus・journal・snapd・polkit の socket。どれも 0666 で、誰の uid からも届く) | 子の名前空間で、`/run` を空の読み取り専用の tmpfs に覆う。`/run/lock` など誰でも書ける所だけ作り直し、作業場所を重ねる。覆わないと、ネットワークの無い子でも名前解決で外へ聞き、journal に偽の行を書けた |
| `/tmp`・`/var/tmp`・`/dev/shm` のほかの子・ホストのファイル | 作業場所 (`ai-convert` の `/var/lib/ai-convert/<子>`) を 3 つに重ねる。子が終われば作業場所ごと消える |
| `/dev` のホストのノード (GPU・`/dev/shm` 以外) | GPU を使う子 (高解像度化) 以外は、`null`・`zero`・`full`・`random`・`urandom`・`tty` だけの自分の `/dev` |
| SysV・POSIX の IPC (共有メモリ・メッセージキュー) | 子ごとの IPC の名前空間 (`/dev/mqueue` は作り直す) |
| ネットワーク | 子ごとの空のネットワークの名前空間 (ループバックも上がっていない)。作れない機械では、子はホストのネットワークで動き、ログに残る。その場合も、変換用の uid はループバック以外へ送れない (`ai-loopback-guard`) |
| ほかの子の uid・プロセス | 作業場所ごとに別の uid。終われば、その uid の残りを殺す |
| 新しい user 名前空間・`io_uring`・`bpf`・`perf_event_open`・`setns` ほか | seccomp の拒否表 (`converter_sandbox::seccomp`) |
| 変換の仲介 (`ai-convert@`、Whisper の ffmpeg) | 接続ごとのユニット。ネットワークは `AF_UNIX` だけで、`/run` は空の tmpfs (`TemporaryFileSystem=/run:ro`)・データの置き場は空・`/dev`・`/tmp`・IPC・PID は自分のもの |

上限 (cgroup): AI-Router のユニットは `Delegate=yes` で、起動のとき自分を `main` に、子を `converters` に分けます。`converters` はタスク 2,048・メモリ 8 GiB・**swap 無し** (`memory.swap.max = 0`。上限を超えた子は殺され、機械の swap を使い切らない)、CPU は `main` と順番に分け合います (重み。上限ではない: ほかが要らなければ子が全部使える)。`io` の上限は無い (どの装置かを決められない)。ユニット自身には `TasksMax=16384` だけで、`MemoryMax`・`CPUQuota` は付けていません (付けるなら、サービスの割り当てが見えてから)。ユニットの書ける所は、データの置き場・子の作業場所・`/run/ai-router` (uid の取り合いの印) だけです。`ProtectSystem=strict` は `/run` を書ける所のまま残すので (`/run` は独立のマウント)、`ReadOnlyPaths=/run` で読み取り専用にし、`/run/ai-router` だけを書けるようにしています。乗っ取られたルーターが `/run/systemd/system` にユニットを置くことはできません。ただし、`/run` の socket (名前解決・D-Bus・systemd の private) には、書き込みの要らない `connect` で届きます (残る道。V1 で見る)。仲介の 1 回の実行は `TasksMax=2048`・`MemoryMax=8G`・`MemorySwapMax=0`・`RuntimeMaxSec=4h` です。変換の子の家 (`HOME`・`TMPDIR`) は作業場所で、`/tmp`・`/var/tmp`・`/run`・`/dev` の下には置けません (置くと、子が入るときに覆われる。試験が設定の値を見る)。

### ホストのデータディレクトリ (AI_DATA_DIR)

ホストのディレクトリは、コンテナの root だけが入れるようになります (`claim_data_mount_root`)。マウントの上の階層に、root と自分以外が書けるディレクトリがあると止まります (書ける人が、データのディレクトリを別のものに差し替えられるため)。

## 設定ファイル (ai-router-deploy.toml / ai-router-dev.toml)

TOML のキー名がそのまま設定名で、セクションは整理用です (どこに書いてもよい)。ひな形は [ai-router-deploy.toml.example](../ai-router-deploy.toml.example)、全部の設定は `./ai-router-setup.sh settings` で出ます。表に無い環境変数は `[env]` に書くと、コンテナと各サービスの env ファイルへそのまま渡ります。`[env]` の名前は環境変数の名前の形 (英字か `_` で始まり、英数字と `_`) に限り、表の設定・自動生成の値・セットアップやシェル自身の変数と同じ名前は断られます (表の設定は `[env]` の外に書く)。

主な設定:

| 設定 | 何か |
| --- | --- |
| `PUBLIC_BIND_ADDRESS` | LXD の proxy がホストで待ち受けるアドレス (必須。既定は無い) |
| `AI_ROUTER_PORT` | ホストの公開ポート (既定 28090。dev は 28190) |
| `AI_ROUTER_PUBLIC_URL` | 呼び手が使う URL (https のプロキシの前に置くなら、その https:// の URL) |
| `AI_ROUTER_ADMIN_PUBLIC` | 管理画面と管理の API を外に出すか (既定 false) |
| `AI_ROUTER_APP_TOKENS` | アプリのトークンを作る。`<名前>:<型>` をカンマで区切る (型は `app`・`index`。既定は空) |
| `AI_ROUTER_EXTRA_TOML` | `ai-router.toml` に足す TOML (GPU の量・`[arbiter]`・`[files]`・`hide_paths` など。[docs/ai-router.md](ai-router.md))。`[turns]`・`[harness]` は A1 で無くなり、書くと設定を作る段 (`render`) で断ります |
| `INSTALL_OLLAMA`・`INSTALL_AI_WORKER`・`INSTALL_AI_*` | 何を入れるか |
| `INSTALL_SEARXNG`・`SEARXNG_PORT`・`AI_ROUTER_SEARXNG_URL` | Web 検索の SearXNG を入れるか (既定は入れる)・コンテナの 127.0.0.1 のポート (既定 8790)・入れずに使う運用者の SearXNG ([Web 検索 (SearXNG)](#web-検索-searxng)) |
| `ENABLE_GPU` | GPU のパススルー (`auto`・`none`・GPU の UUID・JSON) |
| `AI_DATA_DIR` | ホストのデータディレクトリ |

AI-Router の設定ファイル (`/etc/ai-router/ai-router.toml`) は、この設定から書き出されます。AI-Router のトークン・エンドポイントの表・束はデータベースにあり、ここには無い ([docs/ai-router.md](ai-router.md))。

### 秘密

セットアップが自動で作る秘密は、SearXNG の `secret_key` だけです。コンテナの中のインストーラが作り、SearXNG の設定 (`/etc/ai-router/searxng/config/settings.yml`、0600) にだけ置きます (次のセットアップはそれを保つ。コンテナを作り直すと新しく作るが、失うものは無い)。AI-Router のトークンはデータベースにハッシュだけがあり、秘密は残りません。

埋め込みサーバーの鍵 (`LLAMA_CPP_EMBEDDING_SERVER_API_KEY`) は無くなりました。セットアップは鍵を作らず、`<設定名>.secrets.env` もコンテナの写し (`system/setup-secrets.env`) も、もう読み書きしません (以前のセットアップが残したファイルは、使われないまま残ります。要らなければ手で消してください)。守りは次の節のとおり、ループバックの番です。

`[arbiter] embedding_mb` (AI-Router の設定) も消えました。埋め込みのモデルの大きさは、ほかのモデルと同じ実測 (`vram_bytes`) です。設定に残っていると AI-Router が起動しないので、見本を写した設定からは消してください。

### 埋め込みのサービスの守り

埋め込みのサービス (`ai-embedding`) は、Whisper と同じく鍵を照合しません。使える利用者は番 (`ai-loopback-guard`) が決めます。

- サービスの口 (`deploy/ai-services.json` の `embedding` の port): つなげるのは root (AI-Router) だけ (`static.nft` の AI サービスの口の規則)。待ち受けられるのは、このユニットの cgroup の中のソケットだけ (`owner-embedding.nft`。ユニットが起きるたびに読み込む)
- 子の `llama-server`: 起動のたびに**ランダムな**ループバックの口で待ち受けます。口が決まらないので、口でなくユニットの cgroup で守ります (`embedding.nft`。ユニットが起きるたびに読み込む)。つなげるのは root と `ai-service` の利用者だけで、変換用の uid など、ほかの利用者の接続は、cgroup のどの口でもはねます (サービス自身の口は除く)。そのうえで子は、起動ごとに作る使い捨ての鍵 (メモリの中だけ。環境変数で子に渡す) を要求します
- 残る穴: `ai-service` の利用者で動く別のユニット (AI ワーカーの各モードなど) は、子の口まで届く。鍵は PID 名前空間に隠れた環境にあるので使えないが、口を先に取る競争 (サービスが空きポートを選んでから子が待ち受けるまで) は、番では防げない (サービスは、答えたソケットが子のものであることを確かめてから使う)

## トークン

- **管理トークン** (`{"admin": true}`): 完了の表示に 1 回だけ出ます (ハッシュだけが残る)。無くしたら、コンテナの中で作り直します: `echo '{"admin": true}' | lxc exec -T <コンテナ> -- ai_router token create --name <名前> --policy -`
- **アプリ用** (`AI_ROUTER_APP_TOKENS` の名前): 作ってコンテナの `/etc/ai-router/tokens/` に置きます (root の 0600)。取り出し方と使い方は [docs/connect-apps.md](connect-apps.md)

## TLS で公開する

既定の `AI_ROUTER_PUBLIC_URL` は平文の http です。トークンも、AI に送る内容も暗号化されずに流れるので、インターネットや信頼できない経路に出す前に、TLS を終端するプロキシをホストの前に置きます (コンテナの Caddy は平文の HTTP だけを話します)。中継先は `PUBLIC_BIND_ADDRESS:AI_ROUTER_PORT` です。Tailscale なら、たとえば次のようにします。

```bash
tailscale serve --bg --https=8443 http://<PUBLIC_BIND_ADDRESS>:28090
```

そして `AI_ROUTER_PUBLIC_URL` をそのプロキシの `https://` の URL にして、`./ai-router-setup.sh apply-config` を流します (Caddy は HSTS のヘッダも送ります)。

## GPU 対応

- LXD — NVIDIA / AMD / Intel GPU を検出して CDI デバイスとしてパススルー (`ENABLE_GPU`)。デバイスの mode は 0666 で、AI サービスは root でない利用者で動きます
- GPU を調べるのは 1 回 — コンテナが GPU 付きで起動した直後に、[gpu_probe.py](../scripts/setup/gpu_probe.py) がコンテナの中の GPU (NVIDIA は名前と compute capability、AMD は gfx、Intel は GPU と NPU) を `/etc/ai-router/gpu.json` に書きます。起動できずに外した GPU は載りません。下の選び方は、どれもこのファイルを読みます。GPU を足したり外したりしたら、セットアップを流し直してください
- ネイティブスタック — 送る束 (NVIDIA は CUDA、AMD は ROCm、Intel は OpenVINO、GPU があれば Vulkan も) と、llama.cpp / whisper.cpp の候補 (CUDA → ROCm か OpenVINO → Vulkan → CPU)。どの候補も使う前に試しに動かし、CUDA 13 の版は compute capability 7.5 未満の GPU では使いません (Pascal の GPU は Vulkan に落ちる)
- ai-worker — [install_worker_requirements.py](../apps/ai-worker/install_worker_requirements.py) が、NVIDIA の GPU の compute capability から torch の wheel (7.5 未満は cu126) と onnxruntime (NVIDIA があれば CUDA 版、無ければ CPU 版) を選びます。AMD と Intel の GPU では CPU で動きます
- Ollama — AMD の GPU があれば ROCm の runner も入れます
- Real-ESRGAN — プレビルドの `realesrgan-ncnn-vulkan` を使用 (Vulkan)

## Web 検索 (SearXNG)

AI-Router の Web 検索 (`POST /v1/search`・互換 API のサーバー側の `web_search`。[docs/ai-router.md](ai-router.md#web-検索-post-v1search)) は、SearXNG に語を渡します。インストーラは、既定でコンテナの中に SearXNG を入れ、設定まで済ませます。

- **入るもの**: Docker (`docker-ce`・`docker-ce-cli`・`containerd.io`・`docker-compose-plugin`。Docker の apt のリポジトリから。鍵は指紋で確かめる) と、SearXNG のイメージ (ダイジェストで固定。[固定した版とハッシュの更新](#固定した版とハッシュの更新))。Docker の compose のプロジェクト `ai-searxng` (`/etc/ai-router/searxng/compose.yml`) を、ユニット `ai-searxng` が起こし、見張り、止めます。Docker は SearXNG を自分では起こしません (`restart: "no"`)。SearXNG が止まればユニットが起こし直し (`Restart=always`)、Docker が起き直せば、ユニットも起き直します (`PartOf=docker.service`)。Docker の設定 (`/etc/docker/daemon.json`) は書きません。apt のリポジトリの 2 つのファイル (`/etc/apt/keyrings/docker.asc`・`/etc/apt/sources.list.d/docker.sources`) は Docker の文書のとおりなので、同じ機械に Docker を入れるほかのインストーラと重なっても壊れません。
- **SearXNG の設定** (`/etc/ai-router/searxng/config/settings.yml`。0600 で、持ち主は SearXNG を動かす利用者 `ai-searxng`): SearXNG の既定 (検索エンジン・`safe_search`・`autocomplete`・外への通信 `outgoing`) に、`secret_key` (最初に作り、次のセットアップは保つ)・`limiter: false` (呼び手は AI-Router だけで、回数はトークンの方針が数える)・`search.formats` の `json`・検索エンジンの `bing` と `yahoo` (既定では無効) を足したものです。既定で結果を返すエンジンは duckduckgo・google cse・brave の 3 つだけで、どれも検索サイトのページを読むので、同じ機械からの問い合わせが続くと 3 つともブロックされ (429・CAPTCHA)、結果が 0 件になりました (`web-search-engines-blocked-2026-12-01.md`)。Valkey は入れません。limiter を切った SearXNG が Valkey を読むのは、HTML の画面が読む `/client<token>.css` だけで、それは 500 になります (JSON の API は Valkey を読まない)。手で書き換えても、次のセットアップが書き直します。
- **AI-Router の設定**: `ai-router.toml` の `[search] searxng_url` を `http://127.0.0.1:<SEARXNG_PORT>` にします。`POST /v1/search` とサーバー側の `web_search` を使えるのは、方針の `services` に `search` があるトークンです。型 `app` のトークンの方針には `search` が入ります (`index` には入りません)。手で作るトークンは、方針の `services` に `search` を書きます。
- **待ち受け**: SearXNG の口は、コンテナの `127.0.0.1:<SEARXNG_PORT>` (既定 8790) だけです (Docker が公開する。SearXNG 自身はコンテナの中の 8080 で待つ)。外には開きません。
- **ループバックの番**: その口につなげるのは root (AI-Router) だけです。規則は output の hook の priority raw の鎖にあり、Docker の nat (Docker の proxy を切った Docker は、宛先をコンテナのアドレスに書き換える) より先に見ます。Docker の proxy を通らずにコンテナのアドレスへ行く道 (SearXNG の Docker のブリッジ `ai-searxng`) も、root だけが使えます (output と postrouting の鎖)。ポートで待ち受けられるのは Docker の proxy (`docker.service`) だけで (`owner-searxng.nft`。`ai-searxng` が起動のたびに読む)、SearXNG が止まっている間に、ほかの利用者がポートを取って AI-Router の検索を受けることはできません。SearXNG のコンテナから、この機械 (Caddy のポートなど) へ新しくつなぐことはできません。
- **封じ込め**: SearXNG は、このためだけのシステムの利用者 `ai-searxng` (ログインもホームも無い) で動きます (イメージの利用者 977 は使わない。この機械では、ほかのシステムの利用者の番号でありうる)。ケーパビリティを全部落とし (`cap_drop: ALL`)、増やせません (`no-new-privileges`)。ファイルシステムは読むだけで、書けるのは小さい tmpfs 2 つ (`/tmp`・`/var/cache/searxng`) だけです。タスクは 256、メモリは 1 GiB までです。Docker のネットワークは SearXNG だけのものです。
- **docker のグループ**: どの利用者も `docker` のグループに入れません。compose を動かすのはインストーラ (root) とユニット `ai-searxng` (root) です。AI-Router のユニットは root (uid 0) なので、Docker の socket (root の 0660) にはグループと関係なく届きます。そこで、AI-Router のユニットからは Docker と containerd の socket を隠します (`InaccessiblePaths=-/run/docker.sock -/run/containerd`)。AI-Router は Docker を使わないので、いつも隠します (`run_code` は、チャットサーバーが動かします)。Docker の socket は `docker.socket` が持ち、dockerd の起き直しでは作り直されません。パッケージの更新で作り直されたときは、AI-Router の次の起動から隠れます。
- **ログ**: SearXNG は、検索エンジンが失敗したときに、検索の語を含む URL をログに書きます。そこで、コンテナのログは残しません (compose の `logging: driver: none`。`docker logs` は何も返さない)。エンジンの失敗の数と種類は、SearXNG のメモリにあり、`lxc exec <コンテナ> -- curl -s http://127.0.0.1:8790/stats/errors` で見られます。起動しないときに SearXNG の出力を見るには、ユニットを止め、compose を前に出して起こします (出力は端末に出るだけで、残りません): `systemctl stop ai-searxng` → `docker compose -p ai-searxng -f /etc/ai-router/searxng/compose.yml up` → Ctrl-C → `docker compose -p ai-searxng -f /etc/ai-router/searxng/compose.yml down` → `systemctl start ai-searxng`。
- **スイッチ**: `INSTALL_SEARXNG = false` で入れません。Web 検索は無くなり、`capabilities` の `search` は `unavailable` です。前のセットアップが入れた SearXNG は止めて消します (Docker と、取ったイメージは残す)。自分の SearXNG があれば、`AI_ROUTER_SEARXNG_URL` にその URL を書きます (Docker も SearXNG も入れない。`search.formats` に `json` が要る)。どれも入れるものが変わるので、`apply-config` ではなく `./ai-router-setup.sh` を流し直します。
- **Docker が動かないとき**: Docker は LXD のコンテナの中で入れ子で動きます (インストーラがコンテナに `security.nesting` を付ける)。動かなければ、セットアップは理由を書いて止まります。Web 検索を入れないなら `INSTALL_SEARXNG = false`、自分の SearXNG を使うなら `AI_ROUTER_SEARXNG_URL` を書いて流し直します。
- **入れた直後の確かめ** (2026-11-08、dev を作り直して確かめた。何も足さずに通った): コンテナの中で `systemctl status ai-searxng` (active)・`docker ps` (`ai-searxng-searxng-1` が `127.0.0.1:<SEARXNG_PORT>->8080/tcp`)。呼び手の側では、`app` のトークンで `GET /v1/capabilities` の `services` の `search` が `up`、`POST /v1/search` が 200 で外の検索エンジンの結果 (`engine` は `brave`・`google cse` など) を返します。`index` のトークンは `403 service_not_allowed` です。封じ込めは、AI-Router のユニットから `/run/docker.sock` が `s---------` で見え (`nsenter -t <MainPID> -m ls -l /run/docker.sock`)、`nobody`・`ai-service` からは `127.0.0.1:<SEARXNG_PORT>` もコンテナのアドレスにも届かず (`setpriv --reuid=… curl`)、`docker` のグループに誰もいないことで見ます。
- **サーバー側の `web_search` を試すには、ツールを呼べる LLM の行が要ります。** 既定の行の表の Ollama の行 (`gemma4:e4b`) は、行があるだけで、インストーラはモデルを取り込みません (`ollama list` は空)。小さなモデルを入れるなら `lxc exec <コンテナ> -- ollama pull qwen3:1.7b` のあと、管理の API か管理画面で行を足します ([docs/ai-router.md](ai-router.md#管理の-api))。
- **検索の語は外へ出ます**: 語は SearXNG から外の検索エンジンに送られます。トークンに `search` を許すかは、この点も含めて決めます ([docs/ai-router.md の「サーバー側の web_search」](ai-router.md#サーバー側の-web_search))。

## 固定した版とハッシュの更新

セットアップが root で取得して実行するものは、版と sha256 を固定しています (apt のリポジトリは鍵の指紋)。上流の配布元が書き換えられても、固定した値と合わなければ、セットアップはそこで止まります。版を上げるときは、値を取り直してコミットし、セットアップを流し直します。値は公式の配布元から取り、できれば 2 か所 (GitHub のリリースの digest と `sha256sum.txt` など) で突き合わせます。

| 対象 | 固定している場所 | 値の取り方 |
| --- | --- | --- |
| Ollama | `setup/container/60-builds.sh` の `PINNED_OLLAMA_VERSION` と `PINNED_OLLAMA_SHA256` (amd64・arm64・amd64-rocm の 3 つ) | リリースの `sha256sum.txt` (`https://github.com/ollama/ollama/releases/download/v<版>/sha256sum.txt`) の `ollama-linux-<名前>.tar.zst` の行 |
| uv | `setup/container/10-packages.sh` の `UV_VERSION` と `UV_SHA256` (x86_64・aarch64) | 上流のリリースの `uv-<target>.tar.gz.sha256` |
| rustup | `setup/container/10-packages.sh` の `RUSTUP_INIT_VERSION` と `RUSTUP_INIT_SHA256` (x86_64・aarch64) | `https://static.rust-lang.org/rustup/archive/<版>/<target>/rustup-init.sha256` |
| apt のリポジトリの鍵 | `setup/container/10-packages.sh` の `CADDY_REPO_KEY_FINGERPRINT` `APT_FAST_REPO_KEY_FINGERPRINT` `DOCKER_REPO_KEY_FINGERPRINT` | 配布元の文書に載る指紋と、取った鍵の `gpg --show-keys <鍵のファイル>` の指紋が同じこと。鍵のファイルには、その鍵 1 つだけが入っていなければならない |
| Docker (`docker-ce`・`docker-ce-cli`・`containerd.io`・`docker-compose-plugin`) | 版は固定しない。apt のリポジトリの鍵の指紋 (上の行) だけ。リポジトリの最新が入る (Caddy と同じ)。同じ機械に Docker を入れるほかのインストーラと、版を上げ下げし合わないため。2026-11-08 に確かめた版は docker-ce 29.9.3・containerd.io 2.4.2・docker-compose-plugin 5.7.0 | — |
| SearXNG のイメージ | `setup/container/93-searxng.sh` の `SEARXNG_IMAGE` (`docker.io/searxng/searxng:<タグ>@sha256:<ダイジェスト>`) | 下の「SearXNG のイメージ」 |
| Real-ESRGAN | `setup/container/60-builds.sh` の `REALESRGAN_ZIP_SHA256` ほか | リリースの zip の sha256 |
| native-stack の束 | `native-stack.manifest.json` (束ごとの sha256・大きさ。リリースは `release_tag`) | 下の「native-stack の束」 |
| AI ワーカーの venv | `apps/ai-worker/pyproject.toml` (版) と `uv.lock`、そこから書き出す一覧 (ハッシュ) | 下の手順 |
| pnpm | リポジトリ直下の `package.json` の `packageManager` (`pnpm@<版>+sha512.<16 進>`) | `npm pack pnpm@<版>` で取った tarball の `sha512sum` |

Python の一覧 (AI ワーカーの venv、pip・setuptools・wheel) は、uv のプロジェクト (`apps/ai-worker`) の `uv.lock` から、[scripts/hashed-locks.py](../scripts/hashed-locks.py) が書き出します。人が書くのは `pyproject.toml` だけで、`uv.lock` と一覧 (`.txt`) は手で書きません。AI ワーカーの一覧は、インストーラが GPU に合わせて選ぶ 3 つです: `cuda` (NVIDIA の compute capability 7.5 以上)・`cu126` (7.5 未満。x86_64 だけ)・`cpu`。`AI_WORKER_LOCK` で選び方を固定できます。

```bash
python3 -m venv /tmp/uv && /tmp/uv/bin/pip install uv
# pyproject.toml を書き換えてから (版を上げる、依存を足す)
scripts/hashed-locks.py --uv /tmp/uv/bin/uv lock
# 1 つだけ最新に: lock --upgrade-package <名前>、全部を最新に: lock --upgrade
```

一覧が変わると、次のセットアップが venv を作り直します。CI が `scripts/hashed-locks.py check` で、`uv.lock` と一覧が合っていることを見ます。

### SearXNG のイメージ

SearXNG は安定版の系列を持たず、main のビルドがそのまま日付とコミットのタグ (`2026.11.6-ac11e14c5`) になります。`latest` の指すものが最新です。検索エンジンは外のサイトの変更で壊れ、新しいビルドで直るので、ときどき上げます。値は、タグの**索引** (amd64・arm64・arm/v7 の像を束ねたもの) のダイジェストで、2 か所で突き合わせます。

```bash
docker buildx imagetools inspect docker.io/searxng/searxng:<タグ>     # Digest: の行
# レジストリの API でも (Docker-Content-Digest)
tok=$(curl -fsS 'https://auth.docker.io/token?service=registry.docker.io&scope=repository:searxng/searxng:pull' | python3 -c 'import json,sys; print(json.load(sys.stdin)["token"])')
curl -fsSI -H "Authorization: Bearer $tok" -H 'Accept: application/vnd.oci.image.index.v1+json' \
  https://registry-1.docker.io/v2/searxng/searxng/manifests/<タグ> | grep -i docker-content-digest
```

`SEARXNG_IMAGE` を `docker.io/searxng/searxng:<タグ>@sha256:<ダイジェスト>` にして、`./ai-router-setup.sh` を流し直します。新しいイメージでは、像のファイルがほかの利用者にも読めるか (コンテナは利用者 `ai-searxng` で動く。上流の `container/Dockerfile` は 977:977 で入れる)、`/healthz` と `format=json` の検索が答えるかを確かめます。`scripts/tests/test_setup_pins.py` が、イメージがダイジェストで固定されていることと、この表に載っていることを見ます。

### native-stack の束

llama.cpp と whisper.cpp のプレビルド (CPU・CUDA・ROCm・OpenVINO・Vulkan・arm64) とソースは、**このリポジトリの Release** (`native-stack-<日付>`) に束ごとの tar.gz として置きます。モデル (bge-m3・Whisper の large-v3-turbo) は Hugging Face から取り、sha256 を確かめます。道具は [scripts/assets-dist.py](../scripts/assets-dist.py) です。

```bash
scripts/assets-dist.py fetch native-stack.manifest.json --select machine=x86_64 backend=cpu,cuda component=llama,whisper,source --cache .assets-cache
scripts/assets-dist.py pack native-stack.manifest.json --tag native-stack-<日付>     # 束の dir を固めて manifest の sha256 を更新
scripts/assets-dist.py upload native-stack.manifest.json                               # Release に上げる (gh が要る)
```

束を変えたら、`pack`・`upload` のあと manifest をコミットします。非公開のリポジトリは `gh` が入っていればそれで、無ければ `GITHUB_TOKEN`・`GH_TOKEN` で読みます (ファイルは 0600 で、コマンドラインには載せません)。

## 更新・作り直し・消し方

- 更新: リポジトリを更新して `./ai-router-setup.sh` を流し直す。変わった部分だけがビルドされ、データは残る
- 作り直し: 設定の `RECREATE_CONTAINER = true` で、既存のコンテナを消して作る (`AI_DATA_DIR` を使っていればデータは残る)
- 消す: `lxc delete --force <コンテナ>`。`AI_DATA_DIR` のディレクトリは自分で消す
- 開発用のコンテナ `ai-router-dev` は、本番のコンテナ `ai-router` と別です。1 台に両方を置いてもポート (28090 と 28190) は重なりません
- 開発用のコンテナを作り直すとき (名前や置き場が変わったときなど) は、上書きせずに `lxc delete --force ai-router-dev` してから `--dev` を流します。コンテナを作ったら、ビルドでホストのメモリを使い切らないように、すぐ上限を付けます: `lxc config set ai-router-dev limits.memory 12GiB`・`limits.memory.swap false`・`limits.cpu 6` (1 つずつ)

## つなぐアプリのインストーラとの関係

このリポジトリのインストーラは、AI-Router だけを入れます。つなぐアプリのインストーラは、そのアプリだけを入れればよく、AI のサービスも GPU の判別も持つ必要がありません。2 つを同時に流す仕組みは持ちません。必要なら、2 つのコマンドを並べるシェルスクリプトで足ります。
