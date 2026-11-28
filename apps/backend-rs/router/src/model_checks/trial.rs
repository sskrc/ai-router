//! Trying a model by calling it (model-checks-2026-11-25.md): its thinking, each way of telling it on and off;
//! an image; the window it runs in once loaded. The calls take the row's turn as the outside's calls take it (its
//! slot, and its model on the GPU group), and a model the trial loaded is let go after, as the benchmark does.

use super::{ContextCheck, EffortCheck, ImagesCheck, LevelTry, Reply, ThinkingCheck, WireTry, EFFORT_CAP};
use crate::api::{ApiError, AppState};
use crate::completion::NoPull;
use ai_router_core::arbiter::gpu::LeaseClass;
use ai_router_core::thinking::{refusal_names_thinking, ThinkingAsk, ThinkingSupport, ThinkingWire};
#[cfg(test)]
use ai_router_core::thinking::ThinkingLevel;
use ai_router_core::config::{llm_models, AiEndpoint, LlmModel};
use ai_router_core::llm_slots::Caller;
use axum::http::StatusCode;
use llm_wire::llm::{LlmClient, LlmRow, ModelCatalog, ReplySink};
use llm_wire::llm_call::CallOptions;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;

/// What to try.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Thinking,
    Images,
    Context,
    Effort,
}

/// What a trial found.
pub enum Found {
    Thinking(ThinkingCheck),
    Images(ImagesCheck),
    Context(ContextCheck),
    Effort(EffortCheck),
}

/// How long a trial may take in all, the model's load and the wait for its turn included.
const TRIAL_TIMEOUT: Duration = Duration::from_secs(600);

/// The most tokens a call of a trial may have. A try stops at the reply's first words, so this is room, not what is
/// spent: room for a model that thinks before its answer, and above the least budget of thought Anthropic's API takes
/// (1024 tokens), which a budget under the call's `max_tokens` would fall below and be refused for.
const CALL_TOKENS: u64 = 4096;

/// What a try of thinking asks: a question that takes steps, so that a model that thinks when it sees the need
/// (Anthropic's adaptive thinking) does; the answer is short.
const THINKING_PROMPT: &str = "A shop sells pens at 3 for 2 dollars. How many pens can you buy with 10 dollars, and how much money is left? Answer as: pens, dollars.";

/// Two 64×64 PNGs of one color each, red (220, 20, 20) and blue (20, 40, 220), each asked its color: one right
/// answer can be a guess, two are not.
const RED_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAAT0lEQVR42u3PQQkAAAgEsAtx/ZMZxgi+hcEKLNO+FgEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQGBywKqxUDxqh7TUQAAAABJRU5ErkJggg==";
const BLUE_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAAUElEQVR42u3PQQkAAAgEsAthCPvnMYwRfAuDFViq57UICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICFwWbcSBAMU++S8AAAAASUVORK5CYII=";
const IMAGE_PROMPT: &str = "What color is this image? Answer with one word.";

/// The words of each color an answer may use: English, Japanese, Chinese.
const RED: [&str; 9] = ["red", "crimson", "scarlet", "赤", "紅", "红", "レッド", "あか", "あか色"];
const BLUE: [&str; 9] = ["blue", "navy", "azure", "青", "藍", "蓝", "ブルー", "あお", "あお色"];

fn failed(code: &'static str, detail: String) -> ApiError {
    ApiError::new(StatusCode::BAD_GATEWAY, code).detail(detail)
}

/// What a server said, with the row's key taken out wherever it is (a server may echo a header) and cut short.
fn said(error: &str, row: &LlmRow) -> String {
    let mut text = error.to_string();
    if let Some(key) = row.api_key.as_deref().filter(|key| key.len() >= 4) {
        text = text.replace(key, "***");
    }
    text.chars().take(300).collect()
}

