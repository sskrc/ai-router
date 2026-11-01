//! The settings, as one table (architecture-review-settings-2026-10-17.md).
//!
//! Each row is a setting: its key, its type, its default, the environment
//! variable that sets it, what kind of setting it is, and the check of its
//! value. The macro makes everything else from the rows: the values as they
//! apply ([`Settings`]), a set of some of them ([`SettingsLayer`]: what the
//! environment sets, the saved rows, a PATCH, the setup form), the table of
//! names ([`SETTINGS`]), reading the environment, the rows of the settings
//! database and the checks.
//!
//! A setting was five structs and six hand-written copies (the environment,
//! the database's load and save, the overlay of the defaults, the PATCH, the
//! setup's defaults): one forgotten copy lost the value on a restart or kept
//! it from the screen, and nothing said so. Now a setting the settings screen
//! changes is a row here, a row of the setup table in async-setup.sh, a field
//! of the form and its words.

use crate::ai_backends::AiAssignments;
use crate::audit::AuditLevel;
use crate::config::{AiEndpoint, BackendConfig, BackendType};
use crate::external_services::ExternalServices;
use crate::language::Language;
use crate::llm_bundles::ModelBundle;
use crate::tool_policy::ToolPolicy;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::HashMap;

/// What is wrong with a value, as a code the screens translate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum Invalid {
    /// A number below `min`.
    AtLeast { min: u64 },
    /// A number outside `min..=max`.
    Between { min: u64, max: u64 },
    /// Empty where a value is needed.
    Required,
    /// A path that does not start with `/`.
    NotAbsolute,
    /// Not what the setting holds (a JSON value of another shape).
    Malformed,
    /// A second backend at `/`.
    OneRootMount,
    /// An ACL entry that is neither a uid nor `*`.
    NotAUid,
    /// Read when the server starts; the setup sets it.
    SetAtSetup,
    /// A GPU group a YuE2-Turbo row shares with another service: Turbo
    /// keeps its weights on the device and cannot let them go for the other.
    GroupOfItsOwn,
    /// An id a row or another bundle already has.
    IdTaken,
    /// A bundle's member that is not an LLM row of the endpoint table with
    /// a model.
    NotAnLlmRow,
    /// An `http://` address of another machine, which the token and the users' data
    /// would cross in the clear, without `ai_router_allow_plaintext`.
    PlaintextOffMachine,
}

/// One value that is wrong: the setting, and inside it the place of the
/// value (`backends.1.path`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct SettingError {
    pub field: String,
    #[serde(flatten)]
    pub invalid: Invalid,
}

impl SettingError {
    pub fn new(field: impl Into<String>, invalid: Invalid) -> Self {
        Self { field: field.into(), invalid }
    }
}

/// What kind of setting a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The public shell configuration carries it: the page needs it before
    /// anyone signs in, and a share's visitor too.
    Public,
    /// The setup page, which answers before anyone signs in, does not show
    /// it ([`SettingValue::redacted`]), and a blank one in the setup form
    /// keeps the one configured.
    Secret,
    /// Read when the server starts: the setup sets it, the settings screen
    /// does not.
    Boot,
    /// A row of AI-Router's, which the harness reads through `Settings`
    /// because it takes the value there (`router/src/turns/settings.rs` fills
    /// them from the router's own `[turns]` and its tables). This app never
    /// sets one: the environment is not read for it, the setup has no
    /// variable for it, the screens do not show it. (A test of the harness's
    /// loop in this crate sets them through a layer, as the router's turns
    /// do.)
    /// It moves out with the harness (ai-router-2026-11-01.md D2).
    Carried,
    /// A value of the environment that does not read stops the start, where
    /// for the others it is a warning: a typo in the authentication switch
    /// must not be read as "no authentication" (PA-15).
    Strict,
}

/// A row of the table, for code that goes over all of them.
#[derive(Debug, Clone, Copy)]
pub struct Setting {
    pub key: &'static str,
    pub env: &'static str,
    pub kinds: &'static [Kind],
}

impl Setting {
    pub fn is(&self, kind: Kind) -> bool {
        self.kinds.contains(&kind)
    }

    pub fn named(key: &str) -> Option<&'static Setting> {
        SETTINGS.iter().find(|setting| setting.key == key)
    }
}

/// A type a setting can have.
pub trait SettingValue: Clone + PartialEq + Serialize + DeserializeOwned {
    /// The value an environment variable's text spells, or what it should
    /// spell.
    fn from_env_text(text: &str) -> Result<Self, &'static str>;

    /// The value a row of the settings database holds (JSON).
    fn from_stored(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|error| error.to_string())
    }

    /// The value as the rest of the backend reads it (trimmed, filled in),
    /// whichever source gave it.
    fn normalized(self) -> Self {
        self
    }

    /// What the public shell configuration shows of a public row.
    fn public_view(&self) -> Self {
        self.clone()
    }

    /// What the setup page shows of a secret row.
    fn redacted(&self) -> Self {
        self.clone()
    }

    /// A secret row the setup form sent back blank: the configured value.
    fn or_configured(self, _configured: &Self) -> Self {
        self
    }
}

impl SettingValue for bool {
    fn from_env_text(text: &str) -> Result<Self, &'static str> {
        crate::env::parse_bool(text).ok_or("true or false")
    }
}

macro_rules! whole_numbers {
    ($($ty:ty),*) => {$(
        impl SettingValue for $ty {
            fn from_env_text(text: &str) -> Result<Self, &'static str> {
                text.trim().parse().map_err(|_| "a whole number")
            }
        }
    )*};
}
whole_numbers!(u8, u16, u32, u64);

impl SettingValue for String {
    fn from_env_text(text: &str) -> Result<Self, &'static str> {
        Ok(text.trim().to_string())
    }

    fn redacted(&self) -> Self {
        String::new()
    }

    fn or_configured(self, configured: &Self) -> Self {
        if self.trim().is_empty() {
            configured.clone()
        } else {
            self
        }
    }
}

impl SettingValue for Language {
    fn from_env_text(text: &str) -> Result<Self, &'static str> {
        Language::from_tag(text).ok_or("ja or en")
    }
}

impl SettingValue for AuditLevel {
    fn from_env_text(text: &str) -> Result<Self, &'static str> {
        match text.trim().to_ascii_lowercase().as_str() {
            "off" => Ok(AuditLevel::Off),
            "write" => Ok(AuditLevel::Write),
            "all" => Ok(AuditLevel::All),
            _ => Err("off, write or all"),
        }
    }
}

/// A list of names: the AI services an admin left out of the endpoint table.
impl SettingValue for Vec<String> {
    fn from_env_text(text: &str) -> Result<Self, &'static str> {
        Ok(text.split(|ch: char| ch.is_whitespace() || ch == ',').map(str::to_string).collect::<Vec<_>>().normalized())
    }

    /// Trimmed, lower-case, no blank, no repeat.
    fn normalized(self) -> Self {
        let mut names: Vec<String> = Vec::new();
        for name in self.into_iter().map(|name| name.trim().to_lowercase()).filter(|name| !name.is_empty()) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }
}

impl SettingValue for Vec<BackendConfig> {
    fn from_env_text(text: &str) -> Result<Self, &'static str> {
        serde_json::from_str(text).map_err(|_| "a JSON array of backends")
    }

    /// The Google Drive client secret and refresh token are taken out.
    fn redacted(&self) -> Self {
        self.iter()
            .cloned()
            .map(|mut backend| {
                backend.google_client_secret = None;
                backend.google_refresh_token = None;
                backend
            })
            .collect()
    }

    /// A backend of the same name keeps its Google Drive secrets.
    fn or_configured(self, configured: &Self) -> Self {
        let blank = |value: &Option<String>| value.as_deref().is_none_or(|value| value.trim().is_empty());
        self.into_iter()
            .map(|mut backend| {
                if let Some(previous) = configured.iter().find(|previous| previous.name == backend.name) {
                    if blank(&backend.google_client_secret) {
                        backend.google_client_secret = previous.google_client_secret.clone();
                    }
                    if blank(&backend.google_refresh_token) {
                        backend.google_refresh_token = previous.google_refresh_token.clone();
                    }
                }
                backend
            })
            .collect()
    }
}

impl SettingValue for Vec<AiEndpoint> {
    /// Row by row: a malformed row costs that row (PA-115).
    fn from_env_text(text: &str) -> Result<Self, &'static str> {
        Ok(crate::config::parse_ai_endpoints(text))
    }

    fn from_stored(json: &str) -> Result<Self, String> {
        Ok(crate::config::parse_ai_endpoints(json))
    }

    fn normalized(self) -> Self {
        crate::config::normalize_ai_endpoints(self)
    }

    /// The keys of the OpenAI-compatible rows are taken out. A row that has
    /// one shows it empty, for the setup page to say it is set.
    fn redacted(&self) -> Self {
        self.iter()
            .cloned()
            .map(|mut endpoint| {
                if endpoint.api_key.is_some() {
                    endpoint.api_key = Some(String::new());
                }
                endpoint
            })
            .collect()
    }

    /// A row of the same id keeps its key.
    fn or_configured(self, configured: &Self) -> Self {
        self.into_iter()
            .map(|mut endpoint| {
                if endpoint.api_key.as_deref().is_none_or(|key| key.trim().is_empty()) {
                    if let Some(previous) =
                        endpoint.id.as_ref().and_then(|id| configured.iter().find(|previous| previous.id.as_ref() == Some(id)))
                    {
                        endpoint.api_key = previous.api_key.clone();
                    }
                }
                endpoint
            })
            .collect()
    }
}

