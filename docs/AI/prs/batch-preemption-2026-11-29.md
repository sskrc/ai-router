# interactive が来たら batch を途中で止めて並び直させる (2026-11-29)

方針: [batch-preemption-2026-11-29.md](../plan/done/batch-preemption-2026-11-29.md)。元の調査: [urgent-during-batch-2026-11-25.md](../research/done/urgent-during-batch-2026-11-25.md) (G1〜G3)。

## 何が変わったか

利用者の決めごと:

- `interactive` は、`batch` を途中で止めて先に走る。
- `user_job` は、`batch` より先に並ぶが、走っている `batch` の 1 件が終わるのを待つ。
- 止めた `batch` は、送り元に知らせずに `batch` の列の先頭へ戻し、後で走らせる。

### 行の枠 (`core/src/llm_slots.rs`)

- 枠を持つ呼び出しの一覧 (`holders`) を、列の中に持つ。
- `LlmSlot::preemptible()` で、`batch` の呼び出しが「止めてよい」と言える。`interactive` が席を待っていて空きが無いと、止めてよい `batch` に止めの合図を送る。数は、待っている `interactive` から、空きの数と合図を送り済みの数を引いた分。選ぶのは、最後に枠をもらった呼び出しから (失う進み具合が一番少ない)。
- `acquire_again` で戻った呼び出しは、同じクラスの中で、まだ走っていない呼び出しより先に並ぶ。より急なクラスの後ろであることは変わらない。
- `user_job` が待っていても、合図は送らない。

### モデルの表 (`core/src/arbiter/models.rs`)

- 待ち手が列に入るたびに `queued` を鳴らす。`GpuGroups::asked_to_yield(key, id, by)` (と `ModelUse`・`ModelHeld` の同名の関数) は、`by` 以上に急な待ち手が別のモデルを待ち始めた時点で終わる。使用が無くなったときも終わる (`false`)。窓の更新を待たない。
- 「より急な待ち手」として数えるのは、その使用のモデルの場所を要る待ち手だけ。つまり、そのモデルが使われていると載らず、使われていなければ載る待ち手 (`ModelGroup::room_with`)。予算のあるグループで、隣に載る待ち手や、アイドルのモデルを下ろせば載る待ち手は数えない。待ち手は下ろしている間も列にいるので、数えると、知らせを押し出すようになってから毎回窓を閉じてしまう (試験 `only_a_waiter_that_needs_the_room_asks_a_batch_use_to_yield`)。窓の更新の `urgent` も、同じ判定で出す。
- `/admin/arbiter` の `yield_requested` は、`batch` の使用にだけ立てる。調査の G2 では、`user_job` の使用にも立っていた。

### 窓 (`router/src/windows.rs`)

- 窓を開くとき、その使用を見張るタスクを起こす (`asked_to_yield(.., UserJob)`)。急な待ち手が来たら、窓は `Urgent` で閉じ始める。呼び手には、まだ言わない (`Closing.told = false`)。呼び手が `yield` を聞くのは、いままでどおり次の更新のとき。30 秒の猶予も、いままでどおり呼び手が聞いた時点から数える。
- 窓の下の要求は、窓のモデルの使用に頼るもの (`attached`) と、頼らないものに分ける。`Urgent` で閉じ始めた窓は、頼る要求が 0 になった時点でモデルの使用を返す。
  - `interactive` のとき: 走っている要求は自分を止めて (`WindowPermit::detach`) 窓に頼らなくなるので、使用はすぐ返る。
  - `user_job` のとき: 走っている要求が終わってから返る。
- 閉じ始めてから呼び手が `yield` を聞くまでに来た要求は、断らずに受ける。窓に頼らないもの (`attached = false`) として受け、自分でモデルの使用を取らせる。`429 window_closing` は、呼び手が聞いたあと (`told`) だけ。
- `drained`・`other_model` で閉じる窓は、いままでどおり、呼び手が返すか期限が切れるまでモデルの使用を持つ (試験 `a_window_is_held_while_its_caller_has_work_and_given_on_when_it_has_none`)。