/// Try `part` of the saved row `row`: take its turn, call it, let the model go if the trial loaded it.
pub async fn run(state: &AppState, row: &AiEndpoint, part: Part) -> Result<Found, ApiError> {
    let model = llm_models(std::slice::from_ref(row)).into_iter().next().ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "not_llm"))?;
    // The depths a server lists are its word, read without loading the model or taking its turn (sskrc/ai-router#20).
    if part == Part::Effort {
        if let Some(check) = declared_effort(state, &state.liveness.checks().fill(model.wire())).await {
            return Ok(Found::Effort(check));
        }
    }
    let was_loaded = crate::benchmark::measure::in_table(state, row).is_some();
    let trial = async {
        let serving = &state.serving;
        let _slot = serving.take_slot(&model, Caller::of("admin-check", None), LeaseClass::UserJob, |_| {}).await?;
        let _held = serving.take_model(&model, LeaseClass::UserJob, false).await?;
        // What was found of the model before stands for what this trial does not try (how it thinks, for the image).
        let row = state.liveness.checks().fill(model.wire());
        match part {
            Part::Thinking => thinking(state, &row).await.map(Found::Thinking),
            Part::Images => images(state, &row).await.map(Found::Images),
            Part::Context => context(state, &model, &row).await.map(Found::Context),
            Part::Effort => effort(state, &row).await.map(Found::Effort),
        }
    };
    let found = tokio::time::timeout(TRIAL_TIMEOUT, trial).await.unwrap_or_else(|_| Err(ApiError::new(StatusCode::GATEWAY_TIMEOUT, "check_timeout")));
    crate::benchmark::measure::let_go(state, row, was_loaded).await;
    found
}

/// A catalog of the trial's own: what a server refused in one try is not carried to the next, nor to the calls.
fn catalog() -> ModelCatalog<NoPull> {
    ModelCatalog::new(NoPull).with_ollama_window(ai_router_core::config::ollama_window())
}

/// Where a try's reply goes: its first words are enough to tell whether it began with thoughts.
struct FirstWords {
    thinking: String,
    content: String,
    seen: Arc<Notify>,
}

impl FirstWords {
    fn verdict(&self) -> Option<Reply> {
        if !self.thinking.trim().is_empty() {
            return Some(Reply::Thought);
        }
        let content = self.content.trim_start();
        if content.is_empty() || "<think".starts_with(content) {
            return None;
        }
        Some(if content.starts_with("<think") { Reply::InContent } else { Reply::Plain })
    }
}

impl ReplySink for FirstWords {
    async fn content(&mut self, text: &str) {
        self.content.push_str(text);
        if self.verdict().is_some() {
            self.seen.notify_one();
        }
    }

    async fn thinking(&mut self, text: &str) {
        self.thinking.push_str(text);
        if self.verdict().is_some() {
            self.seen.notify_one();
        }
    }
}

/// One call with the thinking `ask`ed on the way `wire`, stopped at its first words. `Err`: the call failed for
/// another reason than the way of telling it.
async fn one_try(state: &AppState, row: &LlmRow, wire: Option<ThinkingWire>, ask: ThinkingAsk) -> Result<(Reply, Option<String>), ApiError> {
    let tried = LlmRow { thinking: Some(ThinkingSupport::Toggle), thinking_wire: wire, thinking_level: None, thinking_levels: Vec::new(), ..row.clone() };
    let catalog = catalog();
    let client = LlmClient::new(&tried, &state.serving.http).with_thinking(ask).with_options(CallOptions { max_tokens: Some(CALL_TOKENS), ..CallOptions::default() });
    let seen = Arc::new(Notify::new());
    let mut sink = FirstWords { thinking: String::new(), content: String::new(), seen: seen.clone() };
    let messages = vec![json!({"role": "user", "content": THINKING_PROMPT})];
    match client.chat(&catalog, messages, None, true, &mut sink, async move { seen.notified().await }).await {
        // The call refused the field and was sent again without it.
        Ok(_) if catalog.refuses_thinking(&tried.id) => Ok((Reply::Refused, None)),
        Ok(_) => Ok((sink.verdict().unwrap_or(Reply::Plain), None)),
        Err(error) if refusal_names_thinking(&error) => Ok((Reply::Refused, Some(said(&error, row)))),
        Err(error) => Err(failed("check_failed", said(&error, row))),
    }
}