impl SettingValue for Vec<ModelBundle> {
    fn from_env_text(text: &str) -> Result<Self, &'static str> {
        serde_json::from_str(text).map_err(|_| "a JSON array of bundles ({id, label, members})")
    }

    fn normalized(self) -> Self {
        crate::llm_bundles::normalize_model_bundles(self)
    }
}

impl SettingValue for ToolPolicy {
    fn from_env_text(text: &str) -> Result<Self, &'static str> {
        serde_json::from_str(text).map_err(|_| "a JSON object ({\"providers\": {name: bool}, \"tools\": {name: bool}})")
    }

    fn normalized(self) -> Self {
        ToolPolicy::normalized(self)
    }
}

impl SettingValue for AiAssignments {
    fn from_env_text(text: &str) -> Result<Self, &'static str> {
        serde_json::from_str(text).map_err(|_| "a JSON object of row ids by use (chat, caption, ...)")
    }

    fn normalized(self) -> Self {
        AiAssignments::normalized(self)
    }
}

impl SettingValue for ExternalServices {
    fn from_env_text(text: &str) -> Result<Self, &'static str> {
        serde_json::from_str(text).map_err(|_| "a JSON object of the external services")
    }

    fn normalized(self) -> Self {
        self.trimmed()
    }

    /// The geocoder's URL is the backend's alone (SR-85).
    fn public_view(&self) -> Self {
        self.for_the_browser()
    }
}

/// The check of a row that takes any value of its type.
fn any<T>(_: &T) -> Result<(), Invalid> {
    Ok(())
}

fn at_least(value: u64, min: u64) -> Result<(), Invalid> {
    if value >= min {
        Ok(())
    } else {
        Err(Invalid::AtLeast { min })
    }
}

fn between(value: u64, min: u64, max: u64) -> Result<(), Invalid> {
    if (min..=max).contains(&value) {
        Ok(())
    } else {
        Err(Invalid::Between { min, max })
    }
}

fn required(value: &str) -> Result<(), Invalid> {
    if value.trim().is_empty() {
        Err(Invalid::Required)
    } else {
        Ok(())
    }
}

/// Empty, or an `http://` or `https://` address.
fn http_url_or_empty(value: &str) -> Result<(), Invalid> {
    let value = value.trim();
    let scheme_is = |scheme: &str| value.len() > scheme.len() && value[..scheme.len()].eq_ignore_ascii_case(scheme);
    if value.is_empty() || scheme_is("http://") || scheme_is("https://") {
        Ok(())
    } else {
        Err(Invalid::Malformed)
    }
}

/// Whether `value` is an `http://` address whose host is not this machine (the loopback or
/// `localhost`): what the token and the users' data would cross in the clear.
fn router_url_is_plaintext_off_machine(value: &str) -> bool {
    let value = value.trim();
    let Ok(url) = url::Url::parse(value) else { return false };
    if url.scheme() != "http" {
        return false;
    }
    match url.host() {
        Some(url::Host::Ipv4(ip)) => !ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => !ip.is_loopback(),
        Some(url::Host::Domain(name)) => !name.eq_ignore_ascii_case("localhost"),
        None => false,
    }
}

fn absolute(value: &str) -> Result<(), Invalid> {
    required(value)?;
    if value.starts_with('/') {
        Ok(())
    } else {
        Err(Invalid::NotAbsolute)
    }
}

/// `value` when its row's check takes it; otherwise a warning that names
/// where it came from, and nothing.
fn checked<T>(key: &str, from: &str, value: T, check: fn(&T) -> Result<(), Invalid>) -> Option<T> {
    match check(&value) {
        Ok(()) => Some(value),
        Err(invalid) => {
            tracing::warn!(setting = key, from, ?invalid, "a setting's value is not one it takes; read as unset");
            None
        }
    }
}

macro_rules! settings {
    ($(
        $(#[doc = $doc:literal])*
        $key:ident: $ty:ty = $default:expr, env($env:literal), [$($kind:ident),*] $(, check($check:expr))?;
    )*) => {
        /// The settings as they apply: a value for each.
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
        pub struct Settings {
            $( $(#[doc = $doc])* pub $key: $ty, )*
        }

        impl Default for Settings {
            fn default() -> Self {
                Self { $( $key: $default, )* }
            }
        }

        /// Some of the settings: what one source sets.
        #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct SettingsLayer {
            $(
                #[serde(default, skip_serializing_if = "Option::is_none")]
                pub $key: Option<$ty>,
            )*
        }

        /// Every row: its key, its variable and its kinds.
        pub const SETTINGS: &[Setting] = &[
            $( Setting { key: stringify!($key), env: $env, kinds: &[$(Kind::$kind),*] }, )*
        ];

        impl SettingsLayer {
            /// These, with `top`'s values where it has them.
            pub fn overlay(mut self, top: SettingsLayer) -> Self {
                $( if top.$key.is_some() { self.$key = top.$key; } )*
                self
            }

            /// The values: these, and the defaults for the rest.
            pub fn resolve(&self) -> Settings {
                let defaults = Settings::default();
                Settings { $( $key: self.$key.clone().unwrap_or(defaults.$key), )* }
            }

            /// The keys this sets.
            pub fn keys(&self) -> Vec<&'static str> {
                let mut keys = Vec::new();
                $( if self.$key.is_some() { keys.push(stringify!($key)); } )*
                keys
            }

            pub fn is_empty(&self) -> bool {
                self.keys().is_empty()
            }

            /// The keys `top` sets to something other than these hold
            /// (names only: values can be secrets).
            pub fn replaced_by(&self, top: &SettingsLayer) -> Vec<&'static str> {
                let mut keys = Vec::new();
                $(
                    if let (Some(mine), Some(theirs)) = (&self.$key, &top.$key) {
                        if mine != theirs { keys.push(stringify!($key)); }
                    }
                )*
                keys
            }

            /// Each value as the rest of the backend reads it (a PATCH, a
            /// setup form: the environment and the saved rows are read so).
            pub fn normalized(mut self) -> Self {
                $( self.$key = self.$key.map(SettingValue::normalized); )*
                self
            }

            /// The secret rows left blank take `configured`'s values.
            pub fn or_configured(mut self, configured: &Settings) -> Self {
                $(
                    if Setting::named(stringify!($key)).is_some_and(|setting| setting.is(Kind::Secret)) {
                        self.$key = self.$key.map(|value| SettingValue::or_configured(value, &configured.$key));
                    }
                )*
                self
            }

            /// What `read` (one variable's text) sets. A value that does
            /// not read as its type, or that its check refuses, is left
            /// unset with a warning; on a [`Kind::Strict`] row it is the
            /// error.
            fn read_env(read: &dyn Fn(&str) -> Option<String>) -> Result<Self, String> {
                let mut layer = Self::default();
                $(
                    if Setting::named(stringify!($key)).is_some_and(|setting| setting.is(Kind::Carried)) {
                        // Not this app's to set.
                    } else if let Some(text) = read($env).filter(|text| !text.trim().is_empty()) {
                        match <$ty as SettingValue>::from_env_text(&text) {
                            Ok(value) => {
                                let check: fn(&$ty) -> Result<(), Invalid> = settings!(@check $($check)?);
                                layer.$key = checked(stringify!($key), $env, value.normalized(), check);
                            }
                            Err(expected) => {
                                if Setting::named(stringify!($key)).is_some_and(|setting| setting.is(Kind::Strict)) {
                                    return Err(format!("{}={text:?} is not {expected}", $env));
                                }
                                crate::env::warn_unreadable($env, &text, expected);
                            }
                        }
                    }
                )*
                Ok(layer)
            }

            /// The rows of the settings database: each key with its value
            /// as JSON, or `None` where this does not set it.
            pub fn to_rows(&self) -> Vec<(&'static str, Option<String>)> {
                vec![
                    $(
                        (
                            stringify!($key),
                            self.$key.as_ref().and_then(|value| serde_json::to_string(value).ok()),
                        ),
                    )*
                ]
            }

            /// The layer the rows of the settings database hold. A row that
            /// is not a value of its setting is left out with a warning.
            pub fn from_rows(rows: &HashMap<String, String>) -> Self {
                let mut layer = Self::default();
                $(
                    if let Some(json) = rows.get(stringify!($key)) {
                        match <$ty as SettingValue>::from_stored(json) {
                            Ok(value) => {
                                let check: fn(&$ty) -> Result<(), Invalid> = settings!(@check $($check)?);
                                layer.$key = checked(stringify!($key), "the settings database", value.normalized(), check);
                            }
                            Err(error) => tracing::warn!(setting = stringify!($key), %error, "a saved setting does not read; left out"),
                        }
                    }
                )*
                layer
            }
        }

        impl Settings {
            /// The keys whose values differ from `other`'s.
            pub fn changed_from(&self, other: &Settings) -> Vec<&'static str> {
                let mut keys = Vec::new();
                $( if self.$key != other.$key { keys.push(stringify!($key)); } )*
                keys
            }

            /// These, with the public rows as the public shell
            /// configuration shows them.
            fn public_values(&self) -> Settings {
                let mut shown = self.clone();
                $(
                    if Setting::named(stringify!($key)).is_some_and(|setting| setting.is(Kind::Public)) {
                        shown.$key = SettingValue::public_view(&self.$key);
                    }
                )*
                shown
            }

            /// These, with the secret rows as the setup page shows them.
            pub fn redacted(&self) -> Settings {
                let mut shown = self.clone();
                $(
                    if Setting::named(stringify!($key)).is_some_and(|setting| setting.is(Kind::Secret)) {
                        shown.$key = SettingValue::redacted(&self.$key);
                    }
                )*
                shown
            }

            /// The secret rows that hold something [`Self::redacted`] takes
            /// out, for the setup page to say "configured".
            pub fn configured_secrets(&self) -> Vec<&'static str> {
                let shown = self.redacted();
                let mut keys = Vec::new();
                $( if shown.$key != self.$key { keys.push(stringify!($key)); } )*
                keys
            }

            /// Each row's own check.
            fn check_rows(&self, errors: &mut Vec<SettingError>) {
                $(
                    let check: fn(&$ty) -> Result<(), Invalid> = settings!(@check $($check)?);
                    if let Err(invalid) = check(&self.$key) {
                        errors.push(SettingError::new(stringify!($key), invalid));
                    }
                )*
            }
        }
    };
    (@check $check:expr) => { $check };
    (@check) => { any };
}

