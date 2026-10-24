# 長い会話を開く重さを減らした (段 A1・A2)

方針は [chat-features-2026-10-22.md](../plan/open/chat-features-2026-10-22.md) の A。測り方と修正前の値は [chat-history-weight-2026-10-23.md](../research/done/chat-history-weight-2026-10-23.md)。

## 何を変えたか

### バックエンド (A1)

| 変更 | 場所 |
| --- | --- |
| メッセージの行に `thinking_chars` (思考の全体の字数) と `thinking_tail` (最後の 1 行) を足した。保存のとき、先頭 32,000 字で切る前に作る。続きの答え (承認のあと) は、前の行の字数に足す | `stores/schema/metadata.sql`, `stores/ai_chat_store.rs`, `ai_chat/persistence.rs` |
| 会話を開く応答 `GET /api/fs/ai/chat/sessions/:id` は、画面に出る最後の 50 件だけ返す (`?before=<message id>&limit=` で前のページ。`has_more`)。hidden と system の行は返さない | `api/ai_chat_view.rs`, `AiChatStore::list_visible_page` |
| 応答のメッセージ (`MessageView`) は思考の本文を持たず、`thinking_chars` と `thinking_tail` を返す。トレースの 2,000 字を超える文字列は先頭だけにし、切った項目に `abridged`・`abridged_chars` を付ける (確認待ちのカードの `write_file` の本文も同じ。承認はサーバーの登録を使うので、本文が無くても承認できる) | `api/ai_chat_view.rs` (`abridge_trace`) |
| `GET /api/fs/ai/chat/sessions/:id/messages/:message_id/details?part=thinking\|trace`: 思考 (サーバーが持つ先頭 32,000 字と、全体の字数)、または切らないトレース。持ち主の行だけ読める | `api/ai_chat_view.rs` (`message_details`) |
| 応答の型を ts-rs で `types/api.generated.ts` に出す | `api/response_types.rs` |

### フロント (A2)

- ストリームの思考は、トレースの項目の 1 か所だけに持つ (`rawDetails.thinking` への二重のつなぎをやめた)。
- 更新は `useFrameBatchedState` で、1 フレームに 1 回 `setState` する (タブが隠れて rAF が止まっても 100 ms で流す)。
- 思考のカードは `ThinkingPanel.tsx` に分けた。ストリームの思考は開いたとき最後の 20 行だけ描き、「前の N 行も表示」で全部。保存済みのメッセージは最後の 1 行を出し、開いたときに `details` から本文を取る。サーバーが持たない分は「以下略 (N 字)」と出す。
- 切られたトレースの項目の下に「以下略 (N 字)」と「全文を読み込む」を出す。押すと切られた項目だけ全文に戻す (承認済みのカードの状態は残す)。
- ページ分け: 上へスクロールしたとき (か「前のメッセージを読み込む」) に前のページを読み、読んだあとも見ていたメッセージが同じ位置に残るようにする。窓掛けは CSS の `content-visibility: auto` (最新の 6 件は常に描く)。
- 末尾への追従 (`useStickToBottom`) は、利用者が上へスクロールしたときだけ外す。ブラウザのスクロールアンカーは切った (`overflow-anchor: none`): アンカーが scrollTop を動かして、速いストリームで追従が外れていた。
- インラインの style を `ToolTraceView.tsx` から 2 つ消した (カードの色・破線)。

## 試験

- バックエンド: `api/ai_chat_view.rs` に 6 本 (30 ターンの会話を開く応答が 1 MB 未満・ページを前へたどれる・長い文字列の切り詰め・切ったカードで本文ごと承認できる・details が持ち主のものだけ・思考の長さと最後の行)。
- フロント: `chatSessionsApi`・`thinkingPanel`・`useFrameBatchedState` の試験。画面の台本に 3 つ (`long-opens-and-follows-at-the-bottom`・`older-page-above`・`abridged-card-loads-whole`) を足し、模擬 (`scenarios/chat.mjs`) を新しい形にした。`checks/chat.mjs` の開き方も、今のチャットが新しい会話で開くのに合わせた (前の版でも `chat not ready` で全部落ちていた)。

## 修正後の値

[chat-history-weight-2026-10-23.md](../research/done/chat-history-weight-2026-10-23.md) の末尾。

## 確かめていないこと


- 実機 (Android の WebView) での OOM の改善。`device-verification-pending-2026-10-13.md` の項目に当たる。
- 画面の比較 (`screens.mjs`・`compare.mjs`) は、A2 が触るチャットの 11 場面 (`ch-*`、dark) だけ流した: 前の版 (c09cdc51、その版の台本) と今の版で差 0。他の場面 (全 262) は、チャット以外に触れていないので流していない。

## 追従が外れる不具合 (後から直した)

台本 `long-opens-and-follows-at-the-bottom` が、負荷の下で 3 回に 1 回ほど「追従が外れる」と落ちた。原因はアプリ側の欠陥だった: 最新の 6 件から出た行が `content-visibility` で高さを手放すと、一覧が縮んで、ブラウザが scrollTop を新しい末尾に切り詰める。そのあとストリームで一覧が伸びてから届く scroll イベントは、「scrollTop が前より小さく、末尾から遠い」ので、`useStickToBottom` が利用者が上へスクロールしたと読んで追従を止めていた。一覧が縮んだ間の scrollTop の減りは利用者の操作に数えないようにした (`useStickToBottom.ts`)。直したあと台本は 4 回続けて通った (A2 の前の版も、速いストリームで追従が外れることがあった)。