/// Each way of telling the model, on and off, in the family's order (the one way for an Ollama).
async fn thinking(state: &AppState, row: &LlmRow) -> Result<ThinkingCheck, ApiError> {
    let wires: Vec<Option<ThinkingWire>> = match row.provider.thinking_wires() {
        [] => vec![None],
        wires => wires.iter().copied().map(Some).collect(),
    };
    let mut tries = Vec::new();
    for wire in wires {
        let (on, on_said) = one_try(state, row, wire, ThinkingAsk::On).await?;
        let (off, off_said) = one_try(state, row, wire, ThinkingAsk::Off).await?;
        tries.push(WireTry { wire, on, off, detail: on_said.or(off_said) });
    }
    Ok(ThinkingCheck::from_tries(tries, crate::util::now_ms()))
}

/// What a try of the depths asks: a question that takes many steps, so that a model thinks past the shallow
/// depths' budgets (llama-server's `--reasoning-effort-budget`, a budget of tokens) where it is let.
const EFFORT_PROMPT: &str = "How many integers n with 1 <= n <= 300 make n*n + n + 41 a prime number? Check each one. Reply with the number only.";

/// Where a try of a depth's reply goes: its thoughts counted, piece by piece, to the cap (thoughts written into
/// the answer as `<think>` count until `</think>`).
struct Counted {
    thinking: u64,
    content: String,
    cap: Arc<Notify>,
}

impl ReplySink for Counted {
    async fn content(&mut self, text: &str) {
        self.content.push_str(text);
        let open = self.content.trim_start().starts_with("<think") && !self.content.contains("</think>");
        if open {
            self.thinking += 1;
        }
        if !open || self.thinking >= EFFORT_CAP {
            self.cap.notify_one();
        }
    }

    async fn thinking(&mut self, text: &str) {
        if !text.is_empty() {
            self.thinking += 1;
        }
        if self.thinking >= EFFORT_CAP {
            self.cap.notify_one();
        }
    }
}

/// The depths the model's server lists (`reasoning_efforts`), on the way that carries them: the row's, else
/// `reasoning_effort`, the way such a server reads them. `None` when it lists none (or cannot be asked).
async fn declared_effort(state: &AppState, row: &LlmRow) -> Option<EffortCheck> {
    let catalog = catalog();
    let facts = LlmClient::new(row, &state.serving.http).facts_without_pull(&catalog).await.ok()?;
    let efforts = facts.efforts?;
    let wire = row.thinking_wire.or(facts.thinking.wire);
    Some(EffortCheck::declared(wire, &efforts, row.provider.levels_on(wire), crate::util::now_ms()))
}

/// Each depth the way of telling the model carries (the way its thinking was found to take, else the row's), asked
/// for with the long question: whether the server takes it, and how much the model thinks. The model must be
/// known to think (its thinking tried, or the row saying so).
async fn effort(state: &AppState, row: &LlmRow) -> Result<EffortCheck, ApiError> {
    if !matches!(row.thinking, Some(ThinkingSupport::Toggle | ThinkingSupport::Always)) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "effort_needs_thinking"));
    }
    let wire = row.thinking_wire.or_else(|| row.provider.thinking_wires().first().copied());
    let mut tries = Vec::new();
    for &level in row.provider.levels_on(wire) {
        let tried = LlmRow { thinking_wire: wire, thinking_level: Some(level), thinking_levels: vec![level], ..row.clone() };
        let catalog = catalog();
        let client = LlmClient::new(&tried, &state.serving.http).with_thinking(ThinkingAsk::On).with_thinking_level(Some(level)).with_options(CallOptions { max_tokens: Some(CALL_TOKENS), ..CallOptions::default() });
        let cap = Arc::new(Notify::new());
        let mut sink = Counted { thinking: 0, content: String::new(), cap: cap.clone() };
        let messages = vec![json!({"role": "user", "content": EFFORT_PROMPT})];
        let outcome = client.chat(&catalog, messages, None, true, &mut sink, async move { cap.notified().await }).await;
        let refused = catalog.refused_levels(&tried.id).contains(&level) || catalog.refuses_thinking(&tried.id);
        tries.push(match outcome {
            Ok(_) if refused => LevelTry { level, taken: false, thinking: 0, detail: None, declared: false, read_as: None },
            Ok(_) => LevelTry { level, taken: true, thinking: sink.thinking, detail: None, declared: false, read_as: None },
            Err(error) if refusal_names_thinking(&error) => LevelTry { level, taken: false, thinking: 0, detail: Some(said(&error, row)), declared: false, read_as: None },
            Err(error) => return Err(failed("check_failed", said(&error, row))),
        });
    }
    Ok(EffortCheck::from_tries(wire, tries, crate::util::now_ms()))
}

