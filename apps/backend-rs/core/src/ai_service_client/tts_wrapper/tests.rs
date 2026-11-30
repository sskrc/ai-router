//! The wrapper's client against the mock of the wrapper (`mock_tts_wrapper`), which counts
//! how often VOICEVOX was started. No engine runs.

use super::*;
use crate::ai_service_client::mock_tts_wrapper::{MockTtsWrapper, WrapperBehavior};
use std::time::Duration;

const QUICK: Duration = Duration::from_secs(5);

fn wrapper(mock: &MockTtsWrapper, key: Option<&str>) -> TtsWrapper {
    TtsWrapper::new(mock.client(), &mock.url, key).with_unload_wait(Duration::from_millis(10))
}

fn reading<'a>(text: &'a str, voice: &'a str) -> SpeechRequest<'a> {
    SpeechRequest { text, voice, speed: 1.0, lang: "ja" }
}

fn ids(voices: &[Voice]) -> Vec<&str> {
    voices.iter().map(|voice| voice.id.as_str()).collect()
}

fn is_token(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
}

/// The voices are asked without starting VOICEVOX: while it does not run only COEIROINK's list
/// (read from disk) is asked; once it runs its list is asked and remembered, and is given again
/// after it stops, with no request that would start it.
#[tokio::test]
async fn the_voices_do_not_start_voicevox_and_its_list_is_remembered() {
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    for _ in 0..3 {
        let voices = wrapper.voices(QUICK).await.unwrap();
        assert_eq!(ids(&voices), ["coeiroink.140", "coeiroink.141"], "VOICEVOX has not been asked: its list is not known");
    }
    assert_eq!(mock.voicevox_starts(), 0, "a round must not start VOICEVOX");
    assert!(mock.seen().iter().filter(|seen| seen.path == "/speakers").all(|seen| seen.query.as_deref() == Some("engine=coeiroink")), "{:?}", mock.seen());

    // Someone starts VOICEVOX: the next round asks its list.
    mock.start_voicevox();
    let voices = wrapper.voices(QUICK).await.unwrap();
    assert_eq!(ids(&voices), ["coeiroink.140", "coeiroink.141", "voicevox.1", "voicevox.2", "voicevox.11", "voicevox.12", "voicevox.21", "voicevox.22"], "the sung styles are left out");
    assert_eq!(voices[0].name, "Character 0 (のーまる)");
    assert_eq!((voices[2].name.as_str(), voices[2].lang.as_str()), ("Speaker 0 (ノーマル)", "ja"));
    assert_eq!(mock.voicevox_starts(), 1);

    // It is stopped (the arbiter's unload): the last answer is given, and nothing is asked of it.
    wrapper.unload(QUICK).await.unwrap();
    assert!(!mock.voicevox_running());
    let asked_before = mock.seen().iter().filter(|seen| seen.query.as_deref() == Some("engine=voicevox")).count();
    let again = wrapper.voices(QUICK).await.unwrap();
    assert_eq!(ids(&again), ids(&voices));
    assert_eq!(mock.seen().iter().filter(|seen| seen.query.as_deref() == Some("engine=voicevox")).count(), asked_before);
    assert_eq!(mock.voicevox_starts(), 1, "a round did not start it again");
}

/// More than a hundred voices (VOICEVOX and COEIROINK with all their characters) are all listed,
/// each with an id the protocol takes and once.
#[tokio::test]
async fn more_than_a_hundred_voices_are_listed() {
    let mock = MockTtsWrapper::start().await;
    mock.set(WrapperBehavior { voicevox_speakers: 70, coeiroink_speakers: 75, ..Default::default() });
    mock.start_voicevox();
    let voices = wrapper(&mock, None).voices(QUICK).await.unwrap();
    assert_eq!(voices.len(), 140 + 75);
    assert!(voices.iter().all(|voice| is_token(&voice.id) && voice.name.chars().count() <= 64 && voice.lang == "ja"));
    let unique: std::collections::HashSet<&str> = ids(&voices).into_iter().collect();
    assert_eq!(unique.len(), voices.len());
}

/// What a hostile list says is not believed: an id is a number that fits a `u32` and is once, a name
/// is cut and has no control or direction marks, and a speaker that is not an object is skipped.
#[tokio::test]
async fn a_hostile_list_of_speakers_is_cut_and_checked() {
    let mock = MockTtsWrapper::start().await;
    mock.set(WrapperBehavior { hostile_speakers: true, coeiroink_speakers: 0, ..Default::default() });
    mock.start_voicevox();
    let voices = wrapper(&mock, None).voices(QUICK).await.unwrap();
    assert_eq!(ids(&voices), ["voicevox.3", "voicevox.7", "voicevox.10"], "{voices:?}: a style with nothing to show (9) is left out");
    for voice in &voices {
        assert!(voice.name.chars().count() <= 64, "{}", voice.name);
        assert!(!voice.name.chars().any(|ch| is_unseen(ch) || ch == '\u{202e}'), "{:?}", voice.name);
        assert_eq!(voice.name, voice.name.trim());
    }
    assert_eq!(voices[2].name, "padded", "an empty speaker's name leaves the style's, trimmed");
    assert!(voices[..2].iter().all(|voice| voice.name == "あ".repeat(64)), "{voices:?}");
    // The character and the style apart, cut the same way; the character's id only when it is a token.
    assert_eq!((voices[0].speaker.as_deref(), voices[0].style.as_deref(), voices[0].speaker_uuid.as_deref()), (Some("あ".repeat(64).as_str()), Some("あ".repeat(64).as_str()), Some("x")));
    assert_eq!((voices[2].speaker.as_deref(), voices[2].style.as_deref(), voices[2].speaker_uuid.as_deref()), (None, Some("padded"), None));
}

