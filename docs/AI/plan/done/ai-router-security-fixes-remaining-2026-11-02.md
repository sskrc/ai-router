# AI-Router のセキュリティの見直しの直し: 残り (2026-11-02)

> **2026-11-24: 閉じた。** 関門-1 (依存の監査) と関門-2 (Caddy の遮断) を流して ✅。関門-4 は V1 と同じく行わない。絞り-1 は行わない (Caddy 2.11.9 は `read_header` を書かなくても 60 秒で切る。dev で測った)。記録は deps-audit-2026-11-24.md。

元の方針 (済んだ分): [ai-router-security-fixes-2026-11-01.md](../done/ai-router-security-fixes-2026-11-01.md)。調査: [ai-router-security-review-2026-11-01.md](../../research/done/ai-router-security-review-2026-11-01.md) と、その残り [ai-router-security-review-remaining-2026-11-02.md](../../research/done/ai-router-security-review-remaining-2026-11-02.md)。直した記録: [ai-router-security-fixes-2026-11-01.md](../../prs/ai-router-security-fixes-2026-11-01.md)。

> 2026-11-15: 各行を今の AI-Router の事実で見直した (行ごとの状態を下に書いた)。チャット・MCP・RAG-System 本体の設定は ai-chat と RAG-System の側へ移ったので、その行は AI-Router の側では閉じた。生きているのは**関門-1・関門-2・関門-4・絞り-1**。実機の道具が要るもの (関門-1・2) は、利用者が頼むか、dev で行う。

高は見つからず、中 7 件 (RS-1〜6・28) は全部直した。ここに残るのは、**実機の道具が要るもの**と、**大きな別の段が要るもの**だけである。

## 進捗表

| 番号 | 内容 | 直し方 | 状態 |
| --- | --- | --- | --- |
| 関門-1 | 依存の既知の脆弱性 | `cargo audit` と `pnpm audit --prod` を手で流す (`scripts/audit-deps.sh`。CI は動かない。このホストに `cargo-audit` が無い (2026-11-15 に `which` で確かめた) ので、入れてから)。見つかったものを直す | ✅ (2026-11-24): `cargo audit` の 14 件 (quinn-proto・quinn-udp・rustls・rustls-webpki・webpki-roots・url・libsqlite3-sys) を版上げで 0 件にした。`pnpm audit --prod` は moderate 1 件 (i18next。関門の `high` の下・直すには major の版上げ) で、残す。deps-audit-2026-11-24.md |
| 関門-2 | インストール済みの Caddy の遮断 | 実際の Caddy で、`/ui/`・`/admin/` が `//`・`..`・`%61dmin`・大文字のパスでも 404 であることを確かめる。ルーターの口の `request_body` の上限 (2 GB) の動きも (`setup/container/80-caddy.sh` が今も Caddy を入れ、`request_body` を持つ) | ✅ (2026-11-24): dev の Caddy 2.11.9 で、`80-caddy.sh` と同じ照合 (`@admin path /ui /ui/* /admin /admin/*`) の仮の口を立て、`//`・`..`・`/./`・`%61dmin`・`%75i`・`%2F`・大文字の 13 通りが全部 404、ほかの道は 200。dev の本物の Caddyfile は `AI_ROUTER_ADMIN_PUBLIC=true` で遮断が無いので、仮の口で見た。`request_body` の 2 GB は描いた Caddyfile にあることだけを見た (2 GB は送っていない)。deps-audit-2026-11-24.md |
| 関門-3 | 実機の AI ノード | `RAG_NODE_ROLE=ai` の機械を入れ、LXD の proxy → Caddy → AI-Router の口を通して確かめる。コンテナが非特権の LXD かも | **行わない (2026-11-15)**: 前提の `RAG_NODE_ROLE=ai` とゲートウェイは 2026-11-01 の R7 で廃止された。代わりの「本番の形のコンテナ `ai-router` を通す」は [installer-remaining-2026-11-07.md](installer-remaining-2026-11-07.md) の I-1 |
| 関門-4 | 変えた範囲の見直しの再実行 | 段 1〜3 と、今回の変更 (CORS・認証の絞り・トークンの分離・ユニットの封じ込め) の範囲を、もう一度回す | チャットを分けたあと、両方のプロダクトで回す。**自動では実行しない** ([chat-product-split-remaining-2026-11-15.md](chat-product-split-remaining-2026-11-15.md) の V1)。**行わない (2026-11-24)**: V1 と一緒に閉じた |
| RS-5 (MCP) | stdio の MCP の子の uid とネットワークの分離 | サーバーごとに uid を分けるには、変換用の利用者の仕組み (`rag-core` の `converter` の uid の貸し出し) を MCP の子に広げる。ネットワークは、外へ繋がる必要のあるサーバーが多いので、サーバーの定義に「ネットワークなし」を足す案 (`network = false`) | **済 (ai-chat、2026-11-14)**: MCP の子はチャットサーバーへ移り、RS5 (ai-chat `72ae2fc`・`9897e3b`) でサーバーごとの uid と `network=false` を入れた。AI-Router には MCP が無い。残りの穴は V1 ([chat-product-split-remaining-2026-11-15.md](chat-product-split-remaining-2026-11-15.md)) |
| 絞り-1 | Caddy の `read_header` の時間 | Caddy の global の `servers` の書き方を変えるので、Caddyfile の global を書き直す段で | 未 (2026-11-15 も有効: `80-caddy.sh` の `servers :<port>` に `read_header` が無い。`listener_wrappers` の `proxy_protocol` の書き方と一緒に直す)。**行わない (2026-11-24)**: dev の Caddy 2.11.9 に、頭を途中まで送って黙る接続を張ると、ちょうど 60.0 秒で切られた (Caddy の既定)。書き足しても守りはほぼ変わらない |
| 検査-1 | RAG-System 本体の `ai_chat_http_allow_hosts` の検査 | `rag-core` の `settings.rs` に、AI-Router と同じ規則 (`allow_hosts_problem`) を置く。規則の関数を `rag-core` に移し、harness がそれを使う形が良い | **行わない (2026-11-15)**: RAG-System 本体に `ai_chat_http_allow_hosts` が無くなった (`rg` で見つからない)。ai-chat のサーバーが自分の設定の検査 (`allow_hosts_problem`) を持つ | |
