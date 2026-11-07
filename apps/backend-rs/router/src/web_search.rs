//! The server tool `web_search` of the compatible API's Anthropic family
//! (`POST /v1/messages`, ai-router-web-search-2026-11-07.md section 2): a caller
//! that declares it in `tools` the standard way (`type: web_search_<version>`,
//! `name: web_search`) has the router run the searches the model asks for,
//! as Anthropic's API runs them for the caller.
//!
//! The model is shown `web_search` as a plain tool that takes one `query`
//! ([`function_tool`], in the declaration's place). When it calls it, the router
//! searches the machine's SearXNG (`search::search_in_chat`, the same search as
//! `POST /v1/search`), gives the model the results and lets it go on: a request
//! is a loop of steps (`completion::serve`), at most [`STEPS_PER_REQUEST`]. The
//! caller is shown each call as a `server_tool_use` block and its results as a
//! `web_search_tool_result` block, in the order they happened; a result's
//! lines are sealed in its `encrypted_content` (`sealed`), which the caller
//! sends back with the blocks and the router reads back
//! ([`History`], [`open`]).
//!
//! What differs from Anthropic's API, and why:
//! - Every version is called directly: the router runs no code, so
//!   `allowed_callers` is read and taken as `["direct"]`, and
//!   `response_inclusion` (what a completed code execution's results look like)
//!   is read and has nothing to act on.
//! - No citations: the rows' models do not write Anthropic's citation blocks.
//! - `max_uses` is [`DEFAULT_MAX_USES`] when the declaration does not say.
//! - A domain with a `*` is refused (`POST /v1/search`'s rule).
//! - `user_location` is read for its country only, as SearXNG's language and
//!   region ([`LOCALES`]).
//!
//! The results and the words searched for are the caller's: nothing of them is
//! written to the log (`search`), and the sealed ones are read only for the
//! token that searched.

use crate::api::{ApiError, AppState};
use crate::chat_request::{given, invalid, random_hex};
use crate::search::{search_in_chat, Domains, SearchRequest, SearchResult};
use crate::tokens::TokenRecord;
use axum::http::StatusCode;
use llm_wire::llm::{AssistantReply, ContextUsage, WIRE_BLOCKS};
use llm_wire::llm_call::FinishReason;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

mod sealed;

pub use sealed::{Found, Sealer};

/// The tool's name, in the declaration and as the model calls it.
pub const NAME: &str = "web_search";
/// The versions of Anthropic's tool the router takes (all called directly).
pub const VERSIONS: [&str; 3] = ["web_search_20250305", "web_search_20260209", "web_search_20260318"];
/// How many searches a turn may make when the declaration gives no `max_uses`.
/// Anthropic sets none; a model of the rows that searches over and over is
/// stopped here, and every search is SearXNG's (and its engines') work.
pub const DEFAULT_MAX_USES: u32 = 10;
/// How many times one request calls the model. A step whose model asks for
/// more searches past it ends the request with `pause_turn`, its searches not
/// run; the caller sends the reply back to go on, as it does when
/// Anthropic's API pauses a turn, and the next request runs them first. The
/// searches past `max_uses` and those with no query use nothing of the
/// token's minute, so they are held by this; a search refused for the minute
/// makes the next step the last (`Turn::spent`).
pub const STEPS_PER_REQUEST: usize = 10;
/// What the id of a `server_tool_use` starts with, as Anthropic's do.
const SERVER_ID_PREFIX: &str = "srvtoolu_";
/// The longest id of a `server_tool_use` read back.
const ID_MAX_CHARS: usize = 128;
/// The codes of a failed search (`web_search_tool_result_error`), Anthropic's.
pub const ERROR_CODES: [&str; 6] = ["too_many_requests", "invalid_tool_input", "max_uses_exceeded", "query_too_long", "request_too_large", "unavailable"];

