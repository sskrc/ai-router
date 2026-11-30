//! The VOICEVOX/COEIROINK wrapper's own API (`tts-wrapper`,
//! new-backends-2026-11-15.md section 1 (b)): `GET /speakers`, `POST /tts`,
//! `GET /health`, `GET /engines`, `POST /unload`. Speech for the kind `tts`:
//! [`super::speech::SpeechEngine`] is the face the routes use, and the wrapper is
//! its second engine beside `AiService`.
//!
//! - [`TtsWrapper::state`]: `GET /health` (no key, starts no engine: the liveness
//!   probe) and `GET /engines` (RSS only: no `vram_bytes`).
//! - [`TtsWrapper::voices`]: **`GET /speakers` without an `engine` starts VOICEVOX**, and so
//!   does `?engine=voicevox`, so a round that asked it every 15 seconds would keep VOICEVOX
//!   (and its GPU) up outside the arbiter. COEIROINK's list is read from disk and starts
//!   nothing: it is asked every time. VOICEVOX's is asked only while `GET /engines` says it
//!   runs, and the last answer is **remembered** (its speakers do not change until its
//!   version does) and given while it does not run. A reading in a voice of the form
//!   `voicevox.<number>` goes to the wrapper whether the list has it or not
//!   ([`is_voicevox_voice`]): it starts VOICEVOX, and a 404 that says the style is not there is
//!   [`is_voice_refusal`] (any other failure is the wrapper's: `error.code` `unknown_voice`, or for an older wrapper a `detail` that names the style). The ids are written `voicevox.3` and `coeiroink.<style>`
//!   (`Voice.id` has no `:`).
//! - [`TtsWrapper::about`]: made here, the wrapper has no `about`. The terms of the
//!   characters are not the router's to judge: it says that they apply, and whose
//!   duty it is.
//! - [`TtsWrapper::speech`]: `POST /tts`, the WAV read up to its limit and checked.
//! - [`TtsWrapper::unload`]: `POST /unload` (never `force`: it would break another
//!   caller's reading), a 409 (busy) asked again a few times.
//!
//! The wrapper's key (`TTS_API_KEY`, if its operator set one) is the row's `api_key`,
//! sent as `X-API-Key` to the row's URL only (no redirect is followed: the clients
//! never do). The row's URL is a private address (`Invalid::NeedsPrivateAddress`),
//! and **nothing it sends is believed**: every body is read up to a limit, the
//! speakers' numbers and names are checked and cut, and a WAV must be one.

use super::heavy::{Credit, EngineAbout, SpeechRequest, Voice, SPEECH_MAX_BYTES, SPEECH_TEXT_MAX_CHARS};
use super::own_api::EngineState;
use super::speech::{ReadingSettings, INTONATION, PHONEME_LENGTH, PITCH, SPEED, VOLUME};
use crate::http::RowServer;
use bytes::Bytes;
use futures::StreamExt;
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use std::time::Duration;
use tokio::sync::mpsc;

pub mod accent;
pub mod faces;

use accent::{AccentPhrase, ReadingWarning};
use faces::Face;
use std::sync::Arc;

/// What a refusal of a voice starts with (see [`is_voice_refusal`]).
pub const VOICE_REFUSED: &str = "the wrapper does not know the voice";

/// What a refusal of the kana notation starts with (see [`is_kana_refusal`]).
pub const KANA_REFUSED: &str = "the wrapper refused the kana notation";

/// The most a list of speakers may be read as (a wrapper with all its characters says some
/// 100 KB; this is room, not a promise).
const SPEAKERS_MAX_BYTES: usize = 4 * 1024 * 1024;
/// The most speakers, styles of one speaker and voices kept from a list.
const SPEAKERS_MAX: usize = 1_000;
const STYLES_MAX: usize = 64;
const VOICES_MAX: usize = 2_000;
const VOICE_NAME_MAX_CHARS: usize = 64;
const MESSAGE_MAX_CHARS: usize = 1_000;
const JSON_MAX_BYTES: usize = crate::http::AI_STATUS_MAX_BYTES;
/// The wrapper's reading of a text (`POST /kana`) and VOICEVOX's answers of accent phrases are read up to this.
const ACCENT_JSON_MAX_BYTES: usize = 4 * 1024 * 1024;
/// The routes of the wrapper and of its engines (`/raw/<engine>/...`) the router asks for a reading's
/// accents (sskrc/ai-router#23). Constants: what a caller says goes in the query or the body, never in a path.
const KANA_ROUTE: &str = "kana";
const VOICEVOX_ACCENT_PHRASES: &str = "raw/voicevox/accent_phrases";
const VOICEVOX_MORA_DATA: &str = "raw/voicevox/mora_data";
const VOICEVOX_SYNTHESIS: &str = "raw/voicevox/synthesis";
const VOICEVOX_SPEAKER_INFO: &str = "raw/voicevox/speaker_info";
const COEIROINK_SPEAKERS: &str = "raw/coeiroink/v1/speakers";
const COEIROINK_POLICY: &str = "raw/coeiroink/v1/speaker_policy";
/// What VOICEVOX makes a reading of accent phrases at (the wrapper's `/tts` default).
const SAMPLING_RATE: u32 = 24_000;
/// How many times, and after how long, a busy wrapper's `POST /unload` is asked again.
const UNLOAD_RETRIES: u32 = 3;
const UNLOAD_WAIT: Duration = Duration::from_secs(5);
/// The credits the router writes for the wrapper's engines.
const VOICEVOX_URL: &str = "https://voicevox.hiroshiba.jp/";
const COEIROINK_URL: &str = "https://coeiroink.com/";

/// What `GET /speakers?engine=voicevox` last said, by the wrapper's URL (the last
/// answer is what a wrapper that does not run VOICEVOX is given). A few URLs at most.
static REMEMBERED: LazyLock<Mutex<HashMap<String, Vec<Voice>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
const REMEMBERED_URLS_MAX: usize = 64;

/// Forget what was remembered of the wrapper at `base_url` (a test's, whose port
/// another may be given later).
pub fn forget_voices(base_url: &str) {
    let base_url = base_url.trim().trim_end_matches('/');
    REMEMBERED.lock().remove(base_url);
    faces::forget(base_url);
}

