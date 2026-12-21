# 書いている呼び出しの量を `ai_router_tool_draft` で知らせる (2026-12-21)

調査は `tool-draft-events-2026-12-21.md` (research)、方針は `tool-draft-events-2026-12-21.md` (plan)。
RAG-System のチャットで、ファイルやデザインを書いている間の「N 行」を出すため。

## 変えたもの

- **`ai_router_client::extensions`**: `TOOL_DRAFT_EVENT` (`"ai_router_tool_draft"`) と `Draft { index, tool, target, lines, bytes }`。
  `Draft::data` が出来事の JSON を書き、`Draft::of` が読む。
- **`chat_request`**: `ChatRequest::drafted` (Anthropic の形の要求で `eager_input_streaming: true` の道具)。
  `StreamWriter::draft` (既定は何も書かない。OpenAI の形はこのまま)。
- **`anthropic_wire`**: 道具を読むときに `eager_input_streaming` を見て `drafted` に入れる。`Stream::draft` は `event: ai_router_tool_draft`。
- **`completion`**: 行の `LlmClient` に `with_drafted` を付ける。Anthropic の行には同じ道具に `eager_input_streaming` が付いて送られる。
  `Forward` は `tool_draft` を `DraftThrottle` で間引いて `Piece::Draft` にし、流れの書き手へ渡す。
- 文書: `docs/ai-router.md` の「拡張の見出し」と `docs/api/reference.md` の流れの説明。

## 確かめたこと

- 新しい試験 `a_call_asked_to_be_drafted_is_told_as_it_is_written` (`completion/tests.rs`): OpenAI の行と Anthropic の行の両方で、
  断片で流れる呼び出しの知らせが `tool_use` の `content_block_start` より先に出る。知らせに引数は入らない。呼び出しそのものは前と同じ。
  印の無い道具と、OpenAI の形の要求には出ない。
- `a_draft_is_read_back_as_it_was_written` (`extensions.rs`): `Draft::data` を `Draft::of` で読み戻せる。`Wait::of` とは混ざらない。
- `cargo test --workspace` (router 557・llm-wire 440 ほか) と `cargo clippy --workspace --all-targets -- -D warnings` が通った。

## 残り

- 本物の行 (dev の llama-server) が引数を断片で流すかは、まだ見ていない。断片で流さない行では、知らせは出ないか、終わりに 1 回だけになる。