### 互換のチャット (`router/src/completion.rs`)

- G1: `Serving::take_slot` は、要求のクラスで `acquire_for` を呼ぶ。チャットの行の枠も、クラスの順に並ぶ。ベンチマークは自分のクラス (`CLASS`)、管理のモデルの確かめは `user_job` で並ぶ。
- 応答をまとめて返す道では、`batch` の 1 手順を、上流の呼び出しと次の 2 つの合図との `select!` にする。
  - 枠を `interactive` が求めた (`slot.preemptible()`)。
  - 別のモデルを `interactive` が待っている。窓の使用か自分の使用の `asked_to_yield(Interactive)` で知る。
- 止められる手順は、上流へはストリームで送り (`chat(.., stream = true, ..)`)、答えを組み立てて、呼び手にはまとめて返す。サーバーはストリームが閉じると生成をやめる (PA-194) が、まとめて返す呼び出しを接続が切れた時点でやめるかは、サーバーによる。止められない手順 (2 回止めたあと・`batch` でないもの) は、いままでどおりまとめて送る。
- 合図が来たら、上流の future を捨てる (ストリームが閉じる)。枠を返し、モデルを求められたときは窓に頼るのをやめる (`detach`)。そのあと `take_slot_again` で並び直し、走らせ直す。止めるのは 1 手順に `MAX_STOPS` (2) 回まで。止めるたびに、ログ `a batch step made way for an interactive call; it runs again` (行と回数) を出す。
- 止めないもの:
  - ストリームで返している呼び出し: 返し始めた答えは、黙ってやり直せない。
  - AI サービス (`calls.rs`): ai-worker は接続が切れても処理を続ける。
  - 埋め込み: 16 件ずつ枠を取り直す。
- ストリームの道・埋め込み・AI サービスでは、窓に頼らない要求が自分でモデルの使用を取る (`WindowPermit::attached` を見る)。

## 確かめたこと

- `cargo test --workspace`・`cargo clippy --workspace --all-targets` が通る。
- 足した試験:
  - `llm_slots`: `an_interactive_call_stops_a_batch_call_and_it_comes_back_first`・`a_job_or_a_free_slot_stops_nothing`
  - `models`: `a_use_hears_at_once_that_a_more_urgent_request_waits` と、表示の確かめ (`batch_work_is_asked_to_yield_to_a_more_urgent_model`)
  - `windows`: `an_interactive_caller_is_heard_at_once_and_the_window_lets_go`・`a_job_waits_for_the_requests_in_hand`
  - `completion`: `an_interactive_request_stops_a_batch_one_on_its_row_and_the_batch_one_runs_again`・`an_interactive_request_for_another_model_stops_the_batch_under_a_window`・`a_job_request_waits_for_the_batch_request_in_hand`
- 動いている `ai-router-dev` の `ai_router` を、このツリーから作り直して入れ替えた (セットアップの `cargo_build` と同じ利用者・ツールチェーンでビルドし、`ai-router.service` を再起動。`active` で、バイナリに新しいログ文があることを見た)。再起動で、その時にあった窓は消えた (呼び手は 404 で知って取り直す)。

## 確かめていないこと

- 上の理由で、止められる手順はストリームで送るので、まとめて返す呼び出しを接続が切れた時点で止めるかは問わない。
- 実機での動き。窓の下で長い `batch` を流しながら `interactive` を送り、ログの `made way`・`interactive` の遅れ・サーバーが生成をやめることを見る、という確かめはしていない。そのための一時トークンを作る操作が、この作業の権限では通らなかった。

## 呼び手 (RAG-System) への影響

- API の形は変わらない。
- 窓の下の 1 件は、止められた分だけ遅れて答えが返ることがある。ただし送り元のタイムアウト (`WORK_TIMEOUT` 600 秒) とルーターの `model_wait` (600 秒) は変わらない。`interactive` が長く続けば、その時間で切れる。
- `yield` を聞く前に送った 1 件は、`429 window_closing` で断られなくなった。