/// The language and region SearXNG is asked in for a country of
/// `user_location` (a code of ISO 3166-1): the country's most spoken language,
/// as SearXNG names its locales (`sxng_locales`). A country not here is
/// searched in SearXNG's own language.
pub const LOCALES: [(&str, &str); 55] = [
    ("AR", "es-AR"), ("AT", "de-AT"), ("AU", "en-AU"), ("BE", "nl-BE"), ("BG", "bg-BG"), ("BR", "pt-BR"), ("CA", "en-CA"),
    ("CH", "de-CH"), ("CL", "es-CL"), ("CN", "zh-CN"), ("CO", "es-CO"), ("CZ", "cs-CZ"), ("DE", "de-DE"), ("DK", "da-DK"),
    ("EE", "et-EE"), ("ES", "es-ES"), ("FI", "fi-FI"), ("FR", "fr-FR"), ("GB", "en-GB"), ("GR", "el-GR"), ("HK", "zh-HK"),
    ("HR", "hr-HR"), ("HU", "hu-HU"), ("ID", "id-ID"), ("IE", "en-IE"), ("IN", "en-IN"), ("IT", "it-IT"), ("JP", "ja-JP"),
    ("KR", "ko-KR"), ("LT", "lt-LT"), ("LV", "lv-LV"), ("MX", "es-MX"), ("NL", "nl-NL"), ("NO", "nb-NO"), ("NZ", "en-NZ"),
    ("PE", "es-PE"), ("PH", "en-PH"), ("PK", "en-PK"), ("PL", "pl-PL"), ("PT", "pt-PT"), ("RO", "ro-RO"), ("RU", "ru-RU"),
    ("SA", "ar-SA"), ("SE", "sv-SE"), ("SG", "en-SG"), ("SI", "sl-SI"), ("SK", "sk-SK"), ("TH", "th-TH"), ("TR", "tr-TR"),
    ("TW", "zh-TW"), ("UA", "uk-UA"), ("US", "en-US"), ("VE", "es-VE"), ("VN", "vi-VN"), ("ZA", "en-ZA"),
];

// ------------------------------------------------------------ the declaration

/// The server tool as a request declared it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    /// The searches a turn may make.
    pub max_uses: u32,
    pub allowed_domains: Option<Vec<String>>,
    pub blocked_domains: Option<Vec<String>>,
    /// SearXNG's language, from `user_location`'s country.
    pub language: Option<String>,
}

impl Declared {
    /// `tool` (an entry of `tools`) read as the declaration of the server tool:
    /// `Ok(None)` for a tool that is not one (no `type` of the tool's), a 400 for
    /// a declaration the router does not take. The fields are read the way
    /// Anthropic's API defines them; `null` is not given; a field the router
    /// does not know (`cache_control`, `defer_loading`, `strict`, `citations`
    /// ...) is passed over, as for a tool of the caller's.
    pub fn read(tool: &Value) -> Result<Option<Self>, ApiError> {
        let Some(kind) = tool.get("type").and_then(Value::as_str) else { return Ok(None) };
        if kind != NAME && !kind.starts_with("web_search_") {
            return Ok(None);
        }
        if !VERSIONS.contains(&kind) {
            return Err(invalid("unsupported_tool_version"));
        }
        let refused = || invalid("invalid_web_search_tool");
        if tool.get("name").and_then(Value::as_str) != Some(NAME) {
            return Err(refused());
        }
        let max_uses = match given(tool, "max_uses") {
            None => DEFAULT_MAX_USES,
            Some(value) => value.as_u64().filter(|uses| *uses >= 1).map(|uses| uses.min(u32::MAX as u64) as u32).ok_or_else(refused)?,
        };
        // Every caller is the model itself here: there is no code execution to call from.
        if let Some(callers) = given(tool, "allowed_callers") {
            if !callers.as_array().is_some_and(|callers| callers.iter().all(Value::is_string)) {
                return Err(refused());
            }
        }
        // What a completed code execution's results look like: nothing to act on.
        if let Some(inclusion) = given(tool, "response_inclusion") {
            if !matches!(inclusion.as_str(), Some("full" | "excluded")) {
                return Err(refused());
            }
        }
        let allowed_domains = domains_field(tool, "allowed_domains")?;
        let blocked_domains = domains_field(tool, "blocked_domains")?;
        Domains::of(allowed_domains.as_ref(), blocked_domains.as_ref()).map_err(invalid)?;
        let language = match given(tool, "user_location") {
            Some(location) => language_of(location)?,
            None => None,
        };
        Ok(Some(Self { max_uses, allowed_domains, blocked_domains, language }))
    }
}

