# 読み上げのアクセントを呼び手が取得・編集できるようにした (sskrc/ai-router#23) (2026-11-30)

調べ: [tts-accent-editing-2026-11-30.md](../research/done/tts-accent-editing-2026-11-30.md)。方針と進捗: [tts-accent-editing-2026-11-30.md](../plan/done/tts-accent-editing-2026-11-30.md)。

呼び手 (AI Playground) が VOICEVOX エディタのような「アクセント句を直して読み上げる」画面を作れるように、Issue の A〜D を入れた。

## 変えたこと

| 段 | 何 | どこ |
| --- | --- | --- |
| C | `422 invalid_kana` に誤りの位置を付けた。ラッパーの `detail.problems` を core が確かめて (位置は `u32`・理由は 32 字までの語・文字は 4 字まで・100 件まで) 誤りの行に持たせ、ルーターが `error.problems` (配列) と `error.detail` (`accent_notfound at 0 (タ)` の 1 行) で返す。`error.detail` は文字列のまま (管理画面などが文字列として読む) | `core/.../tts_wrapper.rs` (`refusal`・`kana_problems`)・`router/src/api.rs` (`ApiError::problems`)・`audio_api.rs` (`kana_refused`) |
| — | 前後の無音 `pre_phoneme_length`・`post_phoneme_length` (0〜5 秒、既定 0.1) を、ラッパーの行だけの読み上げの設定に足した (範囲外は `400 invalid_phoneme_length`、ほかの行は `X-AI-Ignored`)。`tts.params` にも出す | `core/.../speech.rs`・`tts_wrapper.rs`・`audio_api.rs`・`engine_info.rs` |
| D | `tts.voices[]` に `speaker`・`style`・`speaker_uuid` を足した (contract の `Voice` の省略できる欄)。ラッパーの `/speakers` の `speaker_uuid` は英数字と `-` の 64 字までのときだけ写す。protocol のエンジンが同じ欄を言っても取らない | `contract/src/engine.rs`・`core/.../tts_wrapper.rs` (`voices_of`)・`heavy.rs` |
| A | `POST /v1/audio/accent-phrases` `{"input", "voice"}` → `{"voice", "kana", "accent_phrases", "warnings"}`。ラッパーの `POST /kana` で読みと声の検査をし (読めない文字は `warnings`)、VOICEVOX の声は答えの記法を `/raw/voicevox/accent_phrases` (`is_kana=true`) に渡して、その声の高さと長さを付ける。COEIROINK の声は読みとアクセントだけ | `core/.../tts_wrapper/accent.rs` (形・検査・記法)・`tts_wrapper.rs` (`accent_phrases`)・`audio_api.rs` |
| B | `POST /v1/audio/speech` に `input` の代わりの `accent_phrases`。VOICEVOX の声は、`/speakers?engine=voicevox` でスタイルを確かめ、欠けた高さ・長さを `/raw/voicevox/mora_data` で補い (VOICEVOX の `Mora` が必須とする `pitch`・`vowel_length` は 0 を入れて送り、答えから欠けていたものだけを取る。呼び手の値は残す。補った後も欠けていれば失敗)、`AudioQuery` を組んで `/raw/voicevox/synthesis`。その WAV はラッパーの整え (`canonical_wav`) を通らないので、標準の形でなければ AI-Router が書き直す。COEIROINK の声は、句を記法に書き直して `/tts` (`kana: true`)。送られた高さ・長さは `X-AI-Ignored`。`stream: true` でも全体を作ってから返す | `tts_wrapper.rs` (`speech_of_phrases`)・`audio_api.rs` (`speech_of_phrases`) |
| D | `GET /v1/audio/voices/{id}/icon`・`/portrait` (PNG)・`/policy` (`{"voice", "policy", "license"}`)。VOICEVOX は `/raw/voicevox/speaker_info` (`resource_format=base64`)、COEIROINK は `/raw/coeiroink/v1/speakers` (全員を 1 度に) と `/v1/speaker_policy`。PNG の印があって上限 (アイコン 1 MiB・立ち絵 8 MiB) 以内のものだけ残し、規約は改行とタブ以外の制御文字を除く。読んだものはラッパーの URL と話者ごとに 64 MiB まで覚え (古いものから捨てる)、覚えている話者はエンジンの順番を待たず、トークンの同時実行の数にも数えずに答える (`Call::row_for` で行だけを選ぶ。声の一覧の画面が一度に頼んでも `429` にならない) | `core/.../tts_wrapper/faces.rs`・`tts_wrapper.rs` (`voice`・`face`)・`engine_info.rs` (`Register::voice`)・`audio_api.rs` (`voice_face`) |
| 文書 | 呼び手の API (`docs/api/reference.md` の 3.9・全ルート・エラー表)・`docs/ai-router.md`・ラッパーへの約束 (`docs/backends/tts-wrapper.md`: 呼ぶ道に `/kana` と `/raw/*` の 7 つを足し、どれも任意と書いた)・`docs/ai-service-protocols.md` | — |