/// Whether an answer names a color by one of `words`: a word of its own in English (not "shared" for red), anywhere
/// in Japanese or Chinese, which have no spaces.
fn names(answer: &str, words: &[&str]) -> bool {
    let lower = answer.to_lowercase();
    let latin: Vec<&str> = lower.split(|ch: char| !ch.is_ascii_alphanumeric()).filter(|word| !word.is_empty()).collect();
    words.iter().any(|word| if word.is_ascii() { latin.contains(word) } else { lower.contains(word) })
}

/// Whether a failed call is the server refusing the image: any 4xx, or an error of another status that says so
/// (llama.cpp answers a model with no projector with HTTP 500 "image input is not supported ... mmproj", seen on
/// the dev routers, model-checks-2026-11-25.md).
fn refuses_images(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    lower.contains("http 4") || lower.contains("mmproj") || ["image", "vision", "multimodal"].iter().any(|word| lower.contains(word)) && ["not supported", "unsupported", "does not support"].iter().any(|said| lower.contains(said))
}

/// One image, asked its color, thinking the least the model can: the answer, or why the server refused the image.
async fn color_of(state: &AppState, row: &LlmRow, png: &str) -> Result<Result<String, String>, ApiError> {
    let client = LlmClient::new(row, &state.serving.http).with_thinking(ThinkingAsk::Least).with_options(CallOptions { max_tokens: Some(CALL_TOKENS), ..CallOptions::default() });
    let messages = vec![json!({"role": "user", "content": IMAGE_PROMPT, "images": [png]})];
    match client.chat(&catalog(), messages, None, false, &mut (), std::future::pending()).await {
        Ok(reply) => {
            let answer: String = reply.content.trim().chars().take(100).collect();
            if answer.is_empty() {
                return Err(failed("check_empty", "モデルが何も答えませんでした (考えだけで上限に達した可能性があります)。".to_string()));
            }
            Ok(Ok(answer))
        }
        // The server refused the image (a model with no projector, a family that takes none): it does not read one.
        Err(error) if refuses_images(&error) => Ok(Err(said(&error, row))),
        Err(error) => Err(failed("check_failed", said(&error, row))),
    }
}

/// A red image and a blue one, each asked its color: the model reads images when it names both, and each only.
async fn images(state: &AppState, row: &LlmRow) -> Result<ImagesCheck, ApiError> {
    let checked_at = crate::util::now_ms();
    let red = match color_of(state, row, RED_PNG).await? {
        Ok(answer) => answer,
        Err(refused) => return Ok(ImagesCheck { supported: false, answer: refused, checked_at }),
    };
    let blue = match color_of(state, row, BLUE_PNG).await? {
        Ok(answer) => answer,
        Err(refused) => return Ok(ImagesCheck { supported: false, answer: refused, checked_at }),
    };
    let supported = names(&red, &RED) && !names(&red, &BLUE) && names(&blue, &BLUE) && !names(&blue, &RED);
    Ok(ImagesCheck { supported, answer: format!("{red} / {blue}"), checked_at })
}

