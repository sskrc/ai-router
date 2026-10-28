# Anthropic の行は、tool_search でツールを読み込んだ次の呼び出しで 400 になる (2026-10-28)

dev のチャットで、`claude-opus-5-5 @ cloud` の行が次のエラーで止まった。原因を調べた。

方針は [anthropic-thinking-signature-tool-search-2026-10-28.md](../../plan/done/anthropic-thinking-signature-tool-search-2026-10-28.md)、
修正の記録は [prs/anthropic-thinking-signature-tool-search-2026-10-28.md](../../prs/anthropic-thinking-signature-tool-search-2026-10-28.md) (10-28 に全部入った)。

```
anthropic chat failed for claude-opus-5-5: HTTP 400 Bad Request: messages.1.content.0:
Invalid signature in thinking block. The block is bound to a different conversation.
Remove the block, or set thinking.block_binding.prefix_mismatch_behavior to "drop_block".
That setting requires the thinking-binding-controls-2026-08-01 value in the anthropic-beta header.
The tools list differs from the one this block was created with.
```

## 何が起きたか

- 会話 `3953873b-…` の 1 ターン目 (17:17 JST)。利用者は「Gemma4 を呼び出して何か会話をしてください」と頼んだ。
- 段 1: モデルは思考して、`tool_search` (query: `Gemma LLM 呼び出し 会話`) を呼んだ。
  `task` と `run_code` などの定義が読み込まれた (`ai_chat_messages.tool_trace` の `tool_result`)。
- 段 2: 段 1 の返事を、思考のブロックと署名ごと送り返した。ただし `tools` の末尾には、読み込んだ定義が増えている。
  API はこの署名を「作られたときと tools の一覧が違う」として断った。`messages.1` は段 1 の assistant で、`content.0` はその思考のブロック。

## なぜ一覧が変わるのか

ターンの中で、次の 2 つが別々に作られ、組み合わせては試されていない。

- **ツールの一覧はターンの中で増える** (`apps/backend-rs/src/ai_chat/tool_set.rs`、chat-tool-search-2026-10-24.md)。
  - `tool_search` が当たったとき (`ToolSet::search`) と、まだ読み込んでいないツールを名前で直接呼んだとき (`ToolSet::check`) に、
    `ToolSet::load` が定義を `schema` の末尾に足す。
  - 各段の要求の `tools` は、その時点の `self.tools.schema()` (`agent_step.rs`)。
  - 末尾に足すのは、前方一致で効くプロンプトのキャッシュを保つため。キャッシュには効くが、署名は一覧全体に結び付く。
- **思考のブロックは、同じターンの中で署名ごと送り返す** (chat-thinking-backend-2026-10-23.md)。
  - `prompt.rs` の `assistant_message_from_reply` が `wire_blocks` を assistant の発言に付ける。
  - `anthropic_compat.rs` の `convert_messages` が、それを来たままの形で `messages` に戻す。
  - 別のターンには持ち越さない (保存しない)。だから壊れるのは、ツールを読み込んだターンの中だけ。

## 送り直しが、かえって行の思考を止めた

- `thinking.rs` の `refusal_names_thinking` は「HTTP 4xx で、本文に think・reasoning・effort のどれかがある」を、
  思考の指定を断られたと見なす。このエラー文には `thinking` があるので当てはまる。
- `llm.rs` の送り直しの輪は、次のとおり 3 回送った。dev のジャーナルに 2 行の WARN がある (17:17:42 JST)。
  1. 深さ `low` 付き → 400 → `refuse_level`: この行には `low` をもう送らない。
  2. 深さなしの思考 → 400 → `refuse_thinking`: この行には思考をもう送らない。
  3. 思考の指定なし (`Unsent`) → 400 → エラーを画面に返した。
- 3 回目も落ちたのは、`messages` に段 1 の署名付きブロックが残ったままだから。思考の指定を外しても、一覧の違いは変わらない。
- 2 つの「もう送らない」は `ModelCatalog` のメモリに持つ。fs のプロセスを再起動するまで、この行は思考しない。

## 影響の範囲

- 思考が ON の Anthropic の行すべて (dev では `claude-opus-5-5 @ cloud` と `claude-haiku-5-5 @ claude`)。
- 会話の本体だけでなく、`task` の子も同じ `ToolSet` を使う。子の中でツールを読み込んでも同じことが起きるはず (試していない)。
- Ollama と OpenAI 互換の行は `wire_blocks` を送らない (`llm.rs` で外す)。だから起きない。
- 承認の後の続きのターンは、保存した履歴から組む。履歴には `wire_blocks` が無い。だから起きない。

## 確かめていないこと

- 段 1 で思考せずに `tool_search` を呼んだ場合。思考のブロックが無いので、断られないはず。
- エラー文が挙げる `thinking.block_binding.prefix_mismatch_behavior` と、beta の値 `thinking-binding-controls-2026-08-01` の実際の挙動。
