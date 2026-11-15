# 埋め込みを常駐から外す E1・E2 (子の寿命の共通部と embedding_service)

方針は [embedding-not-resident-2026-11-15.md](../plan/open/embedding-not-resident-2026-11-15.md) の段 E1 と E2、事実は
[調査](../research/open/embedding-not-resident-2026-11-15.md)。2026-11-15。**まだ配備していない**
(arbiter の規則 5・ルーターの配線・セットアップは後の段 E3a・E3b・E3c・E4)。この変更だけでも既存のビルドと試験は通り、
`ai-embedding.service` は今までどおり `llama-native-launcher` を動かす。

## E1 (`core/src/child_service/`・whisper の挙動は変えない)

whisper サービスの「子の寿命」の道具を切り出した。whisper は使う側に回っただけで、アイドルの下ろしは足していない。

| 部品 | 中身 |
| --- | --- |
| `pick_free_port`・`listener_belongs_to` | 子のポートと、そのポートで答えているソケットが子のものだという検査 (SC-16)。whisper から**そのまま移した** |
| `wait_until_ready` (`ReadyWait`) | 起動待ち。子が終わったら止める・答えが子のものでなければ使わない。whisper は 240 回×500 ms で同じ挙動 |
| `kill_and_reap` | kill して wait。返ったときプロセスは無い |
| `Resident` | `status` がロックを取らずに言う「載っているか」と、`compute_pids` の前後の差から知る子の番号・`vram_bytes` |
| `IdleClock` | 最後に使われた時刻。時刻は呼び手が渡す (試験で時計を止められる)。**whisper は使わない** |
| `StderrTail` | 子の標準エラーを別タスクで最後まで読み、末尾 64 KiB だけ持つ。whisper は今までどおり `Stdio::null()` |

whisper の試験は**期待値を変えていない**。変えたのは `whisper_service/mod.rs` の試験の補助 (`test_state()` が `Resident::new(true)` を
作る・`state.loaded.load(..)` が `state.resident.is_loaded()`) の 2 行で、`a_listener_is_known_by_the_process_that_holds_it` は
`child_service/tests.rs` へそのまま移した。

## E2 (`core/src/embedding_service/`・`core/src/bin/embedding_service.rs`)

`llama-server --embedding --pooling cls --parallel 1 …` を子として**最初の要求 (か `/api/ai/load`) で**起動し、`/api/ai/unload`・
アイドル (既定 600 秒)・最後の要求から 600 秒で kill して下ろす。`/v1/embeddings` は本文をそのまま子へ通す。

- 要求は子のセッションを**読み取りで**持ち、起動・unload・アイドルの下ろしは**書き込みで**持つ。unload は進行中の要求を待ってから kill し、同時に来た冷たい起動の要求は 1 つの子を共有する (`acquire`)。`--parallel 1` と順番はそのまま (サービスは待ち列も並列も足さない)。
- `status` はロックを待たない (`try_read`)。子が死んでいれば `loaded: false`。
- 子の死: 次の要求で作り直す。要求の中で死んだ要求は 502。接続できなかったときだけ 1 回やり直す。起動に失敗したら 5 秒は再試行しない (待っていた要求が順に起動を繰り返さない)。
- 子は `contained` (環境を空にする) で起動し、渡すのは今回の起動だけの鍵 (`LLAMA_API_KEY`)・`LD_LIBRARY_PATH` だけ。ポートは空きポート、答えたソケットが子のものであることを確かめる。親が死んだら kernel が子を kill する (`PR_SET_PDEATHSIG`)。
- 子の標準エラーは `StderrTail` が読む (詰まらない)。起動に失敗したときは末尾をログに出す。
- 子の答えは信じない: 16 MiB まで読み、`embedding_server::parse` (本文の件数・有限の数・同じ大きさ) と、この起動で最初に見た次元との一致を確かめてから通す。要求は 8 MiB・64 件まで、`input` の形を確かめてから子を起こす。
- バイナリの選び方 (CUDA → Vulkan → CPU・起動の試験) はサービスの起動時に 1 回。子の起動が失敗したら次の候補へ。
- BGE-M3 のライセンス: `BAAI/bge-m3` も `ggml-org/bge-m3-Q8_0-GGUF` も **MIT** (Hugging Face の表示を 2026-11-15 に読んだ)。llama.cpp は MIT。`about` に出す。

