# この機械で、NVIDIA の CDI の GPU を付けたコンテナが起きない (2026-11-30)

[lxd-keep-running-2026-11-30.md](../../prs/lxd-keep-running-2026-11-30.md) (sskrc/ai-router#16) を確かめる途中で見つけた。直し方はまだ書かない。

## 事実

- 環境: LXD 5.21.10 (snap rev 41505)、NVIDIA Container Toolkit 1.20.2、ドライバ 595.99.02、RTX 2060。
- `ubuntu:26.04` と `alpine/3.22` の新しいコンテナに `gpu gputype=physical id=nvidia.com/gpu=all mode=0666` を付けると、`lxc start` が `Failed to run: .../lxd forkstart ...: exit status 1` で失敗する。`lxc info --show-log` は次のとおり。

  ```
  ERROR utils - lxc_mkdir_p - Permission denied - Failed to create directory "/var/snap/lxd/common/lxc//var/run/nvidia-container-devices"
  ERROR conf - mount_entry_create_dir_file - Permission denied - Failed to create directory ".../var/run/nvidia-container-devices/void"
  ERROR conf - lxc_setup - Failed to setup mount entries
  ```

  今の CDI の spec が、コンテナの `/var/run/nvidia-container-devices/void` への mount を持ち、LXC がその場所を作れない。Alpine では、`/var/run` が symlink なので `Too many levels of symbolic links` になる。
- 走っている dev (`ai-router-dev`、2026-11-09 作成) には、その mount が無い (`/proc/self/mountinfo` に `nvidia-container` が無い)。dev のコンテナが最後に起きたのは 2026-11-22 16:13。
- 日付: NVIDIA Container Toolkit 1.20.2 は 2026-11-20 に入った (dev が起きる前)。LXD の snap は 2026-11-27 10:39 に 5.21.9 (rev 41296) から 5.21.10 (rev 41505) に替わった (dev が起きたあと)。**LXD の更新で CDI の mount の作り方が変わった、というのは推測で、試していない** (5.21.9 に戻して起こしてはいない)。
- そのため、**dev を止めて起こす (ホストの再起動も含む) と、同じ理由で起きない恐れがある** (試していない)。
- `start_lxd_container_with_fallback` (`setup/host/40-lxd.sh`) は、GPU を外して起こし直す前に `is_lxd_gpu_start_failure` で出力を見る。今の出力は `Failed to run: ... forkstart` だけで、見ている語 (`failed to start device "gpu`・`nvidia.com/gpu`・`libcuda.so` など) を含まない。そのため GPU 無しへ戻らず、段は失敗する ([lxd-keep-running-2026-11-30.md](../../prs/lxd-keep-running-2026-11-30.md) で、失敗が段に届くようにした。前は起きていないのに成功を返していた)。
- 走っているコンテナに CDI の GPU は足せない (`Device cannot be added when instance is running`)。
