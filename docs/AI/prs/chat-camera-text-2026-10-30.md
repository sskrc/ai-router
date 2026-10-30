# カメラの「見えたものの文」を吹き出しに出し、消せるようにした (2026-10-30)

方針は [chat-features-remaining-2026-10-24.md](../plan/open/chat-features-remaining-2026-10-24.md) の段 H4 (未確定の 4)。
前の決定は [chat-media-input-2026-10-24.md](chat-media-input-2026-10-24.md) の「決めたこと (H2)」。形は 10-30 にユーザーが (c) に決めた。

## 何が困っていたか

「画面を見せる」で送ったカメラの 1 枚は、見えたものの文 (1 枚 600 字まで) になって、そのターンの `model_content` に残る。
モデルは次のターンでもそれを知っていられるが、利用者には見えなかった。部屋の様子の文が、見えないまま残っていた。

## 変えたこと

- 履歴には残す。次のターンも、さっきカメラに見えていたものを知っている。
- 文は、カメラの印の行 (`application/x-camera-frame`) の `preview` にも書く。ユーザーの吹き出しの印の下に、畳んだ「カメラに見えたもの」として出る (`CameraWordsCard.tsx`)。
  - 文の長さは、`preview` の上限と同じ 512 字にした (600 から)。吹き出しに見える文と、モデルが読んだ文を、同じにするため。
  - 印の行は、これまでどおりバイトもファイルも持たない。
- モデルに渡す文は、`attachments.rs` の `camera_block` が決まった 2 行ではさむ。消すときは、`without_camera_block` がその範囲と、隣の空行を、プロンプトから取る。文の中に閉じの行があっても、ブロックを早く終わらせない。
- 消すのは `DELETE /api/fs/ai/chat/attachments/:attachment_id/camera-words`。1 回の書き込みで、次の 3 つをする (`AiChatStore::remove_camera_words`)。
  - 印の行の `preview` を空にする。
  - 同じメッセージの `model_content` から、その文を取る。次のターンでモデルに送るものから無くなる。
  - 持ち主の会話でなければ 404。
- 消せるのはターンの間だけ。その会話に書いている最中のメッセージ (`streaming`) があれば 409 (`turn_in_progress`)。Anthropic の思考の署名は、前のメッセージに結び付くので、ターンの途中で前のメッセージを書き換えない。画面も、答えを読んでいる間は、ボタンを出さない (文は見える)。
- 送ったばかりのメッセージは、サーバーの id を知らない。`session` のイベントに `camera: {id, words}` を足し、画面は印の行の id を入れ替えて文を持つ (`numberTurnRows`)。開き直した会話は、これまでどおり行の `preview` から作る。
- API の行 `aiChatCameraWords` (`routes.ts`)、訳 `chat.camera.words` ・`wordsDelete`・`wordsDeleteFailed` (ja・en)、`docs/ai-features.md`。

## どう確かめたか

- `cargo test -p fs --lib`: `ai_chat` の 347 本が通った。新しい 2 本。
  - `the_words_of_a_camera_frame_can_be_deleted`: 印の `preview` に文が入る。他の利用者は消せない (見つからない)。ターンが書いている間は消せない。消すと、`preview` が空になり、`history_for_prompt` (次の要求のメッセージ) に文も囲みの行も無い。
  - `the_camera_block_comes_out_whole`: 前・中・後ろ・無いプロンプトで、空行を 1 つだけ残して取れる。文が閉じの行を含んでも終わらない。
- vitest: `cameraFrame.test.ts` (`session` の `camera` で印の id と文が入る)・`messageAttachments.test.tsx` (畳んだ欄が出る・消すと呼ばれる・文が無ければ何も出ない・読んでいる間はボタン無し)。全体で通らないのは、触っていない `ChatThreadView.tsx` の `outline: none` と `PersonDetailView.tsx` の 3 件だけ (HEAD でも同じ)。
- tsc・ESLint は通った。
- e2e (`e2e/checks/chat.mjs` の `camera-words-fold-and-delete`): API を模擬して、畳んだ欄が出る・開くと文が見える・消すと欄も文も消えて印は残る・DELETE が 1 回だけ飛ぶ。

## 残したこと

- 実機 (HTTPS の前に立つものがある環境) でカメラを開いて確かめることは、段 Z で行う。
- 過去に作った会話の印には文が無いので、畳んだ欄は出ない (移行はしない)。
- `cargo clippy --workspace --all-targets -D warnings` は、触っていない `services/subtitle_translate.rs:873` の `MutexGuard` を await をまたいで持つ指摘 (テスト側) で止まる。この変更とは関係なく、HEAD でも出る。