settings! {
    /// Where the files are mounted.
    mount_point: String = "/mnt/rag".to_string(), env("FS_MOUNT_POINT"), [Boot], check(|value| absolute(value));
    /// The port of the API (inside the container).
    api_port: u16 = 3000, env("FS_API_PORT"), [Boot], check(|value| at_least(u64::from(*value), 1));
    /// Sign-in with OIDC. Off is the development mode: every request is the
    /// operator (`FS_NO_AUTH_UID`).
    auth_enabled: bool = false, env("FS_AUTH_ENABLED"), [Strict];
    allow_sharing: bool = true, env("FS_ALLOW_SHARING"), [Public];
    allow_publishing: bool = true, env("FS_ALLOW_PUBLISHING"), [Public];
    photo_explorer_enabled: bool = true, env("FS_PHOTO_EXPLORER_ENABLED"), [Public];
    photo_face_detection_enabled: bool = true, env("PHOTO_FACE_DETECTION_ENABLED"), [];
    photo_derivative_generation_enabled: bool = true, env("PHOTO_DERIVATIVE_GENERATION_ENABLED"), [Public];
    photo_heic_high_quality_enabled: bool = true, env("PHOTO_HEIC_HIGH_QUALITY_ENABLED"), [Public];
    photo_similarity_detection_enabled: bool = true, env("PHOTO_SIMILARITY_DETECTION_ENABLED"), [];
    photo_semantic_search_enabled: bool = true, env("PHOTO_SEMANTIC_SEARCH_ENABLED"), [];
    photo_video_analysis_enabled: bool = true, env("PHOTO_VIDEO_ANALYSIS_ENABLED"), [];
    media_conversion_enabled: bool = true, env("FS_MEDIA_CONVERSION_ENABLED"), [Public];
    image_upscale_enabled: bool = true, env("FS_IMAGE_UPSCALE_ENABLED"), [Public];
    /// The separation into stems (UVR's models), and so the dub, which
    /// takes its instrumental from it. Off, neither is offered while a
    /// separation row answers (`user_jobs::separation_offered`).
    audio_separation_enabled: bool = true, env("FS_AUDIO_SEPARATION_ENABLED"), [];
    /// Whether users may switch the chat composer to "full access"
    /// (chat-agent-upgrade-2026-09-20.md).
    ai_chat_full_access_enabled: bool = true, env("FS_AI_CHAT_FULL_ACCESS_ENABLED"), [Public];
    /// `run_code`: model-written Python in a throwaway container
    /// (chat-code-execution-2026-09-24.md). Off unless an admin turns it on.
    code_sandbox_enabled: bool = false, env("FS_CODE_SANDBOX_ENABLED"), [Carried];
    /// Each user's own instructions to the chat, put into every turn's
    /// system prompt below the rules (chat-features-2026-10-22.md D).
    ai_chat_custom_instructions_enabled: bool = true, env("FS_AI_CHAT_CUSTOM_INSTRUCTIONS_ENABLED"), [];
    /// The chat's `http_request` (chat-features-2026-10-22.md O): off until
    /// an admin turns it on. Anything but a plain read, and a read after the
    /// conversation has read something, waits for a click.
    ai_chat_http_request_enabled: bool = false, env("FS_AI_CHAT_HTTP_REQUEST_ENABLED"), [Carried];
    /// The hosts a read by `http_request` may go to without a click after
    /// the conversation has read something (names separated by commas or
    /// spaces; `*.example.com` for the names below it).
    ai_chat_http_allow_hosts: String = String::new(), env("FS_AI_CHAT_HTTP_ALLOW_HOSTS"), [Carried];
    ai_processing_enabled: bool = true, env("FS_AI_PROCESSING_ENABLED"), [Public];
    image_ai_processing_enabled: bool = true, env("FS_IMAGE_AI_PROCESSING_ENABLED"), [];
    yomitoku_ocr_enabled: bool = true, env("FS_YOMITOKU_OCR_ENABLED"), [];
    whisper_transcription_enabled: bool = true, env("FS_WHISPER_TRANSCRIPTION_ENABLED"), [];
    /// Which operations of the mount are written to the audit log.
    audit_level: AuditLevel = AuditLevel::default(), env("FS_AUDIT_LEVEL"), [];
    /// Where YomiToku runs: `auto`, `cpu` or `cuda:<n>`.
    ai_ocr_device: String = "auto".to_string(), env("AI_OCR_DEVICE"), [], check(|value| required(value));
    ai_index_max_image_pixels: u64 = 1_572_864, env("AI_INDEX_MAX_IMAGE_PIXELS"), [], check(|value| at_least(*value, 1));
    ai_index_video_frame_interval_seconds: u64 = 60, env("AI_INDEX_VIDEO_FRAME_INTERVAL_SECONDS"), [], check(|value| at_least(*value, 1));
    ai_index_batch_size: u64 = 128, env("AI_INDEX_BATCH_SIZE"), [], check(|value| at_least(*value, 1));
    /// The longest recording (minutes) that is split into stems: a longer one
    /// is refused when the job is asked for (chat-features-2026-10-22.md U).
    separation_max_minutes: u64 = 30, env("SEPARATION_MAX_MINUTES"), [], check(|value| at_least(*value, 1));
    /// What one user's files of the chat may come to in all: what they
    /// attached or a tool made for a conversation, and the recordings waiting
    /// to be sent (security-leftovers-fixes-2026-10-30.md 46b). 0 turns the
    /// limit off.
    ai_chat_files_max_bytes_per_user: u64 = 20 * 1024 * 1024 * 1024, env("AI_CHAT_FILES_MAX_BYTES_PER_USER"), [];
    /// How many chat turns run at once, in all (ai-router-2026-11-01.md A3):
    /// a turn started past it is refused with `chat_busy`. A turn is the
    /// whole of an answer, including a conversation's own turns and a
    /// request that names no conversation. 0 turns the limit off.
    ai_chat_max_turns: u64 = 16, env("AI_CHAT_MAX_TURNS"), [];
    /// How many chat turns one user runs at once (refused with `chat_busy`
    /// past it). 0 turns the limit off.
    ai_chat_max_turns_per_user: u64 = 3, env("AI_CHAT_MAX_TURNS_PER_USER"), [];
    /// How long a call waits for a free slot of a model row (the row's
    /// `max_parallel`) before it fails. The slots go to the users in turn
    /// (`llm_slots`), so a user with many calls does not hold up the rest.
    ai_llm_slot_wait_seconds: u64 = 600, env("AI_LLM_SLOT_WAIT_SECONDS"), [Carried], check(|value| at_least(*value, 1));
    /// How many read tools one reply of the model runs at once (ai-router-2026-11-01.md
    /// A4): the calls that come in a row and only read (the tools of the
    /// class `Read`, not the media tools) start together and their results
    /// reach the model in the order they were called. Any other call ends
    /// the run, and one that asks for a click is not in it. 1 runs them one
    /// by one.
    ai_chat_max_parallel_reads: u64 = 4, env("AI_CHAT_MAX_PARALLEL_READS"), [Carried], check(|value| between(*value, 1, 16));
    /// How many sub-agents one `task` call runs at once, and so how many
    /// `tasks` it may name.
    ai_chat_max_parallel_subagents: u64 = 4, env("AI_CHAT_MAX_PARALLEL_SUBAGENTS"), [Carried], check(|value| between(*value, 1, 8));
    /// What one user's jobs may hold for download at once: the outputs of the
    /// ones that finished and the room the running ones were admitted for.
    /// They go when downloaded or after a day. 0 turns the limit off.
    user_job_downloads_max_bytes_per_user: u64 = 10 * 1024 * 1024 * 1024, env("USER_JOB_DOWNLOADS_MAX_BYTES_PER_USER"), [];
    /// The AI services: where each listens and which resource (group) it
    /// occupies; a model row per model of the chat and the captions.
    /// An AI service is there to take work when the table has a row for it
    /// (AR-40): an empty table is a deployment with none.
    ai_endpoints: Vec<AiEndpoint> = Vec::new(), env("AI_ENDPOINTS"), [Carried, Secret];
    /// Where AI-Router is, the server the AI features are asked of
    /// (ai-router-2026-11-01.md C1): empty is none. What the app offers of the
    /// AI follows the router's answer to what its token may use
    /// (`GET /v1/capabilities`): with none set, or none that answers, the
    /// files go on and the AI features are not offered.
    ai_router_url: String = String::new(), env("AI_ROUTER_URL"), [], check(|value| http_url_or_empty(value));
    /// The token the app asks AI-Router with (`air_...`). What the token may
    /// use is the router's to say, and to change.
    ai_router_token: String = String::new(), env("AI_ROUTER_TOKEN"), [Secret];
    /// The token the index workers ask AI-Router with (`air_...`): one of its own, that may use only what the
    /// indexing calls (the models, the embeddings, the captions, the OCR, the faces, the CLIP and Whisper) and none
    /// of the router's tools. A worker is a process of the least-trusted uid that reads the files; the token of
    /// the chat is more than it needs (ai-router-security-review-2026-11-01.md RS-12). Empty: the workers ask
    /// no router, and the index waits; they never fall back to `ai_router_token`, which may use the chat's
    /// tools and the MCP servers (ai-router-finishing-2026-11-01.md).
    ai_router_worker_token: String = String::new(), env("AI_ROUTER_WORKER_TOKEN"), [Secret];
    /// Whether `ai_router_url` may be an `http://` address of another machine. Not by
    /// default: the token (`air_...`) and what the users send the AI would cross the
    /// network unencrypted. For a closed network the operator trusts; a loopback
    /// address needs no such word (ai-router-security-review-2026-11-01.md RS-10).
    ai_router_allow_plaintext: bool = false, env("AI_ROUTER_ALLOW_PLAINTEXT"), [];
    /// Which LLM rows of `ai_endpoints` each use may run on, by row id: the
    /// chat's default, the captions, the subtitles' translation. Unset uses
    /// take their default row (`ai_backends::AiAssignments`).
    ai_assignments: AiAssignments = AiAssignments::default(), env("AI_ASSIGNMENTS"), [];
    /// Rows of `ai_endpoints` the admin declares to be one model, each under
    /// a name (`llm_bundles`): the chat's model menu and the assignments'
    /// chat can name a bundle where they name a row, and a turn runs on the
    /// member that is up and has a free slot. A bundle's id is not a row's.
    ai_model_bundles: Vec<ModelBundle> = Vec::new(), env("AI_MODEL_BUNDLES"), [Carried];
    /// Which tools the chat may offer, by provider (`builtin:files`,
    /// `builtin:web`, `mcp:<server>`) and by tool; the tool's own switch
    /// beats its provider's (`tool_policy`). Not named = on. It only takes
    /// tools out: the switches of the tools and an MCP server's `denyTools`
    /// still decide first. The settings screen does not show it.
    ai_tool_policy: ToolPolicy = ToolPolicy::default(), env("AI_TOOL_POLICY"), [];
    /// The third-party hosts the web UI may contact, and the backend's
    /// reverse geocoder.
    external_services: ExternalServices = ExternalServices::default(), env("FS_EXTERNAL_SERVICES"), [Public];
    photo_preview_max_edge: u32 = 1280, env("PHOTO_PREVIEW_MAX_EDGE"), [];
    photo_preview_webp_quality: u8 = 80, env("PHOTO_PREVIEW_WEBP_QUALITY"), [], check(|value| between(u64::from(*value), 1, 100));
    /// The video preview's CRF, on libvpx-vp9's scale: larger is smaller and
    /// blurrier.
    photo_preview_video_crf: u8 = 63, env("PHOTO_PREVIEW_VIDEO_CRF"), [], check(|value| between(u64::from(*value), 0, 63));
    default_language: Language = Language::Ja, env("FS_DEFAULT_LANGUAGE"), [Public];
    instance_name: String = "RAG-System".to_string(), env("FS_INSTANCE_NAME"), [Public], check(|value| required(value));
    /// Empty = not configured (the OIDC rows).
    oidc_issuer_url: String = String::new(), env("FS_OIDC_ISSUER_URL"), [];
    oidc_client_id: String = String::new(), env("FS_OIDC_CLIENT_ID"), [];
    oidc_client_secret: String = String::new(), env("FS_OIDC_CLIENT_SECRET"), [Secret];
    oidc_redirect_url: String = String::new(), env("FS_OIDC_REDIRECT_URL"), [];
    /// The native store with its pools, and the mounts of host folders and
    /// Google Drive folders.
    backends: Vec<BackendConfig> = default_backends(), env("FS_BACKENDS"), [Secret];
}

