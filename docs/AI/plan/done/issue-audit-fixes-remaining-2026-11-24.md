# sskrc/ai-router#12・#13 の残り: 実機か利用者の構成を見てから入れるもの (2026-11-24)

[issue-audit-fixes-2026-11-24.md](../done/issue-audit-fixes-2026-11-24.md) から分けた。調査は [issue-audit-2026-11-24.md](../../research/done/issue-audit-2026-11-24.md) (#12・#13 の表)。済んだ分の記録は [issue-audit-fixes-2026-11-24.md](../../prs/issue-audit-fixes-2026-11-24.md)。

> **済み (2026-11-30)。** R1・R2・R4 は入れ、R3 は行わないと決めた (理由は下)。

どれも Issue の指摘は正しい。ただ、ここ (GPU も LXD のコンテナも無い作業の場所) で確かめずに入れると、入れたホストで GPU やつながりを壊しうる。2026-11-24 に、4 項目を 1 つずつ Issue に出し (#16〜#19)、#12・#13 は閉じた。

## 進捗

| 項目 | 扱い | 入れる前に確かめること |
| --- | --- | --- |
| R1 (#13.3) 既存のコンテナを毎回 `lxc stop --force` する | ✅ 2026-11-30 (sskrc/ai-router#16、[lxd-keep-running-2026-11-30.md](../../prs/lxd-keep-running-2026-11-30.md))。CDI の GPU は走っているコンテナに足せないので、変わるときは穏やかに止める | `40-lxd.sh` の GPU の機器 (`gpu*`) を `gpu_device_ids` と比べ、同じなら外さない・止めない。違うときは `lxc stop --timeout N` で穏やかに止めてから `--force`。CDI の機器を走っているコンテナへ足せるかは LXD の実機で見る |
| R2 (#12.5) `UMask=0077`・`ProtectKernelTunables`・`ProtectKernelModules`・`ProtectControlGroups` | ✅ 2026-11-30 (sskrc/ai-router#17、[ai-units-sandbox-more-2026-11-30.md](../../prs/ai-units-sandbox-more-2026-11-30.md))。NVIDIA の実機で全部のサービスを確かめた。**AMD (ROCm) は確かめていない** (AMD の GPU が無い。足したのは書き込みを取り上げるものだけなので入れた) | NVIDIA (CUDA) と AMD (ROCm) のホストで、whisper・embedding・ai-worker・Ollama が GPU を使えること。`UMask` は、サービスが書いたファイルを別の利用者が読む所が無いこと |
| R3 (#12.8) `/dev/dri` を `mode=0666` でなく `0660` と `render` の gid で渡す | 行わない 2026-11-30 (sskrc/ai-router#18)。下の「R3 を行わない理由」 | gid はコンテナを立ててからしか分からない。LXD が CDI の ID (`nvidia.com/gpu=all` など) に `mode`・`gid` を効かせるか。困るのは実質 Caddy だけなので、得は小さい |
| R4 (#12.9c) Caddy を `bind 127.0.0.1` にする | ✅ 2026-11-30 (sskrc/ai-router#19、[caddy-bind-loopback-2026-11-30.md](../../prs/caddy-bind-loopback-2026-11-30.md))。`rag-system-demo` はゲートウェイを使っていた | LXD の proxy device は 127.0.0.1 へつなぐ。ほかのコンテナや lxdbr0 の隣が、コンテナの IP で直に AI-Router を使っていないか (利用者の構成) |

## R3 を行わない理由 (2026-11-30)

dev (`ai-router-dev`、NVIDIA) の中で見た機器と利用者:

- `/dev/nvidia*` (`nvidia0`・`nvidiactl`・`nvidia-uvm` など) も `/dev/dri/card0`・`renderD128` も `crw-rw-rw- root root`。
- GPU を使うユニットは群で開ける: ai-service のユニットは `SupplementaryGroups=video render`、ollama は `video`・`render` に入っている。ルーターは root。`ai-convert@` は `PrivateDevices=yes`。0660 にして閉め出されるのは、実質 Caddy だけ。

得は「Caddy が乗っ取られたときに GPU の機器を開けない」ことだけで、小さい。一方で:

- LXD の gpu の機器は gid を 1 つしか持てない。`card*` は `video`、`renderD*` は `render` が慣わしで、1 つにすると片方の群の利用者が閉め出される。
- `render` の gid はコンテナの中で決まり、コンテナを立ててからしか分からない。今の段の順 (機器を付ける → コンテナの中を作る) では、2 回目のセットアップまで効かない。
- CDI の ID (`nvidia.com/gpu=all` など) に `mode`・`gid` がどう効くかは、AMD・Intel のホストで確かめられない (この機械は NVIDIA だけ)。
- 機器を変えるにはコンテナを止める要がある (CDI の GPU は走っているコンテナに足せない、[lxd-keep-running-2026-11-30.md](../../prs/lxd-keep-running-2026-11-30.md))。そして今のこの機械では、GPU を付けたコンテナが起きない ([lxd-cdi-fresh-start-2026-11-30.md](../../research/open/lxd-cdi-fresh-start-2026-11-30.md))。

壊したときに GPU が使えなくなる恐れに比べて得が小さいので、入れない。

