//! The models a turn may run on: the rows of the connection its model is on
//! (chat-product-split-2026-11-07.md section 2, C2).
//!
//! The chat server keeps a table of connections. One is AI-Router, called in
//! Anthropic's form with the extension headers (`router_call`): its rows and
//! bundles are what the AI-Router token bound to the chat token may use, as
//! `GET /v1/capabilities` says. The others are external APIs the server calls
//! itself through `llm-wire`'s client (`Via::Direct`): their models are written
//! in the server's file. A turn's rows are the rows of one connection, so a
//! task's child runs on the parent's connection and nowhere else.
//!
//! Which row of a bundle answers, a row's slots and the GPU it runs on are
//! AI-Router's: nothing here waits for a slot or holds a model.
//!
//! A row is known by its connection and its name together (`ModelRow::id`,
//! `<connection>/<name>`): two connections may each have a model of the same
//! name (AI-Router's row `gemma` and an external API's `gemma`), and what a card
//! approved for one must not go to the other (SE-33). Every comparison of rows
//! is of that one value; the name alone is what the turn's `model` and a task's
//! `model_id` are looked for by, among the rows of one connection.

use super::*;
use ai_contract::lease::LeaseClass;
use llm_wire::llm::LlmRow;

/// How a row is called.
#[derive(Clone)]
pub enum Via {
    /// The row's own server, through `llm-wire`'s client: a connection to an
    /// external API (OpenAI-compatible or Anthropic) that the server calls itself.
    Direct,
    /// AI-Router's compatible API in Anthropic's form (`router_call`): the
    /// row's `wire` holds AI-Router's address, the bound AI-Router token as its
    /// key, and the name AI-Router knows the row or the bundle by.
    Router(Arc<RouterLink>),
}

impl std::fmt::Debug for Via {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Via::Direct => f.write_str("Direct"),
            Via::Router(link) => f.debug_tuple("Router").field(link).finish(),
        }
    }
}

/// What the rows of one turn on AI-Router share: who the turn is for, its
/// class, the calls the bound AI-Router token may have at once, and the rows
/// the token may name.
pub struct RouterLink {
    /// The app's user, sent as `metadata.user_id` (R1): AI-Router takes turns
    /// between the users of a token, and keeps a bundle's row for each.
    pub end_user: Option<String>,
    /// Sent as `X-AI-Priority`.
    pub class: LeaseClass,
    /// The calls of the bound AI-Router token that may run at once, which
    /// AI-Router counts (its token's `concurrency` for the class): a call waits
    /// here for a place rather than being refused by AI-Router in the middle of
    /// a turn. Shared by every turn of that AI-Router token.
    pub calls: Arc<tokio::sync::Semaphore>,
    /// The rows (not the bundles) the bound token may name: a turn on one of
    /// them can be held to it (`TurnModels::follow_on`, `RowClient`).
    pub named_rows: HashSet<String>,
    /// How long a step may go without a byte from AI-Router before it is given
    /// up (`router_call::ROUTER_IDLE`).
    pub idle: Duration,
}

impl std::fmt::Debug for RouterLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The end user's name is not logged.
        f.debug_struct("RouterLink").field("class", &self.class).field("calls", &self.calls.available_permits()).field("named_rows", &self.named_rows.len()).field("idle", &self.idle).finish()
    }
}

/// One model a turn may name: a row of AI-Router, one of its bundles, or a
/// model of an external API's connection.
#[derive(Debug, Clone)]
pub struct ModelRow {
    /// What a card, the turn and every comparison name it by: its connection
    /// and its name (`ModelRow::key`).
    pub id: String,
    /// What its connection calls it: a row's id or a bundle's name of
    /// AI-Router's, or the id the server's file gives a model of an external API.
    /// What the turn's `model` and a task's `model_id` name.
    pub name: String,
    pub label: String,
    /// The connection it is on (`[[connections]] name`).
    pub connection: String,
    /// What a call reads: the family, the address, the key, the model's name
    /// and what the model offers (the window, pictures, thinking).
    pub wire: LlmRow,
    /// Whether what a read returns waits for the user's click before the model
    /// reads it (SR-25): the connection's.
    pub confirm_reads: bool,
    /// Whether what is sent to it may leave the operator's network: a hosted
    /// API (SR-45). Every model of an external API's connection does.
    pub external: bool,
    /// Whether it may be given work: not found down.
    pub up: bool,
    /// Whether the model calls tools, as its server says; `None`: not known.
    pub tools: Option<bool>,
    /// An AI-Router bundle: AI-Router chooses which of its rows answers.
    pub bundle: bool,
    pub via: Via,
}

