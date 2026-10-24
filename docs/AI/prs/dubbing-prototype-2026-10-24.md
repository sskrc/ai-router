# 吹き替えの試作 (段 I3) (2026-10-24)

方針: chat-features-2026-10-22.md の I。測定と考察は [dubbing-prototype-2026-10-24.md](../research/open/dubbing-prototype-2026-10-24.md)。

## 入ったもの

| 何を変えたか | どこ |
| --- | --- |
| 試作: 作り物の映画 (cue 8 つ) を分離し、cue ごとに Kokoro で読み直し、slot に合わせて速さを上げ (上限 1.3)、収まらなければ次の cue を遅らせ、伴奏の上に重ねて、各段の時間・速さ・遅れ・割れを出す。サービスの部品 (`separator_worker` の本物の子、`tts_worker` の本物の Kokoro) をそのまま使う。CI では走らせない | `apps/ai-worker/prototypes/dub_prototype.py` (新) |
| 設定画面の「許したモデル」の欄 (U1) | `components/Config/AiBackends/LimitFields.tsx`・`modelIds.ts`、`locales/*`、`BackendRowCard.test.tsx` ([separation-separator-2026-10-24.md](separation-separator-2026-10-24.md)) |

## 判断を I4 に残したこと

I4 は着手していない。測って分かったこと (上の research): Kokoro の `speed` は効きが 0.95 倍ほど弱い、速さ 1.3 で収まらない cue は遅れを積むので訳の長さを詰める手立てが要る、分離が 1 本の動画では支配的な待ち、など。

## 検証と、していないこと

- 試作を最後まで通した (CPU、77 秒)。数字は research に。
- **耳では聞いていない。** GPU・本物の動画・本物の訳では測っていない。dev での確認は [device-verification-pending-2026-10-13.md](../research/open/device-verification-pending-2026-10-13.md)。