/// Whether `id` is a VOICEVOX voice of the form the router writes (`voicevox.<number>`): what
/// a reading may name though VOICEVOX's list is not known (the engine runs only when asked).
pub fn is_voicevox_voice(id: &str) -> bool {
    wrapper_voice(id).is_some_and(|voice| voice.starts_with("voicevox:"))
}

/// Whether `error` (of [`TtsWrapper::speech`]) is the wrapper saying it does not know the voice.
pub fn is_voice_refusal(error: &str) -> bool {
    error.starts_with(VOICE_REFUSED)
}

/// Whether `error` (of [`TtsWrapper::speech`]) is the wrapper refusing the text as kana
/// notation (`kana: true` and the notation does not read: its `422` with `error.code`
/// `invalid_kana`). The caller's mistake, like a voice that is not there; where the notation
/// is wrong is [`kana_problems`] of the same line.
pub fn is_kana_refusal(error: &str) -> bool {
    error.starts_with(KANA_REFUSED)
}

/// What the line of a kana refusal carries after its words: the problems, as JSON.
const KANA_PROBLEMS_MARK: &str = "\nproblems=";
/// The most problems of one notation kept, and the most characters of one problem's character.
const KANA_PROBLEMS_MAX: usize = 100;
const KANA_CHARACTER_MAX_CHARS: usize = 4;

/// One place where a kana notation does not read (the wrapper's `detail.problems`, `/kana/check`):
/// the character's place in the text (0-based, in characters), the character (none past the end),
/// and why, named after VOICEVOX's parse errors (`accent_notfound`, `unknown_text`, ...).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
pub struct KanaProblem {
    pub position: u32,
    pub character: Option<String>,
    pub reason: String,
}

/// The problems a kana refusal's line carries ([`is_kana_refusal`]); none for any other line.
pub fn kana_problems(error: &str) -> Vec<KanaProblem> {
    if !is_kana_refusal(error) {
        return Vec::new();
    }
    error.rsplit_once(KANA_PROBLEMS_MARK).and_then(|(_, problems)| serde_json::from_str(problems).ok()).unwrap_or_default()
}

/// The problems of a refusal's body (`detail.problems`), checked: a place that fits a `u32`, a reason
/// that is a short token, a character of a few characters with nothing unseen; at most
/// [`KANA_PROBLEMS_MAX`]. What is not of that shape is left out.
fn problems_of(body: &Value) -> Vec<KanaProblem> {
    let Some(problems) = body.pointer("/detail/problems").and_then(Value::as_array) else {
        return Vec::new();
    };
    problems
        .iter()
        .filter_map(|problem| {
            let position = u32::try_from(problem.get("position")?.as_u64()?).ok()?;
            let reason = problem.get("reason")?.as_str().filter(|reason| is_code(reason))?.to_string();
            let character = problem.get("character").and_then(Value::as_str).map(|character| clip(character, KANA_CHARACTER_MAX_CHARS)).filter(|character| !character.is_empty());
            Some(KanaProblem { position, character, reason })
        })
        .take(KANA_PROBLEMS_MAX)
        .collect()
}

/// The wrapper's own name of one of the router's voice ids: `voicevox.3` is `voicevox:3`,
/// `coeiroink.140` is `coeiroink:140`. Nothing else (a number of up to 10 digits that
/// fits a `u32`, with no leading zero) is a voice.
fn wrapper_voice(id: &str) -> Option<String> {
    let (engine, number) = id.split_once('.')?;
    // One spelling for a number: no sign, no leading zero (`voicevox.3`, never `voicevox.0003`).
    if !matches!(engine, "voicevox" | "coeiroink") || number.is_empty() || number.len() > 10 || !number.bytes().all(|byte| byte.is_ascii_digit()) || (number.len() > 1 && number.starts_with('0')) {
        return None;
    }
    number.parse::<u32>().ok().map(|number| format!("{engine}:{number}"))
}

/// Whether `uuid` may be a character's id at its engine (`388f246b-8c41-4ac1-8e2d-5d79f3ff56d9`): what is
/// sent back in a query (`speaker_uuid=`, `speakerUuid=`), so ASCII letters, digits and `-` only, 64 at most.
pub fn is_speaker_uuid(uuid: &str) -> bool {
    !uuid.is_empty() && uuid.len() <= 64 && uuid.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// The engine (`voicevox`, `coeiroink`) and the style number of one of the router's voice ids.
fn voice_parts(id: &str) -> Option<(&'static str, u32)> {
    let voice = wrapper_voice(id)?;
    let (engine, number) = voice.split_once(':')?;
    let engine = match engine {
        "voicevox" => "voicevox",
        "coeiroink" => "coeiroink",
        _ => return None,
    };
    Some((engine, number.parse().ok()?))
}

/// What a text reads as in a voice (`POST /v1/audio/accent-phrases`): its accent phrases (VOICEVOX's
/// shape; a VOICEVOX voice's with the pitch and the lengths of that voice, a COEIROINK voice's with
/// none), the same as the wrapper's notation, and what of the text no engine reads.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct AccentReading {
    pub accent_phrases: Vec<AccentPhrase>,
    pub kana: String,
    pub warnings: Vec<ReadingWarning>,
}

/// A character that is not seen and may change what is: Cc (control), Zl/Zp (line and paragraph
/// separators) and the Cf (format) characters (soft hyphen, Arabic marks, zero-width and direction
/// marks and isolates, the byte order mark, the language tags, ...).
fn is_unseen(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch as u32,
            0x00AD | 0x0600..=0x0605 | 0x061C | 0x06DD | 0x070F | 0x0890..=0x0891 | 0x08E2 | 0x180E | 0x200B..=0x200F | 0x2028..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F
                | 0xFEFF | 0xFFF9..=0xFFFB | 0x110BD | 0x110CD | 0x13430..=0x1343F | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F
        )
}

/// A text for people: the unseen characters taken out, the ends trimmed, cut (and trimmed again).
fn clip(text: &str, max: usize) -> String {
    let seen: String = text.chars().filter(|ch| !is_unseen(*ch)).collect();
    let cut: String = seen.trim().chars().take(max).collect();
    cut.trim_end().to_string()
}

/// What a failed body says: the protocol's `error` (`{"code", "message"}`) that the wrapper
/// writes beside FastAPI's `detail` (a string; a list of validation errors for an input that is
/// not the right shape). An older wrapper has `detail` only.
#[derive(Deserialize)]
struct Failed {
    #[serde(default)]
    error: Option<Value>,
    #[serde(default)]
    detail: Option<Value>,
}

