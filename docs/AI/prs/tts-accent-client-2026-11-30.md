# Rust のクライアントに、アクセント句と声の画像の道のメソッドを足した (sskrc/ai-router#23) (2026-11-30)

[tts-accent-editing-2026-11-30.md](tts-accent-editing-2026-11-30.md) で足した道を、RAG-System などが使う `ai-router-client` (`apps/backend-rs/router/client`) からも呼べるようにした。前の記録の「残したこと」の 1 つ目。

## 変えたこと

| 何 | どこ |
| --- | --- |
| アクセント句の型 (`AccentPhrase`・`Mora`・`ReadingWarning`) を `ai-contract` の `accent` に移した。クライアントは `ai-contract` だけに頼るので、core と同じ型を両側が読む。core の `tts_wrapper::accent` は型を写し直さずに使い、検査 (`phrases_of` ほか) は core に残した。`Mora` の無声化を見る関数は `is_devoiced`、句のモーラと無音をたどる関数は `moras_and_pause` として公開した | `contract/src/accent.rs`・`core/.../tts_wrapper/accent.rs` |
| `accent_phrases(input, voice, model, &CallOptions)` → `AccentReading {voice, kana, accent_phrases, warnings}` | `router/client/src/services.rs` |
| `speech_of_accent_phrases(&AccentSpeechRequest)` → WAV。`AccentSpeechRequest` は `SpeechRequest` と同じ設定の欄を持ち、`input` の代わりに `accent_phrases` | 同上 |
| `voice_icon`・`voice_portrait` → PNG の bytes (PNG の印が無ければ `Unreadable`)。`voice_policy` → `VoicePolicy {voice, policy, license}`。声の id はパスに入るので、`[A-Za-z0-9_.-]` の 64 字でなければ送らずに `Unreadable` | 同上 |
| `SpeechRequest` に `pre_phoneme_length`・`post_phoneme_length` (前後の無音) を足した。RAG-System は `SpeechRequest::new` から作っているので、欄が増えても壊れない | 同上 |
| クライアントの表に 2 行 | `docs/ai-router.md` |

## 足していないもの

- `422 invalid_kana` の `error.problems` は、クライアントの `Error` に載せていない。RAG-System が `Error::Status { status, code, retry_after_seconds }` をそのまま組み立てているので、欄を足すと向こうが壊れる。位置が要る画面は、HTTP の答えの `error.problems` を読む。

## 確かめたこと

- `client_tests.rs` の `the_accents_and_the_voices_faces_are_read_by_the_client`: 本物のルーターを空きポートで動かし、模擬のラッパーの行に対して、句を得る → 直して読み上げる (直した `accent` と `pitch`・後の無音が VOICEVOX の `synthesis` に届く) → 前後の無音つきのふつうの読み上げ → アイコン・立ち絵・規約 → 無い声は `unknown_voice` → id でないもの (`../admin`) はラッパーまで届かない → 空の `input` は `invalid_input`。
- `cargo test --workspace` と `cargo clippy --workspace --all-targets` が通る。
