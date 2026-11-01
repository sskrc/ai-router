# AI-Router のセキュリティの見直し: 確かめられていない範囲 (2026-11-02)

元の調査 (済んだ分): [ai-router-security-review-2026-11-01.md](../done/ai-router-security-review-2026-11-01.md)。残りの直し: [ai-router-security-fixes-remaining-2026-11-02.md](../../plan/open/ai-router-security-fixes-remaining-2026-11-02.md)。

調査の項目 (RS-1〜30) は、1 件を除いて直した。ここには、直していない・確かめていない事実だけを書く。

- **MCP の子の uid とネットワーク**: stdio の MCP のサーバーは、PID の空間と `/proc` はサーバーごとに分けたが、uid (`rag-mcp` 1 つ) とネットワークと、ホーム (`/var/lib/rag-mcp`) は共有である。1 つが乗っ取られると、同じ uid で読める範囲が、ほかのサーバーに及ぶ。`docs/ai-router.md` に運用者への注意を書いた。
- **実機での確かめ**: インストール済みの Caddy の遮断 (`//`・`..`・`%61dmin`・大文字)・実機の AI ノード (`RAG_NODE_ROLE=ai`) の公開の口・コンテナが非特権の LXD かどうか・`cargo audit`・`pnpm audit` は、していない。
- **RAG-System 本体の `ai_chat_http_allow_hosts`**: AI-Router の設定には起動の検査 (`*`・`*.com` を断る) を入れたが、RAG-System 本体の設定の検査は、していない。