/// A failed reply as one line: the status, the `error.code` if the wrapper says one (`HTTP 404
/// unknown_voice: ...`, the line [`super::heavy::Refusal`] reads back), and the `error.message`
/// (else FastAPI's `detail`).
async fn failure(response: reqwest::Response) -> String {
    failure_of(response.status().as_u16(), &crate::http::read_error_body(response).await)
}

/// [`failure`] of a body already read.
fn failure_of(status: u16, body: &str) -> String {
    let failed = serde_json::from_str::<Failed>(body).ok();
    let text = |value: &Value| value.as_str().map(str::to_string).filter(|text| !text.trim().is_empty());
    let code = failed.as_ref().and_then(|failed| failed.error.as_ref()?.get("code")?.as_str()).filter(|code| is_code(code)).map(str::to_string);
    let said = failed.as_ref().and_then(|failed| {
        failed.error.as_ref().and_then(|error| text(error.get("message")?)).or_else(|| match failed.detail.as_ref()? {
            Value::Array(errors) => errors.first().and_then(|error| error.get("msg")).and_then(text),
            detail => text(detail),
        })
    });
    let prefix = match &code {
        Some(code) => format!("HTTP {status} {code}"),
        None => format!("HTTP {status}"),
    };
    match said {
        Some(text) => format!("{prefix}: {}", clip(&text, MESSAGE_MAX_CHARS)),
        None if code.is_some() || body.trim().is_empty() => prefix,
        None => format!("{prefix}: {}", clip(body.trim(), MESSAGE_MAX_CHARS)),
    }
}

/// An `error.code` of the protocol: a short token.
fn is_code(code: &str) -> bool {
    !code.is_empty() && code.len() <= 32 && code.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn send_error(error: reqwest::Error) -> String {
    // reqwest's text names the URL: this goes to the logs and may reach a user.
    format!("the voice wrapper did not answer: {}", error.without_url())
}

/// Whether a failed reply's line says that the voice is not there (the wrapper's 404 for "a style that is
/// not installed"), and not something else that is missing (an engine's name, a route). The wrapper's own
/// word is `error.code == "unknown_voice"` (`HTTP 404 unknown_voice: ...`); a wrapper that says no code (an older one)
/// is known by its `404` whose `detail` has `style` in it.
fn says_no_voice(said: &str) -> bool {
    if said.starts_with("HTTP 404 unknown_voice") {
        return true;
    }
    said.starts_with("HTTP 404:") && said.to_ascii_lowercase().contains("style")
}

/// Whether a failed reply's line is the kana notation's refusal: a `422` whose `error.code`
/// is `invalid_kana` (the wrapper checks the notation before any engine starts).
fn says_kana_refusal(said: &str) -> bool {
    said.starts_with("HTTP 422 invalid_kana")
}

/// A failed reply of a route that reads a text in a voice (`/tts`, `/tts/stream`, `/kana`) as one
/// line. Only a 404 that says the style is not there is the voice's refusal, and only a 422 coded
/// `invalid_kana` is the notation's (with its problems after [`KANA_PROBLEMS_MARK`]). A 404 of
/// another thing (an engine's name, a route) and a 422 of another kind (the engine refused the
/// text, or the reading as a whole) are the wrapper's failures: the caller is not told its voice
/// or its notation is wrong.
async fn refusal(response: reqwest::Response) -> String {
    let status = response.status().as_u16();
    let body = crate::http::read_error_body(response).await;
    let said = failure_of(status, &body);
    match status {
        404 if says_no_voice(&said) => format!("{VOICE_REFUSED}: {said}"),
        422 if says_kana_refusal(&said) => {
            let problems = serde_json::from_str::<Value>(&body).map(|body| problems_of(&body)).unwrap_or_default();
            // The line is one line up to the mark (`said` has no line break: `clip` takes them out).
            format!("{KANA_REFUSED}: {said}{KANA_PROBLEMS_MARK}{}", serde_json::to_string(&problems).unwrap_or_else(|_| "[]".to_string()))
        }
        _ => said,
    }
}

/// A refused key as a line the screens show (the wrapper's own 401).
fn refused_key(status: reqwest::StatusCode) -> Option<String> {
    matches!(status, reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN).then(|| format!("the voice wrapper refused the API key (HTTP {})", status.as_u16()))
}

/// A 2xx's JSON, read up to `max` bytes.
async fn json_of<T: serde::de::DeserializeOwned>(response: reqwest::Response, max: usize) -> Result<T, String> {
    if !response.status().is_success() {
        return Err(match refused_key(response.status()) {
            Some(refused) => refused,
            None => failure(response).await,
        });
    }
    crate::http::read_json_as_capped(response, max).await.map_err(|error| format!("unexpected reply from the voice wrapper: {error}"))
}

/// What `GET /engines` says that is read here.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Running {
    /// The engine answers (`running`: not while it is still starting).
    voicevox: bool,
    coeiroink: bool,
    /// An engine is starting (`starting`): the process is made and does not answer yet.
    starting: bool,
    inflight: u64,
}

impl Running {
    fn of(body: &Value) -> Self {
        let running = |engine: &str| body.pointer(&format!("/{engine}/running")).and_then(Value::as_bool) == Some(true);
        let starting = ["voicevox", "coeiroink"].iter().any(|engine| body.pointer(&format!("/{engine}/starting")).and_then(Value::as_bool) == Some(true));
        let inflight = ["voicevox", "coeiroink"].iter().filter_map(|engine| body.pointer(&format!("/{engine}/inflight")).and_then(Value::as_u64)).fold(0u64, u64::saturating_add);
        Self { voicevox: running("voicevox"), coeiroink: running("coeiroink"), starting, inflight }
    }
}

/// The `type`s of a VOICEVOX style that reads a text: `talk`, and `streaming_talk` (VOICEVOX 0.25 and
/// later say this of every reading style: it reads, and can stream too). The sung and frame ones
/// (`sing`, `singing_teacher`, `frame_decode`) are not, nor is a kind not known yet: it may not read
/// (sskrc/ai-router#24, voicevox-streaming-talk-2026-11-30.md).
const VOICEVOX_READING_STYLES: [&str; 2] = ["talk", "streaming_talk"];

