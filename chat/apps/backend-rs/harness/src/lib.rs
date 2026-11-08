//! The chat's harness: the loop of a turn and the tools it runs itself
//! (ai-router-2026-11-01.md B5).
//!
//! The harness builds on the crates AI-Router gives its callers (`ai-contract`,
//! `llm-wire`) and on the chat's foundations (`ai-chat-base`), never on `fs` (the backend): the
//! two are to live in different repositories (section 10 of the plan), and
//! `guards` keeps the direction. What the loop needs of the app that runs it
//! it is given: the settings now, the cards waiting for a click and the files
//! of a conversation (`ports`), and the tools of the app (`contract`,
//! `host_tools`).


use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use rust_mcp_sdk::schema::{
    CallToolRequestParams, ClientCapabilities, ClientRoots, GetPromptRequestParams, Implementation,
    InitializeRequestParams, ListRootsResult, ReadResourceRequestParams, RequestParams, Root,
    RpcError, LATEST_PROTOCOL_VERSION,
};
use rust_mcp_sdk::{
    mcp_client::client_runtime, ClientSseTransport, ClientSseTransportOptions, McpClient,
    RequestOptions, StdioTransport, StreamableTransportOptions, ToMcpClientHandler,
    TransportOptions,
};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::path::Path as FsPath;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::fs;
#[cfg(test)]
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use uuid::Uuid;
use llm_wire::llm::{AssistantReply, ContextUsage, ToolCall};
use llm_wire::tool_draft::Drafted;
use crate::text::{normalize_whitespace, trim_text};

// What an app that calls a turn reads and writes lives in the host contract; the
// paths stay. So does which built-in tools a turn may have (`tool_policy`, C2b of
// chat-product-split-2026-11-07.md), which the chat reads of its own contract and
// never of `ai-contract` (`guards`), and what a token's turns can do
// (`capabilities`, C6), which the chat server answers.
pub use ai_host_contract::{capabilities, contract, error_text, limits, lines, text, tool_policy, wire};

pub mod catalog;
pub mod deployment;
pub mod language;
pub mod ports;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
// The reader of the chat's sources the guards share is the foundations' (the
// path stays for the guards of the harness and the server).
#[cfg(any(test, feature = "test-support"))]
pub use ai_chat_base::source_tokens;
pub mod agent_step;
pub mod approval;
pub mod args;
pub mod ask_user;
pub mod chat_lookup;
pub mod code_sandbox;
#[cfg(test)]
mod code_sandbox_tests;
pub mod dispatch;
pub mod followup;
pub mod host_tools;
pub mod http_request;
pub mod llm_calls;
pub mod loop_context;
pub mod loop_guard;
pub mod loop_support;
pub mod mcp;
pub mod pending;
pub mod prompt;
pub mod result;
pub mod router_call;
pub mod rows;
pub mod run_code;
pub mod schema;
pub mod searxng;
pub mod simulation;
pub mod subagent;
pub mod todo_tool;
pub mod tool_index;
pub mod tool_set;
pub mod tool_spec;
pub mod trace;
pub mod turn_loop;
pub mod turn_settings;
pub mod turn_stop;

pub use catalog::*;
pub use deployment::*;
pub use contract::*;
pub use language::*;
pub use limits::*;
pub use ports::*;
pub use agent_step::*;
pub use approval::*;
pub use args::*;
pub use ask_user::*;
pub use chat_lookup::*;
pub use dispatch::*;
pub use error_text::*;
pub use followup::*;
pub use host_tools::*;
pub use http_request::*;
pub use llm_calls::*;
pub use loop_context::*;
pub use loop_guard::*;
pub use loop_support::*;
pub use mcp::*;
pub use pending::*;
pub use prompt::*;
pub use result::*;
pub use router_call::{plain_code, RouterAnswer, RouterAsk, RouterSink, ROUTER_IDLE};
pub use rows::*;
pub use run_code::*;
pub use schema::*;
pub use searxng::*;
pub use simulation::*;
pub use subagent::*;
pub use todo_tool::*;
pub use tool_index::*;
pub use tool_set::*;
pub use tool_spec::*;
pub use trace::*;
pub use turn_loop::*;
pub use turn_settings::*;
pub use turn_stop::*;
pub use wire::*;

#[cfg(test)]
mod guards;
