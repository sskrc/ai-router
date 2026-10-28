# Anthropic の思考のブロックは、作られたときの tools の下でだけ送り返す (2026-10-28)

調査は [anthropic-thinking-signature-tool-search-2026-10-28.md](../../research/done/anthropic-thinking-signature-tool-search-2026-10-28.md)。
修正の記録は [prs/anthropic-thinking-signature-tool-search-2026-10-28.md](../../prs/anthropic-thinking-signature-tool-search-2026-10-28.md)。

利用者の指示 (10-28): 修正を行う。

## API の決まり (claude-api の資料から)

- 思考のブロックの署名は、それが作られた要求の前の部分 (top-level の `system`・`tools` の集合・それより前のメッセージ) に結び付く。
  前の部分が変わった後に送り返すと 400 になる (2026-08-31 以降に作られたアカウントでは既定)。
- 普通のツールを `tools` に足すのは書き換えになる。`defer_loading: true` のツールは、参照されるまでは照合の外。
- 思考のブロックは、前から続く並びとしてなら外してよい (古い順に)。真ん中だけを外すのは駄目。
  外したら、そのターンの後の要求でも外したままにする。本文とツール呼び出しは残す。
- `thinking.block_binding.prefix_mismatch_behavior: "drop_block"` (beta `thinking-binding-controls-2026-08-01`) は、
  最初に合わないブロックから**後ろを全部**落とす。しかも `adaptive` のときだけで、`disabled`・`between_tools` と一緒に送ると 400。
- 途中でツールを表に出す `tool_addition` (beta `mid-conversation-tool-changes-2026-07-01`) は、
  最初から `defer_loading: true` で宣言しておく形。対応は Opus 5/5.5/4.8・Fable・Mythos・Sonnet 5.5 だけで、Haiku 5.5 は一覧に無い。

## 決めたこと

- **思考のブロックは、作られたときと同じ `tools` の下でだけ送り返す。** 合わない発言からは `thinking`・`redacted_thinking` を外し、
  来たままの本文と `tool_use` は残す。
  - 返事を受けたとき、その要求の `tools` の指紋 (変換後の JSON の SHA-256) をブロックに添える。
  - 送るとき、今の `tools` の指紋と違う発言だけを外す。
  - ターンの中で一覧は増える一方 (`ToolSet::load` が末尾に足すだけ)。だから合わない発言は、いつもターンの前から続く並びになる。
    一度外れた発言は、後の要求でも外れたまま (指紋は戻らない)。API の決まりに合う。
  - 決まりは `anthropic_compat` の中だけに置く。ほかの系統と `ToolSet` は、この結び付きを知らなくてよい。
- **署名のエラーを「思考の指定を断られた」と取り違えない。** `refusal_names_thinking` は、本文に `signature` がある 4xx を外す。
  送り直しても直らないし、行の思考を止めてしまう。
- 失ったときに送り直す仕組みは作らない。ターンの中で前の部分を書き換えるのは tools の一覧が増えるところだけで、ほかは足すだけ (調査)。
  ほかに合わないことが起きたら、それは不具合なので、エラーのまま見せる。
- 採らなかったもの:
  - `drop_block`: 読み込んだ後の思考まで、毎回全部落ちる。`disabled`・`between_tools` では送れない。
  - `defer_loading` と `tool_addition`: beta で、対応するモデルが限られる。対応しないモデルには、結局ここで決めた外し方が要る。
  - Anthropic の行だけツールを全部最初から渡す: tool_search の作り (定義を読み込んで窓を空ける) を系統で分けることになる。
    1 段目の思考を残せる代わりに、毎回すべての定義と案内の文を送る (このコードはキャッシュを使っていない)。

## 進捗

| 段 | 内容 | 状態 |
| --- | --- | --- |
| 1 | `anthropic_compat`: 返事のブロックに要求の `tools` の指紋を添える (`bind_blocks`)。`convert_messages` は指紋が違う発言の思考を外す。模擬の試験 (同じ一覧なら残る・増えたら外れて本文と呼び出しは残る・後の発言の思考は残る) | ✅ |
| 2 | `refusal_names_thinking`: `signature` のある 4xx を思考の拒否と見なさない。今回の文言で試験。送り直しで行の思考を止めないことを `llm.rs` の模擬で確かめる | ✅ |
| 3 | `tool_set.rs` と `AssistantReply::wire_blocks` の説明を直す (キャッシュが「保たれる」の書き方・指紋) | ✅ |
| 4 | dev: release を作り直して再起動し、Opus の行で tool_search を呼ぶターンが最後まで通ることを確かめる | ✅ |
