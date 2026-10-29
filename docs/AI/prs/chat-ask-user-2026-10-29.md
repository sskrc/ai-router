# AI チャットにユーザーへ質問するツール ask_user を足した (2026-10-29)

方針は [chat-ask-user-2026-10-29.md (plan)](../plan/done/chat-ask-user-2026-10-29.md)、事実は
[chat-ask-user-2026-10-29.md (research)](../research/done/chat-ask-user-2026-10-29.md)。
残り (Anthropic の行での確認・実機の音声) は [chat-ask-user-remaining-2026-10-29.md](../plan/open/chat-ask-user-remaining-2026-10-29.md)。

## 何が変わったか

モデルが作業の途中で 1〜3 個の問いを出し、ターンを止めて答えを待てるようになった。
答えは続きのターンでその呼び出しの結果としてモデルに返る。前はモデルが聞くには最終回答の文に書くしかなく、
答えは新しい依頼と区別が付かず、文で聞いた返答は 3 つの差し戻しの仕組みに押し戻されることがあった。

### サーバー (`apps/backend-rs/src/ai_chat/`)

- `ask_user.rs` (新規): 定義・ガイド・引数の検査・カード・答えの検査・続きのターンの組み立て・試験 8 件。
  - 問いは `question`・`header`・`options` (6 個まで)・`multi_select`・`pick` (`folder` / `file`)。1 回に 3 個まで。
    小さいモデルの書き方 (問いを上の階層に 1 つ・選択肢を文字列・`multiSelect`) も受ける。「その他」「その他（指定してください）」などの選択肢は落とす (自由記述の欄は画面が付ける)。
  - カードは確認待ちと同じ `ai_chat_pending_operations` に種別 `ask_user` で登録する。
  - 答え (`operation_followup` の `outcome: "answered"`・`answers`) は、登録した問いと突き合わせる。出した選択肢だけを残し (1 つ選ぶ問いは 1 つ)、自由記述を 2,000 字で切り、
    `path` をユーザーの権限で引き直す (`place_in_storage`。見えない・種類が違うときは `path_error`)。記録が無いとき (期限切れ・別のタブ) は答えだけを渡す。
  - 答えはユーザー メッセージの頭にも `[直前の質問への回答]` として入る。後のターンは呼び出しも結果も持たないため。問いの文 (モデルの文) は入れない (SD-70)。
  - 入力欄から送ったメッセージは開いている問いを `skipped` にし、モデルには「カードで答えずに次のメッセージを送った」と伝える。
  - 番人: 答えた (通り過ぎた) 直後に同じ問いを出すと断る。retryable な失敗の直後の問いは 1 ターンに 1 回差し戻す。どちらもループの番人の拒否 (`Failure::Repeated`) で、繰り返しの記録に数えない。
- `tool_spec.rs`: 行 `Tool::AskUser` と分類 `ToolClass::Ask` (`Switch::Always`・defer しない・会話のループで走る)。生成型 `chatTools.generated.ts` に `ask` が入った。
- `approval.rs`: `settle_pending_result` は問いを自動で通さない (フルアクセス・「常に許可」でも止まる)。
- `operations.rs`: `execute_pending_operation` は `ask_user` を断る。
- `subagent.rs`: `task` の子 (explore・general) には渡さない。
- `followup.rs`・`runtime.rs`: `answered` / `skipped` を `question_followup` へ。答えた続きのターンは「読んだ」に数えない (`OperationFollowup::reads`)。答えた問いを番人へ (`ChatSessionState::answered_questions`)。
- `agent_step.rs`: retryable な失敗の直後かを、ステップの呼び出しの前に覚える (`after_failure`)。
- `persistence.rs`: 記録のカードに `answered` (と `question_answers`)・`skipped` を書く。

### 画面 (`apps/frontend-web/src/`)

- `components/AIChat/QuestionCard.tsx` (新規): 開いている問いのカード (選択肢・複数選択・自由記述・「回答する」・フォルダ/ファイルを選ぶボタン) と、答えた後の行の下の Q&A。
  問いが 1 つで 1 つ選ぶだけなら、押した時点で答える。Enter は IME の変換中を除く。
