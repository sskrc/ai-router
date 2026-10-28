# チャットの使い勝手の指摘 8 件 (2026-10-29)

ユーザーの指摘 (スクリーンショット 2 枚付き) を、コードで原因まで追った。この文書は事実だけを書く。直し方は [chat-ui-feedback-2026-10-29.md](../../plan/done/chat-ui-feedback-2026-10-29.md) (plan)。

**6 を除いて直した** ([prs/chat-ui-feedback-2026-10-29.md](../../prs/chat-ui-feedback-2026-10-29.md))。6 (会話のファイルをまとめる案) と、検証の途中で見つけた答えの追従の不具合は [chat-ui-feedback-remaining-2026-10-29.md](../open/chat-ui-feedback-remaining-2026-10-29.md) に分けた。

## 1. 答えている間は、モデルと思考の深さを変えられない

- 入力欄の `ChatModelMenu` に `disabled={loading}` が渡っていて、ターンの間はチップごと押せない (`ChatComposer.tsx`)。音声会話の `VoiceCallView.tsx` も同じ。
- 止める理由はサーバーに無い。`POST /ai/chat` は毎回 `model_id`・`thinking`・`thinking_level` を本体に入れ (`useChatThread.ts` の `chatRequestBody`、送る瞬間の `agent.current()` を読む)、走っているターンは自分の要求の値で答える。会話のモデルを書く `PATCH /ai/chat/sessions/:id` も、ターンの有無を見ない (`api/ai_chat.rs` の `update_session`)。ターンの終わりの記録 (`persistence.rs`) は会話のモデルを書かない。
- 承認の続きのターンは、押した時点のモデルを持つ (`operationOrigin`)。

## 2. コンテキストのゲージが、答え終わるまで出ない

- ゲージは `context` イベントで描く。サーバーは各段のモデルの返事が**終わってから**、返事に付いた使用量を送る (`agent_step.rs`、`reply.usage`)。使用量は、どの API も流れの最後に来る形で読んでいる (`openai_compat.rs` は `stream_options.include_usage` の最後の塊、Ollama は `done` の `prompt_eval_count`)。
- Anthropic は、流れの最初の `message_start` に読んだ量 (`usage.input_tokens`) が入っている。`anthropic_compat.rs` はそれを受け取って持っておき、最後に返事へ付けるだけで、途中では誰にも渡さない。
- 窓の大きさ (`context_length`) は、段の前に分かっている (`LlmClient` の `facts`: 行の設定・Ollama の `show`・llama-server の `props`・Anthropic のモデル情報)。分からないのは読んだ量だけ。
- 画面はゲージの値をターンの後も持ち越す (`useChatThread.ts` の `contextUsage`)。開き直した会話は `last_prompt_tokens` から描く。だから「出ない」のは、新しい会話の最初の答えの間と、道具を使わない 1 段の答えの間 (ずっと前の値のまま)。

## 3. 接続が切れると、もう一度承認を求められる

2 つある。

1. **「常に許可」が、ページのメモリにしか無い。** `useChatAgentSettings.ts` の `autoApproveKindsRef` (`Set`) で、コメントも「for this page session only」。接続が切れてページを読み直す (スマホでタブが落とされて戻る、を含む) と空になり、同じ種類の操作でまたカードが出る。行の入った鍵 (読み取り・検索・委任、SD-73) は、会話かモデルが替わると `dropRowScopedKeys` で消す。読み直しでは最初の描画で会話が `null` から決まるので、残っていても消える作り。
2. **カードの「実行」の結果が、会話の記録に残らない。** [chat-generation-blocking-and-display-remaining-2026-10-28.md](chat-generation-blocking-and-display-remaining-2026-10-28.md) の 1 と同じ。結果は画面の状態にだけ入り (`useOperationApprovals.ts`)、記録の `tool_trace` のカードは `pending_operation` を持ったまま。読み直すとカードが「実行確認が必要です」に戻り、押すとサーバーの確認待ちの表にはもう無いので 409。却下も同じ。サーバーは実行を `run_operation` (`runtime.rs`)、却下を続きのターンの `operation_followup` (`followup.rs`) で知っているが、どちらも記録を書き換えない。続きのターンは同じ assistant の行に足すが、`merge_with_existing` は配列をつなぐだけで前のカードに触れない。
   - 確認待ちの表 (`ai_chat_pending_operations`) は会話の id を持つが、`take_pending_operation` はそれを返さない。実行に失敗して戻すとき (`restore_pending_operation`) は会話との結び付きが失われる (コメントに「実行の時点では分からない」)。