/// A list of domains of the declaration: strings, or `invalid_domains`.
fn domains_field(tool: &Value, key: &str) -> Result<Option<Vec<String>>, ApiError> {
    match given(tool, key) {
        None => Ok(None),
        Some(Value::Array(entries)) => entries.iter().map(|entry| entry.as_str().map(str::to_string)).collect::<Option<Vec<_>>>().map(Some).ok_or_else(|| invalid("invalid_domains")),
        Some(_) => Err(invalid("invalid_domains")),
    }
}

/// SearXNG's language for `user_location`: `type: approximate` and one or more
/// of `city`, `region`, `country` (two letters) and `timezone`, as strings.
/// Only the country is used ([`LOCALES`]); SearXNG has no place to search from.
fn language_of(location: &Value) -> Result<Option<String>, ApiError> {
    let refused = || invalid("invalid_user_location");
    if !location.is_object() || location.get("type").and_then(Value::as_str) != Some("approximate") {
        return Err(refused());
    }
    let mut named = false;
    for key in ["city", "region", "country", "timezone"] {
        if let Some(value) = given(location, key) {
            value.as_str().ok_or_else(refused)?;
            named = true;
        }
    }
    if !named {
        return Err(refused());
    }
    let Some(country) = given(location, "country").and_then(Value::as_str).map(str::trim) else { return Ok(None) };
    if country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(refused());
    }
    let country = country.to_ascii_uppercase();
    Ok(LOCALES.iter().find(|(code, _)| *code == country).map(|(_, locale)| locale.to_string()))
}

/// The tool the model is shown in the declaration's place: one `query`. The
/// same whatever the declaration says, so the tools a conversation is sent
/// with stay the same from request to request (a thinking block's signature
/// holds under them, anthropic-thinking-signature-tool-search-2026-10-28.md).
pub fn function_tool() -> Value {
    json!({"type": "function", "function": {
        "name": NAME,
        "description": "Search the web. Gives the title, address, date and a few lines of each page found. Use it for what is recent, changing or not known to you.",
        "parameters": {"type": "object", "properties": {"query": {"type": "string", "description": "What to search for."}}, "required": ["query"]}
    }})
}

// ------------------------------------------------------------ the blocks sent back

/// The id of a `server_tool_use` the router gives for a call the model made
/// as `id`: an Anthropic row's `toolu_…` keeps its letters (`srvtoolu_…`), so
/// the row is given its own id back ([`row_id_of`]); another is made up.
fn server_id_for(id: &str) -> String {
    match id.strip_prefix("toolu_") {
        Some(rest) if is_id_text(rest) && id.len() + 3 <= ID_MAX_CHARS => format!("srv{id}"),
        _ => format!("{SERVER_ID_PREFIX}{}", random_hex(12)),
    }
}

fn is_id_text(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// The id the row is given for the call of a `server_tool_use` (`srvtoolu_x`
/// is `toolu_x`): the same in the request that made it and in the next ones.
pub fn row_id_of(server_id: &str) -> String {
    format!("toolu_{}", server_id.strip_prefix(SERVER_ID_PREFIX).unwrap_or(server_id))
}

/// A block a caller sent back that code execution made (its `caller` is not
/// the model itself): content the router does not take, as it runs no code.
fn from_code(block: &Value) -> bool {
    given(block, "caller").is_some_and(|caller| caller.get("type").and_then(Value::as_str) != Some("direct"))
}

/// A `server_tool_use` block a caller sent back: its id and its input. Another
/// server tool than this one, or a call made from code execution, is content
/// the router does not take.
pub fn call_of(block: &Value) -> Result<(String, Value), ApiError> {
    if block.get("name").and_then(Value::as_str) != Some(NAME) || from_code(block) {
        return Err(invalid("unsupported_content"));
    }
    let id = block.get("id").and_then(Value::as_str).filter(|id| id.len() <= ID_MAX_CHARS && id.strip_prefix(SERVER_ID_PREFIX).is_some_and(is_id_text));
    let input = block.get("input").filter(|input| input.is_object());
    match (id, input) {
        (Some(id), Some(input)) => Ok((id.to_string(), input.clone())),
        _ => Err(invalid("invalid_web_search_block")),
    }
}

/// What a `web_search_tool_result` holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Held {
    /// The results, sealed (`encrypted_content`), in their order.
    Sealed(Vec<String>),
    /// The search failed with this code.
    Failed(&'static str),
}

/// A `web_search_tool_result` block a caller sent back: the call it answers and
/// what it holds. A result without its `encrypted_content` is refused as
/// Anthropic's API refuses it.
pub fn result_of(block: &Value) -> Result<(String, Held), ApiError> {
    if from_code(block) {
        return Err(invalid("unsupported_content"));
    }
    let id = block.get("tool_use_id").and_then(Value::as_str).ok_or_else(broken)?;
    let held = match block.get("content") {
        Some(Value::Array(results)) => {
            let mut sealed = Vec::with_capacity(results.len());
            for result in results {
                if result.get("type").and_then(Value::as_str) != Some("web_search_result") {
                    return Err(broken());
                }
                let text = result.get("encrypted_content").and_then(Value::as_str).ok_or_else(|| invalid("invalid_encrypted_content"))?;
                sealed.push(text.to_string());
            }
            Held::Sealed(sealed)
        }
        Some(error) if error.get("type").and_then(Value::as_str) == Some("web_search_tool_result_error") => {
            let code = error.get("error_code").and_then(Value::as_str).and_then(|code| ERROR_CODES.into_iter().find(|known| *known == code)).ok_or_else(broken)?;
            Held::Failed(code)
        }
        _ => return Err(broken()),
    };
    Ok((id.to_string(), held))
}

/// A call of the router's that the request's messages give no result: run
/// first, before the model goes on (after `pause_turn`, or after the caller's
/// tool results when the model called a tool of the caller's beside it).
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub server_id: String,
    pub input: Value,
    /// Its number among the turn's calls.
    pub ordinal: u32,
}