/// The native store in the data directory, when no backend is set.
fn default_backends() -> Vec<BackendConfig> {
    vec![BackendConfig::native(&format!("{}/files", crate::data_dir::root().display()))]
}

impl Settings {
    /// What is wrong with these: each row's check, then what the rows say
    /// together (the backends, the sign-in).
    pub fn validate(&self) -> Vec<SettingError> {
        let mut errors = Vec::new();
        self.check_rows(&mut errors);
        check_backends(&self.backends, &mut errors);
        crate::config::check_ai_endpoints(&self.ai_endpoints, &mut errors);
        crate::llm_bundles::check_model_bundles(&self.ai_model_bundles, &self.ai_endpoints, &mut errors);
        crate::tool_policy::check_tool_policy(&self.ai_tool_policy, "ai_tool_policy", &mut errors);
        self.external_services.check("external_services", &mut errors);
        if router_url_is_plaintext_off_machine(&self.ai_router_url) && !self.ai_router_allow_plaintext {
            errors.push(SettingError::new("ai_router_url", Invalid::PlaintextOffMachine));
        }
        if self.auth_enabled {
            for (key, value) in [
                ("oidc_issuer_url", &self.oidc_issuer_url),
                ("oidc_client_id", &self.oidc_client_id),
                ("oidc_client_secret", &self.oidc_client_secret),
            ] {
                if value.trim().is_empty() {
                    errors.push(SettingError::new(key, Invalid::Required));
                }
            }
        }
        errors
    }

    /// The token a worker of the index asks AI-Router with: its own (`ai_router_worker_token`) and no other.
    /// Empty when there is none: the app's token is wider than the indexing needs and is not a fallback
    /// (ai-router-finishing-2026-11-01.md).
    pub fn worker_router_token(&self) -> &str {
        self.ai_router_worker_token.trim()
    }

    /// The settings as the index worker is given them (`/api/v1/worker/config`): the app's own AI-Router
    /// token is left out, since the worker is the least-trusted process that reads the files and asks with
    /// the token of its own.
    pub fn for_index_worker(&self) -> Self {
        Self { ai_router_token: String::new(), ..self.clone() }
    }

    /// The LLM rows, with what the assignments use each for. When the chat's
    /// default is a bundle (`chat_default_bundle`), no row is the default.
    pub fn llm_models(&self) -> Vec<crate::config::LlmModel> {
        let mut models = crate::config::llm_models(&self.ai_endpoints, &self.ai_assignments);
        if self.chat_default_bundle().is_some() {
            for model in &mut models {
                model.chat_default = false;
            }
        }
        models
    }

    /// The bundle the chat opens on, when the assignments' chat names one:
    /// an id no row has, of a bundle that still has a row.
    pub fn chat_default_bundle(&self) -> Option<&ModelBundle> {
        let id = self.ai_assignments.chat.as_deref()?;
        if self.ai_endpoints.iter().any(|row| row.id.as_deref() == Some(id)) {
            return None;
        }
        let models = crate::config::llm_models(&self.ai_endpoints, &self.ai_assignments);
        self.ai_model_bundles.iter().find(|bundle| bundle.id == id && !bundle.rows(&models).is_empty())
    }

    /// The rows of `family`, in the table's order: a service that is not
    /// assigned (speech, separation, the generators) runs on any of them
    /// (`row_choice` picks), and is off when there are none
    /// (ai-purpose-assignments-2026-10-26.md).
    pub fn family_rows(&self, family: crate::ai_services::Family) -> Vec<crate::config::AiEndpoint> {
        crate::config::endpoints_for_family(&self.ai_endpoints, family)
    }

    /// These, with each AI switch off where AI-Router's answer does not offer
    /// the kind of work it asks for: a service the token may not use takes no
    /// work, whatever its switch says (ai-router-2026-11-01.md C1). For the
    /// code that hands out work; the settings screen shows the switches as saved.
    pub fn in_effect(&self, offered: &crate::ai_services::Offered) -> Settings {
        use crate::ai_services::ServiceKind;
        let mut effective = self.clone();
        effective.yomitoku_ocr_enabled &= offered.has(ServiceKind::Ocr);
        effective.whisper_transcription_enabled &= offered.has(ServiceKind::Whisper);
        effective.photo_face_detection_enabled &= offered.has(ServiceKind::Faces);
        effective.photo_semantic_search_enabled &= offered.has(ServiceKind::Clip);
        effective.photo_similarity_detection_enabled &= offered.has(ServiceKind::Clip);
        effective
    }

