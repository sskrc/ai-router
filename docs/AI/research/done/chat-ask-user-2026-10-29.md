# AI チャットがユーザーに聞く手段 (2026-10-29)

AI チャットのモデルが、作業の途中でユーザーに質問する手段を調べた。
ツールの案は [chat-ask-user-2026-10-29.md (plan)](../../plan/done/chat-ask-user-2026-10-29.md) に書く。ここには今の事実だけを書く。
ここで挙げた欠け (聞く手段が文だけ・答えが問いに結び付かない・選択肢を押せない) は、2026-10-29 に `ask_user` で埋めた
([chat-ask-user-2026-10-29.md (prs)](../../prs/chat-ask-user-2026-10-29.md))。2 の差し戻しの仕組みはそのまま残し、問いはツールの呼び出しなので当たらない。

## 1. 聞く手段は最終回答の文だけ

質問のツールは無い。`ai_chat/tool_spec.rs` の `tools!` の表にあるのは、検索・読み取り・編集・メディア・生成・
`todo_write`・`task` などで、ユーザーに何かを尋ねる行は無い。

モデルが聞くには、最終回答に問いを書いてターンを終えるしかない。ユーザーの次の入力は普通の user メッセージとして届く。
モデルから見ると「自分の問いへの答え」ではなく、新しい依頼と区別が付かない。選択肢を押す UI も無いので、
スマホでは毎回文字を打つことになる。

## 2. 文で聞くと押し戻されることがある

最終回答を差し戻す仕組みが 3 つある (`agent_step.rs` の `answer_or_reprompt`)。

| 条件 | 差し戻す回数 | 文で聞いた返答への影響 |
| --- | --- | --- |
| 直前のツールが retryable な失敗 | 2 回まで | プロンプトにも「retryable な Tool error の直後に、用件を聞き返すだけの最終回答を出してはいけません」(`prompt.rs`) |
| 作業リストの未完了や、やり直していない失敗がある (`loop_guard.rs` の `unfinished_work_reprompt`) | 1 回 | 「どちらに保存しますか」と聞く返答も未完了として差し戻される |
| ツールの結果の後で、返答が「どのようなお手伝い」「ご要望をお聞かせ」「how can i help」「what would you like」などを含む (`runtime.rs` の `is_generic_help_reply`) | 2 回まで | 英語の「What would you like me to do with these files?」のような正当な聞き返しも当たる |

どれも「聞き返して逃げる」小さいモデルを止めるための仕組みだが、本当に聞くべき場面でも推測で進ませる方向に働く。

## 3. 確認待ちカードの流れ (質問を載せられる既存の道)

1. ツールが `pending_operation` を返す。`agent_step.rs` の `run_call` が `StepEnd::Pending` を返す。
   同じ返答で**後ろに並んだツール呼び出しは実行しない** (前のものは実行済み)。
2. `runtime.rs` が `register_pending_operation` で SQLite の `ai_chat_pending_operations` に登録する
   (再起動をまたぐ・会話の削除で消える・1 人 1,000 件まで・他人のものは取り出さない)。カードを `tool_trace` に置き、
   ターンを `Complete` で終える。
3. ユーザーがカードを押すと `POST /ai/operations/execute` が登録済みの内容を実行する。
4. 画面は `useChatThread.ts` の `sendFollowUp` で隠しのターンを送る。本文は `chat.prompts.resumeRequest`、
   `operation_followup` は `{operation_id, outcome}` で、`outcome` は `approved`・`rejected`・`error` の 3 つ。
   別のタブのターンが会話を持っていれば (409)、終わるのを待って 1 回やり直す。
5. サーバーは `followup.rs` の `operation_followup` で、カードを「assistant の tool 呼び出し + tool の結果」の組に組み立て、
   固定の `system` 文を後ろに置く。結果の文は、カードに名前のあるモデル行にだけ渡す (SE-33)。
   クライアントの書いた文は使わない (SC-56)。
6. カードの実行・失敗・却下は、サーバーが記録の `tool_trace` のカードに書く (`record_card_outcome`)。読み直しても状態が残る。

## 4. 自動実行の分岐

`approval.rs` の `settle_pending_result` は、フルアクセスか「常に許可」に入っている種別なら、カードをその場で
`execute_pending_operation` に通し、普通のツール結果にする。`ToolClass::asks_first` がカードになる種別を決める。
質問をカードと同じ道に載せると、この分岐を通る。フルアクセスでも、質問はユーザーにしか答えられない。

## 5. 子のエージェントは聞けない

`subagent.rs` の子のプロンプトに「ユーザーには質問できません。判断に迷う点は報告に書いてください。」とある。
子の最初の確認待ちで子を止め、親の `task` の結果を確認待ちにする道はある。

## 6. 周りの部品

- **ID はモデルに見せない。** `prompt.rs` の `is_internal_id_key` が uuid・ino・operation_id などを落とす。
  ファイルは仮想パスで指す (`resolve_inode_by_path`)。
- **フォルダを選ぶ UI はエクスプローラにある。** `FileExplorer/Modals/MoveToModal.tsx` (移動先のフォルダを選ぶ)。
  チャットからは使っていない。
- **音声会話** (`voiceConversation.ts`) は答えを読み上げ、次の発話を次のターンとして送る。状態機械にカードの扱いは無い。
- **小さいモデル**: dev の行は gemma4:e4b と bonsai2。ツールの説明が多いと窓を埋めるので、めったに使わないツールは
  `defer` で名前と 1 行だけ渡し、`tool_search` で定義を読ませている (`ToolSpec::defer`)。
  `write_file` で引数を 2 つ並べたら小さいモデルが必ず取り違えた例がある (ai-chat-write-file-args-2026-09-27.md)。
