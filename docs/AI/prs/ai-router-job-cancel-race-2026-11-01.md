# AI-Router のジョブの取り消しの競合 (段 R5 の小さな修正、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/done/ai-router-2026-11-01.md) の R5。前の記録は [ai-router-services-api-2026-11-01.md](ai-router-services-api-2026-11-01.md) と [ai-router-upscale-job-2026-11-01.md](ai-router-upscale-job-2026-11-01.md)。進捗表の行は増やしていない。

## 何が起きていたか

エンジンが仕事の開始の要求を受け付けた直後にジョブを `DELETE` すると、エンジンのジョブが消えずに残り、エンジンは誰のためでもない仕事で GPU を使い続けた。負荷が高いと `job_api::tests::a_job_that_is_deleted_stops_the_engine_and_frees_its_place` が 3 回に 1 回ほど落ちたのは、この競合が出たため。

## 根拠

- `router/src/job_runner.rs` の `separate` が、開始の要求 `service.separate(...)` を `tokio::select!` で `cancel` と競わせていた。取り消しが勝つと要求の future が捨てられる。エンジンがもうジョブを作っていても、その id は捨てた応答の中にあるので、ルーターは消す相手を知らないまま止まる。
- エンジンのジョブを `cancel` で消すのは `AiService::await_job` で、これは id を持ってから始まる。id を受け取る前の取り消しは、そこまで届かない。
- 同じ型が `compose` (音楽) にもあった。`MusicEngine::start` (`core/src/ai_service_client/music.rs`) の `music-gen` の枝は、開始の要求を `select!` で `cancel` と競わせる。
- 高解像度化 (`upscale`) は、エンジンのジョブを持たない。この機械の子プロセスなので、この型ではない。

## 直し方

- `separate`: 開始の要求を取り消さず、最後まで待つ (長くても `START_TIMEOUT` の 120 秒)。そのあとの `engine_jobs::finish` → `await_job` が `cancel` を見て、エンジンのジョブを id で消す。取り消しが来ていなければ、動きは前と同じ。
- `compose`: `music-gen` の開始には、取り消されない新しい token を渡す (`start_token`)。取り消しは次の `await_done` が見て、同じく id で消す。
- `job_api/tests.rs` の `a_job_waiting_for_its_turn_can_be_deleted`: 別の揺れも直した。1 件目が `running` になっても、ffmpeg が WAV を作っているうちはエンジンに届いていない。負荷が高いと、固定の 200 ms のあいだに届かないまま 1 件目が消され、「エンジンに 1 件」が 0 件になって落ちた。エンジンに届くまで待ってから消す。競合の修正とは別の、試験の待ち方の誤り。

## 確かめ方

- 決定的な試験を足した (`router/src/job_api/cancel_race_tests.rs`)。本物のモックエンジンの前に、応答を止める小さな関所を置く。要求はすぐエンジンに届いてエンジンはジョブを作り、その応答だけを関所が持つ。試験が `DELETE` してから関所を開ける。順番は試験が決めるので、負荷は要らない。分離と音楽の 2 つ。
- 直す前のコードに戻して流すと 2 つとも落ちた (エンジンのジョブが 1 つ残る)。直した版では通る。
- `cargo test -p ai-router` を 6 回続けて流し、228 件が毎回通った。CPU を 2 コア分塞いだまま `job_api` を 3 回流しても通った。
- `cargo clippy -p ai-router --all-targets -- -D warnings`: 指摘なし。

## 残したこと

- **(直した: [yue2-turbo-cancel-race-2026-11-01.md](yue2-turbo-cancel-race-2026-11-01.md)) YuE2-Turbo の開始 (音楽とカバー) に、同じ競合が 1 つ残っている。** `Yue2Turbo::admitted` (`core/src/ai_service_client/yue2_turbo.rs`) が、要求の送信そのものを `cancel` と競わせている。送信中に取り消すと、Turbo が作ったジョブの id を失う。直すには `admitted` の中で、取り消してよいのを「待ち (`Retry-After` の眠り) と、送る前」に限り、送信中の要求は応答まで待つ必要がある。ただし `rag-core` を変える作業になる (今回は `router/` の範囲に止めた) うえ、`Yue2Turbo` は RAG-System のベンチマーク (`src/benchmarks/heavy.rs`) とも共有している。次のどちらかを利用者が決める。
  - `admitted` を直す (送信中は取り消さない。Turbo の `Idempotency-Key` は呼び手が決める)。
  - いまのまま、閉じた窓の確率に任せる。
  今回 `start_token` が Turbo にはジョブの token を渡し続けるのは、満杯の待ち (最長 30 分) を取り消しで止められるようにするため。
- 開始の応答を待つ間 (最長 120 秒) 取り消しは効かない。エンジンが応答しないままのときは、ジョブの枠とエンジンの順番をその分だけ持ち続ける。
