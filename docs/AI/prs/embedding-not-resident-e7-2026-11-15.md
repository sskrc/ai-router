# 埋め込みの常駐外し E7: 見た大きさを再起動をまたいで持つ・後ろの候補の WARN

方針: [embedding-not-resident-2026-11-15.md](../plan/open/embedding-not-resident-2026-11-15.md) §8・進捗表 E7。
E6 (dev の実機) が見つけた残り 2 件を直した。

## 1. ルーターの再起動の直後の最初の検索が、使用中のチャットを待つ

### 何が起きていたか

arbiter は、2 つのモデルを同じグループに一緒に載せるのは、**両方の大きさを知っているとき**だけ (規則 4)。大きさは、巡回が載っているモデルの状態から読む。ルーターは再起動すると何も知らないので、最初の検索の埋め込みは、大きさ不明として、使用中のチャットの呼び出しが終わるまで待った (最悪で `MODEL_WAIT` の 600 秒。待つあいだ使っていないモデルも下ろす)。両方の大きさが分かっていれば、0.02 秒で同時に載る。ルーターはセットアップのたびに再起動する。

### 直したこと

- **arbiter** (`core/src/arbiter/models.rs`): `GpuGroups::seed_size` (見積り)・`drop_estimate` (取り下げ)・`seen_sizes` (サーバーが言った大きさだけ。見積りを含まない) を足した。グループの表は、`sizes` のうち見積りの印 (`estimated`) を持つ。
  - `seed_size` は、すでに大きさ (見た値か、先の見積り) があるモデルには**何もしない**。見積りが見た値を上書きしない。
  - `observe_size` は、見積りの印を外して値を替える。サーバーの言う大きさが必ず勝つ。
  - 見積りは、規則 4 の計算 (`size_of`・`room_by_size`) では見た値と同じに使う。
- **置き場** (`router/src/size_book.rs`): `<data_dir>/model-sizes.json`。**`router.db` の表にはしなかった**。これは失っても困らない控えで、`router.db` はトークン・表・鍵を持ち、スキーマが違うと起動を止める。表を足すと、配備のたびに既存の `router.db` が `SchemaMismatch` で止まり、トークンも表も作り直しになる。別のファイルなら、読めなくても使わないだけで済む。ファイルは 0600、一時ファイルに書いて `rename` する (途中で止まっても古いファイルが残る)。
- **スキーマ** (`version: 1`): `{"version": 1, "models": [{group, service, model, size, identity, seen_at}]}`。`seen_at` は見た時刻 (ミリ秒)。`identity` は、サーバーの URL と、サーバーが名乗るモデル (AI サービスは `/api/ai/status` の `model`・Ollama は行のモデル名) を `url|model` に繋いだもの。版が違う・JSON でない・`models` が無いファイルは使わず、次の書き込みで作り直す。行ごとに読めない行は、その行だけ外す。移すコードは無い。
- **読み戻し**: `SizeBook::open` が読み、`seed` が見積りとして arbiter に渡す。大きさが 1 MiB 以上 1 TiB 以下・見た時刻が 30 日以内 (と、1 日より先の未来でない) の行だけ。0・負・巨大・数でない値は読まない。
- **古い値を信じすぎない**: 巡回で、サーバーが今名乗るモデル (`stated`) が行の `identity` と違えば、見積りを取り下げて行を消す (そのモデルは大きさ不明の 1 つずつに戻る)。見た値は `observed` の識別と一緒に書く。
- **書く頻度**: `follow` が、arbiter の見た大きさを行と比べ、大きさか識別が変わったときだけ書く。同じ大きさを見続ける行は、時刻の更新を 1 日に 1 回だけ。巡回のたびには書かない。書き込みは `spawn_blocking`。失敗は警告 (続けて失敗するときは 1 回だけ) で、巡回は続き、次の巡回でやり直す。
- **掃除**: サーバーに確かめられていない行は、表から行が消えたとき (表を読めて、空でないとき) と 30 日たったときに消す。
- **配線** (`router/src/vram.rs`): `run` の最初に `SizeBook::open`+`seed`、巡回のたびに `measure_seen` (`measure` に識別を言わせる版・`measure` はその包み) と `follow` と書き込み。

### 試験

- `router/src/size_book.rs`:
  - `a_size_seen_before_a_restart_lets_the_embedding_model_in_beside_a_busy_chat`: 書いた後、新しい arbiter (同じ置き場) で、ファイルが無いと使用中のチャットの後ろで待ち (2 秒で `None`)、読み戻すと待たずに載る。
  - `a_seen_size_replaces_the_estimate_and_is_not_replaced_by_it`・`a_new_observation_is_written_over_the_old_record`・`nothing_is_written_while_nothing_changes`・`an_estimate_of_another_model_is_taken_back`・`an_estimate_of_the_same_model_stays`・`broken_huge_negative_and_zero_values_are_not_read_back`・`records_of_gone_rows_and_old_ones_are_swept`・`a_failed_write_is_not_fatal_and_is_tried_again`。
- `core/src/arbiter/models.rs`: `an_estimate_stands_for_a_size_until_a_server_says_it`・`an_estimate_taken_back_is_unknown_again`。
- `router/src/vram.rs`: `the_round_says_the_model_each_service_has`。

## 2. CUDA が通る機械でも、起動のたびに Vulkan のプローブ失敗が WARN

`select_launches` (`core/src/embedding_service/child.rs`) は、プローブの失敗を WARN に出していた。古いランチャーは出さなかった。**前の候補が通ったあとの失敗は `debug`** にした。通る候補より前の失敗 (CUDA が通らず Vulkan に落ちる) と、どれも通らないときの失敗は、遅いバイナリが動く理由なので WARN のまま。ログの試験は無いので、試験は足していない。

## 検証と見られなかったこと

- `cargo test --workspace --locked --no-fail-fast`: ai-router 427 件・ai-router-client・llm-wire・ai-contract は全部通った。ai-router-core は 1 件 (`embedding_service::tests::a_child_that_logs_much_is_not_blocked_on_its_stderr`) が全体の並列の中で落ち、**単独の 2 回では 22 件とも通った** (子の起動の時間に頼る既存の試験の、負荷の下の揺れ。この変更が触れた経路ではない)。
- `cargo clippy --locked --workspace --all-features --all-targets -- -D warnings`・`python3 -I -m unittest discover -s scripts/tests`・`check-doc-links.py`・`check-code-doc-refs.py` は通った。
- 変異 2 件 (どちらも試験が落ちた): (1) `SizeBook::seed` が何も渡さない (読み戻さない) → `size_book` の 4 件が落ちた。(2) `seed_size` が、すでにある大きさを上書きする (古い値が見た値を上書きする) → `a_seen_size_replaces_the_estimate_and_is_not_replaced_by_it` と、再起動の試験が落ちた。

## 見られなかったこと

**dev の実機は見ていない** (再起動の直後の最初の検索が待たないこと・`model-sizes.json` が書かれること・Vulkan の WARN が消えること)。親が取り込んだ後に、ルーターを再起動して、使用中のチャットの最中の最初の埋め込みの待ちを測ること。識別 (`model` の名乗り) が実機の `/api/ai/status` の答えと合うか (`embedding_service` の状態が `model` を返す) も、実機で `model-sizes.json` を読んで確かめること。
