//! `GET /v1/capabilities` (chat-product-split-2026-11-07.md section 3, C6): what a
//! turn of the calling token can do now, for an app's server and for the chat's
//! screen (`ai_host_contract::capabilities` is the shape).
//!
//! It is made the way a turn is made, with the turn's own pieces, so it says what
//! a turn would be offered (a turn's `builtin` aside, which is the request's):
//!
//! - the tools: the token's step and a short token's narrowing (its policy is
//!   narrowed already), over the MCP servers of the machine
//!   (`settings::steps_policy`); then the machine's switches, the harness's rows
//!   (`offered_tools`) and the server's own (`ChatMedia::offered`), with what the
//!   round last heard of AI-Router's services; and the MCP servers' tools as their
//!   last list says;
//! - the models: the token's connections in its order, AI-Router's rows and
//!   bundles as the round last heard them (`upstream::router_entries`), an external
//!   API's as the file names them, with what the round heard its server say;
//! - the limits: the token's policy and the machine's file.
//!
//! Nothing is asked of anyone: AI-Router, the external APIs and the MCP servers are
//! read as they were last heard (`liveness`; a list of an MCP server that is old is
//! fetched behind the answer). The answer is the token's alone: its connections,
//! its binding's AI-Router, its tools, never another's; and it carries no URL, no
//! key, no name of the bound AI-Router token, and no upstream's name of a model.

use crate::api::{ApiError, AppState, Principal};
use crate::connections::Reach as ConnectionReach;
use crate::files::Holder;
use crate::liveness::ExternalState;
use crate::tokens::TokenRecord;
use crate::turns::media::ChatMedia;
use crate::turns::ports::{ChatReach, TurnFiles};
use crate::turns::upstream::{self, TurnAsk, Unheard};
use ai_contract::lease::LeaseClass;
use ai_harness::capabilities::{
    Capabilities, ConnectionInfo, ConnectionKind, ConnectionState, RouterInfo, RouterService, RowInfo, RowKind, RowState, ServerInfo, ServiceInfo, ServiceState, ShortInfo, TokenInfo, ToolsInfo,
};
use ai_harness::tool_policy::{mcp_provider, ToolPolicy, MCP_PREFIX};
use ai_harness::{delegable_rows, offered_tools, ModelRow, Offer, Tool, TOOL_SEARCH_TOOL};
use axum::extract::State;
use axum::http::HeaderMap;
use axum::{Extension, Json};
use llm_wire::llm::{Abilities, LlmClient, LlmProvider};
use std::sync::Arc;

/// `GET /v1/capabilities`. An app's token may name an end user
/// (`X-AI-End-User`), whose room for files a turn of theirs is held to; a short
/// token is its own end user's (one that names another is refused).
pub async fn show(State(state): State<AppState>, Extension(Principal(token)): Extension<Principal>, headers: HeaderMap) -> Result<Json<Capabilities>, ApiError> {
    let named = crate::file_api::named_end_user(&headers)?;
    let end_user = token.end_user_for(named.as_deref())?.map(str::to_string);
    let holder = Holder::of(&token, end_user.as_deref())?;
    Ok(Json(answer(&state, &token, end_user.as_deref(), holder).await))
}

