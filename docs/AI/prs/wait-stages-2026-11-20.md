# W1: 待ちの状態を広げる (2026-11-20)

方針: [router-holds-no-files-2026-11-20.md](../plan/open/router-holds-no-files-2026-11-20.md) 段 W1 (判断 J7、取り決め「待ちの出来事」)。事実: [streaming-audio-and-wait-status-2026-11-20.md](../research/open/streaming-audio-and-wait-status-2026-11-20.md) B1〜B3。

## 変えたこと

- チャット (`X-AI-Wait-Events: 1` を付けた `stream:true`): `ai_router_wait` のデータに `stage` を足した。`slot` (LLM の行のスロット待ち、今までの)・`queue` (GPU グループの順番待ち。`ahead` は前にいる要求の数)・`loading` (モデルの読み込み。`ahead` なし)。各 stage は状態が変わるたびに出し、待ちが終われば `done:true` を 1 回出す。`slot` の `done` は今までどおり `ahead:0` を持つ。
  - `queue` と `loading` の出どころは GPU グループの表 (`arbiter::models`): 待つ間は `Queued{ahead}`、前にいるモデルを下ろしている間 (`Evict`) は `Loading`。さらに、表に無かったモデル (`ModelHeld::is_fresh`) は、サーバーがこの呼び出しのために読み込むので、最初の言葉 (または思考・プロンプトの読み取り・何も言わずに終わる段) までを `loading` にする。
  - 付けない要求の流れは今のまま (試験で、SDK が読む流れが付けた場合と同じで、`ai_router_wait` を含まないことを確かめている)。
- 2 回目以降のステップ: 理由は「最初の 1 片が HTTP の状態を決める」ので、待ちの通知を最初のステップだけにしていたことだった (`first` の旗)。2 回目以降は、検索の結果の block を送った後で開いている block が無く、既に 200 を返しているので出して差し支えない。旗をやめ、毎ステップ出す (`web_search/tests.rs` の `the_wait_of_a_later_step_is_told_too`)。
- ジョブの `progress.state` にも同じ値: `queued` (スロットまたは GPU の順番待ち。`ahead` を付ける)・`loading` (モデルを下ろしている間と、表に無かったモデルが読み込まれる間。最初の段が来るまで)・`running`。先頭の `queued` は `ahead` なし。
- `ai-router-core`: `GpuGroups::use_model_noting` (待ち方を言う版。`ModelWait::{Queued{ahead}, Loading}` と、読み込まれたかの印を返す)・`gpu_group::use_key_noting`/`use_llm_noting`・`ModelHeld::is_fresh`。`ai-router`: `Call::engage_noting`・`Engaged::model_is_fresh`。
- `ai-router-client`: `extensions::WaitStage {Slot, Queue, Loading}`・`Wait { stage, ahead, done }` (`stage` の無い古い形は `Slot`)。ai-chat/RAG-System のハーネスが `Wait::of(event)` で読むときは `stage` で出し分ける。
- 音・画像など同期の API (`engage_row` の道) は、本文が音・画像なので出来事は流さない (取り決めどおり)。呼び手は要求を出した時点で「待ち」の表示にする。

## 注意 (誤検出)

- 表に無い = 「読み込み中」と見なすので、ルーターを再起動した直後に、サーバーが既に載せているモデルを最初に呼ぶと、最初の言葉までの短い間 `loading` が出ることがある (巡回の読み取り `observe_loaded` で表が埋まれば出なくなる)。

## 検証

- `cargo test -p ai-router -p ai-router-client`、`cargo test -p ai-router-core --lib -- arbiter gpu_group`、`cargo clippy -p ai-router -p ai-router-client -p ai-router-core --all-targets` (既存の 1 件を除いて警告なし)。
- 試験: `completion/tests/extensions.rs` (`the_gpu_queue_and_the_loading_are_told_only_to_a_caller_that_asks`・`a_model_that_is_not_loaded_is_told_as_loading`。両方言語、付けない場合の流れが同じ)・`job_api/tests.rs` (`a_job_tells_that_it_queues_and_that_it_loads`)・core の `a_request_that_waits_is_told_how_it_waits`。
