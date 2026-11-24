# 音楽生成が失敗する原因の調査 (2026-11-19)

> **2026-11-24: 閉じた。AI-Router の側では行わない。** 2 つの失敗のうち、`400 duration_not_accepted` は v0.7.1 の `capped` で直った (music-duration-cap-2026-11-22.md)。`engine_failed` の CUDA OOM は、下の結論のとおりエンジン側 (`music-gen`・V100) の VRAM で、AI-Router の側には直すところが無い。11-22 より後の dev の journal には OOM も音楽のジョブも無く、直ったかどうかは見ていない (ジョブが来ていないだけ)。

## 現象

`ai-chat-dev` からの音楽生成ジョブが、`ai-router-dev` 経由で `engine_failed` となり失敗し続けている。

- `ai-chat-dev` のログ (`journalctl`):
  - `2026-11-19 10:36:03` / `10:39:17` / `10:44:48`: `WARN ai_chat_server::turns::services: a job of AI-Router's failed code=engine_failed`
  - `2026-11-19 10:36:46`: `WARN ai_chat_server::turns::services: AI-Router did not do what a tool asked status=400 code=duration_not_accepted unreachable=false`

## 観測された事実

### 1. `ai-router-dev` のエラーログ (`journalctl -u ai-router`)

対象エンドポイント `aa516b9d-bf2e-4db3-9899-5654a6899400` (`service: "music-gen"`, `url: "http://100.119.12.1:18500"`, `group: "V100"`) で、11/17〜11/19 にかけて `KSampler: CUDA out of memory` が繰り返し発生している:

- **2026-11-17**:
  - `01:48:50`: `KSampler: CUDA out of memory. Tried to allocate 4.52 GiB. GPU 0 has a total capacity of 15.77 GiB of which 2.47 GiB is free. Process 282426 has 432.00 MiB memory in use.`
  - `07:17:34`: `KSampler: CUDA out of memory. Tried to allocate 1.02 GiB. GPU 0 has a total capacity of 15.77 GiB of which 854.25 MiB is free. Process 282426 has 432.00 MiB memory in use.`
  - `09:19:30`: **ベンチマークのみ成功** (`INFO ai_router::benchmark: a row was measured run_id="bench_32f34fabee96583e" row="aa516b9d-bf2e-4db3-9899-5654a6899400" status=Ok took_ms=98270`)
  - `09:40:33`: `KSampler: CUDA out of memory. Tried to allocate 2.92 GiB. GPU 0 has a total capacity of 15.77 GiB of which 1.07 GiB is free. Process 282426 has 432.00 MiB memory in use.`
- **2026-11-18**:
  - `11:04:11`: `KSampler: CUDA out of memory. Tried to allocate 4.14 GiB. GPU 0 has a total capacity of 15.77 GiB of which 1.23 GiB is free. Including non-PyTorch memory, this process has`
  - `11:09:08`: `KSampler: CUDA out of memory. Tried to allocate 4.05 GiB. GPU 0 has a total capacity of 15.77 GiB of which 1.81 GiB is free. Including non-PyTorch memory, this process has`
  - `14:32:30`: `KSampler: CUDA out of memory. Tried to allocate 3.43 GiB. GPU 0 has a total capacity of 15.77 GiB of which 2.20 GiB is free. Including non-PyTorch memory, this process has`
- **2026-11-19**:
  - `09:58:29`: `KSampler: CUDA out of memory. Tried to allocate 3.41 GiB. GPU 0 has a total capacity of 15.77 GiB of which 1.50 GiB is free. Including non-PyTorch memory, this process has`
  - `10:03:02`: `KSampler: CUDA out of memory. Tried to allocate 3.43 GiB. GPU 0 has a total capacity of 15.77 GiB of which 1.49 GiB is free. Including non-PyTorch memory, this process has`
  - `10:36:03`: `KSampler: CUDA out of memory. Tried to allocate 3.37 GiB. GPU 0 has a total capacity of 15.77 GiB of which 1.20 GiB is free. Including non-PyTorch memory, this process has`
  - `10:39:17`: `KSampler: CUDA out of memory. Tried to allocate 3.36 GiB. GPU 0 has a total capacity of 15.77 GiB of which 1.90 GiB is free. Including non-PyTorch memory, this process has`
  - `10:44:48`: `KSampler: CUDA out of memory. Tried to allocate 3.37 GiB. GPU 0 has a total capacity of 15.77 GiB of which 1.20 GiB is free. Including non-PyTorch memory, this process has`

### 2. 他モデルとの競合の有無

- `ai-router-dev` の `/etc/ai-router/ai-router.toml` には `[groups.V100]` の定義がないため、`V100` グループは「1 モデルずつ排他で載せる」モードで動作する (`apps/backend-rs/router/src/vram.rs`)。
- 11/19 `10:57:44` 時点で `http://100.119.12.1:18500/api/ai/status` は `{"status": "ok", "loaded": false, "busy": false, "vram_bytes": null, "mode": "music-gen", "backend": "comfyui"}`、一方で同グループの `http://100.119.12.1:8088/health` (`strata`, `qwen3.8-flash-next-sync-xs`) は `"loaded": true` であり、チャット側が応答する際に `music-gen` がアンロードされて `strata` に切り替わっていることが確認できる。
- 11/18・11/19 の PyTorch CUDA OOM メッセージには他プロセス (`Process <pid> has ... memory in use.`) の記載がなく、`GPU 0 has a total capacity of 15.77 GiB of which 1.20 GiB is free. Including non-PyTorch memory, this process has...` となっているため、OOM 発生時点で V100 上に他のモデルプロセスは居座っていない。
- `/srv/ai-data/router/model-sizes.json` には `2026-11-19T10:42:38+09:00` 時点で `music-gen` のロード時サイズとして `9,638,510,592` バイト (約 8.98 GiB) が記録されている。

### 3. ベンチマークが通って実ジョブが落ちる差

- `http://100.119.12.1:18500/api/ai/music` の応答は `{"length": "lyrics", "max_seconds": 300, "score": "abc-yue2", "plans": ["full", "melody", "off"], "instrumental": true, "audio_input": true}`。
- 成功したベンチマーク (`apps/backend-rs/router/src/benchmark/measure.rs`) は 1 行の短い歌詞 (`"[Verse]\nla la la, the morning light\n"`) かつ `plan: Some(MusicPlan::Off)` で実行している。
- 実ジョブでは `music-gen` (ComfyUI) 単体で 13.6〜14.6 GiB 程度を消費した状態から `KSampler` がさらに 3.36〜4.14 GiB を確保しようとして 15.77 GiB の V100 を超過し、CUDA OOM で失敗している。

## 結論

`ai-router` 側のルーティングや排他制御・アンロードの不具合ではなく、**`100.119.12.1:18500` で動いている `music-gen` (ComfyUI) バックエンド側が、15.77 GiB の V100 上で `KSampler` 実行時に単体で VRAM 不足 (`CUDA out of memory`) を起こしている**のが原因である。
