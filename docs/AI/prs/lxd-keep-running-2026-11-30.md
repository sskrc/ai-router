# セットアップで、GPU の機器が変わらないコンテナを止めない (2026-11-30)

sskrc/ai-router#16。方針: [issue-audit-fixes-remaining-2026-11-24.md](../plan/done/issue-audit-fixes-remaining-2026-11-24.md) の R1。

## 何が起きていたか

`setup/host/40-lxd.sh` の `launch_container` は、既存のコンテナを使うときも毎回 `lxc stop --force` し、GPU の機器を中身が同じでも外して足し直し、起こし直していた。

**この変更で無くなるのは、コンテナごとの強い停止と GPU の機器の付け直しだけ。** フルのセットアップは、このあとコンテナの中の段 (`start_app_units`・`write_ollama_units`) でルーター・ai のユニット・Ollama を毎回 `systemctl restart` する。proxy device も `upsert_proxy` が毎回外して足し直す。そのため、セットアップを流すと走っている仕事や流している応答が切られるのは、今も同じ。止まらなくなったのは、コンテナの中のほかのもの (SearXNG の Docker など) と、コンテナの起動の待ち時間。そして、GPU を付け直さないので、下の「CDI の GPU を付けたコンテナが起きない」に当たらない。

## 変えたこと

| 何 | どこ |
| --- | --- |
| 今のコンテナの機器 (`lxc query /1.0/instances/<name>` の `devices` のうち、名前が `gpu`・`gpu1`〜`gpu127`) が、`sync_lxd_gpu_devices` がその ID で書くもの (順・`gputype=physical`・`id`・`mode=0666`、ほかの鍵なし) と同じかを見る | `scripts/setup/lxd_gpu_devices.py` (新)、`40-lxd.sh` の `lxd_gpu_devices_same` |
| 同じなら、機器に触れず、止めない (止まっていれば起こすだけ)。GPU を付けない設定で `gpu*` が無いときも同じ | `40-lxd.sh` の `launch_container` |
| `security.nesting`・`security.syscalls.intercept.mknod`・`security.syscalls.intercept.setxattr` は、値が違うときだけ書き、そのときは再起動する (起動のときに読む設定なので、前は毎回の強い再起動がこれを効かせていた) | 同上 |
| 止めるときは `lxc stop --timeout 120` で穏やかに止め、止まらなければ `--force`。それでも止まっていなければ段を失敗にする (走っているコンテナには GPU の機器を足せない) | `40-lxd.sh` の `stop_lxd_container_gently` |
| 機器を書いたあとで、比べ直して違えば段を失敗にする。段は `run_timed_step` の中 (`if "$@"`) で走り errexit が効かないので、LXD が断った `lxc config device add` が黙って通り、GPU 無しのまま入れていた | `launch_container` |
| 既存のコンテナを使うとき、機器を決める前に一度起こすのをやめた (最後に 1 回だけ起こす)。下の直しで起動の失敗が段に届くようになったので、今の GPU では起きないコンテナに別の設定 (`ENABLE_GPU=false` など) を与えて直せるように | 同上 |
| **前からのバグ**: `start_lxd_container_with_fallback` が `if lxc start ...; then ... fi` のあとで `start_rc=$?` を取っていて、いつも 0 だった (条件が偽で枝の無い `if` の `$?` は 0)。起きなかったコンテナを起きたと段に言い、次の段 (`probe_container_gpus`) が 180 回待ってから落ちていた。`lxc start ... \|\| start_rc=$?` で取る | `start_lxd_container_with_fallback` |
| 試験 | `scripts/tests/test_lxd_gpu_devices.py` (新) |

## 確かめたこと (この機械の LXD 5.21.10、NVIDIA)

- 比べ方を dev (`ai-router-dev`、`gpu: nvidia.com/gpu=all mode=0666`) の本物の JSON に当て、`ENABLE_GPU=auto` の ID と「同じ」になった。dev でセットアップを流しても、コンテナは止まらない (中のサービスは上のとおり再起動される)。
- 使い捨てのコンテナ (`ubuntu:26.04`) に、本物の `launch_container` を、本番と同じ `if launch_container; then` の形で流した (dev は止めていない)。

| 場合 | 動き |
| --- | --- |
| GPU 無しの設定で、何も変わらない | 止めない (init の PID が同じ)。0.75 秒 |
| `security.nesting` を `false` にしておく | `true` に書き、穏やかに止めて起こした (約 4 秒) |
| 走っているコンテナに GPU を足す設定 | 穏やかに止め、機器を書き、比べ直して同じ。起動は下の理由で失敗し、段は失敗を返した (前は成功を返していた) |
| GPU を付けたまま起きないコンテナに `ENABLE_GPU=false` | 機器を外して起こした (前の形では、最初の起動の失敗で戻って直せなかった) |
| LXD が機器を受けなかった (試験のため `ensure_lxd_gpu_device` を何もしない関数にした) | 「LXD did not take the GPU devices」で段が失敗 |

- **CDI の GPU は、走っているコンテナには足せない** (`Device cannot be added when instance is running`)。機器が変わるときに止めるのは要る。
- GPU を付けたコンテナを起こせる場合 (変わらない GPU のまま走り続ける場合) は、この機械では作れなかった。GPU を付けた新しいコンテナが起きないためで、古いコードでも同じ手順になる。事実は [lxd-cdi-fresh-start-2026-11-30.md](../research/open/lxd-cdi-fresh-start-2026-11-30.md)。分かれ道のコードは GPU 無しの場合と同じで、比べ方は dev の本物の JSON で確かめた。

`cargo test --workspace`・`python3 -m unittest discover -s scripts/tests` が通った。`scripts/check-shell.sh` も、PyPI の `shellcheck-py` (ShellCheck 0.11.0) で通した (この機械に `shellcheck` が無く、CI は課金の理由でジョブが始まらない)。