/// The results of a call that the messages hold sealed, read back before the
/// model is called ([`open`]).
#[derive(Debug, Clone, PartialEq)]
struct SealedAt {
    /// The tool message they are the content of.
    at: usize,
    server_id: String,
    sealed: Vec<String>,
}

/// What a block of an assistant message is, for the order the server tool's
/// blocks keep ([`History::block`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Text or a thought.
    Said,
    /// A call of a tool of the caller's (`tool_use`).
    Call,
    /// A call of the server tool (`server_tool_use`).
    Search,
    /// A search's results (`web_search_tool_result`).
    Result,
}

/// What a request's messages hold of the server tool, read as they are
/// (`anthropic_wire::parse`), and the order they are held to: the order
/// Anthropic's API keeps and refuses others of (the Server tools document).
/// - A call and its result pair by id. The result is in the call's message, or,
///   for a call left without one (a tool of the caller's beside it, or the
///   request's steps used up), it is the first thing of the next assistant
///   message, after a user message of the caller's results alone.
/// - A call left without a result is one of the last blocks of its message:
///   nothing but other calls comes after it there.
/// - An id is one call's.
///
/// Anything else is `invalid_web_search_block`: a turn of the caller's own
/// that comes while a call has no result, a call the request ends with beside
/// a tool of the caller's that nothing answers. The model would be sent a
/// conversation out of order.
///
/// The places are counted among the messages that are not system ones
/// (`anthropic_wire::Notes`): a system message that says nothing may stand
/// anywhere, and one that says something does not stand among these (it is
/// refused while a call has no result). The calls with no result are always
/// one message's: a later message may only begin with their results. Each
/// block is checked at once, whatever the number of calls.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct History {
    /// The router's calls in the turn the messages end in: since the caller's
    /// last message of its own (a user message that is not only tool results).
    /// A request that goes on with a turn (after `pause_turn`, or with the
    /// results of the caller's tools) counts them against `max_uses`.
    pub turn_calls: u32,
    /// The calls with no result yet, in the order they were made (one answered
    /// since is `None`), and where each is.
    calls: Vec<Option<Pending>>,
    open: HashMap<String, usize>,
    /// The message the calls with no result are of.
    open_message: usize,
    sealed: Vec<SealedAt>,
    /// Every call's id read so far.
    ids: HashSet<String>,
    /// How many of the router's calls end the message being read (after its
    /// last block that is not a call), and whether a call of the caller's is
    /// among them.
    trailing: usize,
    trailing_callers: bool,
    /// The calls without a result had a call of the caller's beside them.
    beside_callers: bool,
}

fn broken() -> ApiError {
    invalid("invalid_web_search_block")
}

