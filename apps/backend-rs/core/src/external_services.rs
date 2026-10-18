//! The third-party hosts the web UI may contact, and the reverse geocoder
//! the backend contacts for photo places (the setting `external_services`).
//!
//! Each feature here sends part of a user's file to a host: draw.io's embed
//! editor the diagram, a PlantUML server the source, OpenStreetMap the tiles
//! a map shows, WebAudioFont the instruments a MIDI file names, the trackers
//! a torrent names, and the geocoder a photo's coordinates. `enabled: false`
//! is the switch for closed networks: the viewers then say so instead of
//! hanging on an unreachable host, and the backend sends nothing. A blanked
//! URL turns its one feature off.

use crate::settings::Invalid;
use serde::{Deserialize, Serialize};

/// Where the photo places' reverse geocoding sends coordinates by default.
/// The one entry the backend contacts rather than the browser
/// (security-review-fixes-2026-10-06.md SR-85).
pub const DEFAULT_GEOCODING_URL: &str = "https://nominatim.openstreetmap.org/reverse";

/// The setting. A key that a JSON value leaves out keeps its default, so an
/// operator's `FS_EXTERNAL_SERVICES={"enabled":false}` is the whole switch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct ExternalServices {
    /// The master switch.
    pub enabled: bool,
    /// Each feature's own switch under the master switch. One that is off
    /// keeps its URL, so turning it on again is one click.
    pub services: ExternalServiceSwitches,
    /// draw.io's embed editor origin.
    pub drawio_url: String,
    /// The PlantUML rendering endpoint; the encoded diagram is appended.
    pub plantuml_url: String,
    /// The raster tile template, with `{z}` / `{x}` / `{y}`.
    pub map_tile_url: String,
    /// The attribution HTML the tile provider requires.
    pub map_tile_attribution: String,
    /// The base URL of the WebAudioFont instruments; `<preset>.js` is appended.
    pub soundfont_url: String,
    /// Nominatim's `reverse` endpoint. The server sends photo coordinates
    /// there; the browser is not told it ([`Self::for_the_browser`]).
    pub geocoding_url: String,
}

/// Which features may call out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct ExternalServiceSwitches {
    pub drawio: bool,
    pub plantuml: bool,
    pub map_tiles: bool,
    pub soundfont: bool,
    pub geocoding: bool,
    /// A torrent names its trackers, so this one has no URL: it is whether
    /// the viewer may connect at all (security-review-fixes-2026-10-10.md SD-81).
    pub torrent: bool,
}

impl Default for ExternalServiceSwitches {
    fn default() -> Self {
        Self { drawio: true, plantuml: true, map_tiles: true, soundfont: true, geocoding: true, torrent: true }
    }
}

impl Default for ExternalServices {
    fn default() -> Self {
        Self {
            enabled: true,
            services: ExternalServiceSwitches::default(),
            drawio_url: "https://embed.diagrams.net".to_string(),
            plantuml_url: "https://www.plantuml.com/plantuml/svg/".to_string(),
            map_tile_url: "https://tile.openstreetmap.org/{z}/{x}/{y}.png".to_string(),
            map_tile_attribution: "&copy; <a href=\"https://www.openstreetmap.org/copyright\" target=\"_blank\" rel=\"noreferrer\">OpenStreetMap</a> contributors".to_string(),
            soundfont_url: "https://surikov.github.io/webaudiofontdata/sound/".to_string(),
            geocoding_url: DEFAULT_GEOCODING_URL.to_string(),
        }
    }
}

fn is_web_url(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
}

impl ExternalServices {
    /// Each field trimmed (the form keeps what is typed, spaces included,
    /// PA-291).
    pub fn trimmed(mut self) -> Self {
        for field in self.urls_mut() {
            *field = field.trim().to_string();
        }
        self.map_tile_attribution = self.map_tile_attribution.trim().to_string();
        self
    }

