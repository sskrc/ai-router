# music-gen に品質の段 `quality` を足し、YuE2 の推奨を約束に書いた (2026-12-14)

sskrc/ai-router#27。調査は [music-gen-yue2-recommendations-2026-12-14.md](../research/done/music-gen-yue2-recommendations-2026-12-14.md)、方針は [music-gen-yue2-recommendations-2026-12-14.md](../plan/done/music-gen-yue2-recommendations-2026-12-14.md)。

## issue の 4 つへの答え

| # | 相談 | 答え |
| --- | --- | --- |
| 1 | 品質のノブ | 段の名前 `quality` (`draft`・`standard`・`high`) を足した。エンジンが `GET /api/ai/music` の `qualities` で受ける段を言い、AI-Router は言ったエンジンにだけ送る。生の値 (`steps`・`cfg` など) は入れない。「対応しないエンジンは無視してよい」とも書かない (黙って変えない・知らない欄は 400 の約束のまま) |
| 2 | 参照音声のカバーの既定 | 約束に書いた: 参照音声付きで `plan: null` なら、楽譜を扱うエンジンの既定は `melody`。`only_score` の採譜にも効く。`melody` に渡した `score` のコード記号は、エンジンが外してよい |
| 3 | 採譜の口 (`/api/ai/transcribe`・`format`) | 約束に入れない (エンジン独自の道のまま)。約束に「エンジンは約束の外の道を持ってよい。AI-Router は呼ばない」と書いた |
| 4 | 楽譜の形 | 約束と呼び手の文書に書いた: `score` は `abc-yue2` (ABC) だけ。MIDI・JSON は渡せない |

## 変えたもの

- `contract/src/music.rs`: `MusicQuality` (`draft`・`standard`・`high`)。`MusicCapabilities::qualities` (省けば空、`checked` で重複を落とす、`joined` は和、YuE2-Turbo は空)、`takes_quality`。`plans` の重複も、並びが離れていても落とすようにした (前は隣り合うものだけ)。約束に無い段を言う答えは、知らない `plan` と同じく読めない答え。
- `core`: `MusicRequest::quality` は `None` なら欄を送らない (`skip_serializing_if`)。今のエンジン (YuE2-V100 の `REQUEST_FIELDS`・模擬) は知らない欄を 400 にするので、言わないエンジンへの本体は前と同じ。`MusicAskWire::quality`。YuE2-Turbo に `quality` を頼むと、黙って捨てずに失敗にする (呼び手の口で先に `quality_not_supported` になるので、届かない)。模擬のエンジンは、知らない欄と、`qualities` に無い `quality` を `400 invalid_request` にする。
- `router`: `POST /v1/jobs` の `music`・`cover` の `params.quality`。約束の段でないと `400 invalid_quality`、行のエンジンが言わない段は `400 quality_not_supported` (エンジンへは届かない)。`SongNeed::quality`: 行を名指さない依頼は、その段を言う行へ回る。`GET /v1/engines` の `music.engines[].capabilities.qualities` (言わなければ `[]`)。
- 文書: `docs/ai-service-protocols.md` (`qualities`・`quality`・`plan` と `score` の細かいところ・楽譜の形・約束の外の道)・`docs/backends/music-gen.md` (実装依頼のプロンプトと確かめの表)・`docs/ai-router.md`・`docs/api/reference.md` (`quality`、カバーの `plan`・`only_score` が抜けていたのも足した、誤りの code、`/v1/engines`)。

## 試験

- `contract`: `the_qualities_are_what_the_engine_says` (省けば空・重複を落とす・知らない段は読めない・和・Turbo は空)。
- `core`: `a_quality_goes_only_to_an_engine_that_takes_it` (頼まなければ欄が無い・言わないエンジンは断る・言うエンジンに届く・Turbo は断る)。`a_music_engine_says_what_it_makes` の期待に `qualities: []`。
- `router`: `a_quality_is_asked_only_of_an_engine_that_takes_it` (曲とカバーの `invalid_quality`・`quality_not_supported` がエンジンに届かない・`High` は `high` で届く・頼まなければ欄が無い)。`songs_go_to_the_music_row_that_makes_them` に、両方の行が作れる依頼が `quality` で YuE2 と ACE-Step に分かれる場合と、名指した種類が言わない段の `quality_not_supported`。

## エンジンの側 (YuE2-V100) がすること

- `GET /api/ai/music` に `qualities` (例 `["draft", "standard", "high"]`) を足す。
- `POST /api/ai/generate` の `REQUEST_FIELDS` に `quality` を足し、段を拡散のステップ数・サンプラーに当てる (例: `draft` = 8 ステップ + `dpmpp_2m`、`standard` = 今の 16 ステップ + `dpmpp_2m`、`high` = 32 ステップ + `dpm_2`。当て方はエンジンが決める)。`qualities` に無い段は `400 invalid_request`。
- 言うまでは、AI-Router は `quality` を送らない (呼び手には `quality_not_supported`)。

## 入れたこと

- 2026-12-14 11:08:33 (JST)、`ai-router-dev` に `d12dec8` を入れた。`ai_router`・`ai_router_image` と core の bin (`embedding_service`・`whisper_service`・`ai_convert_run`。契約と core が変わったため) を `ai-dev-build` でビルドし、`ai-router`・`ai-embedding`・`ai-whisper` を再起動。`active`、`/healthz` は `{"status":"ok","version":"0.13.0"}`、journal に warning 以上は無い。
- 版を上げたあと 11:12:34 に `73ae5fe` (v0.14.0) を同じように入れ直した。`/healthz` は `{"status":"ok","version":"0.14.0"}`。記録は [release-v0-14-0-2026-12-14.md](release-v0-14-0-2026-12-14.md)。
- 管理画面は変わっていない (`package.json` の版の数字だけ)。
- dev の `music-gen` の行の先 (V100 の YuE2-V100) は `qualities` をまだ言わないので、AI-Router は `quality` を送らない。送る本体は前と同じ。
- sskrc/ai-router#27 に答えと YuE2-V100 がすることを書いた。