/// The voices of one engine's `GET /speakers` list. `engine` is the id's first word; what the
/// engine says is cut and checked: a style needs a number that fits a `u32` (it is the id), and
/// a VOICEVOX style whose `type` is not one of [`VOICEVOX_READING_STYLES`] is left out (one with
/// no `type` reads), and so is a style with no name to show (its speaker's and its own are empty
/// once cleaned).
fn voices_of(engine: &str, speakers: &Value) -> Vec<Voice> {
    let mut seen: HashSet<u32> = HashSet::new();
    let mut voices = Vec::new();
    let Some(speakers) = speakers.as_array() else {
        return voices;
    };
    'speakers: for speaker in speakers.iter().take(SPEAKERS_MAX) {
        let who = speaker.get("name").and_then(Value::as_str).map(|name| clip(name, VOICE_NAME_MAX_CHARS)).unwrap_or_default();
        // The character's id at its engine: a token (it goes into a query), else none.
        let uuid = speaker.get("speaker_uuid").and_then(Value::as_str).filter(|uuid| is_speaker_uuid(uuid)).map(str::to_string);
        let Some(styles) = speaker.get("styles").and_then(Value::as_array) else {
            continue;
        };
        for style in styles.iter().take(STYLES_MAX) {
            let Some(id) = style.get("id").and_then(Value::as_u64).and_then(|id| u32::try_from(id).ok()) else {
                continue;
            };
            if engine == "voicevox" && style.get("type").is_some_and(|kind| !kind.as_str().is_some_and(|kind| VOICEVOX_READING_STYLES.contains(&kind))) {
                continue;
            }
            if !seen.insert(id) {
                continue;
            }
            let what = style.get("name").and_then(Value::as_str).map(|name| clip(name, VOICE_NAME_MAX_CHARS)).unwrap_or_default();
            let name = match (who.is_empty(), what.is_empty()) {
                (false, false) => clip(&format!("{who} ({what})"), VOICE_NAME_MAX_CHARS),
                (false, true) => who.clone(),
                (true, false) => what.clone(),
                // Nothing to show of it: the voice is left out.
                (true, true) => continue,
            };
            let shown = |text: &str| (!text.is_empty()).then(|| text.to_string());
            voices.push(Voice { id: format!("{engine}.{id}"), name, lang: "ja".to_string(), speaker: shown(&who), style: shown(&what), speaker_uuid: uuid.clone() });
            if voices.len() >= VOICES_MAX {
                break 'speakers;
            }
        }
    }
    voices
}

/// The WAV header of a reading, checked: a 16-bit PCM `fmt ` chunk of one or two channels right
/// after the RIFF header. Returns the RIFF size field (`0xFFFFFFFF` for a stream).
fn check_wav_header(bytes: &[u8]) -> Result<u32, String> {
    let not = || "the voice wrapper's speech is not a WAV".to_string();
    if bytes.len() < 44 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" || &bytes[12..16] != b"fmt " {
        return Err(not());
    }
    let word = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let half = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let (riff, fmt_size, tag, channels, rate, bits) = (word(4), word(16), half(20), half(22), word(24), half(34));
    if riff < 36 || fmt_size < 16 || tag != 1 || !(1..=2).contains(&channels) || bits != 16 || !(8_000..=192_000).contains(&rate) {
        return Err(not());
    }
    Ok(riff)
}

/// The WAV of a reading, checked: a 16-bit PCM `fmt ` chunk of one or two channels right after
/// the RIFF header, and a RIFF length that the body has (a stream's `0xFFFFFFFF` is not a whole
/// sound). The wrapper's `/tts` says this much; anything else is not its sound.
fn check_wav(bytes: &[u8]) -> Result<(), String> {
    let riff = check_wav_header(bytes)?;
    if u64::from(riff) + 8 > bytes.len() as u64 {
        return Err("the voice wrapper's speech is not a WAV".to_string());
    }
    Ok(())
}

/// VOICEVOX's own WAV (`/raw/voicevox/synthesis`, which the wrapper passes on as it is, not through its
/// `canonical_wav`) in the form [`check_wav`] takes: kept when it is that form; else its `fmt ` and `data`
/// chunks found wherever they are (an engine may write others first, or a stream's unknown lengths) and
/// written again behind a plain 44-byte header. Not a 16-bit PCM WAV of one or two channels: an error.
fn canonical_wav(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if check_wav(bytes).is_ok() {
        return Ok(bytes.to_vec());
    }
    let not = || "VOICEVOX's sound is not a WAV".to_string();
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(not());
    }
    let word = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let (mut at, mut fmt, mut data) = (12usize, None, None);
    while at + 8 <= bytes.len() {
        let size = word(at + 4) as usize;
        let start = at + 8;
        let end = start.saturating_add(size).min(bytes.len());
        match &bytes[at..at + 4] {
            b"fmt " => fmt = Some(&bytes[start..end]),
            b"data" => {
                data = Some(&bytes[start..end]);
                break;
            }
            _ => {}
        }
        at = start.saturating_add(size).saturating_add(size & 1);
    }
    let (Some(fmt), Some(data)) = (fmt, data) else {
        return Err(not());
    };
    if fmt.len() < 16 {
        return Err(not());
    }
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&u32::try_from(36 + data.len()).map_err(|_| not())?.to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&fmt[..16]);
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    check_wav(&out)?;
    Ok(out)
}

/// The wrapper at a row's URL, asked with the row's key (a proxy in front of
/// it may check one; the wrapper reads none).
#[derive(Debug, Clone)]
pub struct TtsWrapper {
    server: RowServer,
    unload_wait: Duration,
}

impl TtsWrapper {
    pub fn for_row(client: reqwest::Client, row: &crate::config::AiEndpoint) -> Self {
        Self::new(client, &row.url, row.api_key_to_send().as_deref())
    }

    pub fn new(client: reqwest::Client, base_url: &str, api_key: Option<&str>) -> Self {
        Self { server: RowServer::x_api_key(client, base_url, api_key), unload_wait: UNLOAD_WAIT }
    }

    /// How long a busy wrapper's unload waits before it asks again (a test's is short).
    pub fn with_unload_wait(mut self, wait: Duration) -> Self {
        self.unload_wait = wait;
        self
    }

    pub fn base_url(&self) -> &str {
        self.server.base_url()
    }