impl History {
    /// The user message at `at`: one of the caller's own (not `results`, the
    /// results of its tools alone) starts a turn. While a call has no result,
    /// only the caller's results may come, right after the call's message.
    pub fn user(&mut self, at: usize, results: bool) -> Result<(), ApiError> {
        if self.waits_for_results() && !(results && self.open_message + 1 == at) {
            return Err(broken());
        }
        if !results {
            self.turn_calls = 0;
        }
        Ok(())
    }

    /// A block of `kind` of the assistant message at `message`, in its order:
    /// the calls an earlier message left without a result are answered first.
    pub fn block(&mut self, message: usize, kind: Kind) -> Result<(), ApiError> {
        if kind != Kind::Result && self.waits_for_results() && self.open_message < message {
            return Err(broken());
        }
        match kind {
            Kind::Call => self.trailing_callers = true,
            Kind::Search => {}
            Kind::Said | Kind::Result => {
                self.trailing = 0;
                self.trailing_callers = false;
            }
        }
        Ok(())
    }

    /// A `server_tool_use` of the assistant message at `message`.
    pub fn called(&mut self, server_id: String, input: Value, message: usize) -> Result<(), ApiError> {
        if !self.ids.insert(server_id.clone()) {
            return Err(broken());
        }
        self.turn_calls += 1;
        self.trailing += 1;
        self.open.insert(server_id.clone(), self.calls.len());
        self.open_message = message;
        self.calls.push(Some(Pending { server_id, input, ordinal: self.turn_calls }));
        Ok(())
    }

    /// A `web_search_tool_result` for the call `server_id`, whose results are
    /// the content of the tool message at `at`: a call made before and not
    /// answered yet.
    pub fn answered(&mut self, server_id: &str, held: &Held, at: usize) -> Result<(), ApiError> {
        let found = self.open.remove(server_id).ok_or_else(broken)?;
        self.calls[found] = None;
        if self.open.is_empty() {
            self.calls.clear();
        }
        if let Held::Sealed(sealed) = held {
            self.sealed.push(SealedAt { at, server_id: server_id.to_string(), sealed: sealed.clone() });
        }
        Ok(())
    }

    /// The end of the assistant message at `message`: a call of it left without
    /// a result is among its last calls (no result follows the trailing ones,
    /// so a call without one is among them only if there are as many).
    pub fn ended(&mut self, message: usize) -> Result<(), ApiError> {
        if self.waits_for_results() && self.open_message == message && self.open.len() > self.trailing {
            return Err(broken());
        }
        self.beside_callers = self.trailing_callers;
        self.trailing = 0;
        self.trailing_callers = false;
        Ok(())
    }

    /// Whether a call read so far has no result yet.
    pub fn waits_for_results(&self) -> bool {
        !self.open.is_empty()
    }

    /// The calls with no result, in the order they were made, to run first.
    pub fn take_pending(&mut self) -> Vec<Pending> {
        self.open.clear();
        std::mem::take(&mut self.calls).into_iter().flatten().collect()
    }

    /// Whether the messages hold results to read back.
    pub fn holds_sealed(&self) -> bool {
        !self.sealed.is_empty()
    }

    /// The calls left without a result are the last assistant message's
    /// (`last`, of `count` messages), which ends the request (as `pause_turn`
    /// leaves it, with no call of the caller's beside them that nothing
    /// answers) or is followed by the caller's results alone (`then_results`);
    /// the request declares the tool to run them.
    pub fn check_end(&self, last: Option<usize>, count: usize, then_results: bool, declared: bool) -> Result<(), ApiError> {
        if !self.waits_for_results() {
            return Ok(());
        }
        let at_the_end = last.is_some_and(|last| self.open_message == last && ((last + 1 == count && !self.beside_callers) || (last + 2 == count && then_results)));
        if !at_the_end {
            return Err(broken());
        }
        if !declared {
            return Err(invalid("web_search_not_declared"));
        }
        Ok(())
    }
}

/// What the model is told a search found: each result's title, address, date
/// and lines, the same when the router runs the search and when it reads the
/// results back from a later request.
pub fn result_text(found: &[Found]) -> String {
    if found.is_empty() {
        return "No results.".to_string();
    }
    let mut text = String::new();
    for (number, result) in found.iter().enumerate() {
        if number > 0 {
            text.push_str("\n\n");
        }
        text.push_str(&format!("[{}] {}\nURL: {}", number + 1, result.title, result.url));
        if let Some(published) = &result.published {
            text.push_str(&format!("\nPublished: {published}"));
        }
        if !result.snippet.is_empty() {
            text.push('\n');
            text.push_str(&result.snippet);
        }
    }
    text
}

