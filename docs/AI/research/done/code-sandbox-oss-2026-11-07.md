# run_code の今と、置き換えに使える OSS (2026-11-07)

> 2026-11-15: この調査から出た修正 (方針 [chat-product-split-2026-11-07.md](../../plan/done/chat-product-split-2026-11-07.md) の K1・K2・I1 など) は入ったので、`done/` に移した。方針の残り (V1) は [chat-product-split-remaining-2026-11-15.md](../../plan/done/chat-product-split-remaining-2026-11-15.md) が持つ。

利用者の問い (11-07): RAG-System のときにあった `run_code` は、ai-chat の方針に入っているか。`run_code` と同じか、それより良い OSS があれば、それでもよい。

この文書は事実だけを書く。どうするかは [chat-product-split-2026-11-07.md](../../plan/done/chat-product-split-2026-11-07.md) が持つ。

## 1. 今の run_code

### 2 つの層

| 層 | 場所 | 中身 |
| --- | --- | --- |
| ツール | `harness/src/run_code.rs` | モデルに見せる道具。入力のファイル (`input_files`) を集める・出てきた図とファイルを会話のファイルにする・保存は利用者の確認を経る。冒頭のコメントは「この層は、このシステムを知っている部分」と書く |
| 隔離 | `harness/src/code_sandbox.rs` | モデルが書いた Python を、使い捨てのコンテナで動かす |

### 隔離の層の作り

すべての実行が `docker run --rm` で、次の制限を必ず付ける。外す道は無い (`code_sandbox.rs` の冒頭)。

- `--network none`・`--read-only`・`--tmpfs /tmp` (大きさつき)・`--user 65534:65534`
- `--cap-drop ALL`・`--security-opt no-new-privileges`
- `--pids-limit`・`--memory`・`--cpus`・`--log-driver none`
- 作業場所は、大きさとファイルの数に上限のある専用の tmpfs。出力は読みながら末尾だけを残す
- 同時に動く数の上限 (`SandboxGate`): 全体・利用者ごと・トークンごと (RS-21 で足した)
- 入力のファイルは、呼び手がアクセス権を確かめた写しだけを作業場所に置く。コンテナは置き場の木を見ない

設定 (`router/src/config.rs` の `SandboxConfig`、`[harness.sandbox]`): `image`・`timeout_seconds` (最大 600)・`memory_mb`・`cpus`・`pids`・`tmpfs_mb`・`workspace_mb`・`max_output_files`・`max_output_bytes`・`max_input_bytes`・`concurrent`・`concurrent_per_user`・`concurrent_per_token`。機械のスイッチは `[turns] code_sandbox`。

### 入れ物のイメージ

`deploy/code-sandbox/` (`Dockerfile`・`pyproject.toml`・`uv.lock`・`requirements.txt`)。

- 土台は `python:3.13-slim` をダイジェストで固定している (SR-80)
- CJK フォント (`fonts-noto-cjk`) と `MATPLOTLIBRC=/etc/matplotlibrc` を入れる
- 依存は、版とハッシュを固定した一覧から wheel だけで入れる (SC-72)
- 一覧は `scripts/hashed-locks.py` が書き出す (`PROJECTS` に `deploy/code-sandbox`)

設定の既定のイメージの名前は `rag-code-sandbox:1` (`docs/ai-router.md:99`)。

### RAG-System のときとの違い

| | RAG-System のとき (11-01 より前) | 今 (AI-Router) |
| --- | --- | --- |
| 入力 | 利用者の置き場のファイルをパスで渡せた。`read_file` と同じ解決とアクセス権の確認 (`CodeFiles::open_input`) | 会話のファイル (`chat:<id>`) だけ。`router/src/turns/own.rs` の `NoStorage` は、パスを「読めません。ファイルは chat:<id> で指してください」と断る |
| 出力の保存 | フォルダへの保存を、利用者の確認を経て行えた (`CodeFiles::check_save`・`save`) | 会話のファイルとして返るだけ。フォルダへの保存は、RAG-System の呼び手のツール (`save_chat_files`) か画面のボタン |

RAG-System が AI-Router に送るのは、メッセージの添付だけである (RAG-System の `apps/backend-rs/src/ai_chat/router_files.rs` の `send_attachments`)。置き場のファイルを会話のファイルにする道具は、RAG-System の呼び手のツールに無い。

### インストーラ

- ai-router のインストーラ (`setup/`・`ai-router-setup.sh`) に、入れ物のイメージを作る手順 (`docker build`) が無い。
- Docker を入れるかは未定である ([installer-remaining-2026-11-07.md](../../plan/done/installer-remaining-2026-11-07.md) の I-5)。
- まっさらな機械に入れると、`[turns] code_sandbox` を入れても `run_code` は動かない。