### E3〜E4 に渡す契約

| 項目 | 内容 |
| --- | --- |
| 実行ファイル | `embedding_service` (`ai-router-core` の bin)。ビルドは `cargo build --release -p ai-router-core --bin embedding_service` (`setup/container/60-builds.sh` の `core_bins`)。引数なし。ユニットの `ExecStart=$RUST_TARGET_DIR/release/embedding_service` |
| 待ち受け | `127.0.0.1:6900` 固定。ポートは `deploy/ai-services.json` の `embedding` の `port` (`ai_services::port("embedding")`)。**`LLAMA_CPP_EMBEDDING_SERVER_HOST/PORT` はもう読まない**。鍵は照合しない (ループバックの番人だけ) |
| 環境変数 (読む) | `AI_EMBEDDING_NATIVE_MODEL` (GGUF のパス・必須)・`AI_EMBEDDING_NATIVE_THREADS` (4)・`_CONTEXT` (8192)・`_BATCH` (8192)・`_UBATCH` (8192)・`_GPU_LAYERS` (999)・`AI_EMBEDDING_NATIVE_BACKEND_STATE_DIR` (選んだ束の記録)・**`AI_EMBEDDING_MODEL_IDLE_TIMEOUT`** (秒・既定 600・0 以下で下ろさない)。バイナリの探索は今までの `AI_ROUTER_NATIVE_*`・`LLAMA_CPP_BIN`・`LLAMA_CPP_BACKEND`・`LLAMA_CPP_LIBRARY_PATH` |
| 環境変数 (もう読まない) | `LLAMA_API_KEY`・`LLAMA_CPP_EMBEDDING_SERVER_API_KEY`・`LLAMA_CPP_EMBEDDING_SERVER_HOST/PORT`・`AI_EMBEDDING_NATIVE_BIN` (今も `native_binaries` が候補に足す。サービスの探索はそれを通る) |
| 起動完了の確かめ | `GET /api/ai/status` が 200 (**モデルは載らない**)。`ExecStartPost` の `/v1/models` は使えない (サービスは `/v1/models`・`/health` を持たない) |
| ユニットに要るもの | 子の `llama-server` をネイティブスタックから起動できる・モデルを読める・`nvidia-smi` を実行できる・`/proc/net/tcp` と**自分の子**の `/proc/<pid>/fd` を読める (whisper と同じ)・SIGTERM でグレースフルに止まる。`Restart=always`・`ExecStartPre` の nft・`KillMode=control-group` はそのまま。子は同じ cgroup |
| ループバックの番人 | 子は**毎回ランダムな空きポート**で待つ (127.0.0.1)。持ち主はサービスと同じ利用者。子は起動ごとの鍵 (`LLAMA_API_KEY`) を要求する (`/health` を除く) ので、ポートの持ち主の規則が無くても使われないが、E4 で「ユニットの利用者以外はループバックの子のポートへ行けない」ことを見る |
| 子の鍵が守る範囲 | 子の鍵 (`LLAMA_API_KEY` の環境) が守るのは**別の uid だけ**。同じ uid のプロセスは `/proc/<pid>/environ` で読める (子は exec でダンプ可能に戻る)。同じ uid は脅威に含めない (whisper のユニットと同じ前提)。E4 の子 (ユニットの利用者・番人) もこの前提で組む |
| 話す要求 | 下の表 |