/// What the model is told of a search that failed with `code`.
pub fn error_text(code: &str) -> String {
    match code {
        "max_uses_exceeded" => "No search was run: this turn has made all the searches it may (max_uses_exceeded).".to_string(),
        "too_many_requests" => "No search was run: the searches of this minute are used up (too_many_requests). Answer with what you have, without searching again.".to_string(),
        _ => format!("The search failed ({code})."),
    }
}

/// The router's sealer, made once from its database's key (`Db::content_key`)
/// and held for the process (`Serving::sealer`). The key read is wiped once
/// the sealer's own key is derived from it.
pub async fn sealer(state: &AppState) -> Result<Arc<Sealer>, ApiError> {
    let made = state.serving.sealer.get_or_try_init(|| async {
        let sealer = state.db.run(|db| {
            let mut key = db.content_key()?;
            let sealer = Sealer::new(&key);
            key.fill(0);
            std::hint::black_box(&key);
            Ok(sealer)
        });
        sealer.await.map(Arc::new)
    });
    made.await.cloned().map_err(|error| {
        tracing::error!(%error, "the content key could not be read");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal")
    })
}

/// Read back the results the request's messages hold sealed, into the tool
/// messages they are the content of: refused (`invalid_encrypted_content`)
/// when one is not a result this router sealed for `token` under its call.
pub fn open(messages: &mut [Value], history: &History, sealer: &Sealer, token: &str) -> Result<(), ApiError> {
    for sealed in &history.sealed {
        let found = sealed.sealed.iter().map(|text| sealer.open(token, &sealed.server_id, text)).collect::<Option<Vec<_>>>().ok_or_else(|| invalid("invalid_encrypted_content"))?;
        if let Some(message) = messages.get_mut(sealed.at) {
            message["content"] = json!(result_text(&found));
        }
    }
    Ok(())
}

/// Whether `block` is a search's results (not a failure): what
/// `usage.server_tool_use.web_search_requests` counts.
pub fn ran(block: &Value) -> bool {
    block.get("type").and_then(Value::as_str) == Some("web_search_tool_result") && block.get("content").is_some_and(Value::is_array)
}

/// The stop reason of a reply that ends with calls of the router's not run:
/// `tool_use` when the model called a tool of the caller's beside them (they
/// run when the caller sends its results), `pause_turn` when the request has
/// made its steps ([`STEPS_PER_REQUEST`]). `None`: the reply's own.
pub fn stop_reason(reply: &AssistantReply) -> Option<&'static str> {
    let searches = reply.tool_calls.iter().filter(|call| call.name == NAME).count();
    match searches {
        0 => None,
        _ if searches < reply.tool_calls.len() => Some("tool_use"),
        _ => Some("pause_turn"),
    }
}

// ------------------------------------------------------------ the loop

/// A call of the server tool the router runs.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerCall {
    pub server_id: String,
    /// The id the call goes on with in this request's messages: the row's own
    /// when its reply goes back as it came (an Anthropic row's blocks), else
    /// [`row_id_of`] (what later requests give it).
    loop_id: String,
    pub input: Value,
    pub ordinal: u32,
}

/// What the router does after a step of the model.
#[derive(Debug)]
pub enum Step {
    /// The step is the last: the reply as the caller is shown it.
    Last(AssistantReply),
    /// The router runs `calls` and the model goes on. `shown` is the step as
    /// the caller is shown it, `reply` as the model made it.
    Search { shown: AssistantReply, reply: AssistantReply, calls: Vec<ServerCall> },
}

/// A search the router ran: its block for the caller and its message for the
/// model.
#[derive(Debug, Clone)]
pub struct Searched {
    pub block: Value,
    pub message: Value,
}