impl ModelRow {
    /// The one value a row is known by: `<connection>/<name>`. A connection's name
    /// has no `/` (the server's file holds it to letters, digits, `-`, `_`, `.`),
    /// so the first `/` ends it.
    pub fn key(connection: &str, name: &str) -> String {
        format!("{connection}/{name}")
    }

    /// A model of an external API's connection named `name`, called by
    /// `llm-wire`'s client. The row its wire is called by is the row's own key
    /// (what the catalog remembers of a model is by it).
    pub fn direct(connection: &str, name: &str, mut wire: LlmRow, confirm_reads: bool) -> Self {
        let id = Self::key(connection, name);
        wire.id = id.clone();
        Self { id, name: name.to_string(), label: wire.model.clone(), connection: connection.to_string(), wire, confirm_reads, external: true, up: true, tools: None, bundle: false, via: Via::Direct }
    }

    pub fn router_link(&self) -> Option<&Arc<RouterLink>> {
        match &self.via {
            Via::Router(link) => Some(link),
            Via::Direct => None,
        }
    }

    /// Whether a call of it goes to AI-Router.
    pub fn on_router(&self) -> bool {
        self.router_link().is_some()
    }
}

/// The row a card names as the one its result goes to, as a card shows it: what
/// it is called, how the screen names it, and whether its reads wait for a click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardRow {
    pub id: String,
    pub label: String,
    pub confirm_reads: bool,
    /// Whether the turn's later steps go to that row: not on a bundle that may
    /// reach a hosted API the turn is not held to (`TurnModels::may_move`), where
    /// "always allow" lets no read through.
    pub fixed: bool,
}

/// The row whose key is `id` (`ModelRow::key`), if the turn's rows have it:
/// what a card names, which nothing but the key matches.
pub fn find_row<'a>(rows: &'a [ModelRow], id: &str) -> Option<&'a ModelRow> {
    let id = id.trim();
    rows.iter().find(|row| row.id == id)
}

/// The row a turn's `model` or a task's `model_id` names: its key, else its name
/// among the rows of the one connection a turn runs on.
pub fn find_named<'a>(rows: &'a [ModelRow], name: &str) -> Option<&'a ModelRow> {
    let name = name.trim();
    find_row(rows, name).or_else(|| rows.iter().find(|row| row.name == name))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model of an external API is on a hosted API, and its reads wait as its
    /// connection says.
    #[test]
    fn a_model_of_an_external_api_reaches_out_and_its_reads_wait_as_its_connection_says() {
        let wire = crate::testing::wire_row("gpt", llm_wire::llm::LlmProvider::OpenAi, "https://api.example.com/v1", "gpt-x");
        let row = ModelRow::direct("cloud", "gpt", wire.clone(), false);
        assert_eq!((row.id.as_str(), row.name.as_str(), row.wire.id.as_str(), row.connection.as_str()), ("cloud/gpt", "gpt", "cloud/gpt", "cloud"));
        assert_eq!((row.external, row.confirm_reads, row.on_router()), (true, false, false));
        assert!(ModelRow::direct("cloud", "gpt", wire, true).confirm_reads);
        let rows = vec![row];
        assert!(find_row(&rows, " cloud/gpt ").is_some() && find_row(&rows, "gpt").is_none(), "a card's row is the key alone");
        assert!(find_named(&rows, "gpt").is_some() && find_named(&rows, "cloud/gpt").is_some() && find_named(&rows, "other").is_none());
    }

    /// The key and the end user's name are in no `Debug` of a row.
    #[test]
    fn a_rows_key_and_its_users_name_are_not_in_its_debug() {
        let mut wire = crate::testing::wire_row("r", llm_wire::llm::LlmProvider::Anthropic, "http://127.0.0.1:8700", "r");
        wire.api_key = Some("air_secret-key".to_string());
        let link = Arc::new(RouterLink { end_user: Some("alice-secret".to_string()), class: LeaseClass::Interactive, calls: Arc::new(tokio::sync::Semaphore::new(2)), named_rows: HashSet::new(), idle: crate::router_call::ROUTER_IDLE });
        let row = ModelRow { via: Via::Router(link), ..ModelRow::direct("router", "r", wire, true) };
        let shown = format!("{row:?}");
        assert!(!shown.contains("air_secret-key") && !shown.contains("alice-secret"), "{shown}");
    }
}
