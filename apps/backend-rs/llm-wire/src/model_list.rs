//! What a server's model list (`GET /v1/models`) says of one model without
//! loading it: the window it runs in and whether it takes images
//! (model-facts-from-backend-2026-11-22.md). No field of AI-Router's own: the
//! names are the ones the servers already use.
//!
//! - `meta.n_ctx`: llama-server's window of one slot (a single server, a
//!   router's loaded model; a patched router says it of every model), and
//!   Strata's. `context_length` beside it is the model's trained length
//!   (`n_ctx_train`) and is never the window.
//! - `max_model_len`: vLLM's window.
//! - `max_input_tokens`: Anthropic's Models API.
//! - `architecture.input_modalities` with `"image"`, else Anthropic's
//!   `capabilities.image_input.supported`.
//! - `status.args`: a router's launch arguments for the model, which size its
//!   window when nothing else says it ([`ListedFacts::window_from_args`]).

use serde_json::Value;

/// What one entry of a model list says. `None`: it does not say.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ListedFacts {
    /// The window the server says the model runs in.
    pub window: Option<u64>,
    /// The window a router's launch arguments come to, for a llama.cpp that
    /// says no `meta.n_ctx` of a model it has not loaded: read after
    /// everything the server says itself (`/props` included).
    pub window_from_args: Option<u64>,
    /// Whether the model takes images.
    pub images: Option<bool>,
}

/// The entry of `model` (its `id`) in a model list payload (`data[]`).
pub fn entry_of<'a>(payload: &'a Value, model: &str) -> Option<&'a Value> {
    payload.get("data")?.as_array()?.iter().find(|entry| entry.get("id").and_then(Value::as_str).map(str::trim) == Some(model.trim()))
}

/// What `entry` (one of `data[]`) says.
pub fn facts_of(entry: &Value) -> ListedFacts {
    let window = positive(entry.get("meta").and_then(|meta| meta.get("n_ctx")))
        .or_else(|| positive(entry.get("max_model_len")))
        .or_else(|| positive(entry.get("max_input_tokens")));
    let images = entry
        .get("architecture")
        .and_then(|architecture| architecture.get("input_modalities"))
        .and_then(Value::as_array)
        .map(|modalities| modalities.iter().any(|modality| modality.as_str() == Some("image")))
        .or_else(|| entry.get("capabilities").and_then(|caps| caps.get("image_input")).and_then(|image| image.get("supported")).and_then(Value::as_bool));
    ListedFacts { window, window_from_args: window_from_args(entry), images }
}

fn positive(value: Option<&Value>) -> Option<u64> {
    value.and_then(Value::as_u64).filter(|tokens| *tokens > 0)
}