/// The server tool's part of one request: the turn's count of calls, the
/// request's steps, and what they used.
pub struct Turn {
    state: AppState,
    token: TokenRecord,
    declared: Declared,
    sealer: Arc<Sealer>,
    /// The turn's calls so far, the earlier requests' and this one's.
    calls: u32,
    steps: usize,
    /// A search found the token's minute used up (`too_many_requests`): the
    /// next step is the last. Every step and every search afterwards would
    /// be the token's beyond its minute.
    spent: bool,
    /// What the steps read and wrote, summed (the caller is told the whole request's).
    usage: Option<(u64, u64)>,
}

impl Turn {
    pub fn new(state: AppState, token: TokenRecord, declared: Declared, sealer: Arc<Sealer>, turn_calls: u32) -> Self {
        Self { state, token, declared, sealer, calls: turn_calls, steps: 0, spent: false, usage: None }
    }

    /// Run the calls the messages left without a result; their blocks come
    /// first in the reply, their messages go after the request's. Those end
    /// with the calls' message or the caller's results after it: no system
    /// message that says something stands after a call without a result
    /// (`anthropic_wire::Notes`), so each result follows its call.
    pub async fn run_pending(&mut self, pending: Vec<Pending>, messages: &mut Vec<Value>) -> Vec<Value> {
        let mut blocks = Vec::with_capacity(pending.len());
        for pending in pending {
            let call = ServerCall { loop_id: row_id_of(&pending.server_id), server_id: pending.server_id, input: pending.input, ordinal: pending.ordinal };
            let searched = self.search(&call).await;
            blocks.push(searched.block);
            messages.push(searched.message);
        }
        blocks
    }

    /// What follows the step that made `reply`.
    pub fn plan(&mut self, mut reply: AssistantReply) -> Step {
        self.steps += 1;
        if let Some(usage) = reply.usage {
            let (prompt, completion) = self.usage.unwrap_or_default();
            self.usage = Some((prompt + usage.prompt_tokens, completion + usage.completion_tokens));
        }
        let searches = reply.tool_calls.iter().filter(|call| call.name == NAME).count();
        if searches == 0 {
            return Step::Last(reply);
        }
        // A reply cut short (its length, a refusal) has calls that may be cut too: not run, and not shown.
        if reply.finish_reason() != FinishReason::ToolCalls {
            reply.tool_calls.retain(|call| call.name != NAME);
            drop_searches(&mut reply);
            return Step::Last(reply);
        }
        let kept_blocks = reply.wire_blocks.is_some();
        let mut shown = reply.clone();
        let mut ids: HashMap<String, String> = HashMap::new();
        let mut calls = Vec::new();
        for call in shown.tool_calls.iter_mut().filter(|call| call.name == NAME) {
            let server_id = server_id_for(&call.id);
            self.calls += 1;
            let loop_id = if kept_blocks { call.id.clone() } else { row_id_of(&server_id) };
            calls.push(ServerCall { server_id: server_id.clone(), loop_id, input: call.arguments.clone(), ordinal: self.calls });
            ids.insert(std::mem::replace(&mut call.id, server_id.clone()), server_id);
        }
        show_searches(&mut shown, &ids);
        // The calls of a step after the minute was found used up are not run:
        // the request ends with them (`pause_turn`), as at its last step. A
        // caller that goes on sends a request of its own, which the minute
        // holds (`429 rate_limited`) before any model is called.
        if searches < reply.tool_calls.len() || self.steps >= STEPS_PER_REQUEST || self.spent {
            return Step::Last(shown);
        }
        Step::Search { shown, reply, calls }
    }

    /// The last step's reply, with what the whole request read and wrote.
    pub fn finish(&self, mut shown: AssistantReply) -> AssistantReply {
        if let Some((prompt_tokens, completion_tokens)) = self.usage {
            let context_length = shown.usage.and_then(|usage| usage.context_length);
            shown.usage = Some(ContextUsage { prompt_tokens, completion_tokens, context_length });
        }
        shown
    }

    /// Run `call`: its result for the caller and for the model. A call past
    /// `max_uses`, or one whose input has no query, is not searched.
    pub async fn search(&mut self, call: &ServerCall) -> Searched {
        let found = match self.found(call).await {
            Ok(found) => found,
            Err(code) => {
                self.spent |= code == "too_many_requests";
                return Searched {
                    block: json!({"type": "web_search_tool_result", "tool_use_id": call.server_id, "content": {"type": "web_search_tool_result_error", "error_code": code}}),
                    message: tool_message(&call.loop_id, error_text(code)),
                }
            }
        };
        let results: Vec<Value> = found
            .iter()
            .map(|result| {
                json!({"type": "web_search_result", "url": result.url, "title": result.title,
                       "encrypted_content": self.sealer.seal(&self.token.id, &call.server_id, result), "page_age": result.published})
            })
            .collect();
        Searched {
            block: json!({"type": "web_search_tool_result", "tool_use_id": call.server_id, "content": results}),
            message: tool_message(&call.loop_id, result_text(&found)),
        }
    }

