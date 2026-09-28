# AI チャットの回答本文をストリームする — 実装記録 (2026-09-28)

調査: [research/done/ai-chat-answer-not-streamed-2026-09-28.md](../research/done/ai-chat-answer-not-streamed-2026-09-28.md) /
方針: [plan/done/ai-chat-answer-streaming-2026-09-28.md](../plan/done/ai-chat-answer-streaming-2026-09-28.md) /
利用者向け: `docs/AI_Chat.md` の差し戻しの節。

## 何を変えたか

ツールが有効なとき (実運用では常に) 本文をステップの終わりまで溜め、最後に `token` でまとめて送っていた。
これを、届いたそばから本文欄に流し、「回答ではなかった」と決まったステップの分だけ後から外す形にした。

### SSE イベント

| イベント | 意味 |
| --- | --- |
| `draft_token` (`content`, `step`) 新規 | モデルが書いた本文の断片。フロントは本文欄に追記し、そのステップの書き始めの位置を覚える |
| `assistant_text` (`content`, `step`, `discarded?`) 意味を追加 | そのステップの本文は回答ではなかった。フロントは同じ `step` の仮の本文を本文欄から外し、空白でなければトレースにブロックを足す |
| `token` | エラー文と最大ステップ到達の通知だけ。最終回答の送り直しには使わない |

`assistant_text` を送るのは 4 か所。

- ツール呼び出し付きのステップ (従来からある途中の独り言。本文が空白だけでも、外すために送る)
- 差し戻し 3 種: `discarded` = `retryable_error` / `unfinished_work` / `generic_reply`。消さずにトレースに残す
- `chat_once` が失敗したとき: 空の `content` で送り、途中まで流れた本文を外す (保存される行はエラー文だけなので、
  画面もそれに合わせる)

空白でない `assistant_text` は `ctx.tool_trace` にも積むので、読み込み直しても差し戻した返事が残る。

### バックエンド

- `ai_chat/events.rs`: `step_chunk_event` (`thinking` / `draft_token` の共通形)。
- `ai_chat/provider.rs` `ollama.rs` `openai.rs`: 本文の断片を `draft_token` (`step` 付き) で送る。引数
  `thinking_step` を `step` に改名 (本文にも使うため)。`AssistantReply.content_chunks` は読む所が無くなったので削除。
- `ai_chat/openai.rs`: `StreamAccumulator::finish` は、改行の前で切れた最後の SSE 行を反映するが、そのイベントは
  返さない。送った長さを数えておき、`finish` 後に `reply.content` の残りを `draft_token` で送る
  (今は溜めた断片を送り直していたので欠けなかったが、流すだけにすると最後の断片が画面から消える)。
- `ai_chat/runtime.rs`: `stream_model_text = !tools_enabled` をやめ、常に `content_tx` を渡す。最終回答の
  送り直しを削除。`take_back_draft` で上の 4 か所の `assistant_text` を送る。

### フロントエンド

- `AIChat/chatMessages.ts`: `StreamedAnswer` (`content` と、今のステップの書き始め `draft`)、`appendDraftToken`、
  `takeBackDraft` (外すものが無ければ同じオブジェクトを返す)。
- `AIChat/AIChat.tsx`: `fullContentRef` (文字列) を `answerRef` (`StreamedAnswer`) に置き換え。`draft_token` と
  `token` は本文欄に追記、`assistant_text` は仮の本文を外してからトレースに足す。承認後の続き
  (`suppressUserBubble`) は既存の回答 + 改行から始まるので、外しても既存の回答は残る。
- 差し戻した返事のブロックは点線の枠にし、先頭に理由を 1 行出す (`chat.discardedReply.*`、ja / en)。
- `AIChat/chatTypes.ts`: `ToolTraceItem.discarded`。

## 検証

- `cargo build --release --bin fs` 警告なし。`cargo test --lib -- ai_chat common::openai_compat` 134 件通過。
- `tsc -p tsconfig.app.json --noEmit` 通過、eslint はエラー 0 (警告は既存の `any` のみ)、vitest 全 879 件通過
  (`chatMessages.test.ts` に下書きの 4 件を追加)。
- dev (gemma4 / Ollama) に 1 ターンずつ送り、イベント順を記録した後にセッションを削除した。
  - todo_write を 2 回呼んだ後の最終回答: `draft_token` 81 個が 23.6〜25.0 秒に分かれて届き、`token` の送り直しは無い。
    保存された本文は流れたものと同じ。
  - 「一文書いてから todo_write」: ステップ 1 の本文が `draft_token` → `tool_start` の直前に `assistant_text`
    (外す)。ステップ 2 で todo が未完了のまま「完了」と答え、`assistant_text discarded=unfinished_work`。
    最後のステップの「完了」が回答になり、保存されたトレースに両方の `assistant_text` が残った。
- 画面: headless Chrome で dev の実アプリを開き、`/api/*` は CDP で手元が応答、`POST ai/chat` はページ内の
  `fetch` 差し替えで台本の SSE を遅延付きで流した (dev には何も書かない)。ステップ 1 の本文が本文欄に流れ、
  外された後はツールカードの上のブロックに移ること、差し戻しの点線枠と理由、最終回答の表が流れる途中の表示を、
  light / dark で確認した。
