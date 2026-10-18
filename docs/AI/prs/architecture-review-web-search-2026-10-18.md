# 組み込みの SearXNG を、組み込みのツール web_search として扱うようにした (段 L5、2026-10-18)

方針: [architecture-review-2026-10-16.md](../plan/done/architecture-review-2026-10-16.md) の段 L5 (AR-66)。前の段: `architecture-review-image-capability-2026-10-18.md`。

チャットの web 検索はバックエンドに組み込みの SearXNG のクライアントなのに、MCP のツールに見せかけていた。

- 説明は "[MCP:searxng]"、スイッチは `SEARXNG_MCP_ENABLED` で、`AI_MCP_ENABLED` も効いた。
- MCP の状態の一覧に `builtin_rust_tool` として入り、ツールの数も 1 足していた。
- 結果は MCP の呼び出しの形 (`"operation": "mcp_call"`、`structuredContent`) で返していた。
- 最初のコミットからの別名 `mcp__searxng__web_search` を、承認・表示・振り分けの 3 か所で受けていた。判定の関数は `is_web_search` と `is_web_search_tool_event` の 2 つあった。

本物の MCP サーバーを "searxng" という名前で登録すると、その `web_search` は組み込みに横取りされ、読み取りにも数えられなかった。

## 変えたこと

- `web_search` は組み込みのツール。
  - スイッチは `AI_WEB_SEARCH_ENABLED` (既定で on) の 1 つで、`AI_MCP_ENABLED` とは別。`SEARXNG_MCP_ENABLED` は消した。
  - 説明は「公開の web を検索する (このデプロイの SearXNG)」。
  - ツールの種類は `ToolKind::WebSearch`。
- 別名 `mcp__searxng__web_search` を消した。判定は `is_web_search` の 1 つ (名前が `web_search` か)。
  - `mcp__searxng__web_search` は、ほかの MCP のツールと同じに振り分けられ、読み取りに数えられる。
- 結果は自分の形にした。`raw` は構造化した結果そのもの、`operation_result` は `{"operation": "web_search", "content", "results"}`。
- MCP の状態から `builtin_tools` とツールの数の足し算を消した。
  - 管理者の `/ai/status` に `web_search` (`enabled` と SearXNG の `url`) を置いた。
  - アドレスは管理者だけが見る (SR-24)。利用者の `/ai/status` には出さない。
- 外から来る結果 (web 検索と MCP のツール) を利用者に要約で見せる判定の名前を `is_outside_tool_event` にした。
- セットアップの設定表・設定のリファレンス・docs/AI_Chat.md を新しいスイッチに合わせた。

## 確かめたこと

- 全体の試験 (Rust 1558 件)・clippy が通った。
  - 読み取りの判定の表で、`mcp__searxng__web_search` は読み取り (MCP のツール) に、`web_search` は読み取りでないままになった。
  - SE-76 の試験 (成功した検索の要約・ツールのメッセージ・`raw`・`operation_result`・カードの応答に SearXNG のアドレスが出ない) は、新しい形のまま通る。
  - 管理者の URL の試験は、`builtin_tools` と一緒に消えた。利用者の `/ai/status` に `url` の欄が無いことは、状態の画面の試験が確かめている。
- dev に入れて確かめた。
  - dev の backend.env の `SEARXNG_MCP_ENABLED` を `AI_WEB_SEARCH_ENABLED` に替えた。
  - 管理者の `/ai/status` の `web_search` は `{"enabled": true, "url": "http://127.0.0.1:8080"}`、MCP の状態に `builtin_tools` は無い。
  - チャットで「web_search で Rust programming language を検索して」と頼むと、`web_search` が呼ばれ (要約の Infoboxes が返る)、モデルが見つけたページの題を答えた。
- `AI_WEB_SEARCH_ENABLED=false` と、`searxng` という名前の本物の MCP サーバーは、dev で動かしていない。env を変える試験はプロセス全体に効き、並んで走る MCP の試験を揺らすので、足していない。
