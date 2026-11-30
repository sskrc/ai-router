//! The faces and the terms of the wrapper's characters (sskrc/ai-router#23 D): each style's icon, the
//! character's portrait, and its terms of use, for a screen that offers the voices with their pictures and
//! shows the credits they ask for. The router passes them on; it does not judge the terms.
//!
//! The engines say them, through the wrapper's `/raw/*` (which starts the engine):
//!
//! - VOICEVOX: `GET /speaker_info?speaker_uuid=&resource_format=base64` (Engine 0.26.1): `policy` (Markdown),
//!   `portrait` and each style's `icon` (base64 PNG), and voice samples, which are not read.
//! - COEIROINK: `GET /v1/speakers` (v2.13.0): every character's `base64Portrait` and its styles'
//!   `base64Icon`, at once; `GET /v1/speaker_policy?speakerUuid=`: `policy` and `license`.
//!
//! An answer is large (voice samples, every character's portrait) and the engine has to start for it, so
//! what is read is **remembered**, by the wrapper's URL and the character, up to [`REMEMBERED_BYTES_MAX`]
//! in all (the oldest goes first). A picture is kept only if it is a PNG of up to its limit; the terms
//! are text of up to [`POLICY_MAX_CHARS`] with no control character but the line breaks and tabs.

use parking_lot::Mutex;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock};

/// The most of one answer read: VOICEVOX's speaker with its voice samples, COEIROINK's every character.
pub const SPEAKER_INFO_MAX_BYTES: usize = 32 * 1024 * 1024;
pub const COEIROINK_SPEAKERS_MAX_BYTES: usize = 64 * 1024 * 1024;
/// The most of one icon and of one portrait.
const ICON_MAX_BYTES: usize = 1024 * 1024;
const PORTRAIT_MAX_BYTES: usize = 8 * 1024 * 1024;
/// The most characters of the terms.
const POLICY_MAX_CHARS: usize = 64 * 1024;
/// The most icons of one character, and the most characters of COEIROINK's list kept.
const ICONS_MAX: usize = 64;
const CHARACTERS_MAX: usize = 1_000;
/// The most bytes remembered of all the characters of all the wrappers.
pub const REMEMBERED_BYTES_MAX: usize = 64 * 1024 * 1024;

/// What is known of one character.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Face {
    /// Each style's icon (PNG), by its number.
    pub icons: HashMap<u32, Vec<u8>>,
    /// The character's portrait (PNG).
    pub portrait: Option<Vec<u8>>,
    /// The terms of use, when they have been asked (COEIROINK's come apart from the pictures).
    pub terms: Option<Terms>,
}

/// A character's terms of use, as its engine says them.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Terms {
    /// The terms (VOICEVOX's Markdown; COEIROINK's text).
    pub policy: Option<String>,
    /// COEIROINK's licence's name.
    pub license: Option<String>,
}

impl Face {
    fn bytes(&self) -> usize {
        self.icons.values().map(Vec::len).sum::<usize>() + self.portrait.as_ref().map_or(0, Vec::len) + self.terms.as_ref().map_or(0, |terms| terms.policy.as_ref().map_or(0, String::len) + terms.license.as_ref().map_or(0, String::len))
    }
}

/// Whether `bytes` are a PNG (its signature).
pub fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
}

