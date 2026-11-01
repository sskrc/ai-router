use super::*;

pub fn json_event(
    event_type: &str,
    fields: impl IntoIterator<Item = (impl Into<String>, Value)>,
) -> Value {
    let mut map = Map::new();
    map.insert("type".to_string(), Value::String(event_type.to_string()));
    for (key, value) in fields {
        map.insert(key.into(), value);
    }
    Value::Object(map)
}

/// One piece of a model step as it streams: `thinking`, or `draft_token` —
/// answer text the step's `assistant_text` can still take back
/// (ai-chat-answer-streaming-2026-09-28.md).
pub fn step_chunk_event(event_type: &str, content: &str, step: Option<usize>) -> Value {
    let mut fields = vec![("content".to_string(), Value::String(content.to_string()))];
    if let Some(step) = step {
        fields.push(("step".to_string(), Value::Number(step.into())));
    }
    json_event(event_type, fields)
}

/// How full the model's window is for step `step`, for the composer's
/// gauge (chat-context-gauge-2026-09-22.md). The latest step's prompt is the
/// whole window as it stands, so the screen replaces its reading with this.
/// `estimated`: guessed before the step from what is sent, until the server
/// says (chat-ui-feedback-2026-10-29.md U2).
pub fn context_event(step: Option<usize>, usage: ContextUsage, estimated: bool) -> Value {
    let mut fields: Vec<(String, Value)> = Vec::new();
    if let Some(step) = step {
        fields.push(("step".to_string(), Value::Number(step.into())));
    }
    if let Some(object) = usage.to_json().as_object() {
        fields.extend(object.iter().map(|(key, value)| (key.clone(), value.clone())));
    }
    if estimated {
        fields.push(("estimated".to_string(), Value::Bool(true)));
    }
    json_event("context", fields)
}