- `components/AIChat/askUser.ts` (新規): 問いの読み取り・開いている問いの検索・下書き・送る形・読み上げの文。
- `components/common/PathPickerModal.tsx` (新規): フォルダの木からフォルダかファイルを選ぶ。エクスプローラの「移動先」(`MoveToModal`) もこれを使う薄い包みにした。文言は `pathPicker.*` に移した。
- `useOperationApprovals.ts` の `answer`・`useChatThread.ts` の `send` (開いている問いがあれば `skipped` を添える。送れなかったら戻す)・`useVoiceConversation.ts` (問いで終わったターンは問いと選択肢も読み上げる)。
- `ToolTraceView.tsx`: `ask` の印 (`MessageCircleQuestion`)、問いのカード、答えた/通り過ぎた問いの行。
- 訳: `chat.tools.ask_user`・`chat.question.*`・`pathPicker.*`。

### 文書

- `docs/AI_Chat.md`: ツール一覧の行、`### ask_user` の節、実行フローの「権限モードにかかわらず止まる」。

## 確かめたこと

- `cargo test -p fs --lib ai_chat` 329 件・`cargo clippy -p fs --lib --tests` (警告は触っていない `subtitle_translate.rs` の 1 件だけ)。
  足した試験: フルアクセスでも止まり答えがモデル・記録・後のターンに届く (応答を記録する模擬のモデルで 2 ターン)、retryable な失敗の直後は 1 回差し戻す、
  入力欄で通り過ぎる、別の種別のカードは戻す、ポリシーも子も問いに答えない、場所の引き直し、選択肢の検査、同じ問いの拒否。
- `cargo test --workspace --lib`: fs は 1,546 件中 1,543 件。落ちた 3 件のうち 2 件 (`rag_index_worker` の `/proc/<pid>/environ`・soffice) はこのホストの環境に依るもので、
  `api::shares` の 1 件は単独で流すと通った (負荷の下の揺れ)。rag-core は 438 件中 437 件 (`converter_sandbox` の環境依存の 1 件)。
- 画面: `tsc`・`eslint`・`vitest` (チャット・共通・エクスプローラ・テーマ・番人・訳 179 ファイル 1,650 件中、落ちたのは触っていない `PersonDetailView.tsx` の `styleConventions` の 1 件だけ。10-27 の `3c0b7aba` から)。
  足した試験 `questionCard.test.tsx` (1 つ選ぶ問いは押して答える・複数と自由記述は「回答する」・場所の問い・答えた行・開いている問いの検索・読み上げ・送る形)。
- dev (`1e00ed18`) の gemma4:e4b: 曖昧な変換の依頼で `ask_user` を出し、答えた続きのターンで動画を探して変換カードを出した。一覧の依頼では聞かずに答えた。
  実機で残った「その他（指定してください）」と、path を自由記述で聞いていた点を Q6 で直した。
- dev (`f2457252`) の gemma4:e4b: ask_user を持ちながら、最終回答の文で「どちらを変換しますか」と選択肢を並べた。
  ガイドの頭に「聞くときは本文に書かず ask_user を呼ぶ」を足し (`5817cc13`)、同じ依頼で、先に `search_files` で探してから候補 2 つを選択肢にした ask_user を出すようになった。
  答えた続きのターンは選んだ動画で変換カードを出した (`ffmpeg_convert` に保存先の引数は無いので、保存先は聞かなかった)。
- 同じ版で「買い物リストをテキストファイルに書いて。フォルダは私に選ばせて」: `pick: folder` の問いを出した。`/` と答えると、次に「ファイル名」を `pick: file` で聞いた
  (`pick: file` は既にあるファイルを選ぶもので、新しい名前には合わない)。ガイドとスキーマに「file は既にあるファイル・新しいファイルの名前は聞かずに決める」を足した (`b03aecce`)。
  その版で同じ依頼: `pick: folder` で聞き、`/` と答えると名前は聞かずに `/shopping_list.txt` の書き込みカードを出した。
- claude-haiku-5-5 の行は API の利用上限で 400 (11/1 まで)。思考の署名 (D10) は確かめていない → 残り。
