# ACE-Step 1.5 を music-gen の行としてつなぐ (2026-12-12)

> 2026-12-12: A1〜A6 が ✅ なので `done/` に移した。A7 (実機での通し) は [ace-step-music-gen-remaining-2026-12-12.md](../open/ace-step-music-gen-remaining-2026-12-12.md) に分けた。

元: [ace-step-music-gen-2026-12-12.md](../../research/done/ace-step-music-gen-2026-12-12.md) (research)。sskrc/ai-router#26。

## 決めたこと

> 2026-12-12 (同じ日): 下の「サービス名も family も足さない」「文書は `music-gen.md` の 1 節」は、利用者の指示で覆した。ACE-Step は専用の種類 `ace-step` になった ([ace-step-service-2026-12-12.md](../open/ace-step-service-2026-12-12.md))。`min_seconds`・行を能力で選ぶ・能力の和は、そのまま生きている。

- **ACE-Step は `music-gen` の行として置く。サービス名も family も足さない** (issue の「`ace-step` を推奨」とは違う)。
  - 理由は research の 1・2 節にある。同じサービスの行はいくつでも置ける。また、別の名前にすると、RAG-System のチャット (`engine_answers("music-gen")`) が ACE-Step だけの構成で曲のツールを出さなくなる。
  - 行を見分けるのは `license_note` (例 `ACE-Step 1.5 (MIT)`) と行の id。後でサービス名を分けたくなっても、行のサービスを書き換えるだけで済む。
- **ACE-Step の文書は `docs/backends/music-gen.md` の 1 節にする** (issue の「`docs/backends/ace-step.md` を足す」とは違う)。
  - 管理画面の文書 (`admin_docs.rs`) は「`docs/backends/<サービス名>.md` が 1 つのサービス」という形で、試験もそれを守っている。サービスでない `ace-step.md` はこの形に入らない。
  - 同じ約束で話す別のエンジン (`sskrc/YuE2-V100`) も `music-gen.md` の中で書いているので、それに倣う。
- **`duration` の下限は、約束に `min_seconds` を足して扱う** (省略時は 5)。切り上げはしない。約束の「黙って別の値に変えない」に合わせる。
- **行の選び方を、曲の能力全体で絞る** (`Need::Song` を広げる)。曲の能力は、`duration` の有無・秒の範囲・歌詞なし・`plan`・楽譜・`only_score`・カバー。
- **`/v1/engines` の `music-gen` は、行の能力を合わせたもの (和) を言う**。どれか 1 つの行の能力ではなくする。
  合わせ方: 上限は最大、下限は最小、真偽は「どれかの行ができる」。`length` が行ごとに違うときは `capped` にする (`duration` を省いてもよい、の意味)。
  呼び手がこれに合わせて送った依頼は、上の行の選び方で、それができる行に回る。

## 進み具合

| # | 内容 | 状態 |
| --- | --- | --- |
| A1 | `MusicCapabilities` に `min_seconds` (省略時 5、5〜`max_seconds`) を足し、`music_ask`・模擬のエンジン・`/v1/engines` に通す | ✅ |
| A2 | `Need::Song` を広げ、曲とカバー (`engine: "music-gen"`) の行を能力で選ぶ | ✅ |
| A3 | `/v1/engines` の同じ family の行の能力を和で合わせる | ✅ |
| A4 | issue の `GET /api/ai/music` をそのまま名乗る模擬で、楽譜なしの道を試験で固める (`lyrics: null`・楽譜の欄の 400・カバーの 400・`progress: null` のまま done・下限) | ✅ |
| A5 | 文書: `music-gen.md` (`min_seconds`・ACE-Step の節・行が並ぶとき)・`ai-service-protocols.md`・`ai-router.md`・`api/reference.md` | ✅ |
| A6 | `ai-router-dev` に入れる (ビルド・再起動・`/healthz`) | ✅ |
| A7 | 実機での通し → ace-step-music-gen-remaining-2026-12-12.md へ分けた | — |
