//! The events of a turn as the router sends them (ai-router-2026-11-01.md
//! section 7), made of the events the loop makes. The loop names them for the
//! screen of RAG-System; the router's names are the ones of the plan, and a
//! card that stops the turn is an event of its own.
//!
//! | the loop | the router |
//! | --- | --- |
//! | `draft_token`, `token` | `content` |
//! | `tool_result`, `tool_error` | `tool_end` (+ `approval_required` or `ask_user` for a card) |
//! | `thinking`, `tool_draft`, `tool_start`, `context`, `todo`, `host_tool_call` | the same |
//! | `assistant_text` | `assistant_text`: the text of step `step` was not the answer |
//! | `status`, `subagent_start`, `subagent_done` | the same |

use super::wire::{ToolEnd, TurnEvent};
use ai_harness::{approval_key, is_question, ApprovalCard, CardFormat, CardPreview, Question};
use serde_json::{json, Value};

fn renamed(mut event: Value, to: &str) -> Value {
    if let Some(fields) = event.as_object_mut() {
        fields.insert("type".to_string(), json!(to));
    }
    event
}

/// The card of a pending operation as a caller reads it: what to show
/// (`title`, `summary`, `preview`), the key "always allow" is kept by, and the
/// kind the caller draws it by. A card a caller's tool made is the card the
/// caller gave; the harness's own are made of what the operation says.
pub fn card_of(pending: &Value) -> ApprovalCard {
    let kind = pending.get("kind").and_then(Value::as_str).unwrap_or("operation");
    if let Some(card) = pending.get("card").filter(|card| card.is_object()) {
        if let Ok(mut card) = serde_json::from_value::<ApprovalCard>(card.clone()) {
            card.kind.get_or_insert_with(|| kind.to_string());
            return card;
        }
    }
    let target = pending.get("target").cloned().unwrap_or(Value::Null);
    let title = target.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()).unwrap_or(kind);
    let summary = pending.pointer("/preview/summary").and_then(Value::as_str).unwrap_or_default();
    ApprovalCard {
        title: title.to_string(),
        summary: summary.to_string(),
        preview: pending
            .get("arguments")
            .filter(|arguments| !arguments.is_null())
            .map(|arguments| CardPreview { format: CardFormat::Json, body: serde_json::to_string_pretty(arguments).unwrap_or_default() }),
        approval_key: Some(approval_key(pending)),
        kind: Some(kind.to_string()),
        fields: None,
    }
}

/// The events the router sends for one the loop made.
pub fn to_wire(event: Value) -> Vec<Value> {
    let kind = event.get("type").and_then(Value::as_str).unwrap_or_default().to_string();
    match kind.as_str() {
        "draft_token" | "token" => vec![renamed(event, "content")],
        "tool_result" | "tool_error" => {
            let pending = event.get("pending_operation").filter(|pending| !pending.is_null()).cloned();
            // The end goes out as the type that says what it is (`ToolEnd`).
            let end = match ToolEnd::of(event.clone()) {
                Some(end) => end.into_value(),
                None => {
                    tracing::warn!("a tool's result did not read as a tool's end");
                    renamed(event, "tool_end")
                }
            };
            let mut out = vec![end];
            if let Some(pending) = pending {
                let operation_id = pending.get("operation_id").and_then(Value::as_str).unwrap_or_default().to_string();
                if is_question(&pending) {
                    let questions = pending.pointer("/arguments/questions").cloned().and_then(|questions| serde_json::from_value::<Vec<Question>>(questions).ok()).unwrap_or_default();
                    out.push(TurnEvent::AskUser { operation_id, questions, card: card_of(&pending) }.into_value());
                } else {
                    let kind = pending.get("kind").and_then(Value::as_str).unwrap_or("operation").to_string();
                    out.push(TurnEvent::ApprovalRequired { operation_id, kind, approval_key: approval_key(&pending), card: card_of(&pending) }.into_value());
                }
            }
            out
        }
        "thinking" | "tool_draft" | "tool_start" | "context" | "todo" | "host_tool_call" | "assistant_text" | "status" | "subagent_start" | "subagent_done" => vec![event],
        // What the router itself says of the turn goes as it is.
        "turn_started" | "files" | "turn_end" | "error" | "operation_done" => vec![event],
        // Nothing else is the router's to send: the closing events (`metadata`,
        // `done`) are made by the turn's own end, and `session` and
        // `tool_progress` are an app's own (`LoopEvent`).
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loops_names_become_the_plans() {
        assert_eq!(to_wire(json!({"type": "draft_token", "content": "a", "step": 1})), [json!({"type": "content", "content": "a", "step": 1})]);
        assert_eq!(to_wire(json!({"type": "thinking", "content": "t"}))[0]["type"], "thinking");
        assert!(to_wire(json!({"type": "metadata"})).is_empty() && to_wire(json!({"type": "done"})).is_empty());
    }

    /// A result with a card is the end of the tool's call and the card.
    #[test]
    fn a_card_is_an_event_of_its_own() {
        let card = json!({"operation_id": "op1", "kind": "host_tool", "approval_key": "host:app:notes", "card": {"title": "メモ", "summary": "書く", "approval_key": "host:app:notes"}});
        let events = to_wire(json!({"type": "tool_result", "tool": "write_note", "call_id": "c1", "step": 1, "content": "待ち", "pending_operation": card}));
        assert_eq!(events.iter().map(|event| event["type"].as_str().unwrap()).collect::<Vec<_>>(), ["tool_end", "approval_required"]);
        assert!(events[0].get("pending_operation").is_none() && events[0]["ok"] == true);
        assert_eq!((events[1]["operation_id"].as_str(), events[1]["approval_key"].as_str(), events[1]["card"]["kind"].as_str()), (Some("op1"), Some("host:app:notes"), Some("host_tool")));

        let ask = json!({"operation_id": "op2", "kind": "ask_user", "arguments": {"questions": [{"question": "どれ?"}]}, "preview": {"summary": "質問"}});
        let events = to_wire(json!({"type": "tool_result", "tool": "ask_user", "call_id": "c2", "step": 1, "content": "", "pending_operation": ask}));
        assert_eq!(events[1]["type"], "ask_user");
        assert_eq!(events[1]["questions"][0]["question"], "どれ?");

        let failed = to_wire(json!({"type": "tool_error", "tool": "x", "call_id": "c3", "step": 1, "content": "失敗", "error": "失敗"}));
        assert_eq!((failed.len(), failed[0]["type"].as_str(), failed[0]["ok"].as_bool()), (1, Some("tool_end"), Some(false)));
    }

    /// The harness's own cards are made of what the operation says.
    #[test]
    fn a_card_of_the_harness_is_made_of_its_operation() {
        let operation = json!({"operation_id": "op", "kind": "web_search", "arguments": {"tool": "web_search", "arguments": {"query": "q"}}, "target": {"path": "", "name": "Web 検索"}, "preview": {"summary": "検索します"}});
        let card = card_of(&operation);
        assert_eq!((card.title.as_str(), card.summary.as_str(), card.kind.as_deref(), card.approval_key.as_deref()), ("Web 検索", "検索します", Some("web_search"), Some("web_search")));
        assert_eq!(card.preview.map(|preview| preview.format), Some(CardFormat::Json));
    }
}
