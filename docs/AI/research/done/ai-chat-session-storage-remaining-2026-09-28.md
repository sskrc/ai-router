# AI チャットの会話の保存 — 段 1〜4 のあとに残っている事実 (2026-09-28)

調査だけ。直し方は [ai-chat-multi-session-remaining-2026-09-28.md](../../plan/done/ai-chat-multi-session-remaining-2026-09-28.md)。

**2 つとも 2026-09-28 に直した。** 承認待ちは SQLite の `ai_chat_pending_operations` に置くようになり、再起動をまたいでカードを押せる。
履歴は、窓の半分から固定分を引いた残りに入るだけ積むようになった。固定費は測り直すと 7,541 トークン (窓 32,768) だった。下は直す前の記録。

元の調査 [ai-chat-session-storage-2026-09-23.md](../done/ai-chat-session-storage-2026-09-23.md) の 8 つの事実のうち 6 つは、
2026-09-23 に会話の正をサーバーに移して直した。ここには、まだ効いている 2 つだけを移した。2026-09-28 にコードで確かめた。

## 承認待ちの operation はプロセス内のメモリにある (元の 7)

- pending store は `ai_chat/safety.rs` の `HashMap` のまま。上限 1,000 件 (`MAX_PENDING_OPERATIONS`)、
  寿命は `AI_PENDING_OPERATION_TTL_SECS` (既定 6 時間)。
- 記録に持つのは operation・uid・created_at で、session_id を持たない。
- バックエンドを再起動すると、会話は DB から戻るが、その中の承認カードを押すと operation が見つからない。

## モデルに渡す履歴は件数で選んでいる (元の 4)

- 履歴は DB から組むようになった。user の行は添付を畳み込んだ本文 (`model_content`) が渡るようになった。
  ただし渡すのは本文だけで、前のターンの tool の結果と thinking は今も渡さない (元の「UI には出ているのにモデルは知らない」の一部)。
- ただし選び方は、今も `AI_CHAT_HISTORY_MESSAGES` (既定 8) 件を `LIMIT` で取るだけ (`stores/ai_chat_store.rs` の `history_for_prompt`)。
- 1 ターンの固定費 5,951 トークン ([chat-prompt-fixed-overhead-2026-09-22.md](../open/chat-prompt-fixed-overhead-2026-09-22.md)) は 2026-09-22 の値。
  その後に run_code (09-24)・メディア (09-25)・create_directory (09-27) のツールが増えた。今の値は測っていない。
