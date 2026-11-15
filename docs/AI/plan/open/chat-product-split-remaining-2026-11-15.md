# チャットを分ける方針: 残り (2026-11-15)

元の方針 (済んだ段・設計・決めたこと): [chat-product-split-2026-11-07.md](../done/chat-product-split-2026-11-07.md)。2026-11-15 に、V1 を除く全部の段が ✅ になったので、元の文書を `done/` に移し、残りの V1 だけをここに分けた。コードのコメントが指す設計は元の文書に残る。
実行するエージェントへのプロンプト (タスク T-V1): [ai-chat-split-prompts-2026-11-07.md](ai-chat-split-prompts-2026-11-07.md)。前回の見直し: [ai-router-security-review-2026-11-01.md](../../research/done/ai-router-security-review-2026-11-01.md)。
✅ は、検証が通ってから付ける。

## 進捗表

| 番号 | 内容 | 先に要る | 状態 |
| --- | --- | --- | --- |
| V1 | 両方のプロダクト (AI-Router と ai-chat) のセキュリティの見直しを回し直す。読むだけの子が調べ、結果を各リポジトリの `research/open/` に書き、直しは別の子が行う。次を含む: (i) AI-Router の関門-4 (変えた範囲の見直しの再実行。[ai-router-security-fixes-remaining-2026-11-02.md](ai-router-security-fixes-remaining-2026-11-02.md)) (ii) **C2b と C3 の注記・A3・B1・K2・C4・C5・C6 の注記**: 元の文書の V1 の行の「内容」にある (MCP の結果が `confirm_reads` の行でも読み取りのカードにならない扱い・yt-dlp の「常に許可」の鍵・道具の一時の置き場・短いトークンの鍵の元の秘密・`chat.db` の守りほか)。元の文書の V1 の行を読む (iii) AI-Router の `GET /v1/jobs` の `has_more` (100 件を超えても `false`。`router/src/job_api.rs`。V1b の範囲の外) (iv) A3 で変えた変換の子・ユニットの封じ込めの見直し | A3・I1 (済み) | **未。2026-11-15 利用者の指示: この段は自動では実行しない** (Opus を使う安全の最終再点検は、利用者が頼むまで起こさない。各段の ★ のレビューは今までどおり)。V1a・V1b (AI-Router の置き場と入力の道の直し) は済み: 記録 [chat-product-split-v1a-2026-11-08.md](../../prs/chat-product-split-v1a-2026-11-08.md)・[chat-product-split-v1b-2026-11-08.md](../../prs/chat-product-split-v1b-2026-11-08.md) |