/// What a turn of `token` (for `end_user`, whose files `holder` keeps) can do now.
async fn answer(state: &AppState, token: &TokenRecord, end_user: Option<&str>, holder: Holder) -> Capabilities {
    let turns = &state.turns;
    let policy = &token.policy;
    let servers = crate::turns::run::configured_servers(turns);
    let tools = crate::turns::settings::steps_policy(&policy.access(), &servers);
    let ask = TurnAsk { token, end_user, class: LeaseClass::Interactive };

    // AI-Router as the round last heard it, when a turn of the token may use it.
    let heard = crate::turns::run::uses_router(turns, policy, &tools).then(|| upstream::heard(turns, token));
    let side = heard.as_ref().and_then(|heard| heard.as_ref().ok()).and_then(|(capabilities, _)| upstream::side_of(turns, &ask, capabilities.clone()));
    let router = heard.as_ref().map(|heard| match heard {
        Ok((_, at)) => RouterInfo { state: ConnectionState::Up, checked_at: Some(*at) },
        Err(unheard) => RouterInfo { state: unheard_state(*unheard), checked_at: unheard_at(*unheard) },
    });

    // The connections and their models, in the token's order.
    let (mut connections, mut rows, mut model_rows) = (Vec::new(), Vec::new(), Vec::<ModelRow>::new());
    for name in &policy.connections {
        // One the machine does not have is the operator's mistake (a turn says it,
        // `connection_not_configured`); nothing of it is known to describe.
        let Some(connection) = turns.connections.get(name) else { continue };
        match &connection.reach {
            ConnectionReach::Router => {
                let state = router.as_ref().map_or(ConnectionState::Unavailable, |router| router.state);
                connections.push(ConnectionInfo { name: name.clone(), kind: ConnectionKind::AiRouter, state, checked_at: router.as_ref().and_then(|router| router.checked_at) });
                if let (Some(side), Some(url), Some(bound)) = (&side, turns.router.as_deref(), token.router_token.as_ref()) {
                    for entry in upstream::router_entries(side.said()) {
                        let offers = &entry.offers;
                        rows.push(RowInfo {
                            id: ModelRow::key(name, entry.id),
                            name: entry.id.to_string(),
                            connection: name.clone(),
                            label: entry.label.unwrap_or(entry.id).to_string(),
                            kind: if entry.bundle { RowKind::Bundle } else { RowKind::Row },
                            state: entry.state,
                            external: entry.external,
                            context_length: offers.context_length,
                            images: offers.images,
                            thinking: offers.thinking,
                            thinking_levels: offers.thinking_levels.clone().filter(|levels| !levels.is_empty()),
                            tools: offers.tools,
                        });
                    }
                    model_rows.extend(upstream::rows_of_capabilities(side.said(), connection, url, bound, &ask, side.places()));
                }
            }
            ConnectionReach::Direct { provider, .. } => {
                let external = turns.liveness.external(name);
                let state = external.as_ref().map_or(ConnectionState::Unknown, |heard| match heard.state {
                    ExternalState::Up => ConnectionState::Up,
                    ExternalState::Down => ConnectionState::Down,
                    ExternalState::Refused => ConnectionState::Refused,
                });
                connections.push(ConnectionInfo { name: name.clone(), kind: if *provider == LlmProvider::Anthropic { ConnectionKind::Anthropic } else { ConnectionKind::Openai }, state, checked_at: external.as_ref().map(|heard| heard.at_ms) });
                let direct = connection.direct_rows();
                for row in &direct {
                    // What its server said in the round, else what the file says (the same rule).
                    let offers: Abilities = external.as_ref().and_then(|heard| heard.abilities.get(&row.name).cloned()).unwrap_or_else(|| turns.models.abilities_as_written(&LlmClient::new(&row.wire, &ai_harness::llm_http(&turns.clients))));
                    rows.push(RowInfo {
                        id: row.id.clone(),
                        name: row.name.clone(),
                        connection: name.clone(),
                        // The operator's label, else its name (the row's own: `Connection::direct_rows`).
                        label: row.label.clone(),
                        kind: RowKind::Row,
                        state: match state {
                            ConnectionState::Up => RowState::Up,
                            ConnectionState::Down | ConnectionState::Refused => RowState::Down,
                            ConnectionState::Unknown | ConnectionState::Unavailable => RowState::Unknown,
                        },
                        external: row.external,
                        context_length: offers.window,
                        images: offers.images,
                        thinking: offers.thinking,
                        thinking_levels: Some(offers.thinking_levels).filter(|levels| !levels.is_empty()),
                        tools: offers.tools,
                    });
                }
                model_rows.extend(direct);
            }
        }
    }

    // AI-Router's services the token's tools call, as AI-Router last said.
    let services = RouterService::ALL
        .into_iter()
        .filter(|service| match service {
            RouterService::Search => crate::turns::run::searches_through_router(turns, &tools),
            service => crate::turns::media::calls(&tools, service.kind()),
        })
        .map(|service| ServiceInfo {
            kind: service,
            state: match &heard {
                Some(Ok((capabilities, _))) => match capabilities.service(service.kind()).map(|known| known.state) {
                    Some(ai_router_client::Availability::Up) => ServiceState::Up,
                    Some(ai_router_client::Availability::Down) => ServiceState::Down,
                    Some(ai_router_client::Availability::Unknown) => ServiceState::Unknown,
                    Some(ai_router_client::Availability::Unavailable) | None => ServiceState::Unavailable,
                },
                Some(Err(Unheard::NotYet | Unheard::Stale { .. })) => ServiceState::Unknown,
                Some(Err(_)) | None => ServiceState::Unavailable,
            },
        })
        .collect();

    let names = offered_names(state, token, holder, &tools, model_rows, side).await;
    let listed = |server: &&String| servers.contains(server) && policy.access().has_provider(&mcp_provider(server));
    let mcp_servers: Vec<String> = policy.mcp_servers.iter().filter(listed).cloned().collect();
    let files = &state.files;
    Capabilities {
        server: ServerInfo { name: "ai-chat".to_string(), version: env!("CARGO_PKG_VERSION").to_string() },
        token: TokenInfo {
            id: token.short.is_none().then(|| token.id.clone()),
            name: token.short.is_none().then(|| token.name.clone()),
            rate_per_minute: policy.rate_per_minute,
            concurrency: policy.concurrency,
            concurrency_per_user: policy.user_concurrency(),
            files_bytes: policy.files_bytes,
            files_bytes_per_user: policy.user_files_bytes(),
            files_ttl_seconds: policy.files_ttl_seconds,
            max_file_bytes: files.config().max_file_bytes(),
            session_tokens_per_user: token.short.is_none().then_some(policy.session_tokens_per_user),
            skip_confirmation: policy.skip_confirmation,
        },
        short: token.short.as_ref().map(|short| ShortInfo { end_user: short.end_user.clone(), expires_at: short.expires_at }),
        router,
        connections,
        rows,
        services,
        tools: ToolsInfo {
            // The built-in providers, and the MCP servers the token lists (not the machine's others).
            providers: tools.providers.iter().filter(|(provider, _)| provider.strip_prefix(MCP_PREFIX).is_none_or(|server| policy.mcp_servers.iter().any(|listed| listed == server))).map(|(provider, on)| (provider.clone(), *on)).collect(),
            off: tools.tools.iter().filter(|(_, on)| !**on).map(|(tool, _)| tool.clone()).collect(),
            names,
        },
        mcp_servers,
    }
}