    /// The public shell configuration: the [`Kind::Public`] rows.
    pub fn public(&self) -> serde_json::Map<String, serde_json::Value> {
        let serde_json::Value::Object(all) = serde_json::to_value(self.public_values()).unwrap_or_default() else {
            return serde_json::Map::new();
        };
        all.into_iter()
            .filter(|(key, _)| Setting::named(key).is_some_and(|setting| setting.is(Kind::Public)))
            .collect()
    }
}

fn check_backends(backends: &[BackendConfig], errors: &mut Vec<SettingError>) {
    let mut push = |field: String, invalid: Invalid| errors.push(SettingError::new(field, invalid));
    if backends.is_empty() {
        push("backends".into(), Invalid::Required);
        return;
    }
    if BackendConfig::root_mounts(backends) > 1 {
        push("backends".into(), Invalid::OneRootMount);
    }
    for (index, backend) in backends.iter().enumerate() {
        let at = |what: &str| format!("backends.{index}.{what}");
        let given = |value: &Option<String>| value.as_deref().is_some_and(|value| !value.trim().is_empty());
        match backend.backend_type {
            BackendType::Object => {
                let pools = backend.storage_pools.as_deref().unwrap_or_default();
                if pools.is_empty() {
                    push(at("storage_pools"), Invalid::Required);
                }
                for (pool_index, pool) in pools.iter().enumerate() {
                    if let Err(invalid) = absolute(&pool.path) {
                        push(at(&format!("storage_pools.{pool_index}.path")), invalid);
                    }
                    if let Err(invalid) = required(&pool.group) {
                        push(at(&format!("storage_pools.{pool_index}.group")), invalid);
                    }
                }
            }
            BackendType::Fs => {
                if let Err(invalid) = absolute(backend.path.as_deref().unwrap_or_default()) {
                    push(at("path"), invalid);
                }
            }
            BackendType::Gdrive => {
                for (what, value) in [
                    ("google_client_id", &backend.google_client_id),
                    ("google_client_secret", &backend.google_client_secret),
                    ("google_refresh_token", &backend.google_refresh_token),
                ] {
                    if !given(value) {
                        push(at(what), Invalid::Required);
                    }
                }
                if given(&backend.google_cache_dir) {
                    if let Err(invalid) = absolute(backend.google_cache_dir.as_deref().unwrap_or_default()) {
                        push(at("google_cache_dir"), invalid);
                    }
                }
                if let Some(Err(invalid)) = backend.google_cache_max_gb.map(|gb| at_least(gb, 1)) {
                    push(at("google_cache_max_gb"), invalid);
                }
            }
        }
        for principal in backend.acl.iter().flat_map(|acl| acl.keys()) {
            if principal != "*" && principal.parse::<u32>().is_err() {
                push(at("acl"), Invalid::NotAUid);
            }
        }
    }
}

/// The environment's settings in two parts: what the operator set, and
/// what async-setup.sh filled in with its own defaults (named in
/// `FS_ENV_DEFAULTED`). backend.env carries every setting with its default
/// written out, so laying all of it over the saved settings put the
/// defaults back over what the admin had saved on every restart (PA-16).
/// The defaults still fill what the saved settings do not have.
#[derive(Debug, Clone, Default)]
pub struct Environment {
    pub explicit: SettingsLayer,
    pub defaulted: SettingsLayer,
}

impl Environment {
    /// Read the variables once. An error is a [`Kind::Strict`] value that
    /// does not read: a reason not to start.
    pub fn read() -> Result<Self, String> {
        let defaulted = defaulted_names(crate::env::env_optional_string("FS_ENV_DEFAULTED").as_deref());
        Self::from(&|name| crate::env::env_raw(name), &defaulted)
    }

    fn from(read: &dyn Fn(&str) -> Option<String>, defaulted: &std::collections::HashSet<String>) -> Result<Self, String> {
        let explicit = SettingsLayer::read_env(&|name| read(name).filter(|_| !defaulted.contains(name)))?;
        let mut defaulted_layer = SettingsLayer::read_env(&|name| read(name).filter(|_| defaulted.contains(name)))?;
        // The data directory names the native store when nothing else does.
        if explicit.backends.is_none() && defaulted_layer.backends.is_none() {
            if let Some(dir) = read("RAG_DATA_DIR").map(|dir| dir.trim().trim_end_matches('/').to_string()).filter(|dir| !dir.is_empty()) {
                defaulted_layer.backends = Some(vec![BackendConfig::native(&format!("{dir}/files"))]);
            }
        }
        Ok(Self { explicit, defaulted: defaulted_layer })
    }

    /// Both parts, the operator's over the setup's.
    pub fn all(&self) -> SettingsLayer {
        self.defaulted.clone().overlay(self.explicit.clone())
    }

    /// The settings: the environment's, the `saved` rows over them, the
    /// defaults for the rest.
    pub fn resolve(&self, saved: &SettingsLayer) -> Settings {
        self.all().overlay(saved.clone()).resolve()
    }

    /// Whether the environment says where to mount, on which port and onto
    /// which storage: then it is the setup's, and laid over what was saved.
    pub fn is_complete(&self) -> bool {
        let all = self.all();
        all.mount_point.is_some() && all.api_port.is_some() && all.backends.as_ref().is_some_and(|backends| !backends.is_empty())
    }
}

