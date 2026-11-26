# コンテナに libegl1 を入れ、NVIDIA の Vulkan ドライバを読めるようにした (2026-11-26)

調査: [realsr-vulkan-on-llvmpipe-2026-11-26.md](../research/done/realsr-vulkan-on-llvmpipe-2026-11-26.md)。

## 変えたこと

| 何 | どこ |
| --- | --- |
| 基本のパッケージに `libegl1` を足した。NVIDIA の Vulkan ICD (`libGLX_nvidia.so.0`) は glvnd の `libEGL.so.1` が無いと `vkCreateInstance` を返さず、realesrgan-ncnn-vulkan が llvmpipe (CPU) に落ちていた | `setup/container/10-packages.sh` |
| dev (ai-router-dev) に `apt-get install libegl1` を当てた。サービスの再起動は要らない (高解像度化は 1 枚ごとに起動するプログラム) | — |

## 確かめたこと

- ai-router-dev で、変換用の利用者 (uid 3000007)・空の環境で `vulkaninfo --summary` を動かし、`NVIDIA GeForce RTX 2060` が出た (前は llvmpipe だけ)。
- `python3 -m unittest discover -s scripts/tests`・`bash -n`・`cargo test --workspace` が通った。`scripts/check-shell.sh` はホストに shellcheck が無く走らなかった。
- サービスが起動した本当の高解像度化のジョブでは、まだ確かめていない。次のジョブで `-v` の出力が `[0 NVIDIA GeForce RTX 2060]` になるか、`/proc/PID/maps` に `libnvidia-glcore` があるかを見る。
