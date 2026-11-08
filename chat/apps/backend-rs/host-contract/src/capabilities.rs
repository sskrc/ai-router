//! `GET /v1/capabilities` of the chat server: what a turn of the calling token
//! can do now (chat-product-split-2026-11-07.md section 3, C6). An app and the
//! chat's screen read it to offer what is there: the built-in tools the four
//! steps leave (the machine, the app, the user; a turn's `builtin` is the
//! request's own), the models of the token's connections, its limits, and what
//! the chat server last heard of AI-Router and of the external APIs.
//!
//! The shape follows AI-Router's own answer (`ai-router-client`'s
//! `Capabilities`): `token`, `rows`, `services`, `tools` (`providers`, `off`,
//! `names`) and `mcp_servers` are its words, and mean the same where the two have
//! the same fields. The rows are not the same thing: AI-Router's are every row of
//! its table the token may use, of any kind (their `kind` is the service's: `llm`,
//! `ocr`, ...), its bundles apart; the chat's are the models a turn may name, its
//! bundles among them (their `kind` is `row` or `bundle`). The chat keeps only
//! what is its own: the services its tools call, not every kind of AI-Router's,
//! and no engine. A short token is answered as a token
//! narrowed to its end user (`short`). The answer never carries a URL, a key, the
//! name of the AI-Router token a chat token is bound to, or the name an upstream
//! gives a model: a row is named by its connection and the name a turn's `model`
//! gives it.

use ai_contract::ai_services::ServiceKind;
use ai_contract::thinking::{ThinkingLevel, ThinkingSupport};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
pub struct Capabilities {
    pub server: ServerInfo,
    pub token: TokenInfo,
    /// A short token's: whom it is for and when it ends. None for an app's token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short: Option<ShortInfo>,
    /// AI-Router, as the chat server last heard it for the AI-Router token bound
    /// to the chat token. None when the token's turns cannot use it at all (no
    /// connection to it and no tool of its services).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub router: Option<RouterInfo>,
    /// The connections the token's turns call a model through, in the order a
    /// turn's `model` is looked for in them.
    pub connections: Vec<ConnectionInfo>,
    /// The models of those connections, in the same order: AI-Router's rows and
    /// bundles as AI-Router last said, an external API's as the file names them.
    pub rows: Vec<RowInfo>,
    /// AI-Router's services the token's tools call (only those), as AI-Router
    /// last said.
    pub services: Vec<ServiceInfo>,
    pub tools: ToolsInfo,
    /// The MCP servers of the machine the token's turns may use.
    pub mcp_servers: Vec<String>,
}

/// Which server answered: `ai-chat`, and its version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ServerInfo {
    pub name: String,
    pub version: String,
}

/// The token's limits, as its policy (a short token's narrowed) and the machine
/// hold them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
pub struct TokenInfo {
    /// An app's token: its id and name. Not said to a short token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Turns the token starts in a minute, all its end users together.
    pub rate_per_minute: u32,
    /// Turns of the token at once, and of one end user of it.
    pub concurrency: u32,
    pub concurrency_per_user: u32,
    /// What the token keeps of the chat's files, all its end users together,
    /// and one end user (bytes; 0 is none), and for how long.
    pub files_bytes: u64,
    pub files_bytes_per_user: u64,
    pub files_ttl_seconds: u64,
    /// The largest file one upload may be (bytes).
    pub max_file_bytes: u64,
    /// An app's token: the short tokens one end user may hold at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_tokens_per_user: Option<u32>,
    /// Whether a turn may run what asks first without a click
    /// (`approval_mode: full`, `always_allow`).
    pub skip_confirmation: bool,
}

/// A short token's own: the end user it acts for, and when it ends (seconds
/// since the epoch), so a page knows when to ask for a new one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ShortInfo {
    pub end_user: String,
    pub expires_at: i64,
}

/// What the chat server heard of AI-Router for the token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
pub struct RouterInfo {
    pub state: ConnectionState,
    /// When it last answered (milliseconds since the epoch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<i64>,
}

/// What reaches a connection as the chat server's round last found it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    /// It answered lately.
    Up,
    /// It did not answer (an external API's).
    Down,
    /// Not heard yet, or not lately: what is behind it is not offered.
    Unknown,
    /// It refused the key the chat server calls it with.
    Refused,
    /// The token cannot use it: no AI-Router token is bound to the chat token,
    /// or the machine does not have the connection.
    Unavailable,
}

/// What a connection is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ConnectionKind {
    /// AI-Router's compatible API.
    AiRouter,
    /// An OpenAI-compatible API the chat server calls itself.
    Openai,
    /// Anthropic's Messages API, called by the chat server itself.
    Anthropic,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
pub struct ConnectionInfo {
    pub name: String,
    pub kind: ConnectionKind,
    pub state: ConnectionState,
    /// When it last answered (milliseconds since the epoch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<i64>,
}

/// One model a turn may name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
pub struct RowInfo {
    /// The row's one value, `<connection>/<name>`: what a card and an
    /// approval name it by.
    pub id: String,
    /// What a turn's `model` names it by (the first of the token's connections
    /// that has the name is the one called).
    pub name: String,
    pub connection: String,
    /// What a menu shows: the label the operator gave it, else its name.
    pub label: String,
    pub kind: RowKind,
    pub state: RowState,
    /// What it is sent may leave the operator's network (a hosted API).
    pub external: bool,
    /// What it offers, as its server or its row says (AI-Router's answer for
    /// its rows, `llm-wire`'s rule for an external API's). Absent: not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_length: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingSupport>,
    /// The depths a turn may choose from; absent: it does not choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_levels: Option<Vec<ThinkingLevel>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<bool>,
}