/// The window the server runs the model in once it is loaded: a call is made first so that it is (stopped at its
/// first words), and the loaded model's own word is read (a llama-server's `/props`, the slot it runs in); a
/// server that has none says what it does (an Ollama's `num_ctx` as the router asks it, a hosted API's model
/// window), read as a call reads it with the row leaving the window to it.
async fn context(state: &AppState, model: &LlmModel, row: &LlmRow) -> Result<ContextCheck, ApiError> {
    let catalog = catalog();
    let warm = LlmClient::new(row, &state.serving.http).with_thinking(ThinkingAsk::Least).with_options(CallOptions { max_tokens: Some(CALL_TOKENS), ..CallOptions::default() });
    let seen = Arc::new(Notify::new());
    let mut sink = FirstWords { thinking: String::new(), content: String::new(), seen: seen.clone() };
    warm.chat(&catalog, vec![json!({"role": "user", "content": "Hi"})], None, true, &mut sink, async move { seen.notified().await }).await.map_err(|error| failed("check_failed", said(&error, row)))?;
    let unstated = LlmRow { context_length: None, ..model.wire() };
    let client = LlmClient::new(&unstated, &state.serving.http);
    let tokens = match client.loaded_window().await {
        Some(tokens) => tokens,
        None => {
            let facts = client.facts_without_pull(&catalog).await.map_err(|error| failed("check_failed", said(&error, row)))?;
            client.abilities_of(Some(&facts), &catalog).window.ok_or_else(|| failed("check_unsaid", "読み込んだあとも、サーバーはモデルの窓を言いませんでした。".to_string()))?
        }
    };
    Ok(ContextCheck { tokens, checked_at: crate::util::now_ms() })
}