/// A base64 PNG of up to `max` bytes, or none.
fn png_of(value: Option<&Value>, max: usize) -> Option<Vec<u8>> {
    use base64::Engine as _;
    let text = value?.as_str()?;
    // Base64 is 4 characters for 3 bytes: a longer text is a larger picture than may be kept.
    if text.len() > max.div_ceil(3) * 4 + 4 {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(text.trim()).ok()?;
    (bytes.len() <= max && is_png(&bytes)).then_some(bytes)
}

/// Terms as text: the control characters but the line breaks and tabs taken out, cut.
fn text_of(value: Option<&Value>, max: usize) -> Option<String> {
    let text: String = value?.as_str()?.chars().filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\t')).take(max).collect();
    (!text.trim().is_empty()).then_some(text)
}

/// VOICEVOX's `SpeakerInfo` as a face, with its terms.
pub fn voicevox_face(info: &Value) -> Face {
    let icons = info
        .get("style_infos")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(ICONS_MAX)
        .filter_map(|style| Some((u32::try_from(style.get("id")?.as_u64()?).ok()?, png_of(style.get("icon"), ICON_MAX_BYTES)?)))
        .collect();
    Face { icons, portrait: png_of(info.get("portrait"), PORTRAIT_MAX_BYTES), terms: Some(Terms { policy: text_of(info.get("policy"), POLICY_MAX_CHARS), license: None }) }
}

/// COEIROINK's `SpeakerMeta[]` as faces by the character's id (a token, [`super::is_speaker_uuid`]). Its terms
/// are not in it.
pub fn coeiroink_faces(speakers: &Value) -> HashMap<String, Face> {
    speakers
        .as_array()
        .into_iter()
        .flatten()
        .take(CHARACTERS_MAX)
        .filter_map(|speaker| {
            let uuid = speaker.get("speakerUuid")?.as_str().filter(|uuid| super::is_speaker_uuid(uuid))?.to_string();
            let icons = speaker
                .get("styles")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .take(ICONS_MAX)
                .filter_map(|style| Some((u32::try_from(style.get("styleId")?.as_u64()?).ok()?, png_of(style.get("base64Icon"), ICON_MAX_BYTES)?)))
                .collect();
            Some((uuid, Face { icons, portrait: png_of(speaker.get("base64Portrait"), PORTRAIT_MAX_BYTES), terms: None }))
        })
        .collect()
}

/// COEIROINK's `SpeakerPolicy` as terms.
pub fn coeiroink_terms(policy: &Value) -> Terms {
    Terms { policy: text_of(policy.get("policy"), POLICY_MAX_CHARS), license: text_of(policy.get("license"), 200) }
}

/// The key of a character: the wrapper's URL, the engine and the character's id.
type Key = (String, &'static str, String);

#[derive(Default)]
struct Remembered {
    faces: HashMap<Key, Arc<Face>>,
    order: VecDeque<Key>,
    bytes: usize,
}

static REMEMBERED: LazyLock<Mutex<Remembered>> = LazyLock::new(|| Mutex::new(Remembered::default()));

/// What is remembered of a character, if anything.
pub fn remembered(base_url: &str, engine: &'static str, uuid: &str) -> Option<Arc<Face>> {
    REMEMBERED.lock().faces.get(&(base_url.to_string(), engine, uuid.to_string())).cloned()
}

/// Remember a character (in place of what was), the oldest let go past [`REMEMBERED_BYTES_MAX`]. A face larger
/// than all of it is not remembered.
pub fn remember(base_url: &str, engine: &'static str, uuid: &str, face: Face) -> Arc<Face> {
    REMEMBERED.lock().put((base_url.to_string(), engine, uuid.to_string()), face, REMEMBERED_BYTES_MAX)
}

impl Remembered {
    fn put(&mut self, key: Key, face: Face, max: usize) -> Arc<Face> {
        let face = Arc::new(face);
        let size = face.bytes();
        if size > max {
            return face;
        }
        if let Some(old) = self.faces.remove(&key) {
            self.bytes -= old.bytes();
            self.order.retain(|other| other != &key);
        }
        while self.bytes + size > max {
            let Some(oldest) = self.order.pop_front() else { break };
            if let Some(old) = self.faces.remove(&oldest) {
                self.bytes -= old.bytes();
            }
        }
        self.bytes += size;
        self.order.push_back(key.clone());
        self.faces.insert(key, face.clone());
        face
    }
}

/// Forget every character of the wrapper at `base_url` (a test's, whose port another may be given later).
pub fn forget(base_url: &str) {
    let mut remembered = REMEMBERED.lock();
    let gone: Vec<Key> = remembered.faces.keys().filter(|key| key.0 == base_url).cloned().collect();
    for key in gone {
        if let Some(old) = remembered.faces.remove(&key) {
            remembered.bytes -= old.bytes();
        }
        remembered.order.retain(|other| other != &key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;
    use serde_json::json;

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];

    /// VOICEVOX's answer is read for its icons, its portrait and its terms; what is not a PNG, or is too
    /// large, is not kept; the terms keep their lines and lose other control characters.
    #[test]
    fn voicevoxs_speaker_info_is_read_and_checked() {
        let info = json!({"policy": "# 規約\n\tクレジット\u{1b}[31m", "portrait": b64(PNG), "style_infos": [
            {"id": 3, "icon": b64(PNG), "voice_samples": ["x"]},
            {"id": 4, "icon": b64(b"<svg/>")},
            {"id": 5, "icon": b64(&[PNG, &vec![0u8; ICON_MAX_BYTES]].concat())},
            {"id": -1, "icon": b64(PNG)},
            {"id": 6, "icon": "not base64!"},
        ]});
        let face = voicevox_face(&info);
        assert_eq!(face.icons.keys().copied().collect::<Vec<_>>(), vec![3]);
        assert_eq!(face.portrait.as_deref(), Some(PNG));
        assert_eq!(face.terms.unwrap().policy.as_deref(), Some("# 規約\n\tクレジット[31m"));
    }

    /// COEIROINK's list is read by character (one whose id is not a token is left out); its terms come apart.
    #[test]
    fn coeiroinks_speakers_are_read_by_character() {
        let speakers = json!([
            {"speakerUuid": "cc31327e-1", "base64Portrait": b64(PNG), "styles": [{"styleId": 140, "base64Icon": b64(PNG)}, {"styleId": 141, "base64Icon": null}]},
            {"speakerUuid": "../x", "base64Portrait": b64(PNG), "styles": []},
        ]);
        let faces = coeiroink_faces(&speakers);
        assert_eq!(faces.len(), 1);
        let face = &faces["cc31327e-1"];
        assert_eq!((face.icons.len(), face.portrait.is_some(), face.terms.is_none()), (1, true, true));
        assert_eq!(coeiroink_terms(&json!({"policy": "規約", "license": "CC BY 4.0"})), Terms { policy: Some("規約".to_string()), license: Some("CC BY 4.0".to_string()) });
    }

    /// What is remembered stays within its bytes, the oldest going first; one larger than all of it is not kept.
    #[test]
    fn what_is_remembered_keeps_to_its_bytes() {
        let mut remembered = Remembered::default();
        let key = |uuid: &str| ("http://faces.test:1".to_string(), "voicevox", uuid.to_string());
        let sized = |bytes: usize| Face { portrait: Some(vec![0u8; bytes]), ..Face::default() };
        for uuid in ["a", "b", "c", "d"] {
            remembered.put(key(uuid), sized(30), 100);
        }
        assert!(!remembered.faces.contains_key(&key("a")), "the oldest went");
        assert!(remembered.faces.contains_key(&key("d")) && remembered.bytes == 90);
        remembered.put(key("e"), sized(101), 100);
        assert!(!remembered.faces.contains_key(&key("e")) && remembered.faces.contains_key(&key("d")), "too large for all of it: not kept, and nothing let go for it");
        remembered.put(key("d"), sized(10), 100);
        assert_eq!(remembered.bytes, 70, "a character remembered again is in place of what was");
    }
}
