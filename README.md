# AI-Router

AI の機能 (LLM と AI サービスの振り分け・GPU の割り振り・ジョブ) を、アプリケーションから分けて出すサーバーです。互換 API と GPU の順番待ちだけを持ち、エージェント (チャットのハーネス) は持ちません。チャットは別のプロダクト [ai-chat](https://github.com/sskrc/ai-chat) で、AI-Router を LLM の行き先の 1 つとして呼びます。
もとは [RAG-System](https://github.com/sskrc/RAG-System-2) の一部で、2026-11-02 にこのリポジトリへ分けました (経緯は [docs/AI/prs/repo-split-2026-11-02.md](docs/AI/prs/repo-split-2026-11-02.md))。
呼ぶ側は URL とアクセストークンだけを持ち、ほかのアプリケーションも同じ仕組みで使えます。

何が動くかと API は [docs/ai-router.md](docs/ai-router.md) に、AI の機能の一覧は [docs/ai-features.md](docs/ai-features.md) にあります。チャットの道具の一覧 ([docs/AI_Chat.md](docs/AI_Chat.md)) は、ai-chat のリポジトリへ移す途中です。

## 中身

| 場所 | 何か |
| --- | --- |
| `apps/backend-rs/router/` | サーバー (`ai-router`、バイナリは `ai_router`) |
| `apps/backend-rs/router/client/` | 型つきのクライアント (`ai-router-client`)。呼ぶ側の Rust が使う |
| `apps/backend-rs/contract/` | AI-Router の答えと問いの型 (`ai-contract`) |
| `apps/backend-rs/llm-wire/` | LLM の API の口 (`llm-wire`)。行を 1 つ呼ぶ `LlmClient`・Ollama・OpenAI 互換・Anthropic の口。順番待ちを知らない |
| `apps/backend-rs/core/` | 基盤 (`ai-router-core`)。サーバーとワーカーが共有する部品 (GPU の順番待ち・AI サービスのクライアント・変換の子など) |
| `apps/ai-router-admin/` | 管理画面 (`/ui/`) |
| `apps/ai-types/` | AI-Router の取り決めの型 (設定・順番待ち・ジョブ。Rust の試験が書く) |
| `apps/ai-worker/` | Python の AI ワーカー (OCR・顔・CLIP・音源分離など) |
| `apps/e2e-kit/` | headless Chrome の道具 (管理画面の確かめの台本が使う) |
| `deploy/` | AI サービスの一覧 (`ai-services.json`) |
| `ai-router-setup.sh`・`setup/` | インストーラ。LXD のコンテナを作り、AI-Router と AI サービスと、Web 検索の SearXNG (Docker の compose) を入れる ([docs/setup.md](docs/setup.md)) |
| `native-stack.manifest.json`・`scripts/assets-dist.py` | llama.cpp・whisper.cpp の束 (このリポジトリの Release) の一覧と、取る道具 |
| `ui-kit-assets.manifest.json`・`scripts/vendor-packages.py` | 共通の部品 `@sskrc/ui-kit` (別のリポジトリ [sskrc/ui-kit](https://github.com/sskrc/ui-kit) の Release の tarball) の固定と、`package.json` をそれに合わせる道具。tarball は `vendor/ui-kit/` に置く (git に載せない) |

## 組む・試す

Rust (1.93 以上):

```bash
cd apps/backend-rs
cargo build --release -p ai-router      # target/release/ai_router
cargo test --workspace --locked
cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings
```

画面 (Node 22、pnpm は直下の `package.json` の `packageManager`)。共通の部品は、先に Release の tarball を `vendor/` に置きます (非公開のリポジトリなので、`gh` の認証か `GITHUB_TOKEN`・`GH_TOKEN` が要る):

```bash
python3 scripts/assets-dist.py ensure ui-kit-assets.manifest.json   # vendor/ui-kit/ に置き、sha256 を確かめる
pnpm install --frozen-lockfile                 # 直下の workspace (apps/*: 管理画面・ai-types)
pnpm --dir apps/ai-router-admin lint && pnpm --dir apps/ai-router-admin typecheck && pnpm --dir apps/ai-router-admin test
pnpm --dir apps/ai-types typecheck
pnpm --dir apps/ai-router-admin build         # dist/ を AI-Router が配る (インストーラが作る)
```

Python: `python3 -m unittest discover -s scripts/tests`、`apps/ai-worker/tests` は `apps/ai-worker/requirements-test.txt` を入れた Python 3.14 で `python -m unittest discover -s tests -p "test_*.py"`。

## 入れる

AI-Router は、**単独で入れるサーバー**です。ホストの LXD に専用のコンテナを作ります (呼び手のアプリのコンテナとは別)。

```bash
cp ai-router-deploy.toml.example ai-router-deploy.toml   # PUBLIC_BIND_ADDRESS を書く
./ai-router-setup.sh                                       # コンテナ ai-router を作って入れる
./ai-router-setup.sh --dev                                 # 開発用: コンテナ ai-router-dev に、この作業ツリーをマウントして入れる
```

手順・設定・GPU・コンテナの作り方は [docs/setup.md](docs/setup.md)、アプリとのつなぎ方 (URL とトークン) は [docs/connect-apps.md](docs/connect-apps.md) にあります。インストーラの検査は、`cargo test --workspace` (設定の書き出しを読む試験)・`scripts/check-shell.sh` (shellcheck)・`python3 -m unittest discover -s scripts/tests` です。

## 呼び手のアプリが取るもの

AI-Router を呼ぶアプリ (つなぎ方と例は [docs/connect-apps.md](docs/connect-apps.md)) は、AI の動作を持たず、このリポジトリの Release から次を取り、URL とトークンで AI-Router を呼べます。

- Rust: `ai-router-client`・`ai-contract` を、Release の `ai-router-crates-vX.Y.Z.tar.gz` (展開すると `ai-router/apps/backend-rs/…`。独自の workspace の根を持つ) の path 依存で。`scripts/pack-crates.sh` が作る。同じ tarball に LLM の API の口 `llm-wire` も入る (チャットサーバーが取る。[docs/ai-router.md の「Release の crate」](docs/ai-router.md#release-の-crate))。
- 画面: AI-Router の型 `@sskrc/ai-router-types` を、Release の資産の tarball (`sskrc-ai-router-types-<版>.tgz`) で (sha256 を固定し、`pnpm.overrides` の `file:` で向ける)。`scripts/pack-packages.sh` が作る。共通の部品 `@sskrc/ui-kit` は、このリポジトリではなく [sskrc/ui-kit](https://github.com/sskrc/ui-kit) の Release から取る。
- チャット (`ai-host-contract`・`@sskrc/chat-ui`・`@sskrc/chat-types`・`@sskrc/chat-sdk`) は、`v0.3.0` からこのリポジトリの Release に入りません。チャットのリポジトリ `sskrc/ai-chat` の Release が配ります (`v0.2.0` までは、ここに入っていた)。チャットのターン API・短いトークン・`[turns]`・`[harness]` は、A1 でこのサーバーから消えました。ターン API を呼んでいたアプリは、`sskrc/ai-chat` のチャットサーバーを呼びます。

### v0.4.0 の破壊的変更 (v0.3.0 から)

A1 で AI-Router からチャットの機能を外した版です (記録 [docs/AI/prs/chat-product-split-a1-2026-11-14.md](docs/AI/prs/chat-product-split-a1-2026-11-14.md))。互換の別名は置きません。

- `ai-contract`: `tool_policy` (`ToolProvider`・`ToolPolicy`・`mcp_provider`) が無い。
- `ai-router-client`: `turns` (`start_turn` ほか)・`session_tokens` (`create_session_token`)・`Capabilities` の `tools`・`mcp_servers` (`ToolsInfo`) が無い。`futures` への依存も無い。
- `llm-wire`: 組を渡さない口が既定で下書きにしていたハーネスの 3 つの道具 (`Drafted::harness_files`) が無い。下書きにする道具は呼び手が `with_drafted` で渡す。
- `@sskrc/ai-router-types`: `exports` から `./turn`・`./chatTools`・`./hostTools` が消えた。
- AI-Router のサーバー: ターン API (`/v1/turns` ほか)・短いトークン (`airs_`・`POST /v1/session-tokens`)・トークンの方針の `tools`・`mcp_servers`・`skip_confirmation`・`session_tokens_per_user`・`cors_origins`・設定 `[turns]`・`[harness]`・`ai_tool_policy` が無い。`GET /v1/capabilities` に `tools`・`mcp_servers` が無い。前の `router.db` は開くときに止まる (消して作り直す)。
- **順番**: v0.3.0 の `ai-router-client` は `Capabilities.tools` を必須の欄として読むので、新しい AI-Router の `capabilities` を読めない。新しいクライアントは古い AI-Router の答えを読める。取り込む側 (RAG-System・ai-chat) を先に v0.4.0 に替えてから、AI-Router を入れ替える。

Release を作るとき: `pnpm install --frozen-lockfile` のあと `scripts/pack-packages.sh <空のディレクトリ>` が、型の tarball と crate の tarball と `SHA256SUMS` を作ります。タグを打って `gh release create vX.Y.Z <その中の全部>` で上げます。`v0.3.0` を切ったときの手順と確かめは [docs/AI/prs/ai-router-release-v0.3.0-2026-11-09.md](docs/AI/prs/ai-router-release-v0.3.0-2026-11-09.md) にあります。

## 作業記録

`docs/AI/` に調査・方針・修正内容を置きます (規約は [CLAUDE.md](CLAUDE.md))。分ける前の記録のうち、このリポジトリのコードのコメントが名指すものは、元のリポジトリからの写しとして `docs/AI/` に入っています。インストーラを持ってきた記録は [docs/AI/prs/installer-2026-11-07.md](docs/AI/prs/installer-2026-11-07.md) です。