## 4. 思考の深さを変えると、入力欄の下の並びがずれる

- モデルのチップは、モデル名の後ろに深さの語 (「低」「中」「高」「最大」「オフ」など、`chat.thinking.efforts.*`) を出す (`ChatModelMenu.tsx` の `chipEffort`)。語の幅が違うので、深さを変えるとチップの幅が変わり、左のゲージ・許可のチップ・ボタンが動く。カード (`.card`) は 260px 固定で、動くのはチップだけ。

## 5. 「AIのできること」がスクロールできず、空の会話の文が入力欄と重なる

- 「AIのできること」(`ChatHeader.tsx` の `capabilityGuide`) は、見出しと会話の間に置いた枠で、高さの上限もスクロールも無い。ページは `overflow: hidden` の縦の flex なので、項目が多い (道具が 11 種) とスマホでは会話の欄を押しつぶし、下は切れる。
- 空の会話の表示 (`ChatThreadView.tsx` の `emptyState`) は `position: absolute; inset: 0` で、入力欄を含む会話の欄**全体**の中央に置く。欄が低いと中央が入力欄の上端にかかり、文が入力欄と重なる (1 枚目のスクリーンショット)。

## 6. 周りの AI が作ったものと、チャットに上げたものを 1 つにまとめる案

[chat-ui-feedback-remaining-2026-10-29.md](../open/chat-ui-feedback-remaining-2026-10-29.md) に分けた (ユーザーの判断待ち)。

## 7. Web 検索の画像の格子が、空の枠だけになる

- `web_search` は、一般の検索でも画像の検索をもう 1 回して、画像の結果を 12 件まで返す (`searxng.rs`)。呼び出しの行の下に、その格子を常に出す (`ToolTraceView.tsx` の `renderSearchImages`)。
- 画面は、外のサーバーの画像を読まない (`chatImagePolicy.ts` の `isChatImageSrc`、SC-52: 検索や MCP が名指しした任意の URL を、押さずに読んでいた)。チャットの添付だけを描く。検索のサムネイルは外の URL なので、全部が `ImageIcon` の空の枠になる (2 枚目のスクリーンショット)。押すと元のページが開くだけ。
- サーバーには、公開の Web だけに出る取得の道 (`Clients::egress`、`egress_proxy.rs` の `is_public_address`) と、受け取った画像を変換用の利用者の ImageMagick で作り直す道 (`ai_chat/image_copy.rs`、SC-25) がある。検索はターンの記録 (`TurnRecord`) を受け取っておらず (`tools.rs` の呼び出し)、添付は作れない。

## 8. チャット欄の画像・動画を落とすボタンが無い

- 添付・生成物・ジョブの出力は `MessageAttachments.tsx` が描く。画像は押すと拡大 (`ZoomableImage`)、動画は `<video controls>`、音声は `MiniAudioPlayer`。どれにもダウンロードのボタンは無い。動画はブラウザの既定のメニューに「ダウンロード」がある場合もあるが、スマホでは出ないことが多い。
- 添付の URL は同じオリジン (`/api/fs/ai/chat/attachments/:id`、ジョブの出力は `/api/fs/files/:uuid`) なので、`<a download>` で名前を付けて落とせる。