/// What a trial found, as the answer of `POST /admin/models/check` adds it.
pub fn found_json(found: &Found) -> Value {
    match found {
        Found::Thinking(check) => json!({"part": "thinking", "support": check.support, "wire": check.wire, "in_content": check.in_content(), "tries": check.tries}),
        Found::Images(check) => json!({"part": "images", "supported": check.supported, "answer": check.answer}),
        Found::Context(check) => json!({"part": "context", "tokens": check.tokens}),
        Found::Effort(check) => json!({"part": "effort", "wire": check.wire, "levels": check.levels, "capped": check.capped(), "tries": check.tries}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Env;
    use std::sync::Mutex;

    /// A stand-in llama-server: it thinks (in `reasoning_content`) unless told not to by `enable_thinking: false`,
    /// or by `reasoning_effort: "none"` when it `heeds_effort`; it reads an image when `sees`, and refuses one
    /// otherwise; `/props` says a 16k slot and, wrongly, no vision and a template with no switch. Every chat body
    /// is noted.
    async fn llama(sees: bool, heeds_effort: bool) -> (String, Arc<Mutex<Vec<Value>>>) {
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let noted = bodies.clone();
        let app = axum::Router::new().fallback(move |uri: axum::http::Uri, body: axum::body::Bytes| {
            let noted = noted.clone();
            async move {
                use axum::response::IntoResponse;
                let json_answer = |value: Value| ([("content-type", "application/json")], value.to_string()).into_response();
                match uri.path() {
                    // The list states a window of its own: the loaded model's `/props` is read before it.
                    "/v1/models" => json_answer(json!({"object": "list", "data": [{"id": "m", "object": "model", "meta": {"n_ctx": 4096}}]})),
                    "/props" => json_answer(json!({"default_generation_settings": {"n_ctx": 16384, "params": {}}, "modalities": {"vision": false}, "chat_template": "{{ messages }}"})),
                    "/v1/chat/completions" => {
                        let body: Value = serde_json::from_slice(&body).unwrap();
                        noted.lock().unwrap().push(body.clone());
                        let thinks = body["chat_template_kwargs"]["enable_thinking"] != json!(false) && !(heeds_effort && body["reasoning_effort"] == json!("none"));
                        let image_url = body["messages"].as_array().unwrap().iter().find_map(|message| message["content"].as_array().and_then(|parts| parts.iter().find(|part| part["type"] == "image_url")).map(|part| part["image_url"]["url"].as_str().unwrap_or("").to_string()));
                        let image = image_url.is_some();
                        if image && !sees {
                            // As llama.cpp answers it: a 500, not a 4xx.
                            return (StatusCode::INTERNAL_SERVER_ERROR, [("content-type", "application/json")], json!({"error": {"code": 500, "message": "image input is not supported - hint: if this is unexpected, you may need to provide the mmproj", "type": "server_error"}}).to_string()).into_response();
                        }
                        // Thoughts by the depth asked, as a server with budgets of tokens (`--reasoning-effort-budget`) gives them.
                        let pieces = match body["reasoning_effort"].as_str() {
                            Some("minimal") => 5,
                            Some("low") => 20,
                            Some("medium") => 60,
                            Some("high") | Some("xhigh") => 200,
                            _ => 1,
                        };
                        let answer = match image_url.as_deref() {
                            Some(url) if url.ends_with(RED_PNG) => "Red.",
                            Some(_) => "Blue.",
                            None => "15, 0",
                        };
                        if body["stream"] == json!(true) {
                            let mut events = String::new();
                            if thinks {
                                for _ in 0..pieces {
                                    events.push_str(&format!("data: {}\n\n", json!({"choices": [{"index": 0, "delta": {"reasoning_content": "Hm. "}, "finish_reason": null}]})));
                                }
                            }
                            events.push_str(&format!("data: {}\n\n", json!({"choices": [{"index": 0, "delta": {"content": answer}, "finish_reason": null}]})));
                            events.push_str(&format!("data: {}\n\ndata: [DONE]\n\n", json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]})));
                            ([("content-type", "text/event-stream")], events).into_response()
                        } else {
                            json_answer(json!({"choices": [{"index": 0, "message": {"role": "assistant", "content": answer}, "finish_reason": "stop"}], "usage": {"prompt_tokens": 3, "completion_tokens": 1}}))
                        }
                    }
                    _ => (StatusCode::NOT_FOUND, "{}").into_response(),
                }
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (url, bodies)
    }

    const ADMIN: &str = r#"{"admin": true, "models": ["*"], "services": ["llm"]}"#;

    async fn check(env: &Env, token: &str, part: &str) -> crate::testing::Answer {
        env.post_json(token, "/admin/models/check", &[], json!({"row_id": "m", "part": part})).await
    }

    /// The model is called, not asked of: its thinking is tried on each way, on and off, and the first way that
    /// turns it on and off is the one; the red image is answered red; the window is the loaded model's. What was
    /// found is kept, shown with the row, and read by `/v1/models` over what the server says (here, no images).
    #[tokio::test]
    async fn a_model_is_tried_and_what_was_found_is_kept_and_read() {
        let (url, bodies) = llama(true, true).await;
        let env = Env::new(json!([{"service": "openai", "url": url, "model": "m", "id": "m", "group": "gpu1"}]));
        let admin = env.token("admin", ADMIN);

        let thinking = check(&env, &admin, "thinking").await;
        assert_eq!(thinking.status, StatusCode::OK, "{}", thinking.text());
        let found = &thinking.json()["found"];
        assert_eq!((found["support"].clone(), found["wire"].clone(), found["in_content"].clone()), (json!("toggle"), json!("reasoning_effort"), json!(false)));
        let tries = found["tries"].as_array().unwrap();
        assert_eq!(tries.len(), 4, "each way of the family: {found}");
        assert_eq!((tries[0]["on"].clone(), tries[0]["off"].clone()), (json!("thought"), json!("plain")));
        assert_eq!(bodies.lock().unwrap().len(), 8, "on and off for each way");

        let images = check(&env, &admin, "images").await;
        assert_eq!(images.json()["found"], json!({"part": "images", "supported": true, "answer": "Red. / Blue."}), "{}", images.text());
        let context = check(&env, &admin, "context").await;
        assert_eq!(context.json()["found"], json!({"part": "context", "tokens": 16384}), "{}", context.text());

        let effort = check(&env, &admin, "effort").await;
        let found = &effort.json()["found"];
        assert_eq!(found["levels"], json!(["minimal", "low", "medium", "high", "xhigh"]), "{}", effort.text());
        assert_eq!(found["tries"][0]["thinking"], 5);

        let kept = crate::model_checks::load(&env.db).unwrap();
        assert!(kept.of(&LlmRow { id: String::new(), provider: llm_wire::llm::LlmProvider::OpenAi, url: format!("{url}/"), api_key: None, model: "m".into(), temperature: None, context_length: None, images: None, thinking: None, thinking_level: None, thinking_levels: Vec::new(), thinking_wire: None }).is_some());
        let shown = env.get(&admin, "/admin/endpoints").await.json();
        let checked = &shown["status"][0]["checked"];
        assert_eq!((checked["thinking"]["support"].clone(), checked["images"]["supported"].clone(), checked["context"]["tokens"].clone()), (json!("toggle"), json!(true), json!(16384)));
        let models = env.get(&admin, "/v1/models").await.json();
        let entry = models["data"].as_array().unwrap().iter().find(|entry| entry["id"] == "m").unwrap().clone();
        assert_eq!((entry["thinking"].clone(), entry["images"].clone(), entry["context_length"].clone()), (json!("toggle"), json!(true), json!(16384)), "{entry}");
        assert_eq!(entry["thinking_levels"], json!(["minimal", "low", "medium", "high", "xhigh"]), "the depths found are offered: {entry}");
    }

    /// A server that lists the depths it takes (Bonsai2's llama-server, sskrc/ai-router#20) is taken at its word:
    /// no call is made, the depths its template tells apart are offered, and the aliases are kept.
    #[tokio::test]
    async fn a_server_that_lists_its_depths_is_taken_at_its_word() {
        let asked = Arc::new(Mutex::new(0usize));
        let calls = asked.clone();
        let app = axum::Router::new().fallback(move |uri: axum::http::Uri| {
            let calls = calls.clone();
            async move {
                match uri.path() {
                    "/v1/models" => axum::Json(json!({"object": "list", "data": [{"id": "m", "object": "model", "status": {"value": "unloaded"},
                        "reasoning_efforts": ["none", "minimal", "low", "medium", "high", "xhigh", "max"],
                        "reasoning_effort_aliases": {"minimal": "low", "high": "xhigh", "max": "xhigh"}}]})),
                    "/v1/chat/completions" => {
                        *calls.lock().unwrap() += 1;
                        axum::Json(json!({}))
                    }
                    _ => axum::Json(json!({})),
                }
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let env = Env::new(json!([{"service": "openai", "url": url, "model": "m", "id": "m", "group": "gpu1"}]));
        let admin = env.token("admin", ADMIN);
        let answer = check(&env, &admin, "effort").await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
        let found = &answer.json()["found"];
        assert_eq!((found["levels"].clone(), found["wire"].clone()), (json!(["low", "medium", "xhigh"]), json!("reasoning_effort")), "{found}");
        assert_eq!(found["tries"].as_array().unwrap().iter().find(|one| one["level"] == "high").unwrap()["read_as"], "xhigh");
        assert_eq!(*asked.lock().unwrap(), 0, "the model was not called");

        // A depth list kept earlier (a server since set otherwise) is not read over what the server lists now.
        let key = crate::model_checks::Key::new(llm_wire::llm::LlmProvider::OpenAi, &url, "m");
        let stale = EffortCheck { wire: Some(ThinkingWire::ReasoningEffort), levels: vec![ThinkingLevel::Minimal, ThinkingLevel::High], tries: Vec::new(), checked_at: 1 };
        crate::model_checks::save_effort(&env.db, &key, &stale).unwrap();
        env.state.liveness.set_checks(crate::model_checks::load(&env.db).unwrap());
        env.hear(|_| crate::liveness::Reach::Up).await;
        let models = env.get(&admin, "/v1/models").await.json();
        let entry = models["data"].as_array().unwrap().iter().find(|entry| entry["id"] == "m").unwrap().clone();
        assert_eq!((entry["thinking"].clone(), entry["thinking_levels"].clone()), (json!("toggle"), json!(["low", "medium", "xhigh"])), "the server's list as it is now: {entry}");
    }

    /// A server that refuses the image: the model does not read one. A row that is not saved, or not an LLM's, is
    /// not tried.
    #[tokio::test]
    async fn a_refused_image_is_no_image_and_only_a_saved_llm_row_is_tried() {
        let (url, _) = llama(false, true).await;
        let env = Env::new(json!([{"service": "openai", "url": url, "model": "m", "id": "m", "group": "gpu1"}, {"service": "yomitoku", "url": "http://127.0.0.1:1", "id": "ocr", "group": "gpu2"}]));
        let admin = env.token("admin", ADMIN);
        let images = check(&env, &admin, "images").await;
        assert_eq!(images.status, StatusCode::OK, "{}", images.text());
        assert_eq!(images.json()["found"]["supported"], false);
        assert!(images.json()["found"]["answer"].as_str().unwrap().contains("mmproj"));
        assert_eq!(env.post_json(&admin, "/admin/models/check", &[], json!({"row_id": "nobody", "part": "images"})).await.status, StatusCode::NOT_FOUND);
        assert_eq!(env.post_json(&admin, "/admin/models/check", &[], json!({"row_id": "ocr", "part": "images"})).await.code(), "not_llm");
        assert_eq!(env.post_json(&admin, "/admin/models/check", &[], json!({"row_id": "m", "part": "music"})).await.code(), "invalid_json");
        assert_eq!(check(&env, &admin, "effort").await.code(), "effort_needs_thinking", "its thinking is not known yet");
    }

    #[test]
    fn a_reply_is_told_by_its_first_words() {
        let words = |thinking: &str, content: &str| FirstWords { thinking: thinking.into(), content: content.into(), seen: Arc::new(Notify::new()) }.verdict();
        assert_eq!(words("Let me", ""), Some(Reply::Thought));
        assert_eq!(words("", "  <thi"), None, "it may yet be a tag");
        assert_eq!(words("", "<think>\nThe user"), Some(Reply::InContent));
        assert_eq!(words("", "5"), Some(Reply::Plain));
        assert_eq!(words("", ""), None);
        assert!(names("Red.", &RED) && names("赤です", &RED) && names("红色", &RED) && names("あか", &RED));
        assert!(!names("No image was shared.", &RED), "a word of its own");
        assert!(!names("Blue", &RED) && names("It is blue", &BLUE));
        assert!(refuses_images("openai-compatible chat failed for m: HTTP 500 Internal Server Error: image input is not supported - hint: if this is unexpected, you may need to provide the mmproj"));
        assert!(refuses_images("HTTP 400 Bad Request: no"));
        assert!(!refuses_images("HTTP 500 Internal Server Error: out of memory"), "another failure is a failure");
    }

    /// The way found is the way the calls take: a server that does not heed `reasoning_effort` (the family's first
    /// way) and does `enable_thinking` is told by `enable_thinking`, though its `/props` shows no switch, and a call
    /// that asks for no thinking says so that way.
    #[tokio::test]
    async fn a_call_tells_the_model_the_way_found() {
        let (url, bodies) = llama(true, false).await;
        let env = Env::new(json!([{"service": "openai", "url": url, "model": "m", "id": "m", "group": "gpu1"}]));
        let admin = env.token("admin", ADMIN);
        let found = check(&env, &admin, "thinking").await.json()["found"].clone();
        assert_eq!((found["support"].clone(), found["wire"].clone()), (json!("toggle"), json!("chat_template_kwargs")), "{found}");
        let app = env.token("app", r#"{"models": ["*"], "services": ["llm"]}"#);
        let answer = env.post_json(&app, "/v1/chat/completions", &[], json!({"model": "m", "messages": [{"role": "user", "content": "hi"}], "reasoning_effort": "none"})).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text());
        let sent = bodies.lock().unwrap().last().cloned().unwrap();
        assert_eq!(sent["chat_template_kwargs"], json!({"enable_thinking": false}), "{sent}");
    }
}