| 要求 | 応答 |
| --- | --- |
| `GET /api/ai/status` | `200 {"status":"ok","mode":"embedding","enabled":bool,"loaded":bool,"busy":bool,"model":"<GGUF のファイル名>","vram_bytes":int\|null}`。`enabled` = モデルのファイルがあり llama-server が見つかっている。`vram_bytes` は載っていて `nvidia-smi` が子を見られるときだけ |
| `POST /api/ai/load` | `200 {"status":"ok","loaded":true,"busy":bool}`。載せるのに失敗したら `500 {"error":{"code":"failed",…}}` |
| `POST /api/ai/unload` | `200 {"status":"ok"}`。**進行中の要求が終わるのを待ってから**子を kill する (返ったときプロセスは無い)。下りていても成功 |
| `GET /api/ai/about` | `200 {"engine":"llama.cpp","version":"","model":"BAAI/bge-m3 (GGUF, Q8_0)","license":"MIT","credits":[…]}` (`version` は空) |
| `POST /v1/embeddings` | 本文を子へそのまま通す。`input` が文字列か 1〜64 件の配列でなければ `400 invalid_request`・8 MiB 超は `413`。子が拒んだ 400/413/422 はそのまま (`invalid_request`/`too_large`)・それ以外の失敗と、形の検査に落ちた答えは `502 failed` |

ルーター側 (E3b) の注意: 死活の探りは `GET /api/ai/status` (`AiService::probe`) にする。`/health` は 404。行の `api_key` を送ってもサービスは見ない (ヘッダは子へ渡さない)。

## レビューでの直し

読むだけのレビューで出た中〜低 5 件と細かい 4 点を直した。

| # | 直し |
| --- | --- |
| 1 | 起動待ちを回数だけでなく**壁時計の期限**で切る (`ReadyWait.deadline`)。embedding は起動全体 (launch が複数でも合わせて) で 2 分 (`ReadyLimits.total`)・期限を過ぎたら次の launch を試さない。whisper の回数 (240×500 ms) はそのまま、期限 120 秒を足した。試験: 応答しない子で期限どおりに諦める (共通部・サービス) |
| 2 | 起動中の `unload` は起動を**中断する** (`abort_start` を立て、起動の待ちが次の確認で子を kill して返る)。中断された起動は失敗の数に入れない。失敗のたびのバックオフは 5 秒から倍にして 60 秒まで (`StartBackoff`)・起動に成功したら戻す。試験: unload が 10 秒内に返る・子が消える・次の要求がすぐ起動する・バックオフの列 5/10/20/40/60/60 |
| 3 | 起動の前後で増えた pid を自分の子と見なす前に、`/proc` の親をたどって子か子孫であることを確かめる (`adopt_device_pid`)。見えて子孫でないものは採らない (`vram_bytes` は不明になる)。この PID 名前空間に無い番号は確かめられず採る (ユニットの名前空間はこちら)。CPU で動かす (`-ngl 0`) ときは探さない。`vram_bytes` は、見つけた番号があればそれだけを、無ければ子の番号を聞く。試験: 別プロセスの pid が増えても採らない・子孫は採る・名前空間の外は採る (変異: 確認を外すと落ちる) |
| 4 | `embedding_server::parse` の有限性を `f32` にしたあとで見る (1e300 は f64 で有限・f32 で inf)。試験 (共通部とサービス) |
| 5 | 直さず前提を書いた (上の契約表「子の鍵が守る範囲」) |
| 細 | `input` は文字列か文字列の配列だけ (数の配列・混ざった配列は 400)・`pick_free_port` が取れなければ関数全体でなく次の launch・`pre_exec` に prctl のあと `getppid` の再確認 (親が既に死んでいれば `_exit`)・要求が取り消されて future が落ちても古い子の番号を覗かせないよう、`mark_loaded(false)` を子の終わりを待つ前に移した (`acquire`・`unload`・アイドルの下ろし) |

## 方針とのずれ