    async fn get(&self, path: &str, timeout: Duration) -> Result<reqwest::Response, String> {
        self.server.request(reqwest::Method::GET, path).timeout(timeout).send().await.map_err(send_error)
    }

    /// `GET /engines`: which engine runs and how much it is asked. It starts nothing.
    async fn engines(&self, timeout: Duration) -> Result<Running, String> {
        let body: Value = json_of(self.get("engines", timeout).await?, JSON_MAX_BYTES).await?;
        Ok(Running::of(&body))
    }

    /// `GET /health`, which asks no key and starts no engine; `{"ok": true}` or it is not the wrapper.
    async fn health(&self, timeout: Duration) -> Result<(), String> {
        let response = self.get("health", timeout).await?;
        if !response.status().is_success() {
            return Err(failure(response).await);
        }
        let body: Value = crate::http::read_json_as_capped(response, JSON_MAX_BYTES).await.map_err(|error| format!("unexpected reply from the voice wrapper: {error}"))?;
        match body.get("ok").and_then(Value::as_bool) {
            Some(true) => Ok(()),
            _ => Err("the voice wrapper says it is not well".to_string()),
        }
    }

    /// How the wrapper is: up, busy, which engine runs. Its model is loaded when an engine runs;
    /// it does not say what that takes of the device.
    pub async fn state(&self, timeout: Duration) -> Result<EngineState, String> {
        let (health, engines) = tokio::join!(self.health(timeout), self.engines(timeout));
        health?;
        match engines {
            // An engine that is starting is at work (the wrapper counts it in `inflight` too) and is not loaded yet.
            Ok(running) if running.starting => Ok(EngineState { busy: Some(true), loaded: Some(false), vram_bytes: None }),
            Ok(running) => Ok(EngineState { busy: Some(running.inflight > 0), loaded: Some(running.voicevox || running.coeiroink), vram_bytes: None }),
            // It is up with a key it refuses: found down with the cause, as a call would find it.
            Err(error) if error.contains("refused the API key") => Err(error),
            // It is up and does not say the rest.
            Err(_) => Ok(EngineState::default()),
        }
    }

    /// What the router says of the wrapper (it answers nothing of itself): the
    /// credits of VOICEVOX and COEIROINK, and that the characters' own terms apply.
    /// The terms are not judged here: whoever picks a voice and uses the sound answers for them.
    pub async fn about(&self, _timeout: Duration) -> Result<EngineAbout, String> {
        Ok(EngineAbout {
            engine: "tts-wrapper".to_string(),
            version: None,
            model: None,
            license: None,
            credits: vec![
                Credit { text: "VOICEVOX".to_string(), url: Some(VOICEVOX_URL.to_string()) },
                Credit { text: "COEIROINK".to_string(), url: Some(COEIROINK_URL.to_string()) },
                Credit {
                    text: "Each character has its own terms of use (credit notation, commercial use). The router does not judge them: whoever chooses a voice and uses the sound is responsible for them.".to_string(),
                    url: None,
                },
            ],
        })
    }

    /// `GET /speakers?engine=<engine>` as a list of voices (or what is wrong with it).
    async fn speakers(&self, engine: &str, timeout: Duration) -> Result<Vec<Voice>, String> {
        let body: Value = json_of(self.get(&format!("speakers?engine={engine}"), timeout).await?, SPEAKERS_MAX_BYTES).await?;
        if !body.is_array() {
            return Err("unexpected reply from the voice wrapper: the speakers are not a list".to_string());
        }
        Ok(voices_of(engine, &body))
    }

    /// The voices, as `Voice` of the protocol: COEIROINK's (asked every time: read from its
    /// disk, nothing starts) and then VOICEVOX's (asked only while VOICEVOX runs, else what was
    /// last said of it; none yet is none). One that cannot be had is left out as long as the other
    /// gives voices; if neither does and one failed, that is the error.
    pub async fn voices(&self, timeout: Duration) -> Result<Vec<Voice>, String> {
        let key = self.base_url().to_string();
        let (running, coeiroink) = tokio::join!(self.engines(timeout), self.speakers("coeiroink", timeout));
        let mut failed: Option<String> = None;
        let mut voices = match coeiroink {
            Ok(voices) => voices,
            Err(error) => {
                failed = Some(error);
                Vec::new()
            }
        };
        match running {
            Ok(running) if running.voicevox => match self.speakers("voicevox", timeout).await {
                Ok(listed) => {
                    let mut remembered = REMEMBERED.lock();
                    if remembered.len() >= REMEMBERED_URLS_MAX && !remembered.contains_key(&key) {
                        if let Some(old) = remembered.keys().next().cloned() {
                            remembered.remove(&old);
                        }
                    }
                    remembered.insert(key.clone(), listed);
                }
                Err(error) => failed = failed.or(Some(error)),
            },
            Ok(_) => {}
            Err(error) => failed = failed.or(Some(error)),
        }
        if let Some(known) = REMEMBERED.lock().get(&key) {
            voices.extend(known.iter().cloned());
        }
        voices.truncate(VOICES_MAX);
        match (voices.is_empty(), failed) {
            (true, Some(error)) => Err(error),
            _ => Ok(voices),
        }
    }

    /// The speed's and the settings' ranges.
    fn check_settings(speed: f32, settings: &ReadingSettings) -> Result<(), String> {
        if !SPEED.contains(f64::from(speed)) {
            return Err("the speech speed is 0.5 to 2.0".to_string());
        }
        if settings.pitch.is_some_and(|pitch| !PITCH.contains(pitch)) {
            return Err("the pitch is -1 to 1".to_string());
        }
        if settings.intonation.is_some_and(|intonation| !INTONATION.contains(intonation)) {
            return Err("the intonation is 0 to 4".to_string());
        }
        if settings.volume.is_some_and(|volume| !VOLUME.contains(volume)) {
            return Err("the volume is 0 to 4".to_string());
        }
        if [settings.pre_phoneme_length, settings.post_phoneme_length].into_iter().flatten().any(|length| !PHONEME_LENGTH.contains(length)) {
            return Err("the silence before and after the voice is 0 to 5 seconds".to_string());
        }
        Ok(())
    }

