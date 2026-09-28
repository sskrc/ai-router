# AI チャットの履歴はクライアントに 1 本しかない (2026-09-23)

調査だけ。直し方は [ai-chat-multi-session-2026-09-23.md](../../plan/done/ai-chat-multi-session-2026-09-23.md)。

**ここに書いた状態は、2026-09-23 の段 1〜4 で直した** (会話の正はサーバーの SQLite になった。記録は [ai-chat-multi-session-2026-09-23.md](../../prs/ai-chat-multi-session-2026-09-23.md))。
下の「今どこに何が置いてあるか」は、直す前の状態の記録。
まだ効いている事実 (7 の承認待ちがプロセス内のメモリにあること、4 の履歴を件数で選んでいること) は、
[ai-chat-session-storage-remaining-2026-09-28.md](../open/ai-chat-session-storage-remaining-2026-09-28.md) に移した (2026-09-28)。

## 今どこに何が置いてあるか

| 置き場 | 持っているもの | 寿命 |
| --- | --- | --- |
| IndexedDB `rag-ai-chat` / store `chat-history` / key **`'default'`** | 会話 1 本の全文 (JSON 文字列) | そのブラウザのそのプロファイル |
| `POST /ai/chat` の `history` フィールド | **直近 8 件の `{role, content}` だけ** | そのターンだけ |
| サーバー | **何も持たない** (`ChatSessionState` はターンが終われば落ちる) | ターン |
| `safety.rs` のプロセス内 HashMap | 承認待ち operation (TTL 6h・最大 1000) | プロセス |

- 保存の入口は [`utils/chatHistoryStorage.ts`](../../../../apps/frontend-web/src/utils/chatHistoryStorage.ts#L11)。
  キーは `HISTORY_KEY = 'default'` の 1 つだけで、ここが「1 セッションしかない」の正体。
  元は cookie 分割で、ヘッダが 8KB を超えて Collabora が固まったので IndexedDB に移した経緯がファイル先頭にある。
- 何を残すかを決めているのは [`AIChat/chatHistoryPersistence.ts`](../../../../apps/frontend-web/src/components/AIChat/chatHistoryPersistence.ts) (398 行)。
  メッセージ・tool trace・添付を切り詰める純関数の束で、`aggressive` の 2 段構え。
- 書き出しは 120ms デバウンス、読み込みはマウント時の 1 回
  ([`AIChat.tsx`](../../../../apps/frontend-web/src/components/AIChat/AIChat.tsx#L302))。
- サーバーが履歴に触るのは [`runtime.rs`](../../../../apps/backend-rs/src/ai_chat/runtime.rs#L36) の
  `.rev().take(8).rev()` だけ。フロント側も送る前に `.slice(-8)` している
  ([`AIChat.tsx`](../../../../apps/frontend-web/src/components/AIChat/AIChat.tsx#L1506))。

## ここから出ていること

1. **会話は常に 1 本**。key が固定なので、新しい話題を始める = 前の会話を消す (`handleClearConversation`)。
2. **マウント点 2 つが同じ 1 本を共有している**。タブの `ChatInterface`
   ([`PrivateAppShell.tsx:241`](../../../../apps/frontend-web/src/PrivateAppShell.tsx#L241)) と、
   プレビュー内の Ctrl+L サイドパネル
   ([`FullPreviewOverlay.tsx:2029`](../../../../apps/frontend-web/src/components/FileExplorer/FullPreviewOverlay.tsx#L2029))。
   片方で消すともう片方も消える。ファイルを見ながらの質問と、普段の会話が同じ 1 本に混ざる。
3. **端末を跨がない**。IndexedDB はブラウザ単位なので、PC とモバイルアプリ (WebView) で別物になる。
   サーバーには何も残らないので、ログを追えるのは `AI_CHAT_TRACE_*` を入れているときだけ。
4. **モデルから見える過去が薄い**。送っているのは直近 8 件の `role` + `content` だけで、
   前のターンの tool 結果・添付・thinking は落ちる。UI には出ているのにモデルは知らない、というずれが常にある。
   [chat-prompt-fixed-overhead-2026-09-22.md](../open/chat-prompt-fixed-overhead-2026-09-22.md) の実測で固定費が 5,951 トークンなので、
   32k の窓に対して履歴 8 件という上限は「窓が狭いから」ではなく、単に送る材料が手元にないから。
5. **添付の実体がブラウザに溜まる**。data URL のまま 1 件 20MB・合計 64MB まで保存する
   ([`chatAttachments.ts:55`](../../../../apps/frontend-web/src/components/AIChat/chatAttachments.ts#L55))。
   溢れたら古いメッセージから捨て、それでも入らなければ payload を落として metadata だけにする。
   復元のたびに全部 JSON.parse してメモリに載る。
6. **生成中に閉じると答えが消える**。`chat` は `tokio::spawn` で回っていて `let _ = tx.send(..)` なので、
   クライアントが切れてもループは最後まで走る。ただし結果の置き場がないので、戻っても何も無い。
7. **復元した承認待ちカードは押せない**。pending store はプロセス内メモリ
   ([`safety.rs:23`](../../../../apps/backend-rs/src/ai_chat/safety.rs#L23))。
   バックエンドを再起動すると `execute_operation` が 409 を返す。
8. **モデルと権限がブラウザ全体の設定**。`model_id` は localStorage `aiChat.modelId`、
   `permission_mode` は `aiChat.permissionMode`。会話ごとにモデルを変える、という他サービスにある形が取れない。

## サーバー側に既にある材料

`ChatSessionState` はターンの間、UI が描くものをすべて持っている — `tool_trace` / `sources` /
`presented_files` / `todos` / `final_answer` / `final_context` / `context_usage`
([`mod.rs`](../../../../apps/backend-rs/src/ai_chat/mod.rs#L356))。
`send_metadata_and_done` でまとめて 1 イベントに詰めて捨てているだけなので、**書き出す先さえあれば
クライアントに sanitize させる必要はない**。添付から作った本文 (`effective_prompt`) も同じ場所にある。

DB 側も足りている。`Database` 1 本 + `writer()` + `begin_write(IMMEDIATE)` の規約
([`stores/db.rs`](../../../../apps/backend-rs/src/stores/db.rs))、`photo_albums` という
`owner_uid` 付き CRUD の前例、`derivative_dirs(kind)` というプール配下にバイト列を置く仕組み。

## 数字

| | |
| --- | --- |
| `AIChat.tsx` | 3,365 行 |
| `chatHistoryPersistence.ts` | 398 行 (サーバーが書くようになれば要らなくなる) |
| `ai_chat/` 全体 | 19,257 行 |
| サーバーに渡る履歴 | 直近 8 件 × (role, content) |
| 1 ターンの固定費 | 5,951 トークン (システム 1,750 + tool 定義 4,201) |