1. **`llama-native-launcher` は消していない**。ユニットが今も使うので、消すと E4 までの間セットアップが壊れる。選び方の部分は `embedding_service` に写したので、E4 がユニットを替えるときに一緒に消す。
2. **子に起動ごとのランダムな鍵を付けた** (方針は「`--api-key` は付けない」)。設定の鍵を廃止する話 (質問 2) とは別で、メモリの中の使い捨て。コマンドラインでなく環境変数で渡す。
3. **親が死んだら子を kill する** (`PR_SET_PDEATHSIG`) を足した (whisper にはまだ無い。whisper には足していない)。

## 検証

- `cargo test --workspace --locked --no-fail-fast`: 全部通った (ai-router 408・ai-router-core 411 (うち child_service 7・embedding_service 18・whisper_service は期待値そのまま)・llm-wire 102・ai-contract 10・ai-router-client 11・image 系 16)。
- `cargo clippy --workspace --locked -- -D warnings` と `--all-features --all-targets` の両方: 警告なし。
- `python3 -I -m unittest discover -s scripts/tests` 23 件 OK・`check-doc-links.py` 0 件の壊れ・`check-code-doc-refs.py` OK。
- 模擬の `llama-server` (Python 標準ライブラリだけ。`python3` が無ければ skipped) で、遅延起動・引数・8 つの同時の冷たい起動が 1 回・unload で子が消える・unload が進行中を待つ・アイドル (時計を止めた試験と本物の巡回)・子が死んだら次の要求で作り直す・要求の途中で死んだら 502 のあと復帰・形の悪い答え 7 種と次元の食い違い・要求の検査・起動失敗の再試行の間隔・標準エラー 300 KB・取り決めの例 (`ai-service-lifecycle.json`)。
- 変異試験 6 件はすべて落ちた (落ちた試験を括弧に): アイドルで下ろさない (`the_idle_clock_unloads_the_model_after_the_timeout`・`the_idle_watch_unloads_the_model_by_itself`)・unload で子を kill しない (`unload_kills_the_child_…`)・二重に起動する (`requests_that_arrive_together_start_the_child_once`)・答えの形の検査を外す (`an_answer_that_is_not_the_vectors_asked_for_…`)・標準エラーを読まない (`a_child_that_logs_much_is_not_blocked_on_its_stderr`)・答えたソケットが子のものか見ない (`a_child_is_ready_only_by_its_own_answer`)。二重起動の変異は最初の試験が単一スレッドで競りが起きず通ってしまったので、全員が「子が無い」を見てから起動に入る形に試験を直した (直したあとで落ちる)。

### レビューでの直しのあとの検証

- `ai-router-core` の `embedding_service`・`child_service`・`whisper_service`・`embedding_server` の試験 42 件が通った (whisper の期待値は変えていない)。
- `cargo test --workspace --locked --no-fail-fast` が全部通った (ai-router 408・ai-router-core 416・llm-wire 102・ai-contract 10・ai-router-client 11・image 系 16)。clippy (`--all-features --all-targets -D warnings`) 警告なし。
- unittest 23 件 OK・doc-links 0 件の壊れ・code-doc-refs OK。
- 変異試験: 起動待ちの期限を外す (`a_child_that_never_says_it_is_ready_is_given_up_at_the_deadline`・`a_child_that_never_answers_is_given_up_at_the_deadline_or_when_cancelled` が落ちる)・新しい pid が子の子孫か確かめない (`a_new_process_of_the_driver_is_taken_only_if_it_descends_from_the_child` が落ちる)。どちらも元に戻して差が空であることを確かめた。
- 試験が無いもの: `mark_loaded(false)` を子の終わりの前に移したこと・`pre_exec` の `getppid` の再確認。

## 見られなかったこと

- 本物の `llama-server`・BGE-M3・`nvidia-smi` での `vram_bytes` (whisper と同じ仕掛けを使うが、この段では実機に触れていない)。冷たい起動の秒数・経路の上乗せは E6。
- `PR_SET_PDEATHSIG` で親の死に子が消えること (試験なし)。
- 本物のユニット (`ExecStart`・番人) は E4。
