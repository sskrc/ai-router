# セットアップで、GPU の機器が変わらないコンテナを止めない (2026-11-30)

sskrc/ai-router#16。方針: [issue-audit-fixes-remaining-2026-11-24.md](../plan/open/issue-audit-fixes-remaining-2026-11-24.md) の R1。

## 何が起きていたか

`setup/host/40-lxd.sh` の `launch_container` は、既存のコンテナを使うときも毎回 `lxc stop --force` し、GPU の機器を中身が同じでも外して足し直し、起こし直していた。セットアップを流すたびに、走っている仕事 (ジョブ・流している応答) が切られていた。

## 変えたこと

| 何 | どこ |
| --- | --- |
| 今のコンテナの機器 (`lxc query /1.0/instances/<name>` の `devices` のうち、名前が `gpu`・`gpu1`〜`gpu127`) が、`sync_lxd_gpu_devices` がその ID で書くもの (順・`gputype=physical`・`id`・`mode=0666`、ほかの鍵なし) と同じかを見る | `scripts/setup/lxd_gpu_devices.py` (新)、`40-lxd.sh` の `lxd_gpu_devices_same` |
| 同じなら、機器に触れず、止めない (止まっていれば起こすだけ)。GPU を付けない設定で `gpu*` が無いときも同じ | `40-lxd.sh` の `launch_container` |
| `security.nesting`・`security.syscalls.intercept.mknod`・`security.syscalls.intercept.setxattr` は、値が違うときだけ書き、そのときは再起動する (起動のときに読む設定なので、前は毎回の強い再起動がこれを効かせていた) | 同上 |
| 止めるときは `lxc stop --timeout 120` で穏やかに止め、止まらなければ `--force` (ユニットは `TimeoutStopSec` を書いていないので、systemd の 90 秒が 1 つのユニットを待つ一番長い時間) | `40-lxd.sh` の `stop_lxd_container_gently` |
| 試験 | `scripts/tests/test_lxd_gpu_devices.py` (新) |

## 確かめたこと (この機械の LXD 5.21.10、NVIDIA)

- 比べ方を dev (`ai-router-dev`、`gpu: nvidia.com/gpu=all mode=0666`) の本物の JSON に当て、`ENABLE_GPU=auto` の ID と「同じ」になった。dev でセットアップを流しても、もう止まらない。
- 使い捨てのコンテナ (`ubuntu:26.04`) に、本物の `launch_container` を流した (dev は止めていない)。

| 場合 | 動き |
| --- | --- |
| 何も変わらない | 止めない (init の PID が同じ)。0.75 秒 |
| `security.nesting` を `false` にしておく | `true` に書き、穏やかに止めて起こした (約 4 秒) |
| GPU が増える・`gpu1` が余っている・`ENABLE_GPU=false` にする | 穏やかに止め、機器を書き直して起こした |

- **CDI の GPU は、走っているコンテナには足せない** (`Device cannot be added when instance is running`)。機器が変わるときに止めるのは要る。
- GPU を付けた新しいコンテナは、この機械では起きなかった。古いコードでも同じ手順なので、この変更によるものではない。事実は [lxd-cdi-fresh-start-2026-11-30.md](../research/open/lxd-cdi-fresh-start-2026-11-30.md)。

`cargo test --workspace`・`python3 -m unittest discover -s scripts/tests` が通った (`shellcheck` はこの機械に無い)。