### docker の socket

`docker run` を呼べることは、docker の socket に触れられることで、root と同じ力を持つ。今の AI-Router のユニットは root で動いている (RS-6)。

## 2. OSS の候補 (2026-11 に調べた)

| 候補 | 隔離 | 1 台の機械で動くか | 状態・ライセンス | 出典 |
| --- | --- | --- | --- | --- |
| E2B (`e2b-dev/infra`) | Firecracker の microVM。状態を持つ Jupyter のインタプリタ | 自前で建てるには Terraform・Nomad・Consul の群れが要り、運用が重い | 基盤は Apache-2.0。運営の環境は独自 | [Northflank](https://northflank.com/blog/self-hostable-alternatives-to-e2b-for-ai-agents)・[Spheron](https://www.spheron.network/blog/ai-agent-code-execution-sandbox-e2b-daytona-firecracker/)・[E2B](https://e2b.dev/) |
| Daytona | Sysbox か gVisor (出典で食い違う) | 2026-06 から自前で建てられない (本番のコードが非公開へ移った) | 公開のリポジトリは v0.190.0 で止まった | [Northflank](https://northflank.com/blog/self-hostable-alternatives-to-e2b-for-ai-agents) |
| microsandbox (`superradcompany/microsandbox`、旧 zerocore-ai) | libkrun の microVM。OCI のイメージが動く | KVM が要る。ライブラリとして子のプロセスで VM を起こし、常駐のサーバーは無い | Apache-2.0。**beta** (「壊れる変更・欠けた機能を覚悟して」)。2026-06 に v0.5.6。ネットワークは許可した宛先に絞れるが、全部切れるかは書いていない | [GitHub](https://github.com/superradcompany/microsandbox)・[rywalker](https://rywalker.com/research/microsandbox) |
| OpenSandbox (`alibaba/OpenSandbox`) | Docker か Kubernetes。強い隔離に gVisor・Kata・Firecracker | 手元では Docker で動く。サーバー (`opensandbox-server`) を置く | Apache-2.0。約 16.5k のスター・CNCF Landscape。外への通信の方針・コードのインタプリタの SDK・MCP サーバー。SDK は Python・TS・Java・Go・C#。統合版の Release は署名と来歴に穴があると自ら書く | [GitHub](https://github.com/alibaba/OpenSandbox) |
| llm-sandbox (`vndee/llm-sandbox`) | Docker・Podman・Kubernetes | 動く | MIT。Python のライブラリ。対話のセッション・図の取り出し・コンテナのプール | [PyPI](https://pypi.org/project/llm-sandbox) |
| Anthropic の sandbox-runtime (`srt`) | bubblewrap (Linux) とプロキシでの通信の絞り | 動く (Docker 不要) | 「early research preview」。npm のパッケージ。プロセスを、ホストのファイルの木の上で絞る (イメージは無い) | [GitHub](https://github.com/anthropic-experimental/sandbox-runtime) |
| mcp-run-python (Pydantic) | Pyodide (WASM) を Deno で | 動く | **アーカイブ済み**。2026 年の CVE 2 件 (CVE-2026-25904・25905) に直しが無い | [GitLab advisories](https://advisories.gitlab.com/pkg/pypi/mcp-run-python/)・[miggo](https://www.miggo.io/vulnerability-database/cve/CVE-2026-25905) |
| gVisor (`runsc`) | ユーザー空間のカーネル。Docker と Podman のランタイムとして差し替える | 動く。既定の platform の systrap は KVM も ptrace も要らない (二次の出典) | Apache-2.0 (Google)。`runsc install` で Docker に足し、`docker run --runtime=runsc` で使う。入れ子のコンテナの中の rootless は、UID の写しが限られる | [gVisor の Docker の手引き](https://gvisor.dev/docs/user_guide/quick_start/docker/)・[rootless の手引き](https://gvisor.dev/docs/user_guide/rootless/)・[Dangerzone の記録](https://git.notmyidea.org/almet/dangerzone/src/branch/main/docs/developer/gvisor.md)・[jacar.es](https://jacar.es/?p=241) |

### 候補に共通すること

- どの候補も、隔離と実行の層を出すものである。ツールの層 (会話のファイル・出力の取り込み・保存の確認・トークンごとの上限) は、どれも持たない。
- 状態を持つインタプリタ (変数が呼び出しをまたいで残る) を持つのは、E2B・OpenSandbox・llm-sandbox。

### 確かめていないこと

- gVisor が LXD のコンテナの中で動くか (LXD に限った資料は見つからなかった)。
- microsandbox を LXD のコンテナの中で使うときに、`/dev/kvm` を渡せるか。
- OpenSandbox の、1 台の Docker の機械での gVisor の使い方 (README の本文には Firecracker の名前しか無い)。
