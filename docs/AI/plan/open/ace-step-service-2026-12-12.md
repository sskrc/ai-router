# ACE-Step を専用の種類 `ace-step` にする (2026-12-12)

元: [ace-step-music-gen-2026-12-12.md](../../research/done/ace-step-music-gen-2026-12-12.md) (research)。
前の方針 [ace-step-music-gen-2026-12-12.md](../done/ace-step-music-gen-2026-12-12.md) は「`music-gen` の行として置き、名前は足さない」だった。この方針は、その決定を覆す。
sskrc/ai-router#26・sskrc/RAG-System-2#40。

## 決めたこと (利用者の指示、2026-12-12)

- **ACE-Step は専用の種類 `ace-step` にする** (`deploy/ai-services.json` に `{"name": "ace-step", "family": "music-gen"}`)。
  - 話す約束は `music-gen` と同じなので、family は増やさない (wire の `Family` は変わらない)。
  - 管理画面では種類「ACE-Step」として足す。文書は `docs/backends/ace-step.md`。
- **呼び手がエンジンを種類の名前で名指せるようにする。** `POST /v1/jobs` の `engine` は、family の名前でなく種類 (サービス) の名前として読む (`music-gen`・`ace-step`・`yue2-turbo`・`triposr`・`trellis2`)。
  - `engine: "music-gen"` は `music-gen` の行だけ、`engine: "ace-step"` は ACE-Step の行だけになる。
  - `engine` を省くと、今までどおり曲の行全部から、依頼ができる行を選ぶ。
  - クライアントは `JobRequest::service` (`engine` として送る) を足す。
- **`/v1/engines` の `music.engines` は種類ごとに 1 つにする。** 各項目は `service` を持つ。並びは表の順 (`music-gen`・`ace-step`・`yue2-turbo`)。
  - 古いクライアントの `of(Family::MusicGen)` は、最初の `music-gen` の項目、つまり `music-gen` の種類の行を読む。
- RAG-System のチャットは、`engine_answers("ace-step")` と `engine: "ace-step"` で ACE-Step の道具を出す (#40 を書き直す)。

## 進み具合

| # | 内容 | 状態 |
| --- | --- | --- |
| S1 | `ai-services.json` に `ace-step` を足す。ベンチマークの重い種類に入れる (Rust・管理画面) | ✅ |
| S2 | `engine` を種類の名前で読み、行をその種類に絞る。クライアントの `JobRequest::service` | ✅ |
| S3 | `/v1/engines` の `music` を種類ごとに分け、`MusicEngine::service` を足す | ✅ |
| S4 | 管理画面の種類の表 (`catalog.ts`)・言葉 (ja・en) | ✅ |
| S5 | 文書: `docs/backends/ace-step.md` (`music-gen.md` の節を移す)・`admin_docs`・`ai-router.md`・`api/reference.md`・`ai-service-protocols.md`・README | ✅ |
| S6 | 試験 (`cargo test --workspace`・管理画面の試験・`check-shell.sh`・`scripts/tests`) | ✅ |
| S7 | `ai-router-dev` に入れる (Rust と管理画面) | |
| S8 | sskrc/RAG-System-2#40 を書き直す | |
