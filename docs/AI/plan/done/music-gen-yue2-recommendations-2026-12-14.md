# music-gen の約束を YuE2 の推奨に合わせる (2026-12-14)

調査は [music-gen-yue2-recommendations-2026-12-14.md](../../research/done/music-gen-yue2-recommendations-2026-12-14.md)。sskrc/ai-router#27。

issue の 4 つの相談への答え。

## 1. 品質のノブ: 段の名前 `quality` を、エンジンが言ったときだけ送る

- **生の値 (`steps`・`cfg`・`temperature`・`top_p`) は約束に入れない。** バックエンドはエンジンの名前を見ず、同じ系統に YuE2 と ACE-Step が並ぶ。値の意味はエンジンごとに違い、呼び手が正しく選べない。
- **段 (`draft`・`standard`・`high`) にする。** `draft` = 速さを取る、`standard` = エンジンのいつもの作り方 (省いたのと同じ)、`high` = 時間をかけて質を取る。段を何に当てるか (YuE2 なら 32 ステップ + `dpm_2` など) はエンジンが決める。
- **「対応しないエンジンは無視してよい」とは書かない。** 約束の「黙って変えないでください」と「知らない欄は 400」に反する。画像の `steps` と同じに、エンジンが `GET /api/ai/music` の `qualities` (省いてよい。省けば空 = 受けない) で受ける段を言い、AI-Router は言ったエンジンにだけ `quality` を送る。言わないエンジンには欄そのものを送らない (今のエンジンは変えなくてよい)。
- 呼び手は `POST /v1/jobs` の `music`・`cover` の `params.quality`。知らない値は `400 invalid_quality`、行のエンジンが言わない段は `400 quality_not_supported`。行の選び方 (`SongNeed`) と `GET /v1/engines` の `music` (`qualities`、行の和) にも入れる。YuE2-Turbo は言わない (`qualities` は空)。
- 段の意味をエンジンがどう当てたかは、AI-Router は確かめない (確かめようがない)。

## 2. 参照音声のカバーの既定の `plan`

約束に書く: 参照音声付きで `plan: null` なら、楽譜を扱うエンジンの既定は `melody` (YuE2 の推奨)。`only_score: true` の採譜にも同じく効くので、和音も要る呼び手は `plan: "full"` を送る。参照音声の無い要求の既定はエンジンが決める (YuE2 は `full`)。

あわせて、`plan: "melody"` に `score` を渡したときは、エンジンがその楽譜のコード記号を外して使ってよい (YuE2 の `cot="melody"` は自分では外さない)、と書く。それ以外の点で楽譜を直さないのは今のまま。

## 3. 採譜の口 (`POST /api/ai/transcribe`・`format`) は約束に入れない

エンジン独自の口のままにする。

- ABC への採譜は、カバーの `only_score: true` で約束の内にもうある (AI-Router はそれを使う)。
- `json`・`midi` を正式にするには、新しいジョブの種類・新しい出力の形 (MIDI・JSON の確かめ)・複数の音声の入力が要り、AI-Router の中にそれを使う呼び手が今は無い。`json`・`midi` は実モデルでの通しもまだ。
- 約束に「エンジンは約束の外の道を持ってよい。AI-Router は呼ばない」と書く。呼び手 (RAG-System) から MIDI の要望が出たら、そのとき別の方針で考える。

## 4. 楽譜の形の明記

約束と呼び手の文書に書く: `score` は `abc-yue2` (ABC) の文字列だけ。MIDI・JSON は楽譜として渡せない (YuE2 が読めない)。

## 進捗

| # | 内容 | 状態 |
| --- | --- | --- |
| Q1 | `contract/src/music.rs`: `MusicQuality` と `MusicCapabilities::qualities` (省けば空・`checked` で重複を落とす・`joined` は和・Turbo は空) | ✅ |
| Q2 | `core`: `MusicRequest`・`MusicAskWire` の `quality` (無ければ送らない)。`mock.rs` は言わない段・言わないエンジンへの `quality` を 400 | ✅ |
| Q3 | `router`: `MusicParams`・`CoverParams` の `quality`、`invalid_quality`・`quality_not_supported`、`SongNeed` の `quality` | ✅ |
| Q4 | 試験: 契約 (読み・和)・送る本体 (言うエンジンだけに付く・言わないエンジンには欄が無い)・呼び手の 400・行の選び方 | ✅ |
| Q5 | 文書: 約束 (品質・カバーの既定・`melody` と `score`・楽譜の形・約束の外の道)・`backends/music-gen.md`・`ai-router.md`・`api/reference.md` | ✅ |
| Q6 | `cargo test --workspace`、commit・push、`ai-router-dev` に入れる | ✅ |
| Q7 | Release (minor)、README に取り込む側の注意、#27 に答える | ✅ |
