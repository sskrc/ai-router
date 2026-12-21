# 互換のチャット API は、書いている呼び出しの断片を捨てていた (2026-12-21)

RAG-System のチャットで、`write_file` やデザインの道具 (`design_create`・`design_update`) を書いている間の「N 行」が出ない
(利用者の報告、2026-12-21)。RAG-System の側の調査は `chat-tool-drafts-router-2026-12-21.md` (research)。方針は
[tool-draft-events-2026-12-21.md](../../plan/open/tool-draft-events-2026-12-21.md) (plan)。

## 見たこと

- RAG-System のハーネスは AI-Router の `POST /v1/messages` を Anthropic の形で呼び、下書きにする道具に
  `eager_input_streaming: true` を付けている (`llm_wire::anthropic_compat::build_chat_body_with`)。
- AI-Router は要求の道具を OpenAI の形に読み替えるとき (`anthropic_wire::parse`)、`eager_input_streaming` を読まずに捨てていた。
- 行を呼ぶ `LlmClient` には `with_drafted` を付けていなかった。行の答えの読み手 (`StreamAccumulator`) は引数の断片を
  受けても `ToolDraft` を作らず、`Forward` (`ReplySink`) にも `tool_draft` が無かった。
- 流れの書き手 (`anthropic_wire::Stream::calls`) は、段の答えが全部そろってから、呼び出しを `content_block_start`・
  `input_json_delta` 1 つ (引数の全部)・`content_block_stop` で出す。
- このため、呼び手が受ける引数は段の終わりに 1 回だけで、書いている途中の行数は出せなかった。チャットが行のモデルを
  直接呼んでいた頃 (RAG-System の `chat-features-2026-10-22.md` の B) は出ていたが、チャットが AI-Router を通るようになってから
  出なくなった。

## 引数の断片をそのまま流さない理由

- 呼び出しの id は、答えを読み終えてから決める (`chat_request::call_id`)。
- 引数は読み終えてから JSON の値として整え、書き直して出す。行の断片をつないだ文字列とは同じにならないことがある。
- 署名する行の考えは、段の答えが全部そろってから閉じる (`close_step`)。
- `web_search` の呼び出しは `server_tool_use` に書き替える。
