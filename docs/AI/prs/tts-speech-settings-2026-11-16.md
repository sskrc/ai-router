# tts-wrapper の読み上げ設定 (pitch・intonation・volume・kana) をルーターが中継する (Issue #4)

2026-11-16、段 (TTS-Wrapper の /kana 対応と対)

## 項目ごと

- **core `ai_service_client::speech`**: `ReadingSettings` (pitch・intonation・volume・kana) を足した。`SpeechEngine::speech` はこれを取り、約束側のエンジン (Kokoro) に設定があると送る前に断る (「このエンジンに読み上げの設定は無い」)。
- **core `ai_service_client::tts_wrapper`**: `POST /tts` の本体に、頼まれた設定だけを足して送る (頼まれなければ従来どおり text・voice・speed のみ)。範囲 (pitch −1〜1、intonation・volume 0〜4) は送る前に検べる。ラッパーの `422` で `error.code` が `invalid_kana` のものは記法の断りとして区別する (`KANA_REFUSED`・`is_kana_refusal`)。問題の位置 (`detail.problems`) はこの 1 行には載らない (位置が要る画面はラッパーの `/kana/check` を直接使う)。
- **router `POST /v1/audio/speech`**: `pitch`・`intonation`・`volume`・`kana` を受ける。範囲外・型違いは `invalid_pitch`・`invalid_intonation`・`invalid_volume`・`invalid_request`。`tts-wrapper` でない行に設定を頼むと `400 voice_settings_not_supported` (黙って落とさない)。ラッパーの記法の断りは `422 invalid_kana` で呼び手へ返す。数値は f64 のまま中継する (f32 に落とすと 0.1 が 0.10000000149011612 になって送られるため)。
- **router のクライアント (`ai-router-client`)**: `SpeechRequest` に同じ 4 欄を足した (kana は false なら送らない)。
- **模擬 (`mock_tts_wrapper`)**: `refuse_kana` を足した (kana: true に `422 invalid_kana` と problems を返す)。
- **文書**: 約束 (ai-service-protocols.md の tts-wrapper)、backends/tts-wrapper.md、api/reference.md、ai-router.md に、送る欄・範囲・誤りの写しを書いた。

## 試験

GitHub Actions は使えないため、この機械で `cargo test -p ai-contract -p ai-router-core -p ai-router` を実行した。

- ai-contract: 10 件すべて成功。
- ai-router-core: 349 件成功・44 件失敗。新しい試験 3 件 (設定がそのまま送られる・範囲外は聞かれない、記法の断りが区別できる、約束側のエンジンが設定を断る) は成功。44 件の失敗は変更前 (commit aa201dd の状態) と名前・件数とも同一の、環境依存の既存失敗。
- ai-router: 417 件成功・64 件失敗。新しい試験 (ラッパー行で設定が中継される・記法の断りが 422 invalid_kana になる、約束側の行での `voice_settings_not_supported` と範囲の誤りのケース追加) は成功。失敗は変更前と同一の 63 件に、タイミング依存で揺れる既存の 1 件 (`upscale::tests::a_cancel_before_the_model_stops_the_child_of_the_picture_too`、単独で再実行すると成功) が加わったもの。

実機の TTS-Wrapper (VOICEVOX・COEIROINK) 相手では未確認。ラッパー側の実装は TTS-Wrapper の commit 37471cf で、偽エンジン相手に確かめてある。
