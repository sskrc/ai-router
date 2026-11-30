# VOICEVOX の `streaming_talk` のスタイルを読み上げの声として扱う (sskrc/ai-router#24)

2026-11-30。調査は Issue の本文 (tts-wrapper 側で同じ見落としを直した sskrc/tts-wrapper@cc8687a の報告)。版は上げていない・Release は切っていない。`ai-router-dev` には 2026-11-30 20:44 (JST) に `d7d363f` で入れた (`ai_router`・`ai_router_image` をビルドし直し、`ai-router` を再起動。`/healthz` は `{"status":"ok","version":"0.9.0"}`。[dev-redeploy-rule-2026-11-30.md](dev-redeploy-rule-2026-11-30.md))。

## 何が壊れていたか

VOICEVOX 0.25 以降 (実機は 0.26.1) は、`GET /speakers` で読み上げのスタイルの `type` を `"streaming_talk"` (読み上げに加えてストリーミング合成もできる) と言う。AI-Router の `tts_wrapper::voices_of` は VOICEVOX のスタイルを `type == "talk"` のときだけ読み上げに使っていたので、実機のラッパーでは:

- `GET /v1/engines` の `tts.voices` から VOICEVOX の声が全部消える。
- 一覧でスタイルを確かめる道 (`accent_phrases` の読み上げ・`POST /v1/audio/accent-phrases`・`GET /v1/audio/voices/{id}/*`。どれも `voices_of` を通る) が、VOICEVOX の声を `400 unknown_voice` で断る。
- `voicevox.<数>` の `POST /v1/audio/speech` (一覧を見ない) は、ラッパーが直れば通る。

偽のラッパー (`mock_tts_wrapper.rs`) が `"talk"` しか言わなかったので、試験で見つからなかった。

## 変えたもの

- `core/src/ai_service_client/tts_wrapper.rs`: 読み上げに使う `type` を `VOICEVOX_READING_STYLES` (`talk`・`streaming_talk`) の許可リストにした。`type` が無ければ今までどおり読み上げ可。`sing`・`singing_teacher`・`frame_decode` と、知らない種類・文字列でない `type` は捨てる (増えた種類が読み上げられるとは限らないので、否定形にはしなかった。Issue の勧めのとおり)。
- 偽のラッパー: 各話者の「ノーマル」(`voicevox.1`・`.11`・…) を実機と同じ `streaming_talk` にし、「あまあま」は `talk` のまま (古いエンジン)。これで、一覧の試験と、`voicevox.1` を使う `accent_phrases`・アクセント句・画像の試験がみな `streaming_talk` の声を通る。敵対的な一覧に `singing_teacher`・`frame_decode`・知らない種類 (`whisper_talk`)・数の `type` を足し、どれも出ないことを見る。
- 文書: `docs/backends/tts-wrapper.md` (実装依頼のプロンプト・声の一覧・アクセントの節・例)、`docs/NewBackends/VOICEVOX and COEIROINK.md` の例を `streaming_talk` にした。

## 検証

- 偽のラッパーを `streaming_talk` にしただけで、直す前の `cargo test -p ai-router-core tts_wrapper` が 4 件落ちる (一覧から `voicevox.1`・`.11`・`.21` が消える・`accent_phrases` の声が断られる) ことを確かめ、直したあと 39 件通った。
- `cargo test -j4 --workspace --no-fail-fast`: すべて通った (router 544・core 436 ほか)。`cargo clippy --workspace --all-targets`: 警告なし。
- 本物の VOICEVOX 0.26.1 のラッパーには当てていない (**未確認**。dev に tts-wrapper の行が無い)。
