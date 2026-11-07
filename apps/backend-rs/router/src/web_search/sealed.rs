//! The `encrypted_content` of a search result (ai-router-web-search-2026-11-07.md
//! section 2): what the model read of the result, sealed so that only the
//! router reads it back, and only for the token whose search it was.
//!
//! A caller keeps the blocks of a reply and sends them back with its next
//! request, as Anthropic's API asks; the router then puts the results back
//! where the model read them. The caller sees a result's address, title and
//! date in the clear (as the API shows them); the lines the model read are in
//! the sealed part only, and the router reads them from there, never from
//! what is in the clear.
//!
//! The form, in URL-safe base64 without padding: a version byte (1), a nonce of
//! 12 random bytes, then the result (`Found` as JSON) under ChaCha20-Poly1305
//! with its 16-byte tag. The key is derived from the database's
//! `content_key` (`Db::content_key`) with HKDF-SHA256 for this use alone, so
//! the key of another sealed thing, and the key that signs short tokens, are
//! never this one. The additional data, which the tag covers and the text does
//! not carry, is the version, the token's id and the id of the
//! `server_tool_use` the result answers: a result reads back only for the
//! token that searched (a short token stands for its token) and under the call
//! it answered. The tag is the signature: a text changed anywhere, cut, put
//! under another call or sent with another token does not open, and the
//! request is refused (`invalid_encrypted_content`), as Anthropic's API
//! refuses one. A key that has been replaced (a new database) opens nothing
//! made before, the same way; nothing rotates the key otherwise.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::RngCore;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use ring::hkdf::{Salt, HKDF_SHA256};
use serde::{Deserialize, Serialize};

/// The form of a sealed result. Another form would take another number.
const VERSION: u8 = 1;
/// What the key of this use is derived for.
const PURPOSE: &[u8] = b"ai-router web_search_result v1";
/// The longest sealed text read: a result is a title, an address and a few
/// lines, far under it.
const MAX_CHARS: usize = 64 * 1024;

/// One result as the model read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    pub title: String,
    pub url: String,
    pub snippet: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published: Option<String>,
}

/// What seals and opens the results, with the key of this use.
pub struct Sealer {
    key: LessSafeKey,
}

impl std::fmt::Debug for Sealer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Sealer")
    }
}

/// The data the tag covers beside the text: the version, then the token's id
/// and the call's, each after its length.
fn bound_to(token: &str, call: &str) -> Vec<u8> {
    let mut data = vec![VERSION];
    for part in [token, call] {
        data.extend_from_slice(&(part.len() as u32).to_be_bytes());
        data.extend_from_slice(part.as_bytes());
    }
    data
}

impl Sealer {
    /// The sealer of `content_key` (the database's).
    pub fn new(content_key: &[u8]) -> Self {
        let pseudo_random = Salt::new(HKDF_SHA256, &[]).extract(content_key);
        let derived = pseudo_random.expand(&[PURPOSE], &CHACHA20_POLY1305).expect("a key of the algorithm's length");
        Self { key: LessSafeKey::new(UnboundKey::from(derived)) }
    }

    /// `found` sealed for the token `token`, under the call `call` (the
    /// `server_tool_use` id).
    pub fn seal(&self, token: &str, call: &str, found: &Found) -> String {
        let mut nonce = [0u8; NONCE_LEN];
        rand::rngs::OsRng.fill_bytes(&mut nonce);
        let mut sealed = serde_json::to_vec(found).expect("a result is JSON");
        self.key
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(bound_to(token, call)), &mut sealed)
            .expect("a result is far under the algorithm's limit");
        let mut out = Vec::with_capacity(1 + NONCE_LEN + sealed.len());
        out.push(VERSION);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&sealed);
        URL_SAFE_NO_PAD.encode(out)
    }

    /// What `text` sealed, when it is a result this router sealed for `token`
    /// under `call` and nothing of it changed.
    pub fn open(&self, token: &str, call: &str, text: &str) -> Option<Found> {
        if text.len() > MAX_CHARS {
            return None;
        }
        let bytes = URL_SAFE_NO_PAD.decode(text.trim()).ok()?;
        let (&version, rest) = bytes.split_first()?;
        if version != VERSION || rest.len() < NONCE_LEN {
            return None;
        }
        let (nonce, sealed) = rest.split_at(NONCE_LEN);
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let mut sealed = sealed.to_vec();
        let opened = self.key.open_in_place(nonce, Aad::from(bound_to(token, call)), &mut sealed).ok()?;
        serde_json::from_slice(opened).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found() -> Found {
        Found { title: "Rust".into(), url: "https://www.rust-lang.org/".into(), snippet: "A language".into(), published: Some("2026-11-01".into()) }
    }

    /// A result opens for the token and the call it was sealed for, with the key
    /// it was sealed with, and for nothing else; a changed byte anywhere does
    /// not open. What is sealed is not in the text.
    #[test]
    fn a_result_opens_only_as_it_was_sealed() {
        let sealer = Sealer::new(&[7u8; 32]);
        let text = sealer.seal("t1", "srvtoolu_a", &found());
        assert_eq!(sealer.open("t1", "srvtoolu_a", &text), Some(found()));
        assert!(!text.contains("Rust") && !text.contains("rust-lang") && !text.contains("language"), "{text}");
        assert_ne!(sealer.seal("t1", "srvtoolu_a", &found()), text, "a nonce of its own each time");

        assert_eq!(sealer.open("t2", "srvtoolu_a", &text), None, "another token's");
        assert_eq!(sealer.open("t1", "srvtoolu_b", &text), None, "under another call");
        assert_eq!(Sealer::new(&[8u8; 32]).open("t1", "srvtoolu_a", &text), None, "another key (another database)");
        let bytes = URL_SAFE_NO_PAD.decode(&text).unwrap();
        for at in 0..bytes.len() {
            let mut changed = bytes.clone();
            changed[at] ^= 1;
            assert_eq!(sealer.open("t1", "srvtoolu_a", &URL_SAFE_NO_PAD.encode(&changed)), None, "byte {at} changed");
        }
        assert_eq!(sealer.open("t1", "srvtoolu_a", &URL_SAFE_NO_PAD.encode(&bytes[..bytes.len() - 1])), None, "cut");
        for broken in ["", "!!", "AQ", &"A".repeat(MAX_CHARS + 1)] {
            assert_eq!(sealer.open("t1", "srvtoolu_a", broken), None, "{broken:.8}");
        }
    }

    /// The key of this use is derived from the database's key, not the key itself.
    #[test]
    fn the_key_is_derived_for_this_use() {
        let content_key = [9u8; 32];
        let text = Sealer::new(&content_key).seal("t", "c", &found());
        let raw = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &content_key).unwrap());
        let bytes = URL_SAFE_NO_PAD.decode(&text).unwrap();
        let nonce = Nonce::try_assume_unique_for_key(&bytes[1..1 + NONCE_LEN]).unwrap();
        let mut sealed = bytes[1 + NONCE_LEN..].to_vec();
        assert!(raw.open_in_place(nonce, Aad::from(bound_to("t", "c")), &mut sealed).is_err());
    }
}
