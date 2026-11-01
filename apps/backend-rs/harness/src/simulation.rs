//! `create_simulation`: a page the model writes, run in the conversation
//! (chat-features-2026-10-22.md M).
//!
//! The model writes one HTML document, scripts and styles inline. The page is
//! kept in the conversation and nowhere else: filed as an attachment of the
//! turn's message (the trace holds only its id, title and size, as with
//! `run_code`'s figures), so it survives a reload and goes with the
//! conversation. It is never served to be opened as a page: the attachment
//! endpoint sends anything that is not an image, audio or video as a
//! download.
//!
//! The screen runs it in `/simulation-frame.html`, a sandbox without
//! `allow-same-origin` under a policy that loads nothing and opens no connection of its own kind
//! (`SIMULATION_FRAME_CONTENT_SECURITY_POLICY`; WebRTC is closed by `webrtc 'block'` only in the
//! browsers that have the directive), and only when the user presses
//! the button: the code is the model's, written from whatever it had read.

use super::*;

pub const SIMULATION_TOOL: &str = "create_simulation";

/// The most a page may be: also the frame's own limit (simulation-frame.html).
pub const SIMULATION_MAX_BYTES: usize = 200 * 1024;
pub const TITLE_MAX_CHARS: usize = 80;

pub fn create_simulation_tool_definition() -> ToolDef {
    tool_def(
        SIMULATION_TOOL,
        "動かして見せるシミュレーション (物理・アルゴリズム・グラフなど) を、1 つの HTML として会話の中に出します。\
         利用者が「動かす」を押すと、外へつながらない枠の中で動きます。HTML は JS と CSS を中に書き、200 KB までです。",
        object_schema(
            json!({
                "title": {"type": "string", "description": "シミュレーションの題 (80 字まで)"},
                "html": {"type": "string", "description": "完全な HTML (<!doctype html> から)。JS・CSS は中に書く。外のファイル・CDN・fetch・WebSocket・フォームの送信は使えない。画像は data: か canvas/SVG で描く。200 KB まで"},
            }),
            &["title", "html"],
        ),
    )
}

/// What the screen is told of the page: where to fetch it and what to call it.
#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SimulationPayload {
    /// `id`, `title`, `size` of the page the conversation holds.
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub simulation: Value,
}

/// A note for the model about what the frame will refuse: an address in the
/// page that is not the SVG namespace or a plain link in the text.
pub fn external_use_note(html: &str) -> Option<&'static str> {
    let lower = html.to_ascii_lowercase();
    let loads = ["src=\"http", "src='http", "src=http", "src=\"//", "href=\"http", "url(http", "url(\"http", "url('http", "@import", "fetch(", "xmlhttprequest", "websocket(", "eventsource("]
        .iter()
        .any(|needle| lower.contains(needle));
    loads.then_some("注意: このページには外のファイルや通信を使っていそうな箇所があります。枠はそれらをすべて止めます。必要なものは HTML の中に書き込んでください。")
}

pub async fn create_simulation_impl(
    state: &ChatContext,
    call: &ToolCall,
    step: usize,
    turn: Option<&TurnRecord>,
) -> Result<ToolResult, ToolError> {
    let title = field_str(&call.arguments, "title").map(|text| text.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
    if title.is_empty() {
        return Err("title is required".into());
    }
    let title = trim_text(&title, TITLE_MAX_CHARS);
    let html = field_str(&call.arguments, "html").unwrap_or("");
    if html.trim().is_empty() {
        return Err("html is required".into());
    }
    if html.len() > SIMULATION_MAX_BYTES {
        return Err(ToolError::from(format!(
            "html が大きすぎます ({} バイト。{} バイトまで)。短くするか、繰り返しの部分を関数にまとめてください",
            html.len(),
            SIMULATION_MAX_BYTES
        )));
    }
    let Some(turn) = turn else {
        return Err(ToolError::final_error("この会話は保存されていないので、シミュレーションを出せません"));
    };
    let attachment_id = state
        .chat_files
        .append(&turn.assistant_message_id, None, "document", "simulation.html", "text/html", html.len() as i64)
        .map_err(|error| {
            tracing::warn!(%error, "create_simulation: recording the page failed");
            ToolError::final_error("シミュレーションを保存できませんでした")
        })?;
    if !state.chat_files.write_bytes(&turn.session_id, &attachment_id, html.as_bytes()).await {
        return Err(ToolError::final_error("シミュレーションを保存できませんでした"));
    }
    let mut content = format!(
        "シミュレーション「{title}」を会話に出しました ({} バイト)。利用者が「動かす」を押すと動きます。何が動くかを、答えの中で短く説明してください。",
        html.len()
    );
    if let Some(note) = external_use_note(html) {
        content.push('\n');
        content.push_str(note);
    }
    let mut result = ToolResult::ok(&call.name, &call.id, step, content);
    result.payload = ToolPayload::Simulation(SimulationPayload {
        simulation: json!({"id": attachment_id, "title": title, "size": html.len()}),
    });
    Ok(result)
}
