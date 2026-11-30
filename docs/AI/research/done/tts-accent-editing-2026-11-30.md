# 読み上げのアクセント編集に要るもの: ラッパーにあるもの・AI-Router が中継しているもの (2026-11-30)

sskrc/ai-router#23 (呼び手の AI Playground が、VOICEVOX エディタのようにアクセント句を直して読み上げたい) のための調べ。
事実だけを書く。どう直すかは [tts-accent-editing-2026-11-30.md](../../plan/done/tts-accent-editing-2026-11-30.md) (方針) にある。直した内容は [tts-accent-editing-2026-11-30.md](../../prs/tts-accent-editing-2026-11-30.md)。

一次資料:

- ラッパー: `sskrc/tts-wrapper` の `main` (`37471cf`、11-16 の「Issue #2: 読みとアクセントを確かめる道 (POST /kana・POST /kana/check) を足す」)。`wrapper/app.py`・`docs/API.md`。
- VOICEVOX Engine 0.26.1 の OpenAPI (ラッパーのリポジトリの `vv_openapi.json`)。
- COEIROINK v2.13.0 の OpenAPI (同じく `ci_openapi.json`)。

AI-Router の `docs/NewBackends/VOICEVOX and COEIROINK.md` は、ラッパーの README の古い写しで、`/kana`・`/kana/check`・`error.code` を持たない。この調べでは使っていない。

## AI-Router が今ラッパーに頼むもの

`GET /health`・`GET /engines`・`GET /speakers?engine=`・`POST /tts`・`POST /tts/stream`・`POST /unload` だけ (`core/src/ai_service_client/tts_wrapper.rs`)。`/raw/*`・`/kana`・`/kana/check` は呼ばない。`docs/backends/tts-wrapper.md` (ラッパーを作る人への約束) も「`/raw/*` は呼ばない」と書いている。

- `POST /tts` に送る欄は `text`・`voice`・`speed` と、呼び手が頼んだときだけ `pitch`・`intonation`・`volume`・`kana`。`pre_phoneme_length`・`post_phoneme_length` は送らない。
- ラッパーの `422` で `error.code` が `invalid_kana` のものは、`KANA_REFUSED` で始まる 1 行の文字列になり、ルーターは呼び手に `422 invalid_kana` だけを返す (`audio_api.rs` の `map_speech_error`)。ラッパーの `detail.problems` は、`tts_wrapper.rs` の `failure` が 1 行にするところで捨てられる。
- 声 (`contract::engine::Voice`) は `id`・`name`・`lang` だけ。`voices_of` は話者名とスタイル名を `<話者> (<スタイル>)` の 1 つの `name` にし、`speaker_uuid` は読まない。
- `ApiError` の `error.detail` は文字列 (`router/src/api.rs`)。管理画面 (`ai-router-admin/src/api/client.ts`) も文字列のときだけ読む。`error.detail` に配列を入れると、そこでは読まれない。

## ラッパーにあるもの

### `POST /kana` (読みとアクセント。ラッパー自身の道)

- 本体 `{"text", "voice"}`。答えは `{"kana": "タナカ'タロー", "accent_phrases": [{"moras": [{"text", "consonant", "vowel"}], "accent", "pause", "is_interrogative"}], "warnings": []}`。
- **読みは声によらず、常に VOICEVOX の音素化 (`VOICEVOX_PHONEMIZER_SPEAKER`、既定 3)** で作る。COEIROINK の声でも同じ形で、COEIROINK は起動しない (VOICEVOX は起動する)。
- モーラの**高さ (`pitch`)・長さ (`vowel_length`・`consonant_length`) は返さない**。句の後の無音は `pause` (真偽) で、VOICEVOX の `pause_mora` ではない。母音の大文字は無声化。
- 声の検査をする: 無い VOICEVOX のスタイル・歌のスタイル・無い COEIROINK のスタイルは `404 unknown_voice`。
- 読めない文字 (絵文字・記号) を含む文は、`kana: ""`・`accent_phrases: []` と `warnings: [{"code": "unreadable_characters", "characters": [...], "positions": [...]}]` を返し、エンジンを起動しない。
- `text` は `TEXT_MAX_CHARS` (既定 1,000) 字まで。超えると `413`。

### `POST /kana/check` (記法の検査)

エンジンを起動しない。不正なら `422`・`{"detail": {"problems": [{"position", "character", "reason"}]}, "error": {"code": "invalid_kana", "message"}}`。
`reason` は `unknown_text`・`accent_top`・`accent_twice`・`accent_notfound`・`empty_phrase`・`interrogation_not_at_end`。`position` は 0 始まりの文字の位置、`character` はその文字 (末尾なら `null`)。
`POST /tts` に `kana: true` で送ったときも、同じ検査を先にして同じ答えを返す。

### `POST /tts` のほかの欄

`pre_phoneme_length`・`post_phoneme_length` (0〜5 秒、既定 0.1)・`sampling_rate`・`segment_length` も受ける。`kana: true` とも併せて効く。

### `/raw/{engine}/{path}` (エンジンの API の中継)

- `GET|POST|PUT|DELETE`。クエリ・本体・ヘッダをそのまま渡す。認証は他の道と同じ鍵。
- `use(engine)` で包むので、**エンジンを起動し、処理中の数 (`inflight`) に数える** (`/unload` はその間 `409`)。
- 応答は**エンジンのものをそのまま** (状態・本体・`Content-Type`)。ラッパーの `{"error": {"code"}}` の形にはならない。エンジンの `422` は VOICEVOX・COEIROINK の FastAPI の `{"detail": ...}`。
- COEIROINK への `POST v1/estimate_prosody`・`v1/estimate_prosody_from_kana` と、`text` と `speakerUuid` があって `prosodyDetail` が無い `v1/*` の本体だけ、VOICEVOX の音素化で補う。

### COEIROINK の読み・アクセント

`POST /tts` の COEIROINK は、VOICEVOX の `/accent_phrases` (音素化の話者) の答えを `to_coeiroink_detail` で `prosodyDetail` (`[[{"phoneme", "hira", "accent": 0|1}]]`) に変えて `/v1/synthesis` に送る。
変換が使うのは**アクセントの位置・句の区切りと無音・無声化・疑問だけ**で、モーラの高さと長さは使わない (COEIROINK の `prosodyDetail` にその欄が無い)。

## VOICEVOX 0.26.1 の形 (`vv_openapi.json`)

| 道 | 引数 | 答え |
| --- | --- | --- |
| `POST /accent_phrases` | `text`・`speaker` (必須)・`is_kana` (既定 false) | `AccentPhrase[]`。`400` (記法の誤り)・`422` |
| `POST /mora_data` | `speaker`・本体 `AccentPhrase[]` | 高さと長さを入れ直した `AccentPhrase[]` |
| `POST /synthesis` | `speaker`・`enable_interrogative_upspeak` (既定 true)・本体 `AudioQuery` | `audio/wav`・`422` |
| `GET /speaker_info` | `speaker_uuid`・`resource_format` (`base64` 既定・`url`) | `SpeakerInfo` |

- `AccentPhrase`: `moras` (必須)・`accent` (必須、整数 1 以上)・`pause_mora` (`Mora`、任意)・`is_interrogative` (既定 false)。
- `Mora`: `text`・`vowel`・`vowel_length`・`pitch` が必須。`consonant`・`consonant_length` は任意。長さは 0 以上。
- `AudioQuery`: 必須は `accent_phrases`・`speedScale`・`pitchScale`・`intonationScale`・`volumeScale`・`prePhonemeLength`・`postPhonemeLength`・`outputSamplingRate`・`outputStereo`。任意は `pauseLength` (null 可)・`pauseLengthScale` (既定 1)・`kana`。
- `SpeakerInfo`: `policy` (文字列、Markdown)・`portrait` (base64 の PNG)・`style_infos: [{"id", "icon" (base64 の PNG), "portrait" (任意), "voice_samples": [...]}]`。声の見本 (WAV の base64) を含むので大きい。

## COEIROINK v2.13.0 の形 (`ci_openapi.json`)

- `GET /v1/speakers`: `SpeakerMeta[]`。`{"speakerName", "speakerUuid", "styles": [{"styleName", "styleId", "base64Icon", "base64Portrait" (任意)}], "version", "base64Portrait"}`。全員のアイコンと立ち絵を base64 で含む。
- `GET /v1/speaker_policy?speakerUuid=`: `{"policy", "license"}`。
- `POST /v1/synthesis`: `speakerUuid`・`styleId`・`text`・`prosodyDetail`・各種の倍率。モーラの高さ・長さの欄は無い。

## 試せる環境

- 開発の `ai-router-dev` に `tts-wrapper` の行は無い (`docs/backends/tts-wrapper.md` の「実機での確認はまだ」と同じ)。
- ラッパーのリポジトリの `tests/fake_engine.py` は、ラッパーが使う数個の道 (`/speakers`・`/audio_query`・`/accent_phrases`・`/synthesis`・`/v1/synthesis` など) だけに答える。`/mora_data`・`/speaker_info`・COEIROINK の `/v1/speakers` は無い。
