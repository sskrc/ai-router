# AI チャットの回答本文をストリームする (2026-09-28)

調査: [research/done/ai-chat-answer-not-streamed-2026-09-28.md](../../research/done/ai-chat-answer-not-streamed-2026-09-28.md)
修正: [prs/ai-chat-answer-streaming-2026-09-28.md](../../prs/ai-chat-answer-streaming-2026-09-28.md)

## 方針

本文の断片は届いた順にそのまま本文欄へ流す。そのステップが「回答ではなかった」と決まったら、
流した分を本文欄から外してトレースへ移す。

- 仮の本文は新しいイベント `draft_token` (`content`, `step`) で送る。フロントは本文欄に追記し、
  どこからがそのステップの分かを覚えておく。
- 「回答ではなかった」は既存の `assistant_text` (`content`, `step`) で伝える。フロントは同じ `step` の
  仮の本文を本文欄から外し、トレースに `assistant_text` ブロックを足す。場合は 2 つ。
  - そのステップにツール呼び出しが付いた (今もある途中の独り言)
  - 差し戻しで捨てた。`discarded` に理由 (`retryable_error` / `unfinished_work` / `generic_reply`) を入れる。
    ユーザーの判断で**消さずにトレースに残す** (何が起きたか見えるように)。`ctx.tool_trace` にも積むので、
    読み込み直しても残る
- 最終回答は何も追加で送らない。流した仮の本文がそのまま回答になる。溜めた断片を最後に `token` で送り直す処理は消す。
- `token` はエラー文と最大ステップ到達の通知にだけ残す。
- ツール無しの経路も `draft_token` にそろえる (差し戻しが起きないので、仮の本文がそのまま回答になる)。
- 空白だけの本文は、本文欄から外すために `assistant_text` を送るが、トレースには積まない。

### 取りこぼしの穴

`common/openai_compat.rs` `StreamAccumulator::finish` は、改行で終わらずに切れた最後の SSE 行を反映するが、
そこで出たイベントは捨てている。今は溜めた `content_chunks` を送り直すので本文は欠けないが、流すだけに
すると最後の断片が画面から消える。`openai_chat_once` で送った長さを数え、`finish` 後の残りを送る。

### 見送ったもの

- 仮の本文をトレース側に流し、最終回答なら本文欄へ移す形。これだと最終回答が最後に一度動く。ユーザーが
  待っているのは最終回答の方なので、そちらを動かさない形にした。

## 段

| # | 内容 | 場所 | 状態 |
| --- | --- | --- | --- |
| 1 | 本文イベントを `draft_token` (`step` 付き) にする。`openai_chat_once` の取りこぼし対策。`AssistantReply.content_chunks` を消す | `ai_chat/{provider,ollama,openai,mod}.rs` | ✅ |
| 2 | ループは常に本文を流す。送り直しを消す。ツール呼び出し付きと差し戻しで `assistant_text` を送る | `ai_chat/runtime.rs` | ✅ |
| 3 | `draft_token` を本文欄へ流し、`assistant_text` で外す。純関数にしてテストを書く | `AIChat/{chatMessages.ts,AIChat.tsx,chatTypes.ts}`、`__tests__/chatMessages.test.ts` | ✅ |
| 4 | 差し戻した返事の表示 (理由の一行) | `AIChat.tsx`、`locales/{ja,en}` | ✅ |
| 5 | 検証: cargo build / test、tsc / eslint / vitest、dev で SSE のイベント順、実画面 | — | ✅ |
