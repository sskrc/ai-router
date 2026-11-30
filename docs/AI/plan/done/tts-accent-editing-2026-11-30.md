# 読み上げのアクセントを呼び手が取得・編集できるようにする (sskrc/ai-router#23) (2026-11-30)

調べ: [tts-accent-editing-2026-11-30.md](../../research/done/tts-accent-editing-2026-11-30.md)。実装の記録: [tts-accent-editing-2026-11-30.md](../../prs/tts-accent-editing-2026-11-30.md)。

## 決めたこと

- **ラッパーの道は、ラッパー自身のものを先に使う。** 声の検査・読めない文字の扱い・記法の検査は、ラッパーの `POST /kana`・`/kana/check` がもう持っている。`/raw/*` は、ラッパーの道に無いもの (モーラの高さと長さ・アクセント句からの合成・話者の画像と規約) だけに使う。
- **`/raw/*` の道は定数で、呼び手の文字は `.query()` で渡す** (パスに混ぜない)。**`/raw/*` はエンジンを起こす**ので、新しい道はどれも読み上げと同じく順番待ち (`Call::begin`・`engage`) を通り、最初の 1 回は起動の分の時間を足す。
- **ラッパーやエンジンの JSON は、そのまま通さない。** アクセント句は、行き (呼び手 → エンジン) も帰り (エンジン → 呼び手) も、確かめた欄だけで組み直す。句・モーラの数に上限を置く。
- **COEIROINK にモーラの高さ・長さは送れない** (`prosodyDetail` にその欄が無い)。COEIROINK の声の合成は、アクセント句を AquesTalk 風の記法に書き直して `POST /tts` (`kana: true`) に送る。ラッパーの COEIROINK の合成が使うものと同じもの (アクセントの位置・区切りと無音・無声化・疑問) だけが効く。呼び手が高さ・長さを送ったときは `X-AI-Ignored` で言う。
- **Kokoro (protocol の `tts`) の行は、アクセント句の道を `400 accent_not_supported` で断る。**
- **`invalid_kana` の位置は `error.problems` (配列) に入れる。** `error.detail` は文字列のまま (管理画面などが文字列として読む) にし、誤りを 1 行の文にして入れる。
- **`stream: true` とアクセント句**: protocol のエンジンの `stream: true` と同じく、全体を作ってから返す。

## 進捗

| # | 段 | 状態 |
| --- | --- | --- |
| 1 | C: `422 invalid_kana` に `error.problems` (`position`・`character`・`reason`) を付ける。core が、ラッパーの `detail.problems` を確かめて 1 行の誤りに持たせ、ルーターが取り出す | ✅ |
| 2 | 前後の無音: `pre_phoneme_length`・`post_phoneme_length` (0〜5 秒) を読み上げの設定に足し、ラッパーに送り、`tts.params` に出す | ✅ |
| 3 | D (声の欄): `GET /v1/engines` の `tts.voices[]` に `speaker`・`style`・`speaker_uuid` を足す (ラッパーの行だけ。protocol のエンジンの言うものは消す)。`Voice` は TypeScript に書き出していないので、型の作り直しは要らなかった | ✅ |
| 4 | A: `POST /v1/audio/accent-phrases`。ラッパーの `POST /kana` で読みと声の検査をし、VOICEVOX の声は `/raw/voicevox/accent_phrases` (`is_kana`) でその声の高さと長さを足す | ✅ |
| 5 | B: `POST /v1/audio/speech` の `accent_phrases`。VOICEVOX は高さ・長さの欠けを `/raw/voicevox/mora_data` で補い、`/raw/voicevox/synthesis` で作る。COEIROINK は記法に書き直して `POST /tts` | ✅ |
| 6 | D (画像と規約): `GET /v1/audio/voices/{id}/icon`・`/portrait` (PNG)・`/policy`。VOICEVOX は `/raw/voicevox/speaker_info`、COEIROINK は `/raw/coeiroink/v1/speakers`・`/v1/speaker_policy`。行と話者ごとに覚える (64 MiB まで)。`Cache-Control` は、トークンの層がすべての応答に付ける `no-store` のまま | ✅ |
| 7 | 文書: `docs/backends/tts-wrapper.md` (ルーターが呼ぶ道を足す)・`docs/api/reference.md`・`docs/ai-router.md`・`docs/ai-service-protocols.md` | ✅ |
