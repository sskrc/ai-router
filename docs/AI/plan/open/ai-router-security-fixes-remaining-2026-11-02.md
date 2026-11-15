# AI-Router のセキュリティの見直しの直し: 残り (2026-11-02)

元の方針 (済んだ分): [ai-router-security-fixes-2026-11-01.md](../done/ai-router-security-fixes-2026-11-01.md)。調査: [ai-router-security-review-2026-11-01.md](../../research/done/ai-router-security-review-2026-11-01.md) と、その残り [ai-router-security-review-remaining-2026-11-02.md](../../research/open/ai-router-security-review-remaining-2026-11-02.md)。直した記録: [ai-router-security-fixes-2026-11-01.md](../../prs/ai-router-security-fixes-2026-11-01.md)。

高は見つからず、中 7 件 (RS-1〜6・28) は全部直した。ここに残るのは、**実機の道具が要るもの**と、**大きな別の段が要るもの**だけである。

## 進捗表

| 番号 | 内容 | 直し方 | 状態 |
| --- | --- | --- | --- |
| 関門-1 | 依存の既知の脆弱性 | `cargo audit` と `pnpm audit --prod` を手で流す (`scripts/audit-deps.sh`。CI は動かない。このホストに `cargo-audit` が無いので、入れてから)。見つかったものを直す | |
| 関門-2 | インストール済みの Caddy の遮断 | 実際の Caddy で、`/ui/`・`/admin/` が `//`・`..`・`%61dmin`・大文字のパスでも 404 であることを確かめる。ルーターの口の `request_body` の上限 (2 GB) の動きも | |
| 関門-3 | 実機の AI ノード | `RAG_NODE_ROLE=ai` の機械を入れ、LXD の proxy → Caddy → AI-Router の口を通して確かめる。コンテナが非特権の LXD かも | |
| 関門-4 | 変えた範囲の見直しの再実行 | 段 1〜3 と、今回の変更 (CORS・認証の絞り・トークンの分離・ユニットの封じ込め) の範囲を、もう一度回す | チャットを分けたあと、両方のプロダクトで回す ([chat-product-split-2026-11-07.md](../done/chat-product-split-2026-11-07.md) の段 V1) |
| RS-5 (MCP) | stdio の MCP の子の uid とネットワークの分離 | サーバーごとに uid を分けるには、変換用の利用者の仕組み (`rag-core` の `converter` の uid の貸し出し) を MCP の子に広げる。ネットワークは、外へ繋がる必要のあるサーバーが多いので、サーバーの定義に「ネットワークなし」を足す案 (`network = false`) | MCP の子はチャットサーバーへ移る。[chat-product-split-2026-11-07.md](../done/chat-product-split-2026-11-07.md) の段 I1 で行う |
| 絞り-1 | Caddy の `read_header` の時間 | Caddy の global の `servers` の書き方を変えるので、Caddyfile の global を書き直す段で | |
| 検査-1 | RAG-System 本体の `ai_chat_http_allow_hosts` の検査 | `rag-core` の `settings.rs` に、AI-Router と同じ規則 (`allow_hosts_problem`) を置く。規則の関数を `rag-core` に移し、harness がそれを使う形が良い | |
