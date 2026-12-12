# ACE-Step 1.5 の実機での通し (2026-12-12)

[ace-step-music-gen-2026-12-12.md](../done/ace-step-music-gen-2026-12-12.md) (plan) の A7 を分けた。調査は [ace-step-music-gen-2026-12-12.md](../../research/done/ace-step-music-gen-2026-12-12.md)。sskrc/ai-router#26。

AI-Router の側は入った (`music-gen` の行・`min_seconds`・行を能力で選ぶ)。残りは ACE-Step 1.5 を入れた機械 (V100) でしか確かめられない。この機械には `ACE-Step-local` が無い。

| # | 内容 | 状態 |
| --- | --- | --- |
| R1 | 層の `GET /api/ai/music` が `min_seconds: 10` を答える (層の側、利用者) | |
| R2 | 下ろして ACE-Step が止まっている間、`GET /api/ai/status` が 200・`loaded: false` を返し、行が Down にならない | |
| R3 | 止まっている状態からの `generate` が 120 秒以内に 202 を返し、起こして読み込むのはジョブの中で行う | |
| R4 | `music-gen` の行 (`max_duration` 240・`license_note` `ACE-Step 1.5 (MIT)`) を足し、`POST /v1/jobs` の `kind: "music"` (`lyrics` あり・なし、10 秒と 240 秒) が done になり、音が 1 つ返る | |
| R5 | `vram_bytes` が載っている間に数で出て、同じ GPU グループの別のモデルの要求とアイドルで下ろされる | |
| R6 | 走っているジョブの取り消しで ACE-Step が止まり、次のジョブで起き直す | |
