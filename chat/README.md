# chat/

チャット (エージェントのループ・組み込みツール・MCP・画面の部品・サーバー用の SDK) の木です。**別のリポジトリ `sskrc/ai-chat` の根に当たります。** いまは AI-Router の中にあり、D1 でリポジトリを分けるときに `git filter-repo` でここを根にして移します。方針と段は [docs/AI/plan/open/chat-product-split-2026-11-07.md](../docs/AI/plan/open/chat-product-split-2026-11-07.md) (§6 に木の形・分ける手順)、この木を作った段 (C0) の記録は [docs/AI/prs/chat-product-split-c0-2026-11-07.md](../docs/AI/prs/chat-product-split-c0-2026-11-07.md) です。

## 木

```
chat/
  apps/
    backend-rs/              Cargo の workspace (自分の Cargo.lock)
      harness/               ai-harness: ループ・確認待ち・ask_user・サブエージェント・run_code・http_request・MCP
      host-contract/         ai-host-contract: 呼び手が読み書くもの (道具・出来事・失敗)
    chat-ui/                 画面の部品 (<ai-chat>。パッケージ名 @rag-system/chat-ui)
    chat-sdk-ts/             サーバー用の TypeScript の SDK (パッケージ名 @rag-system/ai-router-sdk)
    example-minimal-chat/    組み込みの最小の例
  deploy/
    code-sandbox/            run_code の像 (Dockerfile・uv のプロジェクト)
    yt-dlp/                  yt-dlp の版 (uv のプロジェクト)
  package.json・pnpm-workspace.yaml・pnpm-lock.yaml   pnpm の workspace (apps/*)
```

これから増えるもの (`server/`・`client/`・`base/`・`chat-types/`・`chat-admin/`・`e2e-kit/`・`setup/`) は、方針の段 (C1・B1・P1・P4 ほか) で置きます。名前 (`@rag-system/…` ほか) は P1・P2・G5 が替えます。

## AI-Router の木から読んでよいもの

`chat/` が AI-Router の木から読むのは、次の 4 つだけです (D1 のあとは AI-Router の Release の資産になります)。

| 読むもの | いまの読み方 |
| --- | --- |
| `ai-contract`・`ai-router-client`・`llm-wire` | Cargo の path 依存 (`../../../../apps/backend-rs/…`) |
| `@sskrc/ui-kit` | `chat/package.json` の `pnpm.overrides` が、AI-Router の `vendor/ui-kit/` の tarball を `file:../vendor/…` で名指す |

一時の例外は、外れる段の名前つきで番人の試験に並べてあります。

- Rust: `chat/apps/backend-rs/harness/src/guards.rs` の `the_chat_reads_only_the_crates_it_is_allowed_of_ai_router` (`ai-router-core` は C2・B1 で、`apps/ai-types` への書き出しは P1 で外れる)。
- 画面: `chat/apps/chat-ui/src/__tests__/chatWorkspaceBoundary.test.ts` (`@sskrc/ai-router-types` は `link:../apps/ai-types` で P1 まで、`apps/e2e-kit/chrome.mjs` は P4 まで)。

## 組む・試す

README.md の「組む・試す」に同じコマンドがあります。

```bash
cd chat/apps/backend-rs
cargo test --workspace --locked --all-features
cargo clippy --workspace --all-targets --all-features --no-deps --locked -- -D warnings

cd chat && corepack pnpm install --frozen-lockfile     # 先に AI-Router の vendor/ui-kit/ に tarball を置く
```

AI-Router のサーバー (`apps/backend-rs/router`) は、A1 まで `turns` がハーネスを path 依存で読みます。`ai-host-contract` は、AI-Router の Release の crate の tarball (`scripts/pack-crates.sh`) に、これまでと同じ場所で入ります。