/// A character's id goes back to the engine in a query: only ASCII letters, digits and `-` are one.
#[test]
fn a_speaker_uuid_is_a_token() {
    for uuid in ["388f246b-8c41-4ac1-8e2d-5d79f3ff56d9", "x", "cc31327e-0"] {
        assert!(is_speaker_uuid(uuid), "{uuid}");
    }
    for uuid in ["", "../speaker_info", "a b", "a&b=c", "a?b", "ｘ", &"a".repeat(65)] {
        assert!(!is_speaker_uuid(uuid), "{uuid}");
    }
}

/// A list that is not a list, or is too large, is an error and not voices.
#[tokio::test]
async fn a_reply_that_is_not_a_list_of_speakers_is_an_error() {
    use axum::routing::get;
    let app = axum::Router::new()
        .route("/engines", get(|| async { axum::Json(serde_json::json!({"voicevox": {"running": false}})) }))
        .route("/speakers", get(|| async { axum::Json(serde_json::json!({"speakers": []})) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    let client = crate::http::Clients::new().unwrap().ai;
    let error = TtsWrapper::new(client, &url, None).voices(QUICK).await.unwrap_err();
    assert!(error.contains("not a list"), "{error}");
}

/// COEIROINK's list still comes when `/engines` does not answer (VOICEVOX is then taken as stopped); when
/// nothing can be had the error is the one that was found.
#[tokio::test]
async fn one_list_that_fails_does_not_take_the_other_with_it() {
    let mock = MockTtsWrapper::start().await;
    mock.set(WrapperBehavior { engines_fail: true, ..Default::default() });
    let voices = wrapper(&mock, None).voices(QUICK).await.unwrap();
    assert_eq!(ids(&voices), ["coeiroink.140", "coeiroink.141"]);
    assert_eq!(mock.voicevox_starts(), 0);
    mock.set(WrapperBehavior { engines_fail: true, coeiroink_speakers: 0, ..Default::default() });
    assert_eq!(wrapper(&mock, None).voices(QUICK).await.unwrap_err(), "HTTP 500", "no voice and a failure is the failure");
    mock.set(WrapperBehavior { coeiroink_speakers: 0, ..Default::default() });
    assert_eq!(wrapper(&mock, None).voices(QUICK).await.unwrap(), Vec::new(), "an empty list is an answer");
    let error = TtsWrapper::new(mock.client(), "http://127.0.0.1:9", None).voices(QUICK).await.unwrap_err();
    assert!(error.contains("did not answer") && !error.contains("127.0.0.1"), "{error}");
}

/// The key is the row's, sent as `X-API-Key` to the row's URL and as nothing else; a wrong key
/// or none is a refusal said as one, and a redirect to another server is not followed with it.
#[tokio::test]
async fn the_key_goes_as_x_api_key_to_the_row_only() {
    let mock = MockTtsWrapper::start_with_key("secret").await;
    let right = wrapper(&mock, Some(" secret "));
    right.voices(QUICK).await.unwrap();
    right.state(QUICK).await.unwrap();
    right.speech(&reading("こんにちは", "coeiroink.140"), &ReadingSettings::default(), QUICK).await.unwrap();
    right.unload(QUICK).await.unwrap();
    let seen = mock.seen();
    assert!(seen.len() >= 6);
    assert!(seen.iter().all(|seen| seen.x_api_key.as_deref() == Some("secret") && seen.authorization.is_none()), "{seen:?}");

    let wrong = wrapper(&mock, Some("guess"));
    assert!(wrong.voices(QUICK).await.unwrap_err().contains("refused the API key"));
    assert!(wrong.state(QUICK).await.unwrap_err().contains("refused the API key"), "the wrapper is up, with a key it refuses");
    assert!(wrong.speech(&reading("あ", "voicevox.1"), &ReadingSettings::default(), QUICK).await.unwrap_err().contains("refused the API key"));
    assert!(!is_voice_refusal(&wrong.speech(&reading("あ", "voicevox.1"), &ReadingSettings::default(), QUICK).await.unwrap_err()), "a refused key is not an unknown voice");
    assert!(wrapper(&mock, None).unload(QUICK).await.unwrap_err().contains("refused the API key"));

    // A server that sends the client elsewhere: the client does not follow, and the other server sees nothing.
    let other = MockTtsWrapper::start_with_key("secret").await;
    let target = other.url.clone();
    let redirecting = axum::Router::new().fallback(move |uri: axum::http::Uri| {
        let location = format!("{target}{}", uri.path());
        async move { (axum::http::StatusCode::TEMPORARY_REDIRECT, [("location", location)]) }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, redirecting).await });
    let redirected = TtsWrapper::new(mock.client(), &url, Some("secret"));
    assert!(redirected.voices(QUICK).await.is_err());
    assert!(redirected.speech(&reading("あ", "voicevox.1"), &ReadingSettings::default(), QUICK).await.is_err());
    assert!(redirected.unload(QUICK).await.is_err());
    assert!(other.seen().is_empty(), "the key went to another server: {:?}", other.seen());
}

/// `GET /health` is the probe: it asks no engine to start, and `GET /engines` says whether one
/// runs and whether it is at work.
#[tokio::test]
async fn the_state_is_read_without_starting_an_engine() {
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    assert_eq!(wrapper.state(QUICK).await.unwrap(), EngineState { busy: Some(false), loaded: Some(false), vram_bytes: None });
    assert_eq!(mock.voicevox_starts(), 0);
    mock.start_voicevox();
    assert_eq!(wrapper.state(QUICK).await.unwrap().loaded, Some(true));
    // It is up and does not say the rest.
    mock.set(WrapperBehavior { engines_fail: true, ..Default::default() });
    assert_eq!(wrapper.state(QUICK).await.unwrap(), EngineState::default());
    // It says it is not well; or it is not there.
    mock.set(WrapperBehavior { unwell: true, ..Default::default() });
    assert!(wrapper.state(QUICK).await.unwrap_err().contains("not well"));
    assert!(TtsWrapper::new(mock.client(), "http://127.0.0.1:9", None).state(QUICK).await.is_err());
    // A key is asked by nothing in `/health`: a keyed wrapper's liveness needs none.
    let keyed = MockTtsWrapper::start_with_key("k").await;
    keyed.set(WrapperBehavior::default());
    assert!(TtsWrapper::new(keyed.client(), &keyed.url, None).health(QUICK).await.is_ok());
}

/// A reading is the wrapper's `POST /tts` with the text, the voice in the wrapper's name and the speed.
#[tokio::test]
async fn a_reading_is_a_wav_from_tts() {
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    let wav = wrapper.speech(&SpeechRequest { text: "こんにちは。", voice: "voicevox.3", speed: 1.5, lang: "ja" }, &ReadingSettings::default(), QUICK).await.unwrap();
    assert_eq!(&wav[..4], b"RIFF");
    assert_eq!(mock.last_tts().unwrap(), serde_json::json!({"text": "こんにちは。", "voice": "voicevox:3", "speed": 1.5}));
    assert_eq!(mock.voicevox_starts(), 1, "a reading starts VOICEVOX, as asked");
    wrapper.speech(&reading("あ", "coeiroink.141"), &ReadingSettings::default(), QUICK).await.unwrap();
    assert_eq!(mock.last_tts().unwrap()["voice"], "coeiroink:141");
}

/// The settings a reading is given go with it (`pitch`・`intonation`・`volume`・the silences・`kana`); one
/// outside its range is refused before the wrapper is asked.
#[tokio::test]
async fn a_reading_sends_the_settings_it_is_given() {
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    let settings = ReadingSettings { pitch: Some(0.1), intonation: Some(1.5), volume: Some(2.0), pre_phoneme_length: Some(0.0), post_phoneme_length: Some(0.5), kana: true };
    wrapper.speech(&reading("タナカ'タロー", "voicevox.3"), &settings, QUICK).await.unwrap();
    assert_eq!(
        mock.last_tts().unwrap(),
        serde_json::json!({"text": "タナカ'タロー", "voice": "voicevox:3", "speed": 1.0, "pitch": 0.1, "intonation": 1.5, "volume": 2.0, "pre_phoneme_length": 0.0, "post_phoneme_length": 0.5, "kana": true})
    );
    for settings in [
        ReadingSettings { pitch: Some(1.5), ..ReadingSettings::default() },
        ReadingSettings { intonation: Some(4.5), ..ReadingSettings::default() },
        ReadingSettings { volume: Some(-0.5), ..ReadingSettings::default() },
        ReadingSettings { pre_phoneme_length: Some(-0.1), ..ReadingSettings::default() },
        ReadingSettings { post_phoneme_length: Some(5.5), ..ReadingSettings::default() },
    ] {
        let before = mock.requests("/tts");
        assert!(wrapper.speech(&reading("あ", "voicevox.3"), &settings, QUICK).await.is_err(), "{settings:?}");
        assert_eq!(mock.requests("/tts"), before, "the wrapper is not asked");
    }
}

/// A notation the wrapper refuses (`422 invalid_kana`) is the notation's refusal, told apart
/// from the wrapper's failures and from a voice that is not there.
#[tokio::test]
async fn a_broken_kana_notation_is_the_notations_refusal() {
    let mock = MockTtsWrapper::start().await;
    mock.set(WrapperBehavior { refuse_kana: true, ..WrapperBehavior::default() });
    let wrapper = wrapper(&mock, None);
    let settings = ReadingSettings { kana: true, ..ReadingSettings::default() };
    let error = wrapper.speech(&reading("タナカタロー", "voicevox.3"), &settings, QUICK).await.unwrap_err();
    assert!(is_kana_refusal(&error), "{error}");
    assert!(!is_voice_refusal(&error), "{error}");
    // Where it does not read goes with the refusal (sskrc/ai-router#23 C).
    assert_eq!(kana_problems(&error), vec![KanaProblem { position: 0, character: Some("タ".to_string()), reason: "accent_notfound".to_string() }]);
    assert!(kana_problems("HTTP 422 invalid_kana: x\nproblems=[]").is_empty(), "only a kana refusal's line has problems");
    // The same text as plain text (no `kana`) is read.
    wrapper.speech(&reading("タナカタロー", "voicevox.3"), &ReadingSettings::default(), QUICK).await.unwrap();
}

/// What is not a voice of the router's form never reaches the wrapper, and what the wrapper does not know
/// (404/422) is the voice's refusal; the text and the speed are checked first.
#[tokio::test]
async fn a_voice_must_be_of_the_form_and_the_request_is_checked_first() {
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    for voice in ["voicevox:3", "voicevox.", "voicevox.-1", "voicevox.+3", "voicevox.0003", "voicevox.00", "coeiroink.007", "voicevox.3a", "voicevox.99999999999", "voicevox.4294967296", "coeiroink.3.4", "VOICEVOX.3", "../x", "voicevox.３", "voicevox. 3", "other.3", ""] {
        let error = wrapper.speech(&reading("あ", voice), &ReadingSettings::default(), QUICK).await.unwrap_err();
        assert!(is_voice_refusal(&error), "{voice}: {error}");
    }
    let long = "あ".repeat(SPEECH_TEXT_MAX_CHARS + 1);
    assert!(wrapper.speech(&reading(&long, "voicevox.1"), &ReadingSettings::default(), QUICK).await.is_err());
    assert!(wrapper.speech(&reading("", "voicevox.1"), &ReadingSettings::default(), QUICK).await.is_err());
    for speed in [0.4, 2.1, f32::NAN, f32::INFINITY] {
        assert!(wrapper.speech(&SpeechRequest { text: "あ", voice: "voicevox.1", speed, lang: "ja" }, &ReadingSettings::default(), QUICK).await.is_err(), "{speed}");
    }
    assert_eq!(mock.requests("/tts"), 0, "nothing of the above was sent");

    // Only a 404 that says the style is not there is the voice's refusal.
    mock.set(WrapperBehavior { unknown_style: Some(9), ..Default::default() });
    let error = wrapper.speech(&reading("あ", "voicevox.9"), &ReadingSettings::default(), QUICK).await.unwrap_err();
    assert!(is_voice_refusal(&error) && error.contains("404") && error.contains("style"), "{error}");
    for status in [422, 404, 400, 500, 503] {
        mock.set(WrapperBehavior { tts_status: Some(status), ..Default::default() });
        let error = wrapper.speech(&reading("あ", "voicevox.1"), &ReadingSettings::default(), QUICK).await.unwrap_err();
        assert!(!is_voice_refusal(&error) && error.starts_with(&format!("HTTP {status}")), "{status}: {error}");
    }
    // An older wrapper (no `error`) is known by the word `style` of a `404`.
    assert!(says_no_voice("HTTP 404: Style 5 not found") && !says_no_voice("HTTP 404: unknown engine") && !says_no_voice("HTTP 422: style"));

    assert!(is_voicevox_voice("voicevox.0") && is_voicevox_voice("voicevox.10") && is_voicevox_voice("voicevox.4294967295"));
    for id in ["coeiroink.3", "voicevox.", "voicevox.x", "voicevox.+3", "voicevox.0003", "voicevox.00", "voicevox:3", "voicevox.4294967296", "voicevox.03x"] {
        assert!(!is_voicevox_voice(id), "{id}");
    }
}

/// A sound that is not a WAV, is a stream's, is not 16 bit, claims another type or does not stop is not taken.
#[tokio::test]
async fn a_sound_that_is_not_a_whole_wav_is_not_taken() {
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    let bad = [
        WrapperBehavior { not_a_wav: true, ..Default::default() },
        WrapperBehavior { streaming_wav: true, ..Default::default() },
        WrapperBehavior { wide_samples: true, ..Default::default() },
        WrapperBehavior { wrong_content_type: true, ..Default::default() },
        WrapperBehavior { endless_sound: true, ..Default::default() },
    ];
    for behavior in bad {
        let label = format!("{behavior:?}");
        mock.set(behavior);
        let error = wrapper.speech(&reading("あ", "voicevox.1"), &ReadingSettings::default(), QUICK).await.unwrap_err();
        assert!(error.contains("not a WAV") || error.contains("larger than its limit"), "{label}: {error}");
        assert!(!is_voice_refusal(&error), "{label}");
    }
    assert!(check_wav(&[0u8; 10]).is_err() && check_wav(&[]).is_err());
}

/// A busy wrapper (409) is asked again a few times and then let be; `force` is never sent.
#[tokio::test]
async fn an_unload_is_asked_again_when_busy_and_never_forced() {
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    mock.set(WrapperBehavior { unload_conflicts: 2, ..Default::default() });
    mock.start_voicevox();
    wrapper.unload(QUICK).await.unwrap();
    assert_eq!(mock.requests("/unload"), 3);
    assert!(!mock.voicevox_running());
    mock.set(WrapperBehavior { unload_conflicts: 10, ..Default::default() });
    mock.start_voicevox();
    let error = wrapper.unload(QUICK).await.unwrap_err();
    assert!(error.contains("busy"), "{error}");
    assert_eq!(mock.requests("/unload"), 3 + 4, "the first and three more");
    assert!(mock.voicevox_running(), "it was let be");
    assert!(mock.seen().iter().filter(|seen| seen.path == "/unload").all(|seen| seen.query.is_none()), "force is not sent");
}

/// What the router says of the wrapper: two credits with their links and the line that the terms are the characters'.
#[tokio::test]
async fn the_router_writes_the_credits_and_leaves_the_terms_to_the_caller() {
    let mock = MockTtsWrapper::start().await;
    let about = wrapper(&mock, None).about(QUICK).await.unwrap();
    assert_eq!(about.engine, "tts-wrapper");
    let credits: Vec<(&str, Option<&str>)> = about.credits.iter().map(|credit| (credit.text.as_str(), credit.url.as_deref())).collect();
    assert_eq!(credits[0], ("VOICEVOX", Some("https://voicevox.hiroshiba.jp/")));
    assert_eq!(credits[1], ("COEIROINK", Some("https://coeiroink.com/")));
    assert!(credits[2].0.contains("terms of use") && credits[2].0.contains("responsible") && credits[2].1.is_none());
    assert!(mock.seen().is_empty(), "the wrapper has no about: nothing is asked");
}

/// A text for people has none of the characters that are not seen (Cc, Zl, Zp, Cf), is trimmed, and is cut.
#[test]
fn a_text_for_people_is_cleaned_trimmed_and_cut() {
    assert_eq!(clip("  Speaker \u{2028}1\u{00ad}\u{061c}\u{2066}\u{e0041}\u{200b}\u{feff}\u{7}  ", 64), "Speaker 1");
    assert_eq!(clip("\u{2028}\u{2029}\u{061c}  \t", 64), "");
    assert_eq!(clip("abc de", 4), "abc", "cut, then trimmed again");
    assert_eq!(clip("あいう", 2), "あい");
}

/// COEIROINK that cannot be listed (a wrapper with no COEIROINK) takes no voice from VOICEVOX's: they are the
/// answer while they can be had (VOICEVOX runs, or was listed once); only when neither gives a voice, the
/// failure is.
#[tokio::test]
async fn a_wrapper_without_coeiroink_still_gives_voicevoxs_voices() {
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    mock.set(WrapperBehavior { coeiroink_fails: true, ..Default::default() });
    // Neither: VOICEVOX does not run and was never listed.
    assert_eq!(wrapper.voices(QUICK).await.unwrap_err(), "HTTP 500");
    assert_eq!(mock.voicevox_starts(), 0);
    // VOICEVOX runs: its voices are the answer.
    mock.start_voicevox();
    let voices = wrapper.voices(QUICK).await.unwrap();
    assert_eq!(ids(&voices), ["voicevox.1", "voicevox.2", "voicevox.11", "voicevox.12", "voicevox.21", "voicevox.22"]);
    // It stops: the list that was remembered is.
    wrapper.unload(QUICK).await.unwrap();
    assert_eq!(wrapper.voices(QUICK).await.unwrap(), voices);
}

/// The wrapper's present refusal has `error.code` and `error.message` beside FastAPI's `detail`: the code says the voice is not
/// there (the words need not), the message is the line's, and a `404` of another code is not the voice's even when its words say `style`.
#[tokio::test]
async fn the_refusals_code_and_message_are_read_before_the_detail() {
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    mock.set(WrapperBehavior { unknown_style: Some(9), error_bodies: true, ..Default::default() });
    let error = wrapper.speech(&reading("あ", "voicevox.9"), &ReadingSettings::default(), QUICK).await.unwrap_err();
    assert!(is_voice_refusal(&error), "{error}");
    assert!(error.contains("HTTP 404 unknown_voice: voice 9 is not installed"), "the message, not the detail: {error}");
    assert!(!error.contains("VOICEVOX style id"), "{error}");

    // A 404 that is `not_found` is not the voice's, though its message names a style; a 422 says its code and message.
    for (status, code) in [(404, "not_found"), (422, "invalid_request"), (400, "invalid_request")] {
        mock.set(WrapperBehavior { tts_status: Some(status), error_bodies: true, ..Default::default() });
        let error = wrapper.speech(&reading("あ", "voicevox.1"), &ReadingSettings::default(), QUICK).await.unwrap_err();
        assert!(!is_voice_refusal(&error), "{status}: {error}");
        assert!(error.starts_with(&format!("HTTP {status} {code}: the engine refused the text")), "{status}: {error}");
    }
    // The line is the one a refusal is read back from.
    let refusal = crate::ai_service_client::heavy::Refusal::of("HTTP 422 invalid_request: the engine refused the text").unwrap();
    assert_eq!((refusal.status, refusal.code.as_str()), (422, "invalid_request"));
}

/// An engine that is starting (`running: false`, `starting: true`) is at work and not loaded: the state says it, and the list of VOICEVOX's
/// speakers is not asked of it (that would wait for it, and a round must start nothing).
#[tokio::test]
async fn an_engine_that_is_starting_is_busy_and_not_loaded() {
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    mock.start_voicevox();
    mock.set(WrapperBehavior { voicevox_starting: true, ..Default::default() });
    let state = wrapper.state(QUICK).await.unwrap();
    assert_eq!((state.busy, state.loaded), (Some(true), Some(false)));
    let voices = wrapper.voices(QUICK).await.unwrap();
    assert_eq!(ids(&voices), ["coeiroink.140", "coeiroink.141"]);
    assert!(mock.seen().iter().all(|seen| seen.query.as_deref() != Some("engine=voicevox")), "{:?}", mock.seen());
    // It answers: loaded, and its list is asked.
    mock.set(WrapperBehavior::default());
    let state = wrapper.state(QUICK).await.unwrap();
    assert_eq!((state.busy, state.loaded), (Some(false), Some(true)));
}

#[tokio::test]
async fn a_streamed_reading_accepts_streaming_wav_and_refuses_bad_ones() {
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    let mut rx = wrapper.speech_stream(&reading("こんにちは", "voicevox.3"), &ReadingSettings::default(), QUICK).await.unwrap();
    let mut received = Vec::new();
    while let Some(chunk) = rx.recv().await {
        received.extend_from_slice(&chunk.unwrap());
    }
    assert!(received.starts_with(b"RIFF"));
    assert_eq!(u32::from_le_bytes(received[4..8].try_into().unwrap()), u32::MAX);
    assert!(mock.seen().iter().any(|seen| seen.path == "/tts/stream"));

    mock.set(WrapperBehavior { not_a_wav: true, ..Default::default() });
    let error = wrapper.speech_stream(&reading("こんにちは", "voicevox.3"), &ReadingSettings::default(), QUICK).await.unwrap_err();
    assert!(error.contains("not a WAV"), "{error}");
}

/// The problems of a refusal are checked before they go anywhere: a place that fits, a reason that is a
/// token, a character of a few characters with nothing unseen, at most a hundred (sskrc/ai-router#23 C).
#[test]
fn a_refusals_problems_are_checked() {
    let body = serde_json::json!({"detail": {"problems": [
        {"position": 3, "character": "ア", "reason": "accent_twice"},
        {"position": 4, "character": null, "reason": "empty_phrase"},
        {"position": 5, "character": "\u{202e}ア\u{200b}イウエオカ", "reason": "unknown_text"},
        {"position": -1, "character": "ア", "reason": "accent_top"},
        {"position": 4294967296u64, "character": "ア", "reason": "accent_top"},
        {"position": 6, "character": "ア", "reason": "not a token: /etc/passwd"},
        {"position": 7, "reason": "accent_notfound"},
        "not a problem",
    ]}});
    let problems = problems_of(&body);
    let shown: Vec<(u32, Option<&str>, &str)> = problems.iter().map(|problem| (problem.position, problem.character.as_deref(), problem.reason.as_str())).collect();
    assert_eq!(shown, vec![(3, Some("ア"), "accent_twice"), (4, None, "empty_phrase"), (5, Some("アイウエ"), "unknown_text"), (7, None, "accent_notfound")]);
    let many = serde_json::json!({"detail": {"problems": (0..500).map(|at| serde_json::json!({"position": at, "character": "ア", "reason": "unknown_text"})).collect::<Vec<_>>()}});
    assert_eq!(problems_of(&many).len(), 100);
    assert!(problems_of(&serde_json::json!({"detail": "text"})).is_empty());
}

/// A text's accent phrases (sskrc/ai-router#23 A): the wrapper's `POST /kana` reads it; a VOICEVOX
/// voice's notation is read again by VOICEVOX in that voice for its pitch and lengths; a COEIROINK
/// voice's are the wrapper's, with no pitch and no length, and COEIROINK is not started.
#[tokio::test]
async fn a_texts_accent_phrases_are_read_by_the_wrapper_and_voicevox() {
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    let read = wrapper.accent_phrases("田中太郎", "voicevox.11", QUICK).await.unwrap();
    assert_eq!(read.kana, "タナカ'タロー");
    assert_eq!(mock.last_body("/kana").unwrap(), serde_json::json!({"text": "田中太郎", "voice": "voicevox:11"}));
    let asked = mock.seen().into_iter().find(|seen| seen.path == "/raw/voicevox/accent_phrases").unwrap();
    let query: std::collections::HashMap<String, String> = url::form_urlencoded::parse(asked.query.unwrap_or_default().as_bytes()).into_owned().collect();
    assert_eq!((query["text"].as_str(), query["speaker"].as_str(), query["is_kana"].as_str()), ("タナカ'タロー", "11", "true"));
    assert_eq!(read.accent_phrases[0].moras.len(), 6);
    assert_eq!(read.accent_phrases[0].moras[0].pitch, Some(5.11), "the pitch of voice 11");
    assert!(accent::are_whole(&read.accent_phrases));

    let before = mock.requests("/raw/voicevox/accent_phrases");
    let read = wrapper.accent_phrases("田中太郎", "coeiroink.140", QUICK).await.unwrap();
    assert_eq!(mock.requests("/raw/voicevox/accent_phrases"), before, "COEIROINK takes no pitch: VOICEVOX is not asked for it");
    assert_eq!(read.accent_phrases[0].moras[0].pitch, None);
    assert_eq!(read.accent_phrases[0].moras[5], accent::Mora { text: "ー".to_string(), consonant: None, consonant_length: None, vowel: "o".to_string(), vowel_length: None, pitch: None });
    assert_eq!(mock.coeiroink_lists(), 0);
}

/// What the wrapper cannot read is said, with no phrases and nothing asked of VOICEVOX; a voice it does not
/// have is the voice's refusal; a voice not of the router's form is not sent; an older wrapper (no `/kana`)
/// is the wrapper's failure, not the caller's.
#[tokio::test]
async fn a_reading_of_accents_says_what_it_cannot_read_and_whose_mistake_it_is() {
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    let read = wrapper.accent_phrases("田中😀", "voicevox.1", QUICK).await.unwrap();
    assert_eq!((read.kana.as_str(), read.accent_phrases.len()), ("", 0));
    assert_eq!(read.warnings, vec![accent::ReadingWarning { code: "unreadable_characters".to_string(), characters: vec!["😀".to_string()], positions: vec![2] }]);
    assert_eq!(mock.requests("/raw/voicevox/accent_phrases"), 0);

    mock.set(WrapperBehavior { unknown_style: Some(99), ..Default::default() });
    let error = wrapper.accent_phrases("田中太郎", "voicevox.99", QUICK).await.unwrap_err();
    assert!(is_voice_refusal(&error), "{error}");
    let before = mock.requests("/kana");
    for voice in ["voicevox:1", "voicevox.01", "kokoro.1", "../kana"] {
        let error = wrapper.accent_phrases("田中太郎", voice, QUICK).await.unwrap_err();
        assert!(is_voice_refusal(&error), "{voice}: {error}");
    }
    assert!(wrapper.accent_phrases("", "voicevox.1", QUICK).await.is_err());
    assert!(wrapper.accent_phrases(&"あ".repeat(1_001), "voicevox.1", QUICK).await.is_err());
    assert_eq!(mock.requests("/kana"), before, "none of them was sent");

    mock.set(WrapperBehavior { no_accent_routes: true, ..Default::default() });
    let error = wrapper.accent_phrases("田中太郎", "voicevox.1", QUICK).await.unwrap_err();
    assert!(!is_voice_refusal(&error) && !is_kana_refusal(&error), "{error}");
}

fn edited_phrases() -> Vec<accent::AccentPhrase> {
    accent::phrases_of(&serde_json::json!([
        {"moras": [{"text": "タ", "consonant": "t", "consonant_length": 0.05, "vowel": "a", "vowel_length": 0.1, "pitch": 6.4},
                   {"text": "ナ", "consonant": "n", "vowel": "a"}], "accent": 1, "pause_mora": {"text": "、", "vowel": "pau"}},
        {"moras": [{"text": "カ", "consonant": "k", "vowel": "a", "pitch": 5.0}], "accent": 1, "is_interrogative": true},
    ]))
    .unwrap()
}

/// Accent phrases in a VOICEVOX voice (sskrc/ai-router#23 B): the voice is checked, what a mora does not say
/// of its sound is VOICEVOX's (what the caller said is kept), and VOICEVOX makes the sound of the whole query
/// with the speed and the settings.
#[tokio::test]
async fn edited_phrases_are_read_by_voicevox_with_what_they_do_not_say_filled() {
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    let settings = ReadingSettings { pitch: Some(0.1), pre_phoneme_length: Some(0.0), ..ReadingSettings::default() };
    let sound = wrapper.speech_of_phrases(&edited_phrases(), "voicevox.12", 1.2, &settings, QUICK).await.unwrap();
    check_wav(&sound).unwrap();
    let query = mock.last_body("/raw/voicevox/synthesis").unwrap();
    let synthesis = mock.seen().into_iter().rev().find(|seen| seen.path == "/raw/voicevox/synthesis").unwrap();
    assert_eq!(synthesis.query.as_deref(), Some("speaker=12"));
    assert_eq!((query["speedScale"].as_f64(), query["pitchScale"].as_f64(), query["intonationScale"].as_f64(), query["prePhonemeLength"].as_f64(), query["postPhonemeLength"].as_f64()), (Some(1.2000000476837158), Some(0.1), Some(1.0), Some(0.0), Some(0.1)));
    assert_eq!((query["outputSamplingRate"].as_u64(), query["outputStereo"].as_bool()), (Some(24_000), Some(false)));
    let moras = &query["accent_phrases"][0]["moras"];
    assert_eq!(moras[0], serde_json::json!({"text": "タ", "consonant": "t", "consonant_length": 0.05, "vowel": "a", "vowel_length": 0.1, "pitch": 6.4}), "what the caller said is kept");
    assert_eq!(moras[1], serde_json::json!({"text": "ナ", "consonant": "n", "consonant_length": 0.06, "vowel": "a", "vowel_length": 0.12, "pitch": 5.12}), "the rest is VOICEVOX's for voice 12");
    assert_eq!(query["accent_phrases"][0]["pause_mora"]["vowel_length"], 0.3);
    assert_eq!(query["accent_phrases"][1]["moras"][0]["pitch"], 5.0);
    assert_eq!(query["accent_phrases"][1]["is_interrogative"], true);

    // VOICEVOX's own WAV is made plain when it is not (a chunk before `fmt `, a stream's lengths).
    mock.set(WrapperBehavior { raw_wav_not_plain: true, ..Default::default() });
    let sound = wrapper.speech_of_phrases(&edited_phrases(), "voicevox.12", 1.0, &ReadingSettings::default(), QUICK).await.unwrap();
    check_wav(&sound).unwrap();
    assert_eq!(&sound[12..16], b"fmt ");
    assert_eq!(sound.len(), 44 + 2_400 * 2);
    mock.set(WrapperBehavior::default());

    // Whole phrases are not sent to be filled.
    let before = mock.requests("/raw/voicevox/mora_data");
    let mut whole = edited_phrases();
    accent::fill_sound(&mut whole, &accent::phrases_of(&mock.last_body("/raw/voicevox/synthesis").unwrap()["accent_phrases"]).unwrap()).unwrap();
    wrapper.speech_of_phrases(&whole, "voicevox.12", 1.0, &ReadingSettings::default(), QUICK).await.unwrap();
    assert_eq!(mock.requests("/raw/voicevox/mora_data"), before);
}

/// A VOICEVOX style it does not have (or a sung one) is the voice's refusal, before anything is made; the
/// settings' ranges are checked first; an older wrapper (no `/raw`) is the wrapper's failure.
#[tokio::test]
async fn edited_phrases_in_a_voice_voicevox_does_not_have_are_refused() {
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    for voice in ["voicevox.3000", "voicevox.99"] {
        let error = wrapper.speech_of_phrases(&edited_phrases(), voice, 1.0, &ReadingSettings::default(), QUICK).await.unwrap_err();
        assert!(is_voice_refusal(&error), "{voice}: {error}");
    }
    assert_eq!(mock.requests("/raw/voicevox/synthesis"), 0);
    assert!(wrapper.speech_of_phrases(&edited_phrases(), "voicevox.1", 3.0, &ReadingSettings::default(), QUICK).await.is_err());
    assert_eq!(mock.requests("/speakers"), 2, "a speed out of range asks nothing");
    mock.set(WrapperBehavior { no_accent_routes: true, ..Default::default() });
    let error = wrapper.speech_of_phrases(&edited_phrases(), "voicevox.1", 1.0, &ReadingSettings::default(), QUICK).await.unwrap_err();
    assert!(!is_voice_refusal(&error), "{error}");
}

/// Accent phrases in a COEIROINK voice are its notation, read by the wrapper as `kana: true` (COEIROINK takes
/// the accents only): no route of VOICEVOX's is asked.
#[tokio::test]
async fn edited_phrases_in_a_coeiroink_voice_are_read_as_their_notation() {
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    let settings = ReadingSettings { volume: Some(1.5), ..ReadingSettings::default() };
    wrapper.speech_of_phrases(&edited_phrases(), "coeiroink.140", 1.0, &settings, QUICK).await.unwrap();
    assert_eq!(mock.last_tts().unwrap(), serde_json::json!({"text": "タ'ナ、カ'？", "voice": "coeiroink:140", "speed": 1.0, "volume": 1.5, "kana": true}));
    assert_eq!(mock.requests("/raw/voicevox/synthesis") + mock.requests("/raw/voicevox/mora_data"), 0);
}

/// A voice's character's pictures and terms (sskrc/ai-router#23 D): VOICEVOX's from its `speaker_info`,
/// COEIROINK's from its list of every character (asked once for all of them) and its terms apart; what was
/// read is remembered and not asked again.
#[tokio::test]
async fn a_characters_pictures_and_terms_are_asked_once() {
    use crate::ai_service_client::mock_tts_wrapper::png_of;
    let mock = MockTtsWrapper::start().await;
    let wrapper = wrapper(&mock, None);
    let voice = wrapper.voice("voicevox.12", QUICK).await.unwrap().unwrap();
    assert_eq!((voice.speaker.as_deref(), voice.style.as_deref(), voice.speaker_uuid.as_deref()), (Some("Speaker 1"), Some("あまあま"), Some("uuid-1")), "VOICEVOX's list was asked for it");
    assert!(wrapper.remembered_face(&voice, false).is_none());
    let face = wrapper.face(&voice, true, QUICK).await.unwrap();
    assert_eq!(face.icons.get(&12), Some(&png_of("icon 12")));
    assert_eq!(face.portrait, Some(png_of("portrait uuid-1")));
    assert_eq!(face.terms.as_ref().unwrap().policy.as_deref(), Some("# Speaker 1 の利用規約"));
    let asked = mock.seen().into_iter().find(|seen| seen.path == "/raw/voicevox/speaker_info").unwrap();
    assert_eq!(asked.query.as_deref(), Some("speaker_uuid=uuid-1&resource_format=base64"));
    wrapper.face(&voice, true, QUICK).await.unwrap();
    assert_eq!(mock.requests("/raw/voicevox/speaker_info"), 1, "remembered");

    let first = wrapper.voice("coeiroink.140", QUICK).await.unwrap().unwrap();
    let face = wrapper.face(&first, false, QUICK).await.unwrap();
    assert_eq!((face.icons.get(&140), face.terms.is_none()), (Some(&png_of("icon 140")), true));
    let second = wrapper.voice("coeiroink.141", QUICK).await.unwrap().unwrap();
    assert!(wrapper.remembered_face(&second, false).is_some(), "every character came with the first");
    let with_terms = wrapper.face(&second, true, QUICK).await.unwrap();
    assert_eq!(with_terms.terms.as_ref().unwrap().license.as_deref(), Some("CC BY 4.0"));
    assert_eq!((mock.coeiroink_lists(), mock.requests("/raw/coeiroink/v1/speaker_policy")), (1, 1));
    let policy = mock.seen().into_iter().find(|seen| seen.path == "/raw/coeiroink/v1/speaker_policy").unwrap();
    assert_eq!(policy.query.as_deref(), Some("speakerUuid=cc31327e-1"));

    assert!(wrapper.voice("voicevox.99", QUICK).await.unwrap().is_none());
    assert!(wrapper.voice("coeiroink.999", QUICK).await.unwrap().is_none());
    let nobody = Voice::plain("voicevox.12", "x", "ja");
    assert!(wrapper.face(&nobody, false, QUICK).await.is_err(), "no character to ask for");
}

/// A WAV that is not plain is written again plain, its sound kept; what is not a 16-bit PCM WAV is not taken.
#[test]
fn a_wav_is_made_plain_or_refused() {
    let plain = crate::ai_service_client::mock::wav_bytes(100);
    assert_eq!(canonical_wav(&plain).unwrap(), plain);
    let with_list = [&plain[..12], b"LIST", &5u32.to_le_bytes(), b"INFOx", b"\0", &plain[12..]].concat();
    let made = canonical_wav(&with_list).unwrap();
    assert_eq!((made.len(), &made[44..]), (plain.len(), &plain[44..]), "the odd chunk is padded and skipped");
    let mut wide = plain.clone();
    wide[34] = 24;
    assert!(canonical_wav(&wide).is_err());
    assert!(canonical_wav(b"RIFF\0\0\0\0WAVEnothing").is_err());
    assert!(canonical_wav(b"<html>").is_err());
}