/// The names `FS_ENV_DEFAULTED` lists, less the one switch that is never a
/// default: the setup's `FS_AUTH_ENABLED` is always the operator's. A value
/// saved from the settings screen must not stand in for it, or a screen that
/// turned authentication off would stay off through every setup, with none of
/// the setup's checks of the address it is served on (security-review-2026-10-10.md
/// SD-49).
fn defaulted_names(listed: Option<&str>) -> std::collections::HashSet<String> {
    listed
        .unwrap_or_default()
        .split_whitespace()
        .filter(|name| *name != "FS_AUTH_ENABLED")
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// The environment `values` with `defaulted` listed in `FS_ENV_DEFAULTED`.
    fn environment(values: &[(&str, &str)], defaulted: &[&str]) -> Result<Environment, String> {
        let values: HashMap<String, String> = values.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        Environment::from(&|name| values.get(name).cloned(), &defaulted_names(Some(&defaulted.join(" "))))
    }

    /// PA-15: the usual spellings of a boolean are read as one; a typo in
    /// FS_AUTH_ENABLED is an error, not no-auth mode; a typo elsewhere is
    /// ignored rather than read as false.
    #[test]
    fn booleans_are_read_strictly() {
        for (value, expected) in [("1", true), ("yes", true), ("True", true), (" on ", true), ("0", false), ("No", false), ("OFF", false)] {
            assert_eq!(bool::from_env_text(value), Ok(expected), "{value}");
        }
        assert_eq!(environment(&[("FS_AUTH_ENABLED", "1")], &[]).unwrap().all().auth_enabled, Some(true));
        assert_eq!(environment(&[("FS_AUTH_ENABLED", "")], &[]).unwrap().all().auth_enabled, None);
        assert!(environment(&[("FS_AUTH_ENABLED", "ture")], &[]).is_err());
        let all = environment(&[("FS_ALLOW_SHARING", "nope"), ("FS_ALLOW_PUBLISHING", "FALSE")], &[]).unwrap().all();
        assert_eq!((all.allow_sharing, all.allow_publishing), (None, Some(false)));
    }

    /// A value its row refuses is read as unset, from the environment and
    /// from the database alike.
    #[test]
    fn a_value_out_of_its_range_is_read_as_unset() {
        let all = environment(&[("PHOTO_PREVIEW_VIDEO_CRF", "80"), ("AI_INDEX_BATCH_SIZE", "0"), ("FS_DEFAULT_LANGUAGE", "en")], &[])
            .unwrap()
            .all();
        assert_eq!((all.photo_preview_video_crf, all.ai_index_batch_size), (None, None));
        assert_eq!(all.default_language, Some(Language::En));
        let rows = HashMap::from([
            ("photo_preview_webp_quality".to_string(), "0".to_string()),
            ("photo_preview_max_edge".to_string(), "1600".to_string()),
            ("instance_name".to_string(), "not json".to_string()),
        ]);
        let stored = SettingsLayer::from_rows(&rows);
        assert_eq!((stored.photo_preview_webp_quality, stored.photo_preview_max_edge), (None, Some(1600)));
        assert_eq!(stored.instance_name, None);
    }

    /// SD-49: whatever setup listed as a default, the authentication switch is
    /// read as the operator's, so it wins over the value saved from the screen.
    #[test]
    fn the_authentication_switch_is_never_a_default() {
        let defaulted = defaulted_names(Some("FS_ALLOW_SHARING FS_AUTH_ENABLED  FS_ALLOW_PUBLISHING"));
        assert!(!defaulted.contains("FS_AUTH_ENABLED"));
        assert!(defaulted.contains("FS_ALLOW_SHARING") && defaulted.contains("FS_ALLOW_PUBLISHING"));
        assert!(defaulted_names(None).is_empty());
        let stored = SettingsLayer { auth_enabled: Some(false), ..Default::default() };
        let env = environment(&[("FS_AUTH_ENABLED", "true")], &["FS_AUTH_ENABLED"]).unwrap();
        let merged = env.defaulted.clone().overlay(stored.clone()).overlay(env.explicit.clone());
        assert_eq!(merged.auth_enabled, Some(true));
        assert_eq!(stored.replaced_by(&env.explicit), ["auth_enabled"]);
    }

    /// PA-16: setup's defaults fill what the saved settings lack, but do not
    /// replace what the admin saved; a value the operator set still wins.
    #[test]
    fn defaults_fill_and_explicit_values_win() {
        let stored = SettingsLayer {
            external_services: Some(ExternalServices { enabled: false, ..Default::default() }),
            allow_sharing: Some(false),
            ..Default::default()
        };
        let env = environment(
            &[("FS_ALLOW_SHARING", "true"), ("FS_ALLOW_PUBLISHING", "true")],
            &["FS_ALLOW_PUBLISHING", "FS_ALLOW_SHARING"],
        )
        .unwrap();
        let explicit = environment(&[("FS_ALLOW_SHARING", "true")], &[]).unwrap().explicit;
        let merged = env.defaulted.clone().overlay(stored.clone()).overlay(explicit.clone()).resolve();
        assert!(!merged.external_services.enabled);
        assert!(merged.allow_publishing, "a default fills a gap");
        assert!(merged.allow_sharing, "the operator's value wins");
        assert_eq!(stored.replaced_by(&explicit), ["allow_sharing"]);
    }

    #[test]
    fn the_data_directory_names_the_native_store_when_no_backend_is_set() {
        let env = environment(&[("RAG_DATA_DIR", "/srv/rag-data/"), ("FS_MOUNT_POINT", "/mnt/rag"), ("FS_API_PORT", "3000")], &[]).unwrap();
        let backends = env.all().backends.unwrap();
        assert_eq!(backends.len(), 1);
        assert_eq!(backends[0].storage_pools.as_ref().unwrap()[0].path, "/srv/rag-data/files");
        assert!(env.is_complete());
        assert!(!environment(&[("FS_MOUNT_POINT", "/mnt/rag")], &[]).unwrap().is_complete());
    }

    /// The rows go into the database as JSON and come back the same.
    #[test]
    fn a_layer_survives_the_database() {
        let layer = SettingsLayer {
            allow_sharing: Some(false),
            audit_level: Some(AuditLevel::All),
            default_language: Some(Language::En),
            photo_preview_video_crf: Some(40),
            oidc_client_secret: Some("s3cret".to_string()),
            backends: Some(vec![BackendConfig::native("/srv/a")]),
            ..Default::default()
        };
        let rows: HashMap<String, String> =
            layer.to_rows().into_iter().filter_map(|(key, value)| Some((key.to_string(), value?))).collect();
        assert_eq!(rows.len(), 6);
        assert_eq!(rows["audit_level"], "\"all\"");
        assert_eq!(SettingsLayer::from_rows(&rows), layer);
    }

    /// What the setup page shows before anyone signs in, and what a blank
    /// secret in its form keeps.
    #[test]
    fn secrets_are_not_shown_and_a_blank_one_keeps_the_configured() {
        let mut drive = BackendConfig::native("/srv/a");
        drive.name = "drive".into();
        drive.backend_type = BackendType::Gdrive;
        drive.google_client_secret = Some("client-secret".into());
        drive.google_refresh_token = Some("refresh".into());
        let cloud: AiEndpoint = serde_json::from_value(serde_json::json!({
            "service": "openai", "url": "https://api.example.org/v1", "group": "cloud",
            "model": "m", "id": "llm-cloud", "api_key": "sk-configured"
        }))
        .unwrap();
        let configured = Settings {
            oidc_client_secret: "oidc".into(),
            ai_router_token: "air_configured".into(),
            backends: vec![drive.clone()],
            ai_endpoints: vec![cloud.clone()],
            ..Settings::default()
        };
        let shown = configured.redacted();
        assert_eq!(shown.oidc_client_secret, "");
        assert_eq!(shown.ai_router_token, "");
        assert_eq!(shown.backends[0].google_client_secret, None);
        assert_eq!(shown.backends[0].google_refresh_token, None);
        assert_eq!(shown.ai_endpoints[0].api_key.as_deref(), Some(""));
        assert_eq!(configured.configured_secrets(), ["ai_endpoints", "ai_router_token", "oidc_client_secret", "backends"]);
        let mut blank = drive.clone();
        blank.google_client_secret = Some(" ".into());
        blank.google_refresh_token = None;
        let mut new_row = cloud.clone();
        new_row.id = Some("llm-other".into());
        new_row.api_key = None;
        let form = SettingsLayer {
            oidc_client_secret: Some(String::new()),
            ai_router_token: Some(String::new()),
            backends: Some(vec![blank]),
            ai_endpoints: Some(vec![AiEndpoint { api_key: Some(String::new()), ..cloud }, new_row]),
            ..Default::default()
        };
        let kept = form.or_configured(&configured);
        assert_eq!(kept.oidc_client_secret.as_deref(), Some("oidc"));
        assert_eq!(kept.ai_router_token.as_deref(), Some("air_configured"));
        assert_eq!(kept.backends.unwrap()[0].google_refresh_token.as_deref(), Some("refresh"));
        let endpoints = kept.ai_endpoints.unwrap();
        assert_eq!(endpoints[0].api_key.as_deref(), Some("sk-configured"));
        assert_eq!(endpoints[1].api_key, None);
    }

    #[test]
    fn validate_names_each_wrong_value() {
        assert_eq!(Settings::default().validate(), []);
        let mut settings = Settings {
            auth_enabled: true,
            oidc_issuer_url: "https://id".into(),
            ai_index_batch_size: 0,
            photo_preview_video_crf: 64,
            mount_point: "mnt".into(),
            ..Settings::default()
        };
        let mut second_root = BackendConfig::native("relative");
        second_root.storage_pools.as_mut().unwrap()[0].group = String::new();
        settings.backends.push(second_root);
        let errors: BTreeMap<String, Invalid> =
            settings.validate().into_iter().map(|error| (error.field, error.invalid)).collect();
        assert_eq!(errors["mount_point"], Invalid::NotAbsolute);
        assert_eq!(errors["ai_index_batch_size"], Invalid::AtLeast { min: 1 });
        assert_eq!(errors["photo_preview_video_crf"], Invalid::Between { min: 0, max: 63 });
        assert_eq!(errors["oidc_client_id"], Invalid::Required);
        assert_eq!(errors["oidc_client_secret"], Invalid::Required);
        assert!(!errors.contains_key("oidc_issuer_url"));
        assert_eq!(errors["backends"], Invalid::OneRootMount);
        assert_eq!(errors["backends.1.storage_pools.0.path"], Invalid::NotAbsolute);
        assert_eq!(errors["backends.1.storage_pools.0.group"], Invalid::Required);
        let json = serde_json::to_value(SettingError::new("ai_index_batch_size", Invalid::AtLeast { min: 1 })).unwrap();
        assert_eq!(json, serde_json::json!({"field": "ai_index_batch_size", "code": "at_least", "min": 1}));
    }

    /// ai-router-2026-11-01.md A4: how many reads and how many sub-agents run
    /// at once start at 4, and stay between 1 and what the loop holds.
    #[test]
    fn the_parallel_limits_of_the_chat_are_checked() {
        let defaults = Settings::default();
        assert_eq!((defaults.ai_chat_max_parallel_reads, defaults.ai_chat_max_parallel_subagents), (4, 4));
        let wrong = Settings { ai_chat_max_parallel_reads: 17, ai_chat_max_parallel_subagents: 9, ..Settings::default() };
        let errors: BTreeMap<String, Invalid> = wrong.validate().into_iter().map(|error| (error.field, error.invalid)).collect();
        assert_eq!(errors["ai_chat_max_parallel_reads"], Invalid::Between { min: 1, max: 16 });
        assert_eq!(errors["ai_chat_max_parallel_subagents"], Invalid::Between { min: 1, max: 8 });
        let none = Settings { ai_chat_max_parallel_reads: 0, ai_chat_max_parallel_subagents: 0, ..Settings::default() };
        assert_eq!(none.validate().len(), 2);
        let edges = Settings { ai_chat_max_parallel_reads: 1, ai_chat_max_parallel_subagents: 8, ..Settings::default() };
        assert_eq!(edges.validate(), []);
    }

    /// The bundles are a setting of their own (`AI_MODEL_BUNDLES`): read from
    /// JSON, checked against the table, and a chat default that names one
    /// leaves every row without the default flag.
    #[test]
    fn bundles_are_a_setting_the_chat_default_may_name() {
        use crate::llm_bundles::ModelBundle;
        let row = |id: &str| AiEndpoint { id: Some(id.to_string()), model: Some("gemma".to_string()), ..AiEndpoint::new("ollama", &format!("http://127.0.0.1:{}", 11000 + id.len()), "gpu1") };
        let bundle = |id: &str, members: &[&str]| ModelBundle { id: id.to_string(), label: None, members: members.iter().map(|member| member.to_string()).collect() };
        let settings = Settings {
            ai_endpoints: vec![row("a"), row("bb")],
            ai_model_bundles: vec![bundle("gemma", &["a", "bb"])],
            ..Settings::default()
        };
        assert_eq!(settings.validate(), []);
        assert!(settings.chat_default_bundle().is_none(), "the assignments name none");
        assert!(settings.llm_models().iter().any(|model| model.chat_default));

        let named = Settings { ai_assignments: AiAssignments { chat: Some("gemma".to_string()), ..Default::default() }, ..settings.clone() };
        assert_eq!(named.chat_default_bundle().map(|bundle| bundle.id.as_str()), Some("gemma"));
        assert!(named.llm_models().iter().all(|model| !model.chat_default), "the default is the bundle, not a row");
        let row_named = Settings { ai_assignments: AiAssignments { chat: Some("bb".to_string()), ..Default::default() }, ..settings.clone() };
        assert!(row_named.chat_default_bundle().is_none());
        assert_eq!(row_named.llm_models().iter().filter(|model| model.chat_default).count(), 1);
        let gone = Settings { ai_model_bundles: vec![bundle("gemma", &["lost"])], ..named.clone() };
        assert!(gone.chat_default_bundle().is_none(), "a bundle with no row left is not a default");

        let wrong = Settings { ai_model_bundles: vec![bundle("a", &["bb"]), bundle("empty", &[])], ..settings };
        let errors: BTreeMap<String, Invalid> = wrong.validate().into_iter().map(|error| (error.field, error.invalid)).collect();
        assert_eq!(errors["ai_model_bundles.0.id"], Invalid::IdTaken);
        assert_eq!(errors["ai_model_bundles.1.members"], Invalid::Required);

        assert_eq!(Vec::<ModelBundle>::from_env_text(r#"[{"id": " g ", "members": ["a", "a"]}]"#).map(SettingValue::normalized), Ok(vec![bundle("g", &["a"])]));
        assert!(Vec::<ModelBundle>::from_env_text("gemma").is_err());
    }

    /// The tool policy is a setting of its own (`AI_TOOL_POLICY`): empty by
    /// default (everything on), read from JSON, and a provider that names
    /// nothing is refused where it is saved.
    #[test]
    fn the_tool_policy_is_a_setting_that_starts_empty() {
        assert_eq!(Settings::default().ai_tool_policy, ToolPolicy::default());
        let from_env = ToolPolicy::from_env_text(r#"{"providers": {" builtin:web ": false}, "tools": {"read_file": false}}"#).map(SettingValue::normalized).unwrap();
        assert!(!from_env.allows("builtin:web", "web_search") && !from_env.allows("builtin:files", "read_file"));
        assert!(from_env.allows("builtin:files", "list_files"));
        assert!(ToolPolicy::from_env_text("web").is_err());
        assert!(ToolPolicy::from_env_text(r#"{"provider": {}}"#).is_err(), "a misspelled field is refused, not read as on");
        let kept = Settings { ai_tool_policy: from_env, ..Settings::default() };
        assert_eq!(kept.validate(), []);
        let wrong = Settings { ai_tool_policy: ToolPolicy::from_env_text(r#"{"providers": {"builtin:network": false}}"#).unwrap(), ..Settings::default() };
        let errors: BTreeMap<String, Invalid> = wrong.validate().into_iter().map(|error| (error.field, error.invalid)).collect();
        assert_eq!(errors["ai_tool_policy.providers.builtin:network"], Invalid::Malformed);
    }

    /// A kind of work AI-Router's answer does not offer takes no work, whatever
    /// its switch says; the switches as saved are what the screen shows.
    #[test]
    fn a_kind_the_router_does_not_offer_takes_no_work() {
        use crate::ai_services::{Offered, ServiceKind};
        let settings = Settings::default();
        let only_ocr = settings.in_effect(&Offered::of([ServiceKind::Ocr]));
        assert!(only_ocr.yomitoku_ocr_enabled);
        assert!(!only_ocr.whisper_transcription_enabled && !only_ocr.photo_face_detection_enabled);
        assert!(!only_ocr.photo_semantic_search_enabled && !only_ocr.photo_similarity_detection_enabled);
        assert!(settings.photo_face_detection_enabled, "the saved switch is left as it is");
        assert_eq!(settings.in_effect(&Offered::all()), settings, "a router that offers every kind takes none away");
        let clip = settings.in_effect(&Offered::of([ServiceKind::Clip]));
        assert!(clip.photo_semantic_search_enabled && clip.photo_similarity_detection_enabled && !clip.yomitoku_ocr_enabled);
        assert!(!settings.in_effect(&Offered::default()).whisper_transcription_enabled, "a router that offers nothing is no AI");
        let none = Settings { ai_endpoints: Vec::new(), ..Settings::default() };
        assert_eq!(none.validate(), [], "a deployment without AI services is one the settings take");
    }

    /// The router's address is an `http(s)` URL or nothing, and its token is a
    /// secret the setup page leaves out and a blank one keeps.
    #[test]
    fn the_router_rows_are_a_url_and_a_secret() {
        let with = |url: &str| Settings { ai_router_url: url.to_string(), ..Settings::default() }.validate();
        assert_eq!(with(""), []);
        assert_eq!(with("http://127.0.0.1:8700"), []);
        assert_eq!(with(" HTTPS://ai.example.com/"), []);
        for wrong in ["127.0.0.1:8700", "ftp://x", "http://", "ai"] {
            assert_eq!(with(wrong).iter().map(|error| error.field.as_str()).collect::<Vec<_>>(), ["ai_router_url"], "{wrong}");
        }
        // An `http://` address of another machine sends the token in the clear: refused unless the operator says so (RS-10).
        for plain in ["http://192.168.5.4:8700", "http://ai.example.com", "HTTP://10.0.0.1/", "http://[fd00::1]:8700"] {
            let errors = with(plain);
            assert_eq!(errors.iter().map(|error| (error.field.as_str(), &error.invalid)).collect::<Vec<_>>(), [("ai_router_url", &Invalid::PlaintextOffMachine)], "{plain}");
            let allowed = Settings { ai_router_url: plain.to_string(), ai_router_allow_plaintext: true, ..Settings::default() };
            assert_eq!(allowed.validate(), [], "{plain} with the word");
        }
        for fine in ["http://127.0.0.1:8700", "http://localhost:8700", "http://[::1]:8700", "https://ai.example.com", "https://192.168.5.4:8700"] {
            assert_eq!(with(fine), [], "{fine}");
        }
        assert!(!Settings::default().ai_router_allow_plaintext, "refused unless said");
        // The index workers have a token of their own, and no other: not the app's (RS-12, ai-router-finishing-2026-11-01.md).
        let both = Settings { ai_router_token: "air_app".into(), ai_router_worker_token: "air_worker".into(), ..Settings::default() };
        assert_eq!(both.worker_router_token(), "air_worker");
        assert_eq!(Settings { ai_router_token: "air_app".into(), ..Settings::default() }.worker_router_token(), "", "none of their own: none, never the app's");
        assert_eq!(Settings { ai_router_token: "air_app".into(), ai_router_worker_token: "  ".into(), ..Settings::default() }.worker_router_token(), "");
        let given = both.for_index_worker();
        assert!(given.ai_router_token.is_empty() && given.worker_router_token() == "air_worker", "the worker is not given the app's token");
        assert!(both.configured_secrets().contains(&"ai_router_worker_token") && both.redacted().ai_router_worker_token.is_empty(), "a secret the settings page leaves out");
        let configured = Settings { ai_router_token: "air_secret".to_string(), ..Settings::default() };
        assert_eq!(configured.redacted().ai_router_token, "");
        assert!(configured.configured_secrets().contains(&"ai_router_token"));
        assert_eq!(Settings::default().ai_router_token, "");
        assert_eq!(Settings::default().ai_router_url, "", "no router unless one is named");
    }

    /// A row of AI-Router's (`Kind::Carried`) is not this app's to set: the
    /// environment says nothing of it, though a row of the app's own is read.
    #[test]
    fn a_carried_row_is_not_read_from_the_environment() {
        let env = |name: &str| match name {
            "FS_AI_CHAT_HTTP_ALLOW_HOSTS" => Some("a.example.com".to_string()),
            "AI_ENDPOINTS" => Some(r#"[{"service": "ollama", "url": "http://127.0.0.1:11434", "group": "gpu1", "model": "m"}]"#.to_string()),
            "FS_AI_PROCESSING_ENABLED" => Some("false".to_string()),
            _ => None,
        };
        let layer = SettingsLayer::read_env(&env).unwrap();
        assert_eq!((layer.ai_chat_http_allow_hosts, layer.ai_endpoints), (None, None));
        assert_eq!(layer.ai_processing_enabled, Some(false));
        assert!(SETTINGS.iter().filter(|setting| setting.is(Kind::Carried)).all(|setting| !setting.is(Kind::Public)), "a carried row is not shown to anyone");
    }

    /// The public shell configuration is the public rows, and no secret is
    /// one.
    #[test]
    fn the_public_rows_carry_no_secret() {
        let public = Settings::default().public();
        assert!(public.contains_key("allow_sharing") && public.contains_key("external_services"));
        assert!(!public.contains_key("oidc_client_secret") && !public.contains_key("backends") && !public.contains_key("auth_enabled"));
        for setting in SETTINGS {
            assert!(!(setting.is(Kind::Public) && setting.is(Kind::Secret)), "{}", setting.key);
        }
    }

    /// A PATCH or a setup form with a key that is not a setting is refused,
    /// not ignored: a misspelt field was a setting that silently did not
    /// change.
    #[test]
    fn a_layer_refuses_a_key_that_is_not_a_setting() {
        assert!(serde_json::from_str::<SettingsLayer>(r#"{"allow_sharing":false}"#).is_ok());
        assert!(serde_json::from_str::<SettingsLayer>(r#"{"allow_sharng":false}"#).is_err());
    }

    /// The variable of a setting is read here and nowhere else: a second
    /// reader with its own default is how the defaults drifted apart
    /// (architecture-review-2026-10-10.md AR-37, AR-39). Tests that hand a
    /// child process its environment may name them.
    #[test]
    fn the_variables_of_the_settings_are_read_here_only() {
        use crate::source_scan::{production_lines, rust_sources};
        let mut found = Vec::new();
        for (rel, file) in rust_sources() {
            if rel == "core/src/settings.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&file).unwrap();
            for (n, line) in production_lines(&text) {
                for setting in SETTINGS {
                    if line.contains(&format!("\"{}\"", setting.env)) && !line.contains(".env(") {
                        found.push(format!("{rel}:{}: {}", n + 1, line.trim()));
                    }
                }
            }
        }
        assert!(found.is_empty(), "a setting's variable read outside the settings:\n{}", found.join("\n"));
    }

    /// AR-36: the web app's types of the settings are these, written by this
    /// test. The AI's part (the endpoint rows, the assignments, the bundles,
    /// the tool policy, the services' traits and the thinking levels: what the
    /// chat, the admin screen of the AI-Router and the settings screen all
    /// read) goes to the workspace package `apps/ai-types`
    /// (`aiSettings.generated.ts`); the rest to `apps/frontend-web/src/types/
    /// settings.generated.ts` (ai-types-package-2026-11-01.md). A row added
    /// here changes a file, and the test fails until the files are written
    /// again (`RAG_WRITE_GENERATED=1 cargo test --lib --
    /// the_frontend_types`) and committed.
    #[test]
    fn the_frontend_types_are_generated_from_the_settings() {
        use crate::audit::AuditLevel;
        use crate::config::StoragePool;
        use crate::inode::Permission;
        use crate::source_scan::{settle_generated, GeneratedHome};
        use ts_rs::TS;
        let cfg = ts_rs::Config::new().with_large_int("number");
        let exported = |declaration: String| match declaration.strip_prefix("type ") {
            Some(rest) => format!("export type {rest}\n\n"),
            None => format!("{}\n\n", declaration.replacen("\ntype ", "\nexport type ", 1)),
        };

        // The AI's part.
        let mut ai = String::from(
            "// Made from apps/backend-rs/core/src/settings.rs by its test\n\
             // `the_frontend_types_are_generated_from_the_settings`. Not to be edited:\n\
             // run `RAG_WRITE_GENERATED=1 cargo test --lib -- the_frontend_types` and commit it.\n\n",
        );
        for declaration in [
            crate::thinking::ThinkingSupport::decl(&cfg),
            crate::thinking::ThinkingLevel::decl(&cfg),
            crate::thinking::ThinkingWire::decl(&cfg),
            AiEndpoint::decl(&cfg),
            AiAssignments::decl(&cfg),
            ModelBundle::decl(&cfg),
            ToolPolicy::decl(&cfg),
            crate::ai_services::Family::decl(&cfg),
            crate::ai_backends::RowField::decl(&cfg),
            crate::ai_backends::Purpose::decl(&cfg),
            crate::ai_backends::ServiceTraits::decl(&cfg),
        ] {
            ai.push_str(&exported(declaration));
        }
        ai.push_str(&format!(
            "/** The services an endpoint row may name (`deploy/ai-services.json`). */\nexport const AI_ENDPOINT_SERVICES = [{}] as const;\n\nexport type AiServiceName = (typeof AI_ENDPOINT_SERVICES)[number];\n\n",
            crate::ai_services::names().iter().map(|service| format!("'{service}'")).collect::<Vec<_>>().join(", ")
        ));
        ai.push_str(&format!(
            "/** What a row of each service takes, and what the backend does with it (`common::ai_backends::traits`). */\nexport const AI_SERVICE_TRAITS: ServiceTraits[] = {};\n",
            serde_json::to_string_pretty(&crate::ai_backends::all_traits()).unwrap()
        ));
        settle_generated(GeneratedHome::AiTypes, "aiSettings.generated.ts", &ai);

        // The rest: RAG-System's own settings (the AI's rows in `Settings` are the AI package's types).
        let mut out = String::from(
            "// Made from apps/backend-rs/core/src/settings.rs by its test\n\
             // `the_frontend_types_are_generated_from_the_settings`. Not to be edited:\n\
             // run `RAG_WRITE_GENERATED=1 cargo test --lib -- the_frontend_types` and commit it.\n\n\
             import type { AiAssignments, AiEndpoint, ModelBundle, ToolPolicy } from '@rag-system/ai-types/aiSettings';\n\n",
        );
        for declaration in [
            Language::decl(&cfg),
            AuditLevel::decl(&cfg),
            Permission::decl(&cfg),
            BackendType::decl(&cfg),
            StoragePool::decl(&cfg),
            BackendConfig::decl(&cfg),
            crate::external_services::ExternalServiceSwitches::decl(&cfg),
            ExternalServices::decl(&cfg),
            Settings::decl(&cfg),
            Invalid::decl(&cfg),
            SettingError::decl(&cfg),
        ] {
            out.push_str(&exported(declaration));
        }
        let keys = |kind: Kind| {
            SETTINGS.iter().filter(|setting| setting.is(kind)).map(|setting| format!("'{}'", setting.key)).collect::<Vec<_>>().join(" | ")
        };
        out.push_str(&format!(
            "/** The rows the public shell configuration carries. */\nexport type PublicSettingKey = {};\n\nexport type PublicSettings = Pick<Settings, PublicSettingKey>;\n\n",
            keys(Kind::Public)
        ));
        out.push_str(&format!(
            "/** The rows the setup page leaves out (it names them in `configured_secrets`). */\nexport type SecretSettingKey = {};\n\n",
            keys(Kind::Secret)
        ));
        out.push_str(&format!(
            "/** The rows the setup sets: the settings screen sends them back unchanged. */\nexport type BootSettingKey = {};\n\n",
            keys(Kind::Boot)
        ));
        out.push_str(&format!(
            "/** The public rows' defaults, for the page before the server has answered. */\nexport const DEFAULT_PUBLIC_SETTINGS: PublicSettings = {};\n",
            serde_json::to_string_pretty(&Settings::default().public()).unwrap()
        ));
        out.push_str(&format!(
            "\n/** The external services' defaults, the geocoder's URL included (the admin's form shows them). */\nexport const DEFAULT_EXTERNAL_SERVICES: ExternalServices = {};\n",
            serde_json::to_string_pretty(&ExternalServices::default()).unwrap()
        ));
        let example = Settings { backends: vec![BackendConfig::native("/srv/rag-data/files")], ..Settings::default() };
        out.push_str(&format!(
            "\n/** Every setting at its default, the native store in the setup's data directory: where tests start. */\nexport const EXAMPLE_SETTINGS: Settings = {};\n",
            serde_json::to_string_pretty(&example).unwrap()
        ));
        settle_generated(GeneratedHome::Web, "settings.generated.ts", &out);
    }

    /// The setup table in async-setup.sh writes each setting's default into
    /// the environment; it must be the default here (rag-score-threshold-2026-10-13.md).
    #[test]
    fn the_setup_table_writes_the_defaults_of_the_settings() {
        let script = crate::setup_script::setup_sources();
        let table: BTreeMap<&str, &str> = script
            .lines()
            .filter_map(|line| {
                let mut columns = line.splitn(4, '|');
                let (name, flags, default) = (columns.next()?, columns.next()?, columns.next()?);
                columns.next()?;
                let is_name = !name.is_empty() && name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
                (is_name && flags.chars().all(|c| c.is_ascii_lowercase())).then_some((name, default))
            })
            .collect();
        // The setup's own choice: a deployment it makes always has Authentik.
        const DIFFERS_ON_PURPOSE: &[&str] = &["FS_AUTH_ENABLED", "FS_INSTANCE_NAME"];
        let defaults = serde_json::to_value(Settings::default()).unwrap();
        let mut compared = 0;
        let mut missing = Vec::new();
        let mut mismatches = Vec::new();
        for setting in SETTINGS {
            // AI-Router's rows have no variable in this app's setup.
            if setting.is(Kind::Carried) {
                assert!(!table.contains_key(setting.env), "{} is AI-Router's: the setup table does not list it", setting.env);
                continue;
            }
            let Some(default) = table.get(setting.env) else {
                missing.push(setting.env);
                continue;
            };
            // `!code` rows are made by the script; an empty default leaves the
            // variable unset, which is the default here.
            if default.is_empty() || default.starts_with('!') || DIFFERS_ON_PURPOSE.contains(&setting.env) {
                continue;
            }
            compared += 1;
            let ours = match &defaults[setting.key] {
                serde_json::Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            if *default != ours {
                mismatches.push(format!("{}: {default:?} != {ours:?}", setting.env));
            }
        }
        assert!(missing.is_empty(), "settings without a row in the setup table: {missing:?}");
        assert!(mismatches.is_empty(), "the setup table's defaults differ:\n{}", mismatches.join("\n"));
        assert!(compared >= 25, "only {compared} rows compared");
    }
}
