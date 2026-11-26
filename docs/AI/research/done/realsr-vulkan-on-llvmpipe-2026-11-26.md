# 高解像度化 (realesrgan-ncnn-vulkan) が GPU でなく CPU の llvmpipe で動いていた (2026-11-26)

修正: [realsr-vulkan-on-llvmpipe-2026-11-26.md](../../prs/realsr-vulkan-on-llvmpipe-2026-11-26.md)。

利用者 (2026-11-26):「今動いているコンテナで RealSR してるんだけど、動作が遅いらしい。本当に vulkan などで動いている?」

## 見たこと

- ai-router-dev で動いていた `realesrgan-ncnn-vulkan -n realesrgan-x4plus-anime -t 128` (cgroup `ai-router.service/converters`・uid 3000007) の `/proc/PID/maps` には `libvulkan_lvp.so` と `libLLVM.so.21.1` があり、NVIDIA のライブラリは 1 つも無かった。`/dev/nvidia*` も開いていない。CPU は 305%、`nvidia-smi` に出ない。**Vulkan ではあるが、Mesa の CPU 実装 (lavapipe / llvmpipe) で動いていた。**
- コンテナの `vulkaninfo --summary` (root でも変換用の利用者でも) に出る機器は `llvmpipe` だけで、ローダが次を出す:
  `loader_scanned_icd_add: Could not get 'vkCreateInstance' via 'vk_icdGetInstanceProcAddr' for ICD libGLX_nvidia.so.0`
- ホストの `vulkaninfo` には `NVIDIA GeForce RTX 2060` が出る。ICD の json (`libGLX_nvidia.so.0`・api 1.4.329) も、NVIDIA のライブラリ (595.99.02。LXD の CDI `nvidia.com/gpu=all` が bind mount する) も、ホストとコンテナで sha256 が同じ。`/proc/driver/nvidia`・`/sys/module/nvidia/initstate`・`/dev/nvidia*` (0666) もコンテナから見える。systemd の枠 (`DevicePolicy=auto`・`PrivateDevices=no`) も GPU を塞いでいない。
- コンテナの strace では、NVIDIA の ICD はデバイスを開く前に `libEGL.so.1` を `dlopen` しようとして ENOENT になり、その直後にローダが上のエラーを出す。コンテナには glvnd の `libglvnd0`・`libgl1` はあるが、`libegl1` (`libEGL.so.1`) が無い。インストーラ (`setup/container/10-packages.sh`) の一覧にも無い。
- `apt-get download libegl1` を展開して `LD_LIBRARY_PATH` で渡すと、`vulkaninfo` に RTX 2060 が出た。

## 速さ (1 回だけの目安)

256×256 の雑音の画像を 4 倍 (`realesrgan-x4plus-anime`・タイル 128)。起動を含む実時間。

| 機器 | 時間 |
| --- | --- |
| NVIDIA GeForce RTX 2060 | 2.6 秒 |
| llvmpipe (CPU) | 22.5 秒 |

画像の大きさや中身で比は変わる。一般の数字ではない。

## 範囲

- 抜けているのはインストーラなので、このインストーラが作ったコンテナはどれも同じ状態のはず。
- 同じコンテナの Vulkan を使う他のもの (Vulkan 版の llama.cpp などがあれば) も同じ ICD を読むが、今回は確かめていない。
- 高解像度化は前から GPU を使う前提で順番待ちに入っている (`[upscale] vram_mb`、既定 1536 MiB)。GPU で動くようになっても、勘定は変わらない。
