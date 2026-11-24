# 読み上げの設定の残り: ほかのエンジンでは読み捨てる・`tts.params`・かな記法を切らない (sskrc/ai-router#2、2026-11-24)

元: sskrc/ai-router#2 (「/v1/audio/speech で抑揚・高さ・音量・kana (アクセント指定) を渡せるようにする」)。欄の受け渡し (お願いの 1) は #4 の [tts-speech-settings-2026-11-16.md](tts-speech-settings-2026-11-16.md) (`f620f0a`) で済んでいた。ここでは残りの 2〜4 を入れた。

## 変えたこと

- **ほかのエンジンの行では読み捨てる (お願いの 2)**: `tts-wrapper` でない行 (Kokoro など) に `pitch`・`intonation`・`volume`・`kana: true` を頼んだとき、今までは `400 voice_settings_not_supported` で断っていた。#2 のとおり、断らずにエンジンへ送らず、応答の `X-AI-Ignored` に頼まれた欄の名前を書く (`transcriptions` の `language` と同じ扱い)。`kana: true` の `input` はふつうの文として読む。`kana: false` と `null` は「頼んでいない」なので書かない。範囲外 (`invalid_*`) はどの行でも今までどおり断る。#4 の記録の「黙って落とさない」は、`X-AI-Ignored` で知らせるので満たしている。core の `SpeechEngine` が約束側のエンジンに設定を送らない守りはそのまま残した (ルーターは設定を空にしてから呼ぶ)。
- **`GET /v1/engines` の `tts.params` (お願いの 3)**: 答えている行が受ける欄と範囲・既定を出す。`speed` はどのエンジンも受けるので、答える行があれば出す。`pitch`・`intonation`・`volume`・`kana` は `tts-wrapper` の行が答えているときだけ出す。答える行が無ければ `{}`。値は tts-wrapper の `docs/API.md` の表 (pitch −1〜1・既定 0、intonation 0〜4・既定 1、volume 0〜4・既定 1、kana 既定 false、speed 0.5〜2.0・既定 1)。
- **範囲は 1 か所に**: core `speech` に `SettingRange` と `SPEED`・`PITCH`・`INTONATION`・`VOLUME` を置き、要求の検査 (`audio_api`)・ラッパーへ送る前の検査 (`tts_wrapper`)・`tts.params` (`engine_info`) が同じ定数を読む。今までは同じ数がルーターとラッパーの口の 2 か所に書かれていた。
- **かな記法は切らない (お願いの 4)**: `kana: true` でラッパーの行のとき、`input` を文の終わりで切らずに 1 片で送る (流すときも)。エンジンが 1 回に取る 1,000 字 (`SPEECH_TEXT_MAX_CHARS`) を超えると、ラッパーに聞く前に `400 input_too_long`。1,000 字以下はもともと 1 片なので、変わるのは 1,000 字を超えたときだけ (今までは記法の途中で切っていた)。ふつうの文を切ったときは、全部の片に同じ設定を送る (もとからそうだった。試験を足した)。
- `ai-router-client` の `SpeechEngines` に `params` (`BTreeMap<String, SpeechParam>`) を足した。`#[serde(default)]` なので、古いルーターの答えも読める。古いクライアントは知らない欄を読み飛ばす。
- 文書: `api/reference.md` (`/v1/engines` の `tts`・読み上げの欄)・`ai-router.md`・`ai-service-protocols.md` (「受けない欄」の古い記述が #4 の後も残っていたのを直した)・`backends/tts-wrapper.md` (送る欄の表。「送りません」の古い記述を直した)。

## 試験

- `audio_api::tests::the_wrappers_settings_are_left_out_by_another_engine_and_said`: Kokoro の行に `intonation`・`pitch`・`kana: true` を頼むと 200 で `X-AI-Ignored: pitch,intonation,kana`、エンジンへの本体にどれも無い。`kana: false` では何も書かない。範囲外は断る。
- `new_backends_tests::a_kana_reading_is_one_piece_and_every_piece_has_the_settings`: かな記法は 1 回の要求 (流すときも)・1,005 字は `input_too_long` でラッパーに聞かない・ふつうの長い文は切られ、最後の片にも `intonation` が付く。
- `new_backends_tests::the_engines_list_the_wrappers_voices_without_starting_voicevox`・`engine_info::tests::the_engines_say_what_they_can_do`・`an_engine_that_is_not_asked_or_does_not_answer_offers_nothing`: ラッパーの行は 5 つの欄、約束側の行は `speed` だけ、答える行が無ければ `{}`。
- 拒否に戻す・かなを切る、のどちらに戻しても、上の試験が落ちることを確かめた。

`cargo test --workspace`・`cargo clippy --workspace --all-targets` の結果は、この記録のコミットの時点で通っている。

## 実機

本物の VOICEVOX・COEIROINK での確認 (受け入れ条件の「`intonation: 2.0` で音が変わる」「`kana: true` でアクセントを指定して読める」) は、まだしていない。dev (`ai-router-dev`) の表には `tts-wrapper` の行があり、エンジンも答える (`/health` は `{"ok":true}`) が、この変更を dev に入れていない。入れるための設定ファイル `ai-router-dev.toml` (追跡しないファイル) が 2026-11-24 の作業ツリーの消失で無くなり、作り直しは利用者に確かめてからにした。試験は模擬のラッパー (`mock_tts_wrapper`) と模擬の約束側エンジンが相手。
