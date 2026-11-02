# AI-Router

AI の機能 (LLM と AI サービスの振り分け・GPU の割り振り・チャット・ジョブ) を、アプリケーションから分けて出すサーバーです。
もとは [RAG-System](https://github.com/sskrc/RAG-System-2) の一部で、2026-11-02 にこのリポジトリへ分けました (経緯は [docs/AI/prs/repo-split-2026-11-02.md](docs/AI/prs/repo-split-2026-11-02.md))。
呼ぶ側は URL とアクセストークンだけを持ち、ほかのアプリケーションも同じ仕組みで使えます。

何が動くかと API は [docs/ai-router.md](docs/ai-router.md) に、チャットは [docs/AI_Chat.md](docs/AI_Chat.md) に、AI の機能の一覧は [docs/ai-features.md](docs/ai-features.md) にあります。

## 中身

| 場所 | 何か |
| --- | --- |
| `apps/backend-rs/router/` | サーバー (`ai-router`、バイナリは `ai_router`) |
| `apps/backend-rs/router/client/` | 型つきのクライアント (`ai-router-client`)。呼ぶ側の Rust が使う |
| `apps/backend-rs/contract/` | AI-Router の答えと問いの型 (`ai-contract`) |
| `apps/backend-rs/host-contract/` | チャットのターンを呼ぶ側が読み書くもの: ツール・出来事・失敗 (`ai-host-contract`) |
| `apps/backend-rs/harness/` | チャットのループと、AI-Router が自分で動かすツール (`ai-harness`) |
| `apps/backend-rs/core/` | 基盤 (`rag-core`)。RAG-System の `rag-core` の写しで、このあと別々に直される |
| `apps/ai-router-admin/` | 管理画面 (`/ui/`) |
| `apps/ai-router-sdk-ts/` | サーバー用の SDK (TypeScript) |
| `apps/chat-ui/` | チャットの部品 (`<ai-chat>`) |
| `apps/ui-kit/` | 共通の部品 |
| `apps/ai-types/` | 取り決めの型 (Rust の試験が書く) |
| `apps/example-minimal-chat/` | 組み込みの最小の例 |
| `apps/ai-worker/` | Python の AI ワーカー (OCR・顔・CLIP・音源分離など) |
| `apps/e2e-kit/` | headless Chrome の道具 (画面の確かめの台本が使う) |
| `deploy/` | AI サービスの一覧 (`ai-services.json`)・コードの実行環境・yt-dlp |

## 組む・試す

Rust (1.93 以上):

```bash
cd apps/backend-rs
cargo build --release -p ai-router      # target/release/ai_router
cargo test --workspace --locked
cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings
```

画面 (Node 22、pnpm は直下の `package.json` の `packageManager`):

```bash
pnpm install --frozen-lockfile
for p in ui-kit chat-ui; do pnpm --dir apps/$p lint && pnpm --dir apps/$p typecheck && pnpm --dir apps/$p test; done
pnpm --dir apps/chat-ui build && pnpm --dir apps/chat-ui build:bundle
pnpm --dir apps/ai-types typecheck
pnpm --dir apps/ai-router-admin build         # dist/ を AI-Router が配る (コンテナの中で作ると root の持ち物になる)
pnpm --dir apps/chat-ui check:example         # headless Chrome (google-chrome) が要る
AI_ROUTER_BIN=$PWD/apps/backend-rs/target/debug/ai_router pnpm --dir apps/example-minimal-chat check:example
```

Python: `python3 -m unittest discover -s scripts/tests`、`apps/ai-worker/tests` は `apps/ai-worker/requirements-test.txt` を入れた Python 3.14 で `python -m unittest discover -s tests -p "test_*.py"`。

## RAG-System から使われる形

RAG-System は、このリポジトリのタグ (`v0.1.0` ほか) から次を取ります。

- Rust: `ai-router-client`・`ai-contract`・`ai-host-contract` を Cargo の git 依存で。
- 画面: `@rag-system/ui-kit`・`@rag-system/chat-ui`・`@rag-system/ai-types` を、Release の資産の tarball で (sha256 を固定する)。

## セットアップ

インストーラ (`async-setup.sh`・`setup/`) は、この最初の切り出しでは RAG-System のリポジトリに残っています。AI-Router を入れるときは、そちらの `INSTALL_AI_ROUTER` の道を使います。インストーラをこのリポジトリへ移すのは持ち越しです (記録の「持ち越し」)。

## 作業記録

`docs/AI/` に調査・方針・修正内容を置きます (規約は [CLAUDE.md](CLAUDE.md))。分ける前の記録のうち、このリポジトリのコードのコメントが名指すものは、元のリポジトリからの写しとして `docs/AI/` に入っています。
