# 裏の処理を走らせている最中に急ぎの要求が来たときの動き (2026-11-25)

> **done (2026-11-29)。** 下の G1〜G3 は、[batch-preemption-2026-11-29.md](../../prs/batch-preemption-2026-11-29.md) で次のように扱った。
> - G1: 直した。互換のチャット API の行の枠は、要求のクラスで並ぶ。
> - G2: `user_job` と `interactive` の使用は譲らない、と決めた (利用者の判断: 始まった `user_job` は止めない)。譲るのは `batch` だけで、`/admin/arbiter` の `yield_requested` も `batch` の使用にだけ立つ。管理のモデルの確かめ (`user_job`) も譲らない。
> - G3: 縮めた。「譲れ」は待ち手が列に入った時点で窓に届き、`interactive` のときは窓の下の `batch` の呼び出しを止める。呼び手が `yield` を聞くのは、いままでどおり次の更新のとき。
>
> 本文は調べた時点 (`b0a4296`) の事実のまま残す。

利用者の問い: 「バックエンド系のリクエストを処理している最中に、リアルタイム性を求められる Job が降ってきたらどうなる?」

ここには、コードを読んで確かめた事実だけを書く。どう直すかは書かない。行番号は `b0a4296` のもの。

## 前提: 3 つのクラスと、順番を決める 2 つの列

- クラスは `interactive` (人が画面で待つ) > `user_job` (人が頼んで待つジョブ) > `batch` (裏の処理)。`X-AI-Priority`・OpenAI の `service_tier`・AI サービスの欄 `priority` で言い、トークンの `max_class` で頭打ち (`docs/ai-router.md` の「クラスと上限」)。ジョブは何も言わなければ `user_job` (`router/src/job_api.rs:393-395`)。
- `batch` は窓 (`X-AI-Window`) の下でしか受けない。窓はモデルの使用を 1 つ、リース付きで持ち (`windows.rs:12-16`、`use_model_leased`)、窓の下の要求は要求ごとにモデルの使用を取らない (`completion.rs:232-235` の `windowed`、`calls.rs:349-352`)。
- 順番を決める列は 2 段ある。
  1. **行の枠** (`core/src/llm_slots.rs`): 行 (サーバー) ごとの `max_parallel` 個の席。空いた席をクラス順 → トークンの順に回す → 利用者の順に回す、で配る (`llm_slots.rs:207-212`)。
  2. **GPU グループのモデルの使用** (`core/src/arbiter/models.rs`): どのモデルをグループに載せておくか。別のモデルを待つ要求はクラス順・同じクラスは到着順 (規則 3、`models.rs:13-17`・`:244-250`)。
- どちらも**取り上げない (非プリエンプティブ)**。走っている呼び出しを途中で止める道は無い。急ぎの要求が前に出るのは「次に空いたとき」だけ。

## 場面ごとの動き

### A. 急ぎの要求が、裏の処理と同じモデルを使う

- モデルは載っているので、使用はすぐ取れる (規則 1)。
- 行の枠が空いていれば、すぐ走る。埋まっていれば、走っている呼び出しの 1 つが終わるのを待つ (止めない)。
  - 埋め込み (`/v1/embeddings`) は 16 件ずつ切って 1 バッチごとに枠を取り直し、枠はクラス順 (`embeddings.rs:255` の `acquire_for(..., class, ...)`)。大きな `batch` の途中に来た `interactive` の問い合わせは、走っているバッチの終わりに割り込む (`docs/ai-router.md:535`)。
  - AI サービス (文字起こし・OCR・画像の生成ほか) もクラス順で枠を待つ (`calls.rs:347`)。
  - **互換のチャット API はクラスを枠に渡していない** (G1)。

### B. 急ぎの要求が、別のモデルを使う (同じ GPU グループ)

1. 予算 (VRAM) に並べて載るなら、何も待たずに載る (`models.rs:298-323`)。下は、載らないときの話。
2. 急ぎの要求は使用の列にクラス `interactive` で並ぶ (`models.rs:467`)。この時から、窓 (`batch`) の使用は「譲れ」の印が立つ (`models.rs:240-242`: 別のモデルを待つ、より急なクラスがいる)。
3. 窓の持ち主がこれを知るのは、**次に窓を更新したとき**だけ (`windows.rs:476-478`、`yield` の `reason: urgent`)。AI-Router から知らせを押し出す道は無い。更新は 20 秒ごとの約束 (`docs/api/reference.md:392`) で、リースは 60 秒なので、遅い呼び手なら最長でそれだけ気づかない。
   - `urgent` は最低の時間 (`min_hold_seconds` 3 分) を待たない (`renewed.yield_requested` を年齢より先に見る)。
4. `yield` の後、窓は新しい要求を `429 window_closing` で断り (`windows.rs:527-529`)、30 秒 (`YIELD_GRACE`、`windows.rs:56`) で使用のリースが切れる (`windows.rs:489-493`)。呼び手が先に `DELETE` すれば、その時に返る。
5. 使用の列は 5 秒ごと (`models.rs:365` の `RECHECK`) か知らせで見直し、窓の使用が消えたらモデル A を下ろさせ (`evict_model`、Ollama なら `keep_alive: 0`、AI サービスなら `/api/ai/unload`。`gpu_group.rs:120-140`)、B を載せて走る。
6. **窓が取り上げられても、窓の下で走っていた HTTP の呼び出しは止めない。** 窓の下の要求は使用を持たないので、表の上ではモデル A は空いて見え、下ろしの指示はすぐ出る。AI サービスの unload は進行中の要求を待つ (`docs/ai-router.md:544`)。LLM サーバーが下ろしの指示を走っている呼び出しとどう並べるかは、サーバーの側の振る舞いで、ここでは確かめていない。
7. 待ちには上限がある: 使用の待ちは `model_wait` (600 秒、`completion.rs:71`) で、過ぎると `503 model_busy` (`Retry-After: 5`)。`X-AI-Wait-Events: 1` のストリームなら、待つ間 `slot`・`queue`・`loading` の段を知らされる。