/// The window of one slot that a router's launch arguments for the model
/// (`status.args`) come to, as llama.cpp sizes it: `--ctx-size` shared by the
/// `--parallel` slots, not shared under `--kv-unified` (the slots draw on one
/// cache), and no slot past the trained length (`context_length`), where
/// llama.cpp stops it. `None` unless the arguments say both sizes (or the
/// size under `--kv-unified`).
fn window_from_args(entry: &Value) -> Option<u64> {
    let args: Vec<&str> = entry.get("status")?.get("args")?.as_array()?.iter().filter_map(Value::as_str).collect();
    // A flag given twice: llama.cpp keeps the last.
    let value_of = |names: &[&str]| args.windows(2).rev().find(|pair| names.contains(&pair[0])).and_then(|pair| pair[1].parse::<u64>().ok());
    let total = value_of(&["--ctx-size", "-c"]).filter(|tokens| *tokens > 0)?;
    let unified = args.iter().any(|arg| matches!(*arg, "--kv-unified" | "-kvu"));
    let slot = if unified { total } else { total / value_of(&["--parallel", "-np"]).filter(|slots| *slots > 0)? };
    Some(positive(entry.get("context_length")).map_or(slot, |trained| slot.min(trained)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Two router-mode llama-servers' `GET /models` as they answered on
    /// 2026-11-22 (llama.cpp b12499; paths replaced): each model's window as
    /// its `/props` said it once loaded, and whether it takes images, read
    /// without loading it (model-facts-unloaded-llama-2026-11-22.md). These
    /// routers are not patched: only a loaded model has `meta.n_ctx`.
    #[test]
    fn a_routers_list_says_the_windows_the_loaded_models_ran_in() {
        let p40: Value = serde_json::from_str(include_str!("fixtures/llama-router/p40-unloaded.json")).unwrap();
        let gtx1070: Value = serde_json::from_str(include_str!("fixtures/llama-router/gtx1070-unloaded.json")).unwrap();
        let qwen_loaded: Value = serde_json::from_str(include_str!("fixtures/llama-router/p40-qwen-loaded.json")).unwrap();
        let window = |payload: &Value, model: &str| {
            let facts = facts_of(entry_of(payload, model).unwrap());
            (facts.window.or(facts.window_from_args), facts.images)
        };
        let expected = [
            (&p40, "gemma-4-12b", 131072),
            (&p40, "gemma-4-26b", 65536),
            // Loaded: its `meta.n_ctx`.
            (&p40, "gemma-4-e4b", 65536),
            (&p40, "jevk5-4b", 262144),
            // 786432 shared by 6 slots is 131072, past the 128000 it was trained for.
            (&p40, "lfm3-vl-2b", 128000),
            // `context_length` (262144) is not the window.
            (&p40, "qwen3.8-27b", 16384),
            (&qwen_loaded, "qwen3.8-27b", 16384),
            (&gtx1070, "gemma-4-e4b", 16384),
            (&gtx1070, "lfm3-vl-2b", 32768),
        ];
        for (payload, model, tokens) in expected {
            let images = model != "jevk5-4b";
            assert_eq!(window(payload, model), (Some(tokens), Some(images)), "{model}");
        }
        assert!(entry_of(&p40, "absent").is_none());
    }

    /// The fields each server says, in the order they are read.
    #[test]
    fn each_servers_fields_are_read() {
        // A patched router (Gemma-V100, Bonsai2-V100) and Strata: `meta.n_ctx` of a model not loaded.
        let patched = json!({"id": "gemma4-12b", "context_length": 262144, "meta": {"n_ctx": 32768}, "architecture": {"input_modalities": ["text", "image", "audio"]}, "status": {"value": "unloaded", "args": ["--ctx-size", "65536", "--parallel", "1"]}});
        assert_eq!(facts_of(&patched), ListedFacts { window: Some(32768), window_from_args: Some(65536), images: Some(true) });
        let strata = json!({"id": "qwen3.8-flash-next-iq3_xxs", "type": "model", "meta": {"n_ctx": 32768}, "architecture": {"input_modalities": ["text", "image"]}});
        assert_eq!(facts_of(&strata), ListedFacts { window: Some(32768), window_from_args: None, images: Some(true) });
        // vLLM.
        assert_eq!(facts_of(&json!({"id": "m", "max_model_len": 8192})).window, Some(8192));
        // Anthropic's Models API.
        let claude = json!({"id": "claude-sonnet-5", "max_input_tokens": 200000, "capabilities": {"image_input": {"supported": true}}});
        assert_eq!(facts_of(&claude), ListedFacts { window: Some(200000), window_from_args: None, images: Some(true) });
        // The trained length alone is no window; zero is nothing said; text only is no images.
        assert_eq!(facts_of(&json!({"id": "m", "context_length": 262144, "meta": {"n_ctx": 0}, "architecture": {"input_modalities": ["text"]}})), ListedFacts { window: None, window_from_args: None, images: Some(false) });
        assert_eq!(facts_of(&json!({"id": "m"})), ListedFacts::default());
    }

    /// The window from the launch arguments: the last of a repeated flag, the
    /// short names, no sharing under `--kv-unified`, the trained length as the
    /// ceiling, and nothing when a size is missing.
    #[test]
    fn the_launch_arguments_size_the_window_as_llama_cpp_does() {
        let window = |args: Value| facts_of(&json!({"id": "m", "context_length": 100000, "status": {"value": "unloaded", "args": args}})).window_from_args;
        assert_eq!(window(json!(["--ctx-size", "8192", "--parallel", "2"])), Some(4096));
        assert_eq!(window(json!(["-c", "8192", "-np", "4", "-c", "16384"])), Some(4096));
        assert_eq!(window(json!(["--ctx-size", "65536", "--parallel", "4", "--kv-unified"])), Some(65536));
        assert_eq!(window(json!(["--ctx-size", "400000", "--parallel", "2"])), Some(100000));
        assert_eq!(window(json!(["--ctx-size", "8192"])), None, "no --parallel: the slots are the server's choice");
        assert_eq!(window(json!(["--parallel", "2"])), None);
    }
}
