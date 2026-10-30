# チャットの停止が届かない所と、最下部の追従 (2026-10-30)

元の調査:

- [chat-generation-blocking-and-display-remaining-2026-10-29.md](../../research/done/chat-generation-blocking-and-display-remaining-2026-10-29.md): yt-dlp のダウンロードが停止を見ない。
- [chat-ui-feedback-remaining-2026-10-29.md](../../research/done/chat-ui-feedback-remaining-2026-10-29.md) の 2: 最下部で送ると、答えを追いかけないことがある。
- [security-leftovers-remaining-2026-10-31.md](../../research/open/security-leftovers-remaining-2026-10-31.md) の 46「AI チャット」: 承認した操作の実行の束縛 (SE-31) が `task_delegate` の子にしか効かない、行を名指ししないカードの結果 (SE-33)、変換の停止スイッチ (SE-78)。詳細は [security-review-fixes-2026-10-12.md](../../prs/security-review-fixes-2026-10-12.md) の段 8 の「気づいた別の問題」。

## 方針

### CS1. 承認した操作も、ターンの停止で止まる

- 生成 (`generation.rs` の `wait_for_job`) と同じ形にする。操作の実行は停止 (`until_turn_stopped`) と競い、止まったら子のプロセスを止める。
- yt-dlp は子のプロセスのグループごと止め、途中のファイルを残さない。
- フルアクセスで自動で実行したカード (`approval.rs` の `settle_pending_result`) も、ツールの呼び出しと停止を競わせる `select!` (`agent_step.rs`) の中で待つ。停止ボタンでサーバーのターンが終わり、次のメッセージが返されない。
- カードの「実行」(`run_operation`) は、操作の id で取り消しの口を登録し、停止で止める。

### CS2. 承認した操作の実行を、セッションに束縛する (SE-31 の残り・SE-33・SE-78)

- SE-31 の束縛 (実行の途中でセッションが終わったら止める) を、`task_delegate` の子だけでなく、yt-dlp・ファイルの編集・MCP の呼び出しにも掛ける。CS1 の取り消しの口を使う。
- SE-33 (決めたこと): 行を名指ししないカードのうち、結果が外から持ち込んだデータ (検索・HTTP 要求・MCP・yt-dlp の情報と検索) のものは、カードを作ったターンの行 (`card_row_id`、サーバーが登録のときに付ける) にだけ結果を渡す。書き換え・変換など、結果が「承認した内容の 1 行」にすぎないカードは、これまでどおり束縛しない。`card_row_id` の無い古いカードは行を名指ししないものとして扱う (移行のコードは書かない)。
- SE-33 (元の記述): 行を名指ししないカード (`WEB_SEARCH_KIND`・`mcp_call` など) の結果が、続きのターンの行へ渡る。カードを作った行と続きのターンの行が違うときに、どう扱うかを決めて直す (元の記述を読んで決める)。
- SE-78: 変換の停止スイッチを呼び手ごとに持つ形を見直す。元の記述を読み、1 か所にできるなら 1 か所にする。読んだ結果: 見直しは `services::user_jobs::start_job` の 1 か所に既にあり (種類ごとの `enabled`)、Web の API とチャットの承認はどちらもここを通る。呼び手ごとの見直しは残っていないので、番人の試験だけを足した。

### CF1. 最下部で送ったら、答えを追いかける

- `useStickToBottom.ts` の `onScroll` は、`scrollTop` が下がって `scrollHeight` が縮んでいなければ「読み手が上へ戻した」とみなす。画面の外の行 (`content-visibility`) が高さを譲って `scrollTop` が下がると、読み手が触っていないのに追従が外れる。
- 追従を外すのは、読み手の操作 (ホイール・タッチ・キー・スクロールバーのドラッグ) で上へ動いたときだけにする。中身の高さの変化で動いた分は、追従を外さない。
- 50 件の会話を開いて最下部に着かない (`openedAtBottom: false`) 落ち方も、同じ根かを確かめて直す。
- 確かめ方: e2e の台本 `long-opens-and-follows-at-the-bottom` (`e2e/checks/chat.mjs`) を、前の版と交互に繰り返し流し、落ちた回数を比べる。10-29 の HEAD は 22 回中 20 回落ちた。

## 進み具合

| 段 | 内容 | 状態 |
| --- | --- | --- |
| CS1 | 承認した操作 (yt-dlp を含む) がターンの停止で止まる | ✅ `cargo test -p fs --lib ai_chat` 333 件。`a_stop_kills_the_program_a_call_waits_on` (止めないと終わらない子とその孫が死ぬ)・`a_card_run_is_stopped_by_its_operation_id`・`an_automatic_run_ends_with_the_turn`。clippy は `subtitle_translate.rs` の既存の 1 件のみ |
| CS2 | 実行のセッションへの束縛 (SE-31 の残り)・SE-33・SE-78 | ✅ SE-31 は CS1 と同じ口 (`unless_turn_stopped`、セッションの終わりは `bind_turn_to_session` が停止の旗を立てる)。SE-33 は `a_card_of_outside_data_names_the_row_that_made_it`。SE-78 は `start_job` の 1 か所に既にあり、`a_kind_that_is_switched_off_starts_no_job` を足した。`cargo test -p fs --lib` の 28 件 (絞り込み) と ai_chat 333 件 |
| CF1 | 最下部で送ったら追いかける・開いたら最下部に着く | ✅ 台本 `long-opens-and-follows-at-the-bottom` を CPU 負荷の下で前の版 (`openedAtBottom: false` で 13 回落ちた・0 回通った) と直した版 (8 回通った・0 回落ちた) で比べた。`stickToBottom.test.ts`・`reader-wheel-up-lets-go-of-the-bottom`・チャットの台本 20 件。詳細は prs `chat-follow-bottom-2026-10-30.md` |
