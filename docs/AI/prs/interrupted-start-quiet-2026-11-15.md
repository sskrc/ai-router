# 起動の途中の停止を静かにする (2026-11-15)

[dev への配備の記録](dev-redeploy-early-sigterm-2026-11-15.md) の「見つけたこと」の 1・2・3 を直した。直前の直しは [early-sigterm-and-probe-warn-2026-11-15.md](early-sigterm-and-probe-warn-2026-11-15.md)。

## 1. 取り消された試し起動が「全候補だめ」の WARN になる

`resolve_component_candidates_uncached` が、停止で取り消された試し起動の結果 (`ok: false`) を拒否として数え、`probe rejected` を 3 行と `no candidate passed … keeping the static order` を 1 行 WARN で出していた。しかも、その並びを**プロセスの解決のキャッシュに入れていた**。

- `native_binaries.rs`: 並べる部分を `order_by_probe` に出した。1 つ試すたびに停止を見て、止まっていれば `Resolved::Interrupted` (静的な並びのまま) で返る。WARN は出さない。通ったときと全部だめだったときだけ `Resolved::Done` で、WARN も従来どおり。
- `resolve_cached`: `Done` だけをキャッシュする。`Interrupted` は返すだけ。
- 試験 (`native_binaries.rs`): `a_resolution_cut_short_by_a_stop_is_quiet_and_not_kept` (停止のあとは試し起動が続かない・ログに `probe rejected`/`no candidate`/`WARN` が無い・`Interrupted` はキャッシュされず `Done` はされる)、`rejections_that_are_not_a_stop_are_still_warned` (停止でない拒否は従来どおり WARN)。
- ログの試験の道具 `Logs` は router の `testing.rs` にあったので、`core/src/test_logs.rs` (test / `test-support`) へ移し、router は再エクスポートした。

## 2. 起動の途中の停止でユニットが `failed (Result: signal)` になる

`ExecStartPost` の待ち (`sh -c` の curl ループ) が停止の SIGTERM (cgroup 全体へ) で殺され、制御プロセスが signal で終わると systemd はユニットを failed にする。**`SuccessExitStatus=` は主プロセスにだけ効き、制御プロセス (`ExecStartPre`/`ExecStartPost`) には効かない**ので、足す案は取らず、待ちの script が TERM を受けたら正常終了する形にした。`Restart=` は変えていない。

- `setup/container/95-units.sh`: `ai-embedding` の `ExecStartPost` の頭に `trap "exit 0" TERM;`。`ExecStartPost` を持つユニットはこれだけ (`ai-whisper` と ai-worker の各ユニットには無い。前の記録の `ai-whisper` の 1 回は、`ExecStartPre` の `nft` が殺された別の経路と思われる。nft は一瞬で終わるので、直していない)。
- 試験 (`setup_script.rs`): `the_embedding_service_holds_no_key_and_is_guarded_in_its_stead` に、描画されたユニットの待ちを実際に `sh` で起こして SIGTERM を送り、終了コード 0 で終わることを足した。

## 3. モデルの読み込みの最中の停止の `llama-server did not come up`

`start_child` は、待ちが `false` で返ったとき、手放した理由を見ずに WARN を出していた。手放しの要求 (`abort`: 停止か unload) が立っていれば INFO (`llama-server given up while it loaded; the start was ended`)。立っていなければ従来どおり WARN。

- 試験 (`embedding_service/tests.rs`): `a_start_ended_while_the_model_loads_is_info_and_a_child_that_dies_is_warn` (読み込みの最中に abort → INFO だけ・WARN 無し。起動で死ぬ子 → WARN のまま)。

## dev での確認

コード `9141dbe` を `git archive` した clean の写し (`~/ai-router-2026-11-09-clean`、コミット名 `ai-router HEAD 9141dbe`) から `DEV_PUBLIC_BIND_ADDRESS=10.172.186.1 ./ai-router-setup.sh --dev` を `~/claude-heavy.sh` の枠で流した (`ai-router-dev` だけ)。

- **setup は rc=0・2 分 02.8 秒** (前回 3 分 57 秒)。旧ビルドの `ai-embedding` を止める待ちは**無くなった**: 起動の途中の止め (`23:15:11`) は 0.4 秒で終わり、`stop-sigterm timed out` は出ていない (ビルドの 1 分 12 秒を除くと、残りはコンテナの起こし直しの 25 秒など)。この止めは**旧ビルド (`79224d7`)** に当たったので、journal には旧ビルドの WARN 4 行と `failed (Result: signal)` が 1 回だけ残っている (今回の直しの前の動作)。
- 新ビルドで `systemctl start --no-block ai-embedding; sleep 0.4; systemctl stop ai-embedding` を 5 回: **停止 0.01 / 0.12 / 0.15 / 0.11 / 0.10 秒・毎回 `systemctl --failed` は空・状態は inactive**。0.3〜3 秒後の止め 9 回 (0.3・0.4×3・0.5・0.7・1・2・3): 停止 0.01〜0.14 秒・failed 0 回。`ai-whisper` の 0.4 秒後の止め 5 回: 各 0.01 秒・failed 無し。
- この間の journal の warning 以上 (`console-getty`・`networkctl` を除く): **無し**。サービスの WARN 行も 0 (前は止めのたびに 4 行)。
- モデルの読み込みの最中の止め (埋め込みの要求の 0.5・0.8・1.2 秒後、`llama-server` が走っている): 停止 0.13〜0.20 秒・failed 無し・孤児 0・warning 以上は無し。`llama-server given up while it loaded; the start was ended` は INFO で 3 回出た。
- 通常の起動: 全サービス active (12 ユニット)・`--failed` 空・孤児 0。埋め込み (`bge-m3`) 200・2 件・1024 次元。読み上げ → 文字起こし 200 (`Hello, this is a test of the transcription ceviche.`: 前回の記録は正確に一致、今回は ASR の揺れで 1 語違う。経路は通っている)。チャット (別の機械の行) 200・8.3 秒。

## 見つけたこと (直していない)

1. **起動の最初の約 0.1 秒の止めは、まだ `failed (Result: signal)` になる**。`ExecStartPre` の `nft` が SIGTERM で殺されるため (`Process: ExecStartPre=/usr/sbin/nft -f …/embedding.nft (code=killed, signal=TERM)`)。`start --no-block` の 0.01〜0.1 秒後に止める 20 回のうち 12 回で出た。`ExecStartPost` の直しが効くのは、メインが起きたあとの止め (約 0.2 秒以降)。`ExecStartPre` はユニット 10 本以上に同じ形 (nft の読み込み。失敗でサービスを起こさない役目があるので、`-` や `SuccessExitStatus=` で包むわけにいかない。`sh -c 'trap … TERM; nft …'` に包めば窓は数 ms に縮む)。人手の停止で当たる幅ではないので、今回は直していない。`SuccessExitStatus=` が制御プロセスに効かないことは、`ExecStartPost` の試験の前に systemd の仕様から確かめた。
2. **起動の最初の数 ms の止めは、まだ 90 秒かかることがある** (20 回の試験で 1 回: `23:19:41`、`sh: Terminated` のあとメインが `stop-sigterm timed out. Killing.` で `Result: timeout`)。メインが exec してから `StopSignal::install()` が SIGTERM を登録するまでの数 ms に来た SIGTERM は、PID 1 (`PrivatePIDs`) では捨てられる。前回の直しで窓は秒から数 ms に縮んだが、ゼロにはならない。ユニットの `TimeoutStopSec=` を短く (10 秒ほど) するのが最小の上限になる。直していない。

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>