    fn build_speech_body(request: &SpeechRequest<'_>, settings: &ReadingSettings) -> Result<Value, String> {
        let chars = request.text.chars().count();
        if chars == 0 || chars > SPEECH_TEXT_MAX_CHARS {
            return Err(format!("a speech request takes 1 to {SPEECH_TEXT_MAX_CHARS} characters, not {chars}"));
        }
        Self::check_settings(request.speed, settings)?;
        let Some(voice) = wrapper_voice(request.voice) else {
            return Err(format!("{VOICE_REFUSED} (it is not a voicevox.<number> or coeiroink.<number>)"));
        };
        let mut body = json!({"text": request.text, "voice": voice, "speed": request.speed});
        if let Some(pitch) = settings.pitch {
            body["pitch"] = json!(pitch);
        }
        if let Some(intonation) = settings.intonation {
            body["intonation"] = json!(intonation);
        }
        if let Some(volume) = settings.volume {
            body["volume"] = json!(volume);
        }
        if let Some(length) = settings.pre_phoneme_length {
            body["pre_phoneme_length"] = json!(length);
        }
        if let Some(length) = settings.post_phoneme_length {
            body["post_phoneme_length"] = json!(length);
        }
        if settings.kana {
            body["kana"] = json!(true);
        }
        Ok(body)
    }

