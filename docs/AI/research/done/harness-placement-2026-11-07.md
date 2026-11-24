# チャットのハーネスは AI-Router の中に要るか: 今の結び付き (2026-11-07)

> 2026-11-15: この調査から出た修正 (方針 [chat-product-split-2026-11-07.md](../../plan/done/chat-product-split-2026-11-07.md) の K1・K2・I1 など) は入ったので、`done/` に移した。方針の残り (V1) は [chat-product-split-remaining-2026-11-15.md](../../plan/done/chat-product-split-remaining-2026-11-15.md) が持つ。

利用者の問い (11-07): RAG-System と AI-Router は分けた。だが、チャットのハーネスまで AI-Router が出す必要があるのか。一方で、同じチャットを複数のサービスで使いたいのは変わらない。

この文書は事実だけを書く。どこに置くかの判断は方針の文書 [chat-product-split-2026-11-07.md](../../plan/done/chat-product-split-2026-11-07.md) が持つ。

## 1. 今の置き場所と大きさ

| クレート・場所 | 行数 (.rs) | 中身 |
| --- | --- | --- |
| `harness` (`ai-harness`) | 19,828 | ループ・確認待ち・ask_user・サブエージェント・tool_search・todo・run_code・http_request・searxng・MCP |
| `router/src/turns` | 4,552 | ターン API・呼び手のツールの中継・メディアの道具 (`media.rs`)・yt-dlp (`ytdlp.rs`) |
| `router` (turns を含む) | 25,947 | 互換 API・窓・ジョブ・仮置き・トークン・短いトークン・管理 |
| `core` (`rag-core`) | 40,610 | LLM の口・行の枠・順番待ち・AI サービスの口など |

ハーネスは `ai_router` の同じプロセスで動く (`router/Cargo.toml:35`)。`ai-harness` を使うのは `router/src/turns` の 15 ファイルだけである。

## 2. ハーネスがルーターの中身を直に使うところ

ハーネスは、公開の互換 API を通らず、プロセスの中の部品を直に呼ぶ。

- LLM の口: `rag_core::llm::LlmClient` (`harness/src/llm_calls.rs:23`, `:48`)。
- 行の枠: `llm_slots.acquire_noting` (`llm_calls.rs:233`)。**枠は 1 回の呼び出しの間だけ取る** (`:227` のコメント)。ターンの間ずっと GPU やモデルを持つことはない。待っている間は `slot_wait` の進み (前に何人) を流れに出す (`:241`)。
- 束の行選び: `choose_member(&row_choice, &llm_slots, &liveness, &members, previous)` (`llm_calls.rs:40`)。前に答えた行に留まる。
- 公平さ: 枠は利用者ごとに順に回る (`slot_user(uid)`, `llm_calls.rs:232`)。
- 死活: サブエージェントに渡せる行を `liveness` で選ぶ (`llm_calls.rs:324`)。ツールの出し入れも `Reachability` で死活を見る (`tool_spec.rs:130`)。
- 設定: `[turns]` の値を `TurnSettings` で読む。

## 3. 互換 API が今運ぶもの

`router/src/chat_request.rs` が読む欄は、モデル (行か束の名前)・メッセージ・ツール・ストリーム・思考・`CallOptions`。クラスは見出し `X-AI-Priority`。思考は、作った行に署名ごと戻す。

§2 のうち、互換 API の呼び手が得られないもの:

- 利用者ごとの公平さの鍵 (ハーネスは `slot_user(uid)` を渡すが、互換 API には欄が無い)
- ターンの間、束の中の同じ行に留める指定
- 枠の待ちの進み (`slot_wait`) の知らせ

## 4. セキュリティの見直しの指摘の出どころ

[ai-router-security-review-2026-11-01.md](ai-router-security-review-2026-11-01.md) の 27 件を、出どころで分けた。

| 出どころ | 件 | 番号 |
| --- | --- | --- |
| ハーネス・組み込みツール・MCP・短いトークン・チャットの部品・SDK | 16 | RS-1・2・3・5・9・16・17・18・19・20・21・22・23・24・25・26 |
| ルーター (トークン・仮置き・ユニット・セットアップ・Ollama の口) | 9 | RS-6・7・8・10・11・12・13・14・15 |
| 両方 (変換用の子と MCP の子の隠し方) | 1 | RS-4 |
| 文書 | 1 | RS-27 |

ハーネスの組み込みツールは、GPU のある機械で、任意のコード (run_code)・外への HTTP (http_request・yt-dlp)・外部 MCP の子を動かす。RS-6 (ユニットに封じ込めが無い) が重いのも、この子たちと同じプロセスの持ち主だからである。

## 5. 呼び手の側 (RAG-System) が持つチャットのコード

ハーネスが AI-Router にあっても、RAG-System の `src/ai_chat` と `src/stores/ai_chat_store` は 15,188 行ある。

- 呼び手のツール: `fs_helpers.rs` 1,849・`fs_host.rs` 1,290・`operations.rs` 966・`tools.rs` 879・`edit_match.rs` 712・`safety.rs` 676・`grep_tool.rs` 471
- 会話の保存: `persistence.rs` 1,177
- ターンの中継と画面: `router_turn.rs` 843・`router_cards.rs` 199・`router_screen.rs` 290・`live_turns.rs` 266
- 添付: `uploads.rs` 629・`attachments.rs` 592

どこにハーネスを置いても、この大半 (ツール・保存・添付) は RAG-System に残る。

## 6. ほかの組み込み先の言語

利用者は、どのアプリに組み込むかをまだ挙げていない。手元 (`~/Desktop`) のほかのリポジトリは Python (DiscordMCP・SarashinaAPIWrapper) と TypeScript (chibatech-student-resource-center-mcp) で、Rust のものは無い。ハーネスは Rust である。今のターン API は HTTP+SSE なので、言語を選ばない。