/// A row, or rows AI-Router's administrator made one model of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RowKind {
    Row,
    Bundle,
}

/// Whether a model answers, as the last that was heard of it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RowState {
    Up,
    Down,
    Unknown,
}

/// One of AI-Router's services a tool of the chat calls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ServiceInfo {
    pub kind: RouterService,
    pub state: ServiceState,
}

/// The services of AI-Router's the chat's tools call, spelled as AI-Router
/// spells its kinds (`ServiceKind`): the transcripts, the high resolution, the
/// separation of a recording, the pictures and the songs made, and the web search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum RouterService {
    Whisper,
    Upscale,
    Separation,
    ImageGen,
    Music,
    Search,
}

impl RouterService {
    pub const ALL: [RouterService; 6] = [Self::Whisper, Self::Upscale, Self::Separation, Self::ImageGen, Self::Music, Self::Search];

    /// AI-Router's kind of it.
    pub fn kind(self) -> ServiceKind {
        match self {
            Self::Whisper => ServiceKind::Whisper,
            Self::Upscale => ServiceKind::Upscale,
            Self::Separation => ServiceKind::Separation,
            Self::ImageGen => ServiceKind::ImageGen,
            Self::Music => ServiceKind::Music,
            Self::Search => ServiceKind::Search,
        }
    }

    /// The service of AI-Router's `kind`, when a tool of the chat calls it.
    pub fn of(kind: ServiceKind) -> Option<Self> {
        Self::ALL.into_iter().find(|service| service.kind() == kind)
    }
}

/// What a service of AI-Router's is doing for the token, as AI-Router said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ServiceState {
    /// A row of it answers: its tools are offered.
    Up,
    /// Every row of it is down.
    Down,
    /// Not heard: AI-Router has not asked it yet, or the chat server has not
    /// heard AI-Router lately. Its tools are not offered.
    Unknown,
    /// The AI-Router token may use no row of it.
    Unavailable,
}

/// The built-in tools as the steps above a turn leave them.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ToolsInfo {
    /// The built-in providers, on or off, and the MCP servers' (`mcp:<server>`)
    /// the token may use: the token's step and a short token's narrowing.
    pub providers: BTreeMap<String, bool>,
    /// The tools the token (or the short token) switched off by name.
    pub off: Vec<String>,
    /// The built-in tools a turn of the token is offered now, the request's
    /// `builtin` aside: the machine's switches, what AI-Router said of the
    /// services a tool calls, the token and the short token all let it. An MCP
    /// server's tools are named as its last list said. `task` is here when a turn
    /// on some model of the token's is offered it: whether one is depends on the
    /// rows of its model's connection.
    pub names: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The answer reads back as it is written, an absent field left out; the
    /// services are spelled as AI-Router spells its kinds.
    #[test]
    fn an_answer_reads_back_with_its_absent_fields_left_out() {
        let answer = Capabilities {
            server: ServerInfo { name: "ai-chat".into(), version: "0.2.0".into() },
            token: TokenInfo {
                id: None,
                name: None,
                rate_per_minute: 600,
                concurrency: 4,
                concurrency_per_user: 2,
                files_bytes: 10,
                files_bytes_per_user: 5,
                files_ttl_seconds: 60,
                max_file_bytes: 1 << 20,
                session_tokens_per_user: None,
                skip_confirmation: false,
            },
            short: Some(ShortInfo { end_user: "さくら".into(), expires_at: 1_800_000_000 }),
            router: Some(RouterInfo { state: ConnectionState::Unknown, checked_at: None }),
            connections: vec![ConnectionInfo { name: "router".into(), kind: ConnectionKind::AiRouter, state: ConnectionState::Unknown, checked_at: None }],
            rows: vec![RowInfo {
                id: "router/gemma".into(),
                name: "gemma".into(),
                connection: "router".into(),
                label: "Gemma".into(),
                kind: RowKind::Row,
                state: RowState::Up,
                external: false,
                context_length: Some(8192),
                images: None,
                thinking: Some(ThinkingSupport::Toggle),
                thinking_levels: None,
                tools: None,
            }],
            services: vec![ServiceInfo { kind: RouterService::ImageGen, state: ServiceState::Unavailable }],
            tools: ToolsInfo { providers: [("builtin:media".to_string(), true)].into(), off: vec![], names: vec!["media_transcript".into()] },
            mcp_servers: vec![],
        };
        let text = serde_json::to_value(&answer).unwrap();
        assert!(text["token"].get("id").is_none() && text["token"].get("session_tokens_per_user").is_none(), "{text}");
        assert!(text["rows"][0].get("images").is_none() && text["router"].get("checked_at").is_none());
        assert_eq!((text["connections"][0]["kind"].as_str(), text["services"][0]["kind"].as_str(), text["services"][0]["state"].as_str()), (Some("ai_router"), Some("image-gen"), Some("unavailable")));
        assert_eq!(serde_json::from_value::<Capabilities>(text).unwrap(), answer);
        for service in RouterService::ALL {
            assert_eq!(RouterService::of(service.kind()), Some(service));
            assert_eq!(serde_json::to_value(service).unwrap(), serde_json::to_value(service.kind()).unwrap(), "AI-Router's spelling");
        }
        assert_eq!(RouterService::of(ServiceKind::Llm), None, "no tool of the chat calls it");
    }
}
