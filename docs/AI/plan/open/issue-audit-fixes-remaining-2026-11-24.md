# sskrc/ai-router#12・#13 の残り: 実機か利用者の構成を見てから入れるもの (2026-11-24)

[issue-audit-fixes-2026-11-24.md](../done/issue-audit-fixes-2026-11-24.md) から分けた。調査は [issue-audit-2026-11-24.md](../../research/open/issue-audit-2026-11-24.md) (#12・#13 の表)。済んだ分の記録は [issue-audit-fixes-2026-11-24.md](../../prs/issue-audit-fixes-2026-11-24.md)。

どれも Issue の指摘は正しい。ただ、ここ (GPU も LXD のコンテナも無い作業の場所) で確かめずに入れると、入れたホストで GPU やつながりを壊しうる。2026-11-24 に、4 項目を 1 つずつ Issue に出し (#16〜#19)、#12・#13 は閉じた。

## 進捗

| 項目 | 扱い | 入れる前に確かめること |
| --- | --- | --- |
| R1 (#13.3) 既存のコンテナを毎回 `lxc stop --force` する | ✅ 2026-11-30 (sskrc/ai-router#16、[lxd-keep-running-2026-11-30.md](../../prs/lxd-keep-running-2026-11-30.md))。CDI の GPU は走っているコンテナに足せないので、変わるときは穏やかに止める | `40-lxd.sh` の GPU の機器 (`gpu*`) を `gpu_device_ids` と比べ、同じなら外さない・止めない。違うときは `lxc stop --timeout N` で穏やかに止めてから `--force`。CDI の機器を走っているコンテナへ足せるかは LXD の実機で見る |
| R2 (#12.5) `UMask=0077`・`ProtectKernelTunables`・`ProtectKernelModules`・`ProtectControlGroups` | ✅ 2026-11-30 (sskrc/ai-router#17、[ai-units-sandbox-more-2026-11-30.md](../../prs/ai-units-sandbox-more-2026-11-30.md))。NVIDIA の実機で全部のサービスを確かめた。**AMD (ROCm) は確かめていない** (AMD の GPU が無い。足したのは書き込みを取り上げるものだけなので入れた) | NVIDIA (CUDA) と AMD (ROCm) のホストで、whisper・embedding・ai-worker・Ollama が GPU を使えること。`UMask` は、サービスが書いたファイルを別の利用者が読む所が無いこと |
| R3 (#12.8) `/dev/dri` を `mode=0666` でなく `0660` と `render` の gid で渡す | 未 (sskrc/ai-router#18) | gid はコンテナを立ててからしか分からない。LXD が CDI の ID (`nvidia.com/gpu=all` など) に `mode`・`gid` を効かせるか。困るのは実質 Caddy だけなので、得は小さい |
| R4 (#12.9c) Caddy を `bind 127.0.0.1` にする | ✅ 2026-11-30 (sskrc/ai-router#19、[caddy-bind-loopback-2026-11-30.md](../../prs/caddy-bind-loopback-2026-11-30.md))。`rag-system-demo` はゲートウェイを使っていた | LXD の proxy device は 127.0.0.1 へつなぐ。ほかのコンテナや lxdbr0 の隣が、コンテナの IP で直に AI-Router を使っていないか (利用者の構成) |
