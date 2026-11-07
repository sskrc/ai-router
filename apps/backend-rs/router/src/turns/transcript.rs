//! What a turn hands back to be kept (`transcript_append`), made fit to be sent
//! again.
//!
//! The loop's messages end wherever the turn did, and a turn that stopped, or
//! that stopped for a card, ends in the middle of a step: the model called some
//! tools, some answered, and the rest did not (the card's tool, the ones the
//! stop dropped). A model's server refuses a history with a call that has no
//! result, so the calls with no result are taken out of the message that made
//! them. The card's own call is put back by the answer to it (`followup`:
//! `splice_into` puts the call and its result after the history), and a thought
//! that was signed over a call that is gone is left out with it.

use serde_json::Value;
use std::collections::HashSet;

/// `append` without the calls that have no result after them.
pub fn settle_dangling(append: &mut [Value]) {
    for at in 0..append.len() {
        let answered: HashSet<String> = append[at + 1..]
            .iter()
            .filter(|message| message.get("role").and_then(Value::as_str) == Some("tool"))
            .filter_map(|message| message.get("tool_call_id").and_then(Value::as_str).map(str::to_string))
            .collect();
        let Some(message) = append[at].as_object_mut() else { continue };
        if message.get("role").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let Some(calls) = message.get_mut("tool_calls").and_then(Value::as_array_mut) else { continue };
        let before = calls.len();
        calls.retain(|call| call.get("id").and_then(Value::as_str).is_some_and(|id| answered.contains(id)));
        if calls.len() == before {
            continue;
        }
        if calls.is_empty() {
            message.remove("tool_calls");
        }
        message.remove(ai_router_core::llm::WIRE_BLOCKS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(id: &str) -> Value {
        json!({"id": id, "type": "function", "function": {"name": "f", "arguments": "{}"}})
    }

    /// The call the card stands for goes, and the one that was answered stays;
    /// a message left with no call is the text it had.
    #[test]
    fn calls_without_a_result_are_taken_out() {
        let mut append = vec![
            json!({"role": "user", "content": "q"}),
            json!({"role": "assistant", "content": "先に読みます", "tool_calls": [call("a"), call("b")], "wire_blocks": [1]}),
            json!({"role": "tool", "tool_call_id": "a", "content": "読んだ"}),
        ];
        settle_dangling(&mut append);
        assert_eq!(append[1]["tool_calls"].as_array().unwrap().len(), 1);
        assert_eq!(append[1]["tool_calls"][0]["id"], "a");
        assert!(append[1].get("wire_blocks").is_none(), "a thought signed over a call that is gone goes with it");

        let mut only_card = vec![json!({"role": "user", "content": "q"}), json!({"role": "assistant", "content": "書きます", "tool_calls": [call("b")]})];
        settle_dangling(&mut only_card);
        assert!(only_card[1].get("tool_calls").is_none());
        assert_eq!(only_card[1]["content"], "書きます");
    }

    /// A turn that ended whole is not touched, thoughts included.
    #[test]
    fn a_whole_turn_is_left_as_it_was() {
        let whole = vec![
            json!({"role": "user", "content": "q"}),
            json!({"role": "assistant", "content": "", "tool_calls": [call("a")], "wire_blocks": [1]}),
            json!({"role": "tool", "tool_call_id": "a", "content": "ok"}),
            json!({"role": "assistant", "content": "答え"}),
        ];
        let mut copy = whole.clone();
        settle_dangling(&mut copy);
        assert_eq!(copy, whole);
    }
}