    fn urls_mut(&mut self) -> [&mut String; 5] {
        [&mut self.drawio_url, &mut self.plantuml_url, &mut self.map_tile_url, &mut self.soundfont_url, &mut self.geocoding_url]
    }

    /// The setting as a share's anonymous visitor's page may know it: the
    /// geocoder's URL is the backend's alone, and an address on the LAN has
    /// no business reaching the browser (SR-85).
    pub fn for_the_browser(&self) -> Self {
        Self { geocoding_url: String::new(), ..self.clone() }
    }

    /// Where reverse geocoding may send a photo's coordinates, or `None`
    /// when it may not: the master switch, its own switch and its URL, the
    /// same three a viewer's call out answers to. The coordinates of every
    /// user's photos went to the public nominatim.openstreetmap.org with
    /// nothing to stop it short of turning the photo explorer off
    /// (security-review-fixes-2026-10-06.md SR-85).
    pub fn reverse_geocoder(&self) -> Option<String> {
        let url = self.geocoding_url.trim();
        (self.enabled && self.services.geocoding && is_web_url(url)).then(|| url.to_string())
    }

    /// The URLs that are neither blank (the feature off) nor an http(s) URL.
    pub fn check(&self, field: &str, errors: &mut Vec<crate::settings::SettingError>) {
        let named = [
            ("drawioUrl", &self.drawio_url),
            ("plantumlUrl", &self.plantuml_url),
            ("mapTileUrl", &self.map_tile_url),
            ("soundfontUrl", &self.soundfont_url),
            ("geocodingUrl", &self.geocoding_url),
        ];
        for (key, url) in named {
            if !url.trim().is_empty() && !is_web_url(url.trim()) {
                errors.push(crate::settings::SettingError::new(format!("{field}.{key}"), Invalid::Malformed));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SR-85: the reverse geocoder answers to the master switch, its own
    /// switch and its own URL; a blank or non-web URL sends nothing.
    #[test]
    fn reverse_geocoding_follows_the_setting() {
        let defaults = ExternalServices::default();
        assert_eq!(defaults.reverse_geocoder().as_deref(), Some(DEFAULT_GEOCODING_URL));
        let read = |json: &str| serde_json::from_str::<ExternalServices>(json).unwrap().reverse_geocoder();
        assert_eq!(read(r#"{"drawioUrl":"https://x"}"#).as_deref(), Some(DEFAULT_GEOCODING_URL), "a key left out keeps its default");
        assert_eq!(read(r#"{"enabled":false}"#), None, "the closed-network switch");
        assert_eq!(read(r#"{"services":{"geocoding":false}}"#), None, "its own switch");
        assert_eq!(read(r#"{"services":{"mapTiles":false}}"#).as_deref(), Some(DEFAULT_GEOCODING_URL), "another feature's switch");
        assert_eq!(read(r#"{"geocodingUrl":""}"#), None, "a blanked URL");
        assert_eq!(read(r#"{"geocodingUrl":"file:///etc/passwd"}"#), None);
        assert_eq!(read(r#"{"geocodingUrl":" http://10.0.0.5/reverse "}"#).as_deref(), Some("http://10.0.0.5/reverse"));
        assert!(serde_json::from_str::<ExternalServices>(r#"{"geocodingURL":"x"}"#).is_err(), "a misspelt key is refused");
    }

    #[test]
    fn the_browser_is_not_told_where_the_geocoder_is() {
        let shown = ExternalServices { geocoding_url: "http://10.0.0.5/reverse".into(), ..Default::default() }.for_the_browser();
        assert_eq!(shown.geocoding_url, "");
        assert_eq!(shown.map_tile_url, ExternalServices::default().map_tile_url);
    }

    #[test]
    fn a_url_is_blank_or_a_web_url() {
        let mut errors = Vec::new();
        ExternalServices { plantuml_url: String::new(), drawio_url: "javascript:alert(1)".into(), ..Default::default() }
            .check("external_services", &mut errors);
        assert_eq!(errors, [crate::settings::SettingError::new("external_services.drawioUrl", Invalid::Malformed)]);
    }
}
