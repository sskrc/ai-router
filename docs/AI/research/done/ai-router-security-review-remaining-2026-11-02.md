# AI-Router のセキュリティの見直し: 確かめられていない範囲 (2026-11-02)

> **2026-11-24: 閉じた。** 残っていた実機の確かめのうち、Caddy の遮断は dev で 404 を見た。`cargo audit` の 14 件は版上げで 0 件にし、`pnpm audit` は moderate 1 件 (i18next) を残した (deps-audit-2026-11-24.md)。dev のコンテナは非特権 (`/proc/self/uid_map` が `0 1000000 1000000000`)。直しの側の文書 (ai-router-security-fixes-remaining-2026-11-02.md) も閉じた。

元の調査 (済んだ分): [ai-router-security-review-2026-11-01.md](../done/ai-router-security-review-2026-11-01.md)。残りの直し: [ai-router-security-fixes-remaining-2026-11-02.md](../../plan/done/ai-router-security-fixes-remaining-2026-11-02.md)。

> 2026-11-15: 1 つ目 (MCP の子の uid とネットワーク) は、MCP がチャットサーバー (ai-chat) へ移り、そちらの RS5 で直した (AI-Router には MCP が無い)。3 つ目 (RAG-System 本体の `ai_chat_http_allow_hosts`) は、その設定が RAG-System から無くなったので閉じた。**今の AI-Router に残る未確認は 2 つ目 (実機での確かめ) のうち、Caddy の遮断・`cargo audit`・`pnpm audit`・コンテナが非特権の LXD か**。

調査の項目 (RS-1〜30) は、1 件を除いて直した。ここには、直していない・確かめていない事実だけを書く。

- **MCP の子の uid とネットワーク**: stdio の MCP のサーバーは、PID の空間と `/proc` はサーバーごとに分けたが、uid (`rag-mcp` 1 つ) とネットワークと、ホーム (`/var/lib/rag-mcp`) は共有である。1 つが乗っ取られると、同じ uid で読める範囲が、ほかのサーバーに及ぶ。`docs/ai-router.md` に運用者への注意を書いた。
- **実機での確かめ**: インストール済みの Caddy の遮断 (`//`・`..`・`%61dmin`・大文字)・実機の AI ノード (`RAG_NODE_ROLE=ai`) の公開の口・コンテナが非特権の LXD かどうか・`cargo audit`・`pnpm audit` は、していない。
- **RAG-System 本体の `ai_chat_http_allow_hosts`**: AI-Router の設定には起動の検査 (`*`・`*.com` を断る) を入れたが、RAG-System 本体の設定の検査は、していない。