決めたことの理由 (方針の文書に詳しく書いた):

- ラッパー自身の道 (`/kana`) を先に使い、`/raw/*` はラッパーに無いもの (モーラの高さと長さ・アクセント句からの合成・話者の画像と規約) だけに使った。`/raw/*` の道は定数で、呼び手の文字はクエリか本体にだけ入る。`/raw/*` はエンジンを起こすので、どの新しい道も読み上げと同じく行の順番を待つ。
- アクセント句は、呼び手からもエンジンからも、確かめた欄だけで組み直す (句 1,000・1 句 64 モーラ・全体 2,000 モーラ、カタカナ・ASCII の音素・数の範囲)。
- COEIROINK はモーラの高さ・長さを受けない (`prosodyDetail` にその欄が無い)。ラッパーの COEIROINK の合成と同じく、アクセントの位置・区切りと無音・無声化・疑問だけが効く。
- 画像の応答の `Cache-Control` は、トークンの層がすべての応答に付ける `no-store` のままにした (認証つきの応答をキャッシュさせない決まりを崩さない)。ルーターが覚えているので、同じ要求はエンジンへ行かない。画面は見せる画像を自分で持つ。

## 確かめたこと

- 終える前の見直しで、模擬では通っていた不具合を 1 つ見つけて直した: `mora_data` に欠けた欄のまま送っていた (VOICEVOX は `422` を返すはず)。Rust の模擬のラッパーと、本物のラッパーにつないだ模擬のエンジンの両方に、VOICEVOX と同じ必須の欄の検査を入れた。この不具合に戻すと Rust の試験が落ちることも確かめた。同じ見直しで、`/raw/voicevox/synthesis` の WAV を整える処理と、覚えている画像をトークンの枠に数えない処理も足した (枠に数える作りに戻すと、同時実行 1 のトークンの 12 件の要求のうち 10 件が `429` になり、試験が落ちる)。

- `cargo test --workspace` (16 の crate) と `cargo clippy --workspace --all-targets` が通る (見直しで直した後に流し直した)。`scripts/check-doc-links.py` も通る。
- 足した試験: core の `tts_wrapper/accent.rs` (形・範囲・記法・欠けの補い・警告)・`faces.rs` (画像と規約の検査・覚え方の上限)・`tts_wrapper/tests.rs` (`/kana` と `/raw` の呼び方・声の断り・古いラッパー・`speech_of_phrases`・`face`)。ルーターの `new_backends_tests.rs` (4 つの道を模擬のラッパーで)・`audio_api/tests.rs` (ほかのエンジンの行は断る)。模擬のラッパー (`mock_tts_wrapper.rs`) に `/kana` と `/raw/*` の 7 つの道を足した。
- **本物のラッパーのコードでも確かめた。** `sskrc/tts-wrapper` の `main` (`37471cf`) の `wrapper/app.py` を、VOICEVOX 0.26.1 と COEIROINK v2.13.0 の OpenAPI (ラッパーのリポジトリの `vv_openapi.json`・`ci_openapi.json`) の形で書いた模擬のエンジンにつなぎ、core の `TtsWrapper` を当てた (一時の試験。リポジトリには入れていない)。A (VOICEVOX・COEIROINK・無い声 3 つ・読めない文字)・B (VOICEVOX は、高さ・長さの無い句 (無音つき) を `mora_data` で補った値が `synthesis` に届く・歌のスタイルは断る・COEIROINK はラッパーが記法から作った `prosodyDetail` でアクセントが保たれる)・C (本物の `422 invalid_kana` の `detail.problems` が取り出せる)・前後の無音 (`/tts` から VOICEVOX の `AudioQuery` に届く)・D (声の欄・両エンジンのアイコンと立ち絵と規約) が通った。
- **本物の VOICEVOX・COEIROINK には当てていない。** 開発の `ai-router-dev` に `tts-wrapper` の行が無い。エンジンの形は OpenAPI から取ったが、模擬のエンジンは自分で書いたもので、実機の値 (モーラの高さ・長さ・画像) は通していない。

## 残したこと

- RAG-System が使う Rust のクライアント (`router/client`) には、新しい道のメソッドを足していない (`Voice` の欄だけは型が同じなので読める)。呼び手の AI Playground は HTTP で直に呼ぶ。 → 同じ日に足した ([tts-accent-client-2026-11-30.md](tts-accent-client-2026-11-30.md))。
- 実機での確認 (ラッパーの行を持つ環境で、4 つの道を 1 度ずつ)。