    async fn found(&self, call: &ServerCall) -> Result<Vec<Found>, &'static str> {
        if call.ordinal > self.declared.max_uses {
            return Err("max_uses_exceeded");
        }
        let query = call.input.get("query").and_then(Value::as_str).ok_or("invalid_tool_input")?;
        let request = SearchRequest {
            query: query.to_string(),
            language: self.declared.language.clone(),
            allowed_domains: self.declared.allowed_domains.clone(),
            blocked_domains: self.declared.blocked_domains.clone(),
            ..SearchRequest::default()
        };
        let results = search_in_chat(&self.state, &self.token, &request).await.map_err(|error| error_code_of(&error))?;
        Ok(results.into_iter().map(found_of).collect())
    }

    /// The model goes on from the step that made `reply`, with the results of
    /// its calls (`messages`, in the calls' order).
    pub fn go_on(&self, conversation: &mut Vec<Value>, reply: AssistantReply, calls: &[ServerCall], messages: Vec<Value>) {
        let tool_calls: Vec<Value> = calls.iter().map(|call| json!({"id": call.loop_id, "function": {"name": NAME, "arguments": call.input}})).collect();
        let mut assistant = json!({"role": "assistant", "content": reply.content, "tool_calls": tool_calls});
        // An Anthropic row's blocks go back as they came: its thoughts and their signatures.
        if let Some(blocks) = reply.wire_blocks {
            assistant[WIRE_BLOCKS] = blocks;
        }
        conversation.push(assistant);
        conversation.extend(messages);
    }
}

fn tool_message(id: &str, text: String) -> Value {
    json!({"role": "tool", "tool_call_id": id, "tool_name": NAME, "content": text})
}

fn found_of(result: SearchResult) -> Found {
    Found { title: result.title, url: result.url, snippet: result.snippet, published: result.published }
}

/// The code of a failed search (`web_search_tool_result_error`) for what the
/// search answered (`search_in_chat`'s codes, ai-router-web-search-w1-2026-11-07.md).
fn error_code_of(error: &ApiError) -> &'static str {
    match error.code() {
        "query_too_long" => "query_too_long",
        "rate_limited" | "too_many_running" => "too_many_requests",
        _ if error.status() == StatusCode::BAD_REQUEST => "invalid_tool_input",
        // `unavailable`, `not_configured`, and a policy that changed since the request was read.
        _ => "unavailable",
    }
}

/// The blocks of a reply as it came (an Anthropic row's) with the calls of the
/// server tool shown as the router's (`ids`: the model's id to the router's).
fn show_searches(reply: &mut AssistantReply, ids: &HashMap<String, String>) {
    let Some(blocks) = reply.wire_blocks.as_mut().and_then(|kept| kept.get_mut("content")).and_then(Value::as_array_mut) else { return };
    for block in blocks.iter_mut() {
        let is_search = block.get("type").and_then(Value::as_str) == Some("tool_use") && block.get("name").and_then(Value::as_str) == Some(NAME);
        let Some(server_id) = block.get("id").and_then(Value::as_str).and_then(|id| ids.get(id)).filter(|_| is_search) else { continue };
        *block = json!({"type": "server_tool_use", "id": server_id, "name": NAME, "input": block.get("input").cloned().unwrap_or_else(|| json!({}))});
    }
}

/// The blocks of a reply as it came without the calls of the server tool.
fn drop_searches(reply: &mut AssistantReply) {
    if let Some(blocks) = reply.wire_blocks.as_mut().and_then(|kept| kept.get_mut("content")).and_then(Value::as_array_mut) {
        blocks.retain(|block| !(block.get("type").and_then(Value::as_str) == Some("tool_use") && block.get("name").and_then(Value::as_str) == Some(NAME)));
    }
}

#[cfg(test)]
mod tests;
