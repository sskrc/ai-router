# ユニットの起動の直後の停止: 残り 2 件 (2026-11-15)

> **2026-11-24: 閉じた。SG1・SG2 は行わない。** どちらもデータを壊さず、起動のごく初め (0.1 秒以内) に止めたときの見た目と最悪の待ちだけ。SG1 はユニット 9 行と描いたユニットを読む試験を全部変える。SG2 の `TimeoutStopSec` を縮めると、モデルを下ろす正常な停止を切る恐れがある。今の状態を正とする。

元の記録: [interrupted-start-quiet-2026-11-15.md](../../prs/interrupted-start-quiet-2026-11-15.md) の「見つけたこと」の 1・2。直前の直し: [early-sigterm-and-probe-warn-2026-11-15.md](../../prs/early-sigterm-and-probe-warn-2026-11-15.md)。最初に見つけた記録: [dev-redeploy-early-sigterm-2026-11-15.md](../../prs/dev-redeploy-early-sigterm-2026-11-15.md)。
どちらも、データを壊さない (起動のごく初めに止めたときの見た目と待ち時間だけ)。直すかどうかは優先度の判断で、直すなら次の形が最小。
✅ は、dev で同じ手順を流して通ってから付ける。

## 進捗表

| 番号 | 内容 | 先に要る | 状態 |
| --- | --- | --- | --- |
| SG1 | 起動の最初の約 0.1 秒以内に止めると、`ExecStartPre` の `nft` が SIGTERM で殺され、ユニットが `failed (Result: signal)` になる。`systemctl start --no-block X; sleep 0.01〜0.1; systemctl stop X` を 20 回流して 12 回で出た。**`ExecStartPre=+/usr/sbin/nft -f …` はユニット 9 行** (`setup/container/` の `92-ai-router.sh`・`93-searxng.sh`・`90-loopback-guard.sh` の ollama 2 行・`95-units.sh` の embedding 2 行・AI サービスごとの 1 行・whisper 2 行。2026-11-15 に `grep` で数えた)。`nft` は失敗でサービスを起こさない役目があるので、`-` や `SuccessExitStatus=` (制御プロセスには効かない) では包めない。包むなら `sh -c 'trap "exit 0" TERM; nft -f …'` の形で、止めのときだけ正常終了し、`nft` 自身の失敗は失敗のままにする。**試験の照合も広がる** (`core/src/setup_script.rs` ほか、描画したユニットの `ExecStartPre` の文字を読む試験が全部この形に合わせる) | | 行わない (2026-11-24。冒頭の注) |
| SG2 | 起動の最初の数 ms に止めると、まれに停止が 90 秒かかる (20 回で 1 回)。メインが exec してから `StopSignal::install()` が SIGTERM を登録するまでの窓に来た SIGTERM は、`PrivatePIDs` の PID 1 ではハンドラが無いので捨てられ、`stop-sigterm timed out` の SIGKILL まで止まらない。前の直しで窓は秒から数 ms に縮んだが、ゼロにはならない。最小の上限は、ユニットの `TimeoutStopSec=` を 10 秒ほどに縮めること (最悪の待ちが 90 秒から約 10 秒になる)。**それより大きい直し** (窓そのものを無くす) は、`ExecStart` の先頭でシェルが SIGTERM を握ってから exec する形などで、設計の判断が要る。縮めた `TimeoutStopSec` が、モデルを下ろす・子を片付ける正常な停止の時間 (llama-server の unload など) より長いことを先に確かめる | | 行わない (2026-11-24。冒頭の注) |

## 決め (2026-11-15)

- 直すかどうかは**利用者の判断を待つ**。優先度は低い (見た目と最悪の待ちだけ)。
- `Restart=` は変えない。