/// The built-in tools a turn of `token` is offered now, `builtin` aside: the
/// harness's rows, the server's own tools and the MCP servers' tools, each by the
/// pieces a turn is made of; `tool_search` only when something of them is
/// deferred (as a turn's tool set has it).
async fn offered_names(state: &AppState, token: &TokenRecord, holder: Holder, tools: &ToolPolicy, rows: Vec<ModelRow>, side: Option<Arc<crate::turns::services::RouterSide>>) -> Vec<String> {
    let turns = &state.turns;
    // `task` is offered on a row a child may run on: some row answers and is not
    // known not to call tools (a turn's rows are one connection's, its parent's own
    // row among them).
    let delegable: Vec<ModelRow> = rows.iter().filter(|row| !delegable_rows(std::slice::from_ref(*row), Some(*row)).is_empty()).cloned().collect();
    let settings = Arc::new(crate::turns::settings::turn_settings(&turns.config, turns.runs_code(), &token.policy, rows, tools.clone()));
    let reach = Arc::new(ChatReach { deployment: turns.deployment.clone(), router: side });
    let offer = Offer::new(&settings, reach.as_ref(), &delegable);
    let mut names: Vec<String> = offered_tools(&offer).into_iter().map(|tool| tool.name().to_string()).collect();
    let files = Arc::new(TurnFiles::new(state.files.clone(), holder, String::new()));
    names.extend(ChatMedia::new(turns.clone(), files, reach.clone(), settings.clone()).offered().into_iter().map(str::to_string));
    names.extend(turns.chat.mcp.offered_names(tools).await);
    // The server's own tools and the MCP servers' start deferred; the harness's by their rows.
    let deferred = names.iter().any(|name| name != TOOL_SEARCH_TOOL && Tool::named(name).is_none_or(|tool| tool.spec().defer));
    if !deferred {
        names.retain(|name| name != TOOL_SEARCH_TOOL);
    }
    names
}

/// The state of AI-Router not heard for a token.
fn unheard_state(unheard: Unheard) -> ConnectionState {
    match unheard {
        Unheard::NoRouter | Unheard::Unbound => ConnectionState::Unavailable,
        Unheard::Refused => ConnectionState::Refused,
        Unheard::NotYet | Unheard::Stale { .. } => ConnectionState::Unknown,
    }
}

/// When AI-Router last answered for the token, when it did.
fn unheard_at(unheard: Unheard) -> Option<i64> {
    match unheard {
        Unheard::Stale { at_ms } => at_ms,
        _ => None,
    }
}