    async fn send_speech(&self, path: &str, body: &Value, timeout: Duration) -> Result<(reqwest::Response, String), String> {
        let response = self.server.request(reqwest::Method::POST, path).json(body).timeout(timeout).send().await.map_err(send_error)?;
        let status = response.status();
        if !status.is_success() {
            if let Some(refused) = refused_key(status) {
                return Err(refused);
            }
            return Err(refusal(response).await);
        }
        if response.content_length().is_some_and(|length| length > SPEECH_MAX_BYTES) {
            return Err("the speech is larger than its limit".to_string());
        }
        let content_type = response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|value| value.to_str().ok()).unwrap_or("").to_string();
        Ok((response, content_type))
    }

    /// The WAV of one piece of text: `POST /tts` with the text, the voice and the speed, and
    /// the `settings` the caller asked (the rest as the wrapper has it), the sound read up to
    /// [`SPEECH_MAX_BYTES`] and checked ([`check_wav`]). The request is checked first (the
    /// text's length, the speed and the settings' ranges, the voice's form).
    pub async fn speech(&self, request: &SpeechRequest<'_>, settings: &ReadingSettings, timeout: Duration) -> Result<Vec<u8>, String> {
        let body = Self::build_speech_body(request, settings)?;
        let (response, content_type) = self.send_speech("tts", &body, timeout).await?;
        Self::read_wav(response, &content_type).await
    }

    /// A reply's WAV, read up to [`SPEECH_MAX_BYTES`] and checked ([`check_wav`]).
    async fn read_wav(response: reqwest::Response, content_type: &str) -> Result<Vec<u8>, String> {
        let sound = crate::http::read_capped(response, SPEECH_MAX_BYTES as usize).await?;
        if sound.truncated {
            return Err("the speech is larger than its limit".to_string());
        }
        if !super::heavy::OutputShape::Wav.accepts(content_type, &sound.bytes) {
            return Err("the voice wrapper's speech is not a WAV".to_string());
        }
        check_wav(&sound.bytes)?;
        Ok(sound.bytes)
    }

    /// Whether VOICEVOX has the talk style `style` (`GET /speakers?engine=voicevox`, which starts it: asked
    /// only when VOICEVOX is about to be used; the list is remembered as the voices' round would).
    async fn voicevox_has(&self, style: u32, timeout: Duration) -> Result<bool, String> {
        let id = format!("voicevox.{style}");
        Ok(self.voicevox_voices(timeout).await?.iter().any(|voice| voice.id == id))
    }

    /// VOICEVOX's voices, asked now (`GET /speakers?engine=voicevox`, which starts it) and remembered as the
    /// voices' round would.
    async fn voicevox_voices(&self, timeout: Duration) -> Result<Vec<Voice>, String> {
        let listed = self.speakers("voicevox", timeout).await?;
        let key = self.base_url().to_string();
        let mut remembered = REMEMBERED.lock();
        if remembered.len() >= REMEMBERED_URLS_MAX && !remembered.contains_key(&key) {
            if let Some(old) = remembered.keys().next().cloned() {
                remembered.remove(&old);
            }
        }
        remembered.insert(key, listed.clone());
        Ok(listed)
    }

    /// The voice `id` as the wrapper lists it (with its character, [`Voice::speaker_uuid`]): of the voices
    /// ([`Self::voices`]), and for a VOICEVOX voice that is not among them, of VOICEVOX's list asked now (which
    /// starts VOICEVOX). None: the wrapper has no such voice.
    pub async fn voice(&self, id: &str, timeout: Duration) -> Result<Option<Voice>, String> {
        if let Some(voice) = self.voices(timeout).await?.into_iter().find(|voice| voice.id == id) {
            return Ok(Some(voice));
        }
        if !is_voicevox_voice(id) {
            return Ok(None);
        }
        Ok(self.voicevox_voices(timeout).await?.into_iter().find(|voice| voice.id == id))
    }

    /// The engine (`voicevox`, `coeiroink`) and the character of `voice`, if it is the wrapper's and its
    /// character is known.
    fn character(voice: &Voice) -> Option<(&'static str, &str)> {
        Some((voice_parts(&voice.id)?.0, voice.speaker_uuid.as_deref().filter(|uuid| is_speaker_uuid(uuid))?))
    }

    /// What is remembered of `voice`'s character (its pictures, and its terms when `terms` and they were asked),
    /// asking nothing.
    pub fn remembered_face(&self, voice: &Voice, terms: bool) -> Option<Arc<Face>> {
        let (engine, uuid) = Self::character(voice)?;
        faces::remembered(self.base_url(), engine, uuid).filter(|face| !terms || face.terms.is_some())
    }

    /// `voice`'s character's pictures (and its terms when `terms`), from what is remembered or else asked of
    /// its engine through the wrapper ([`faces`]; this starts the engine), and then remembered.
    pub async fn face(&self, voice: &Voice, terms: bool, timeout: Duration) -> Result<Arc<Face>, String> {
        if let Some(face) = self.remembered_face(voice, terms) {
            return Ok(face);
        }
        let Some((engine, uuid)) = Self::character(voice) else {
            return Err("the voice's character is not known".to_string());
        };
        let base = self.base_url().to_string();
        if engine == "voicevox" {
            let request = self.server.request(reqwest::Method::GET, VOICEVOX_SPEAKER_INFO).query(&[("speaker_uuid", uuid), ("resource_format", "base64")]);
            let info = self.json_answer(request, timeout, faces::SPEAKER_INFO_MAX_BYTES).await.map_err(|error| format!("VOICEVOX did not say the character: {error}"))?;
            return Ok(faces::remember(&base, engine, uuid, faces::voicevox_face(&info)));
        }
        let mut face = match faces::remembered(&base, engine, uuid) {
            Some(face) => (*face).clone(),
            None => {
                let request = self.server.request(reqwest::Method::GET, COEIROINK_SPEAKERS);
                let speakers = self.json_answer(request, timeout, faces::COEIROINK_SPEAKERS_MAX_BYTES).await.map_err(|error| format!("COEIROINK did not say its characters: {error}"))?;
                let mut found = None;
                for (other, other_face) in faces::coeiroink_faces(&speakers) {
                    match other == uuid {
                        true => found = Some(other_face),
                        false => {
                            faces::remember(&base, engine, &other, other_face);
                        }
                    }
                }
                found.ok_or_else(|| "COEIROINK does not have the character".to_string())?
            }
        };
        if terms && face.terms.is_none() {
            let request = self.server.request(reqwest::Method::GET, COEIROINK_POLICY).query(&[("speakerUuid", uuid)]);
            let policy = self.json_answer(request, timeout, JSON_MAX_BYTES).await.map_err(|error| format!("COEIROINK did not say the character's terms: {error}"))?;
            face.terms = Some(faces::coeiroink_terms(&policy));
        }
        Ok(faces::remember(&base, engine, uuid, face))
    }

    /// The WAV of `phrases` (accent phrases a caller edited) in `voice` (sskrc/ai-router#23 B).
    ///
    /// - A VOICEVOX voice: the voice is checked first (a style VOICEVOX does not have, or a sung one, is
    ///   [`is_voice_refusal`]); the pitch and the lengths a mora does not say are VOICEVOX's for the voice
    ///   (`/raw/voicevox/mora_data`; what the caller said is kept); VOICEVOX makes the sound of the whole
    ///   query (`/raw/voicevox/synthesis`, its `AudioQuery` with the speed and the settings).
    /// - A COEIROINK voice: COEIROINK takes no pitch and no length, only the accents. The phrases are
    ///   written as the wrapper's notation ([`accent::create_kana`]) and read as a `kana: true` reading
    ///   (`POST /tts`), which is what the wrapper does of any text for COEIROINK.
    ///
    /// `settings.kana` is not one of them (the phrases are the reading).
    pub async fn speech_of_phrases(&self, phrases: &[AccentPhrase], voice: &str, speed: f32, settings: &ReadingSettings, timeout: Duration) -> Result<Vec<u8>, String> {
        Self::check_settings(speed, settings)?;
        let Some((engine, style)) = voice_parts(voice) else {
            return Err(format!("{VOICE_REFUSED} (it is not a voicevox.<number> or coeiroink.<number>)"));
        };
        if engine == "coeiroink" {
            let kana = accent::create_kana(phrases);
            let request = SpeechRequest { text: &kana, voice, speed, lang: "ja" };
            return self.speech(&request, &ReadingSettings { kana: true, ..*settings }, timeout).await;
        }
        if !self.voicevox_has(style, timeout).await? {
            return Err(format!("{VOICE_REFUSED}: VOICEVOX has no talk style {style}"));
        }
        let speaker = style.to_string();
        let mut phrases = phrases.to_vec();
        if !accent::are_whole(&phrases) {
            let request = self.server.request(reqwest::Method::POST, VOICEVOX_MORA_DATA).query(&[("speaker", speaker.as_str())]).json(&accent::with_placeholders(&phrases));
            let answered = self.json_answer(request, timeout, ACCENT_JSON_MAX_BYTES).await.map_err(|error| format!("VOICEVOX did not say the moras' sound: {error}"))?;
            let filled = accent::phrases_of(&answered).map_err(|error| format!("unexpected reply from the voice wrapper: {error}"))?;
            accent::fill_sound(&mut phrases, &filled)?;
            if !accent::are_whole(&phrases) {
                return Err("VOICEVOX did not say every mora's pitch and lengths".to_string());
            }
        }
        let query = json!({
            "accent_phrases": phrases,
            "speedScale": speed,
            "pitchScale": settings.pitch.unwrap_or(PITCH.default),
            "intonationScale": settings.intonation.unwrap_or(INTONATION.default),
            "volumeScale": settings.volume.unwrap_or(VOLUME.default),
            "prePhonemeLength": settings.pre_phoneme_length.unwrap_or(PHONEME_LENGTH.default),
            "postPhonemeLength": settings.post_phoneme_length.unwrap_or(PHONEME_LENGTH.default),
            "pauseLength": null,
            "pauseLengthScale": 1.0,
            "outputSamplingRate": SAMPLING_RATE,
            "outputStereo": false,
        });
        let response = self.server.request(reqwest::Method::POST, VOICEVOX_SYNTHESIS).query(&[("speaker", speaker.as_str())]).json(&query).timeout(timeout).send().await.map_err(send_error)?;
        let status = response.status();
        if !status.is_success() {
            return Err(match refused_key(status) {
                Some(refused) => refused,
                None => format!("VOICEVOX did not make the sound: {}", failure(response).await),
            });
        }
        if response.content_length().is_some_and(|length| length > SPEECH_MAX_BYTES) {
            return Err("the speech is larger than its limit".to_string());
        }
        let content_type = response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|value| value.to_str().ok()).unwrap_or("").to_string();
        let sound = crate::http::read_capped(response, SPEECH_MAX_BYTES as usize).await?;
        if sound.truncated {
            return Err("the speech is larger than its limit".to_string());
        }
        if !super::heavy::OutputShape::Wav.accepts(&content_type, &sound.bytes) {
            return Err("VOICEVOX's sound is not a WAV".to_string());
        }
        canonical_wav(&sound.bytes)
    }

    /// Streamed WAV of one piece of text via `POST /tts/stream`. Reads and validates the WAV
    /// header before returning the receiver so startup/format errors fail before headers are sent.
    pub async fn speech_stream(&self, request: &SpeechRequest<'_>, settings: &ReadingSettings, timeout: Duration) -> Result<mpsc::Receiver<Result<Bytes, String>>, String> {
        let body = Self::build_speech_body(request, settings)?;
        let (response, content_type) = self.send_speech("tts/stream", &body, timeout).await?;
        let mut stream = response.bytes_stream();
        let mut head = Vec::new();
        while head.len() < 44 {
            match stream.next().await {
                Some(Ok(chunk)) => {
                    if head.len() + chunk.len() > SPEECH_MAX_BYTES as usize {
                        return Err("the speech is larger than its limit".to_string());
                    }
                    head.extend_from_slice(&chunk);
                }
                Some(Err(error)) => return Err(format!("failed to read the speech stream: {error}")),
                None => break,
            }
        }
        if !super::heavy::OutputShape::Wav.accepts(&content_type, &head) {
            return Err("the voice wrapper's speech is not a WAV".to_string());
        }
        check_wav_header(&head)?;
        let (tx, rx) = mpsc::channel(16);
        let mut total = head.len();
        if tx.send(Ok(Bytes::from(head))).await.is_err() {
            return Ok(rx);
        }
        tokio::spawn(async move {
            while let Some(chunk) = stream.next().await {
                match chunk {
                    Ok(bytes) => {
                        if bytes.is_empty() {
                            continue;
                        }
                        total = total.saturating_add(bytes.len());
                        if total > SPEECH_MAX_BYTES as usize {
                            let _ = tx.send(Err("the speech is larger than its limit".to_string())).await;
                            return;
                        }
                        if tx.send(Ok(bytes)).await.is_err() {
                            return;
                        }
                    }
                    Err(error) => {
                        let _ = tx.send(Err(format!("failed to read the speech stream: {error}"))).await;
                        return;
                    }
                }
            }
        });
        Ok(rx)
    }

    /// A JSON answer of `path`, or the line of its failure: a refused key, the voice's or the notation's
    /// refusal ([`refusal`]), or what the wrapper (or the engine behind `/raw`) said.
    async fn json_answer(&self, request: reqwest::RequestBuilder, timeout: Duration, max: usize) -> Result<Value, String> {
        let response = request.timeout(timeout).send().await.map_err(send_error)?;
        let status = response.status();
        if !status.is_success() {
            return Err(match refused_key(status) {
                Some(refused) => refused,
                None => refusal(response).await,
            });
        }
        crate::http::read_json_as_capped(response, max).await.map_err(|error| format!("unexpected reply from the voice wrapper: {error}"))
    }

    /// What `text` reads as in `voice` (sskrc/ai-router#23 A). The wrapper's `POST /kana` reads it (its
    /// VOICEVOX phonemizer, whichever engine the voice is; it checks the voice, a `404 unknown_voice`
    /// being [`is_voice_refusal`], and names the characters it cannot read, answering no phrases then).
    /// For a VOICEVOX voice its notation is read again by VOICEVOX in that voice
    /// (`/raw/voicevox/accent_phrases`, `is_kana`), which says each mora's pitch and lengths: what an
    /// editor of the sound shows and changes. COEIROINK takes no pitch and no length, so its voice's
    /// phrases have none. Both answers are checked ([`accent::phrases_of`]). Asking starts VOICEVOX.
    pub async fn accent_phrases(&self, text: &str, voice: &str, timeout: Duration) -> Result<AccentReading, String> {
        let chars = text.chars().count();
        if chars == 0 || chars > SPEECH_TEXT_MAX_CHARS {
            return Err(format!("a reading takes 1 to {SPEECH_TEXT_MAX_CHARS} characters, not {chars}"));
        }
        let (Some(wrapper), Some((engine, style))) = (wrapper_voice(voice), voice_parts(voice)) else {
            return Err(format!("{VOICE_REFUSED} (it is not a voicevox.<number> or coeiroink.<number>)"));
        };
        let unexpected = |error: String| format!("unexpected reply from the voice wrapper: {error}");
        let read = self.json_answer(self.server.request(reqwest::Method::POST, KANA_ROUTE).json(&json!({"text": text, "voice": wrapper})), timeout, ACCENT_JSON_MAX_BYTES).await?;
        let kana = read.get("kana").and_then(Value::as_str).filter(|kana| kana.chars().count() <= accent::KANA_MAX_CHARS).ok_or_else(|| unexpected("no notation".to_string()))?.to_string();
        let warnings = accent::warnings_of(read.get("warnings").unwrap_or(&Value::Null));
        let mut phrases = accent::plain_phrases_of(read.get("accent_phrases").unwrap_or(&Value::Null)).map_err(unexpected)?;
        if engine == "voicevox" && !kana.is_empty() {
            let style = style.to_string();
            let request = self.server.request(reqwest::Method::POST, VOICEVOX_ACCENT_PHRASES).query(&[("text", kana.as_str()), ("speaker", style.as_str()), ("is_kana", "true")]);
            let answered = self.json_answer(request, timeout, ACCENT_JSON_MAX_BYTES).await.map_err(|error| format!("VOICEVOX did not read the notation: {error}"))?;
            phrases = accent::phrases_of(&answered).map_err(unexpected)?;
        }
        Ok(AccentReading { accent_phrases: phrases, kana, warnings })
    }

    /// Stop the engines that run (`POST /unload`, without `force`). A 409 says an engine is at
    /// work for another caller: it is asked again after [`UNLOAD_WAIT`], at most [`UNLOAD_RETRIES`]
    /// times, and then let be (`force` would break the other reading).
    pub async fn unload(&self, timeout: Duration) -> Result<(), String> {
        let mut busy = String::new();
        for attempt in 0..=UNLOAD_RETRIES {
            if attempt > 0 {
                tokio::time::sleep(self.unload_wait).await;
            }
            let response = self.server.request(reqwest::Method::POST, "unload").timeout(timeout).send().await.map_err(send_error)?;
            let status = response.status();
            if status.is_success() {
                return Ok(());
            }
            if let Some(refused) = refused_key(status) {
                return Err(refused);
            }
            let said = failure(response).await;
            if status != reqwest::StatusCode::CONFLICT {
                return Err(said);
            }
            busy = said;
        }
        Err(format!("the voice wrapper stayed busy ({busy})"))
    }
}

#[cfg(test)]
mod tests;
