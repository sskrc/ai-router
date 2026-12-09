# 流れる推論を黙っている時間で区切り、行の失敗を種類で言う (2026-12-09)

調査は research `stream-whole-timeout-2026-12-09.md`、変えたものは prs `stream-whole-timeout-2026-12-09.md`。RAG-System の側の方針は、向こうの
`chat-upstream-errors-2026-12-09.md` (plan)。そちらのチャットは、一時的な失敗の段を 10 回までやり直す
(利用者の指示)。繰り返すのは呼び手の 1 か所だけにし、ルーターの中では繰り返さない (10×10 にしないため)。

## 段

| # | 段 | 状態 |
| --- | --- | --- |
| A1 | `llm-wire`: 流れる呼び出し (OpenAI 互換・Anthropic・Ollama) を、全体の時間でなく `INFERENCE_STREAM_IDLE` (600 秒、1 バイトごとに数え直す) で区切る。流れない呼び出しは今のまま全体 600 秒。`LlmClient::with_stream_idle` で変えられる | ✅ 12-09 試験 `a_stream_is_given_up_by_its_silence_not_by_its_length` (3 系統。1.2 秒流れ続ける答えは 300 ms の上限で切れず、黙ると切れる) |
| A2 | `llm-wire`: `LlmClient::chat` の失敗を `ChatError { said, failure }` に (`Refused`・`Silent`・`Broken`)。ルーター: `upstream_refused`・`upstream_silent`・`upstream_error` を答えの頭と流れの中の両方で言う。API の文書 | ✅ 12-09 試験 `a_refused_request_is_upstream_refused_whole_and_streamed`・workspace の試験すべて・clippy |
| A3 | Release `v0.11.1`。ai-router-dev に入れる | ✅ 12-09 Release を上げ、ai-router-dev は `0.11.1` で動いている (prs `stream-whole-timeout-2026-12-09.md`) |
