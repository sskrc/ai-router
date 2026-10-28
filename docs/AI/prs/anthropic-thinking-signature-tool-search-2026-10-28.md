# Anthropic の思考のブロックを、作られたときの tools の下でだけ送り返す (2026-10-28)

調査は [anthropic-thinking-signature-tool-search-2026-10-28.md](../research/done/anthropic-thinking-signature-tool-search-2026-10-28.md)。
方針は [anthropic-thinking-signature-tool-search-2026-10-28.md](../plan/done/anthropic-thinking-signature-tool-search-2026-10-28.md)。

## 直したこと

Anthropic の行で、モデルが思考してから `tool_search` (または、まだ読み込んでいないツールを名前で呼ぶ) を使うと、次の段が 400 で止まっていた。
API は、思考のブロックの署名を、それが作られた要求の `tools` に結び付けて照らす。ところがターンの中で一覧が増えていた。
さらに、思考の指定を断られたときの送り直しがこの 400 を取り違え、行の思考と深さを、fs のプロセスが終わるまで止めていた。

## 何を変えたか

| 段 | 変えたこと | ファイル |
| --- | --- | --- |
| 1 | 返事のブロックに、その要求の `tools` の指紋を添える。送るとき、指紋が今の `tools` と違う発言からは `thinking`・`redacted_thinking` を外す | `core/src/anthropic_compat.rs`・`core/src/llm.rs` |
| 2 | 本文に `signature` のある 4xx は、思考の指定の拒否と見なさない | `core/src/thinking.rs` |
| 3 | 説明を直した (ツールの一覧のキャッシュの書き方・`wire_blocks` の中身) | `src/ai_chat/tool_set.rs`・`core/src/llm.rs`・`core/src/openai_compat.rs` |

### 思考のブロックと tools の指紋 (`anthropic_compat`)

- `bind_blocks(reply, body)`: 返事の `wire_blocks` を `{"tools": <指紋>, "content": [来たままのブロック]}` にする。
  指紋は、要求で送った `tools` (変換後) の JSON の SHA-256。`llm.rs` の Anthropic の枝が、返事を受けたところで 1 回呼ぶ。
- `convert_messages(messages, tools)` は、今の要求の指紋を受ける。発言の指紋が同じなら、ブロックを来たまま送る。
  違えば思考のブロックだけを外し、本文と `tool_use` は来たままにする (`replayed_blocks`)。
- ターンの中で `ToolSet` の一覧は増える一方。だから外れるのは、いつもターンの前から続く発言で、一度外れたら後の要求でも外れたまま。
  API は、前から続く並びとしてなら思考を外してよいとしている。
- 決まりは `anthropic_compat` の中だけにある。`ToolSet` とほかの系統は、この結び付きを知らない。

### 送り直しの判定 (`thinking::refusal_names_thinking`)

- 4xx で、本文に think・reasoning・effort のどれかがあり、`signature` が無いときだけ、思考の指定を断られたと見なす。
- 署名の 400 は、思考の指定を外しても同じ要求で落ちる。だから送り直さず、そのまま呼び手のエラーにする。行の深さと思考は止めない。

## 確かめたこと

- 試験: `cargo test --workspace --lib` (fs 1529 件・rag-core 331 件) が通った。`cargo clippy --workspace --all-targets` の警告は、触っていないファイルの 2 件だけ。
  - `anthropic_compat::tests::a_thought_goes_back_only_under_the_tools_it_was_made_with`: 同じ一覧なら思考が残る。増えたら外れて、本文と呼び出しは残る。増えた後に作られた思考は残る。
  - `anthropic_compat::tests::thinking_blocks_go_back_with_their_signatures`: 指紋を添えた形で、署名の往復を確かめ直した。
  - `llm::tests::the_blocks_of_a_reply_go_back_to_anthropic_only`: `LlmClient` を通して、同じ一覧なら先頭が `thinking`、増えたら `tool_use`。
  - `llm::tests::a_refused_signature_leaves_the_rows_thinking_alone`: 署名の 400 は 1 回だけ送られ、行の深さと思考は止まらない。
  - `thinking::tests::a_refusal_about_thinking_is_a_4xx_naming_it`: 今回のエラー文は拒否と見なさない。
- dev (実物の API): release を作り直して再起動した。`claude-opus-5-5 @ cloud` の行で、深さ `high` のターンを流した。
  段 1 で思考し (thinking のイベント 4 回)、`tool_search` で `run_code` を読み込み、次の段と答えまで通った。
  ジャーナルに思考の拒否の WARN は出ていない。
  - 深さ `low` (この行の既定) の 2 回は、段 1 で思考しなかった。それでも `tool_search` → `run_code` → 答えまで通った。
    思考の筋を確かめるときは、要求に `thinking_level: "high"` を付け、考える必要のある頼みにする。

## 確かめていないこと

- Haiku 5.5 の行 (`claude-haiku-5-5 @ claude`) と、`task` の子の中で読み込む場合。どちらも同じ `anthropic_compat` を通るので、同じ扱いになるはず。
- `between_tools` の行 (Sonnet 5.5) で、ツールの合間の思考のブロックを外したときの挙動。