**最悪の遅れの目安**: 更新までの時間 (約束どおりなら ≤20 秒、怠る呼び手は ≤60 秒) + 猶予 (≤30 秒。呼び手が早く返せば短い) + 列の見直し (≤5 秒) + 下ろしと読み込み (モデルによる。数秒〜数十秒)。実機で測ったことはない。

### C. 急ぎの要求が来たとき、走っているのが `user_job` (ジョブ) だった

- ジョブはジョブの間ずっと行の枠とモデルの使用を持つ (`calls.rs:340-352` の `Engaged`)。音楽・動画・3D のジョブは長い。
- `interactive` が別のモデルを待つと、ジョブの使用にも「譲れ」の印は立つ (`models.rs:1114-1117` の試験) が、**読む者がいない** (G2)。ジョブは終わるまで動き、急ぎの要求は終わるまで待つ。600 秒を超えれば `503 model_busy`。
- 同じモデルなら A と同じ (載っているので使用はすぐ。枠は AI サービスならクラス順)。

### D. ffmpeg などのメディアの処理

- メディアの席 (`arbiter/media.rs`) にはクラスがあるが、RAG-System から写した種類 (`ConvertImage`・`Thumbnail`・`Index` ほか) で、AI-Router が使うのはジョブの `ConvertMedia` だけ (`job_runner.rs:218`・`:267`)。急ぎの要求はこの席を通らないので、ここで待たされることは無い。

## 見つかった穴

| # | 事実 | 何が起きるか |
| --- | --- | --- |
| G1 | 互換のチャット API の行の枠は、クラスを見ない。`Serving::take_slot` (`completion.rs:217-220`) → `LlmSlots::acquire_noting` は `LeaseClass::Interactive` を決め打ちで渡す (`llm_slots.rs:316-324`)。`llm_slots.rs:31-34` の注釈「チャットは全部 `Interactive` なので順は変わらない」と `prs/ai-router-embeddings-2026-11-01.md` の同じ判断は、チャットが AI-Router の中にあった頃のもので、A1 (2026-11-14) の後の互換 API はクラスを持つ | 同じ行に `batch` (窓の下) と `interactive` の呼び出しが並ぶと、席はクラスでなくトークンの順に回る。違うトークンなら、`interactive` のトークンは最近もらっていないので先に来ることが多いが、**同じトークン**が両方を送ると、同じ利用者の中は到着順なので `batch` の後ろに並ぶ。窓の同時件数 (`max_in_flight` ≤ `max_parallel`) が 1 つの窓の列を短くするが、窓が複数あれば合計は席の数を超える。`docs/ai-router.md:535` の「チャットの行の枠と同じ列 (クラスが先)」も、チャットの側では成り立っていない |
| G2 | `ModelUse::yield_requested` (`models.rs:798-802`) は試験のほかに呼び手がいない。「譲れ」が届くのは窓の更新だけ | 窓でない使用 (`user_job` のジョブ・`interactive` の長い呼び出し・管理のモデルの確かめ `model_checks/trial.rs:88`) は、より急な要求が別のモデルを待っていても譲らない。`/admin/arbiter` は、その使用にも `yield_requested: true` を出す (`models.rs:773`) ので、画面は「譲るよう言われている」と見せるが、誰も動かない |
| G3 | 「譲れ」は引き (更新) でしか届かず、取り上げた後も窓の下の呼び出しは走り続ける (場面 B の 3・6) | 急ぎの要求の遅れは、呼び手の更新の間隔と、走っている `batch` の 1 件の残りに左右される。AI-Router の側で縮める手段は猶予 (30 秒、定数) だけ |

## 試験で守られていること

- `models.rs:1044-1069` `other_models_wait_in_class_order`: 別のモデルの待ちはクラス順。
- `models.rs:1071-1090` `a_new_use_queues_behind_a_waiter_that_is_ahead_of_it`: 載っているモデルの新しい使用も、より急な待ち手を追い越さない。
- `models.rs:1092-1118` `batch_work_is_asked_to_yield_to_a_more_urgent_model`: `batch` は別のモデルの、より急な待ち手に譲るよう言われ、同じクラスには言われない。
- `llm_slots.rs:547-576` `a_more_urgent_class_goes_first_and_the_users_take_turns_within_it`: `acquire_for` の席はクラス順 (チャットの `take_slot` はこの道を通らない、G1)。
- `router/src/windows/tests.rs:223-227`: 窓は、より急な待ち手がいると `yield: urgent` を言われ、言われたままになる。
- `router/src/benchmark/tests.rs:524` `the_benchmark_yields_to_a_more_urgent_waiter`: ベンチマーク (一番低いクラス) は、同じグループを待つ急な要求の後ろに回る。これも待ちの順で、走っている呼び出しを止めるものではない。
