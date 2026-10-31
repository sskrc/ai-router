# YuE2-Turbo の送信中の取り消しの競合 (2026-11-01)

[ai-router-job-cancel-race-2026-11-01.md](ai-router-job-cancel-race-2026-11-01.md) の「残したこと」の 1 つめを直した。方針の進捗表の行は増やしていない。

## 欠陥

`Yue2Turbo::admitted` (`core/src/ai_service_client/yue2_turbo.rs`) が、要求の送信そのものを `cancel` と `tokio::select!` で競わせていた。Turbo がジョブを作った直後、その id を載せた応答が届く前に取り消すと、応答の future が捨てられ、id を失う。Turbo のジョブは誰にも止められないまま GPU を使い続ける。

音楽 (`submit`) とカバー (`cover`) の両方がこの関数を通る。呼び手は `MusicEngine::start` / `start_cover` (`core/src/ai_service_client/music.rs`) で、RAG-System の音楽・カバーのジョブ (`src/services/user_jobs/music.rs`・`src/ai_chat/music.rs`)、ベンチマーク (`src/benchmarks/heavy.rs`)、AI-Router の `compose` (`router/src/job_runner.rs`) が共有している。

## 直し方

`admitted` の取り消しの見方を変えた。

- 見るのは、要求を送る前 (`is_cancelled`) と、満杯の待ち (`Retry-After` の眠り) の中だけ。満杯の待ち (最長 30 分) は、前と同じく取り消しですぐ止まる。
- 送信を始めたら、応答を受け取るまで取り消さない。最長は `SEND_TIMEOUT` の 600 秒。
- 応答のジョブを受け取ったあとに取り消しを見て、来ていたら、そのジョブを id で `cancel` (`POST /v1/jobs/{id}/cancel`) してから `"cancelled"` を返す。ペア (`n: 2`) は親の id で子ごと止まる。
- 取り消しが来ていなければ、動きは前と同じ。呼び手の側は変えていない。`"cancelled"` を返すところは前と同じで、AI-Router の `engine_failed` が `Failure::Cancelled` にする。

AI-Router (`job_runner.rs`) の `start_token` は、Turbo にジョブの token を渡し続ける。コアが送信中の取り消しを待ってくれるので、これで孤児は出ない。変えたのは `start_token` のコメントだけ (「まだ残っている」の注意を外した)。

## 確かめ方

- 決定的な試験を足した。負荷には頼らない。
  - `mock_turbo.rs` に、Turbo がジョブを作ってから応答だけを止める口 (`hold_answers`・`held`・`release`) と、止めたジョブの数 (`cancelled_jobs`)、429 の `Retry-After` の秒数 (`TurboBehavior::retry_after`) を足した。
  - `yue2_turbo::tests::a_cancel_while_the_answer_is_held_stops_the_job_it_made`: 応答を止めている間に取り消し、応答を放す。`"cancelled"` が返り、Turbo のジョブが 1 つ止まっていること。曲とカバーの両方。
  - `yue2_turbo::tests::a_cancel_before_sending_or_in_a_wait_sends_no_more`: 取り消し済みなら何も送らないこと。`Retry-After` 60 秒の満杯の待ちを取り消しですぐ抜けること。
  - `router/src/job_api/cancel_race_tests.rs` の `a_turbo_job_deleted_as_turbo_takes_it_does_not_leave_turbos_job`: AI-Router のジョブ (音楽とカバー) を、Turbo の応答が止まっている間に `DELETE` する。Turbo のジョブが止まり、ジョブの枠が空くこと。
- 直す前のコード (`select!` に戻した版) では、コアの試験とルーターの試験が落ちた (止まったジョブが 0 件)。直した版では通る。コアの取り消しの 2 つは 3 回続けて通った。
- `cargo test -p rag-core --lib`: 前から落ちる 1 件 (`converter_sandbox::…a_directory_holding_the_converters_own_program_is_not_covered`、この機械の mount namespace が要る) 以外は通る。
- `cargo test -p fs --lib`: 1,655 件が通り、落ちたのは前から落ちる 3 件 (`a_child_cannot_read_the_workers_environment`・`pdftotext_and_soffice…`・`a_job_reserves_the_disk_until_its_work_is_over`)。最後の 1 つはディスクの空きと割り当てに依る試験で、単独でも同じ理由で落ちる。この修正と関係はない (`user_jobs` の `OutputQuota`)。
- `cargo test -p ai-router`: 229 件が通る。
- `cargo clippy -p rag-core -p ai-router --all-targets -- -D warnings`: 指摘なし。`--workspace` では前から出る `subtitle_translate.rs` の `await_holding_lock` 1 件だけ。

## 残したこと

- 送信の応答を待つ間 (最長 600 秒。カバーは録音の送信を含む) は、取り消しが効かない。Turbo が応答しないままのときは、ジョブの枠と順番をその分だけ持ち続ける。AI-Router の `music-gen` の開始 (最長 120 秒) と同じ型の割り切り。
- 応答が届かなかった場合 (接続が切れるなど) は、Turbo にジョブがあっても id が分からない。`Idempotency-Key` で同じ要求を送り直せば同じジョブが返るが、取り消しのためだけに送り直す仕組みは作っていない。
