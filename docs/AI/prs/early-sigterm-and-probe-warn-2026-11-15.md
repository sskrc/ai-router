# 起動の途中の SIGTERM と、通った後の候補の WARN (2026-11-15)

[dev への配備の記録](dev-redeploy-after-cleanup-2026-11-15.md) の「見つけたこと」の 1 と 2 を直した。

## 1. 起動の途中の SIGTERM が捨てられ、停止に 90 秒かかった

**原因**: `PrivatePIDs=yes` のユニットの本体は PID 1 で、ハンドラの無い SIGTERM をカーネルが捨てる。Rust のサービスの `process::stop_requested()` は、サーバーが立ち上がって `with_graceful_shutdown` の future が最初に poll されるまで SIGTERM を取らなかった。`ai-embedding` ではその前に `select_launches` (バイナリの試し起動、数秒) がある。ai-worker (Python) も同じで、uvicorn が SIGTERM を取るのは、torch などの import とアプリの作成のあとだった。

**直したもの**

| どこ | 何を |
| --- | --- |
| `core/src/process.rs` | `stop_requested()` を `StopSignal` に置き換えた。`install()` は呼んだ時点で SIGTERM・SIGINT を同期的に登録し、要求は保たれる (あとから `requested()` を呼んでも解ける)。`blocking_unless_stopped` は、止まりの要求が先に来たら、ブロックする仕事を待たずに `None` を返す。 |
| `core/src/bin/embedding_service.rs`・`whisper_service.rs` | `forbid_inspection` (システムコール 1 つ) とランタイムの構築の直後、ログの初期化・起動処理より前に `StopSignal::install()`。終わりは `runtime.shutdown_timeout(5s)` (試し起動のスレッドを待ち過ぎない)。 |
| `core/src/embedding_service/mod.rs` | `run(stop)`。試し起動は `blocking_unless_stopped` で待ち、止まりの要求が来たら試し起動を取り消して (`native_binaries::cancel_probes`) きれいに終わる。起動後の止まりでは、子の起動待ちの要求を `abort_start` で手放し、子は kill して回収する。進行中の要求が 5 秒で終わらなければ戻る (子は `die_with_the_service` でカーネルが kill)。 |
| `core/src/native_binaries.rs` | 試し起動の `run_probe_command` が取り消しの旗を見て、走っている子を kill・wait して返る。取り消された結果はキャッシュしない。 |
| `core/src/whisper_service/mod.rs` | `run(stop)`。5 秒のタイマーの `process::exit` を、`select!` の枝にした (戻ってから作業場所を消す)。 |
| `router/src/server.rs` | ルーターも同じ型で、`serve` の最初で `StopSignal::install()`。DB を開く・変換器の準備・bind の間の SIGTERM を取りこぼさない。 |
| `apps/ai-worker/early_stop.py`・`main.py` | `main.py` の最初の行 (`import early_stop`) で SIGTERM のハンドラを入れ、きれいに (終了コード 0) 終わる。uvicorn が動き出せば uvicorn のものに替わる。 |

**試験**: `process.rs` (来る前の要求が保たれる・ブロックする仕事を手放す・`main` の順序の番人)、`embedding_service/tests.rs` (起動の途中の停止が試し起動を待たずに 3 秒以内で終わる・モデルの読み込み待ちの停止が子を kill して 4 秒以内に終わる)、`native_binaries.rs` (取り消された試し起動の子が回収される)、`apps/ai-worker/tests/test_early_stop.py`。

## 2. `probe rejected the native binary` の WARN

`probe_selection` が、失敗のたびに WARN を出していた。CUDA が通る機械でも `select_launches` が Vulkan の候補を試して 1 行残った。**水準は呼び手が決める** ことにした。`probe_selection` は debug。`select_launches` は、前に通った候補が無いときだけ WARN (E7 のまま)。`resolve_component_candidates` の探索 (最初に通った候補で止まる) は、通る前に落ちた候補に WARN を出す。選べる候補が 1 つも無いときは、候補ごとの WARN と "no candidate passed" の WARN が残る。ログの試験は無いので、試験は足していない。

## 検証

`cargo test --workspace --locked --no-fail-fast`・clippy・`scripts/tests`・doc-links・code-doc-refs の結果は、コミットの報告に書いた。実機 (`systemctl start --no-block ai-embedding; sleep 0.4; systemctl stop ai-embedding`) は、dev への配備のあとに親が確かめる。
