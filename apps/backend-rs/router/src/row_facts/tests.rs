//! What the round hears of the LLM rows' servers, as `GET /v1/models` and
//! `GET /v1/capabilities` show it (chat-product-split-2026-11-07.md R5).

use super::*;
use crate::db::Db;
use crate::liveness::Liveness;
use crate::testing::Env;
use serde_json::{json, Value};
use std::sync::Mutex;

/// A stand-in LLM server: it answers `answers` by path (404 otherwise, the
/// way an Ollama says a model is missing) and notes every request it gets.
struct Server {
    url: String,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Server {
    async fn start(answers: Vec<(&'static str, Value)>) -> Self {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let noted = asked.clone();
        let app = axum::Router::new().fallback(move |method: axum::http::Method, uri: axum::http::Uri| {
            let (noted, answers) = (noted.clone(), answers.clone());
            async move {
                noted.lock().unwrap().push(format!("{method} {}", uri.path()));
                match answers.iter().find(|(path, _)| *path == uri.path()) {
                    Some((_, answer)) => (axum::http::StatusCode::OK, axum::Json(answer.clone())),
                    None => (axum::http::StatusCode::NOT_FOUND, axum::Json(json!({"error": "model 'm' not found"}))),
                }
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { url, asked }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

/// An Ollama whose models take images and tools and think, with a 16k window.
fn ollama_show() -> Vec<(&'static str, Value)> {
    vec![
        ("/api/version", json!({"version": "0.40.12"})),
        ("/api/ps", json!({"models": []})),
        ("/api/show", json!({"model_info": {"llama.context_length": 16384}, "capabilities": ["completion", "tools", "vision", "thinking"]})),
    ]
}

/// A llama-server of 2026 in the shape of its `/props`: an 8k slot, no
/// images, a template that takes `enable_thinking` and tools.
fn llama_props() -> Vec<(&'static str, Value)> {
    vec![(
        "/props",
        json!({
            "default_generation_settings": {"n_ctx": 8192, "params": {}},
            "modalities": {"vision": false, "video": false, "audio": false},
            "chat_template": "{%- if enable_thinking is defined -%}{{ tools }}",
            "chat_template_caps": {"supports_tools": true, "supports_tool_calls": true, "supports_system_role": true},
        }),
    )]
}

struct Servers {
    ollama: Server,
    llama: Server,
    plain: Server,
    anthropic: Server,
    down: Server,
    lacking: Server,
}

impl Servers {
    async fn start() -> Self {
        Self {
            ollama: Server::start(ollama_show()).await,
            llama: Server::start(llama_props()).await,
            // An OpenAI-compatible server that says nothing of its model.
            plain: Server::start(Vec::new()).await,
            anthropic: Server::start(vec![("/v1/models/claude-x", json!({"id": "claude-x", "max_input_tokens": 200000, "capabilities": {"image_input": {"supported": true}}}))]).await,
            down: Server::start(ollama_show()).await,
            // An Ollama without the model.
            lacking: Server::start(Vec::new()).await,
        }
    }

    /// The table: a row per kind of answer.
    fn table(&self) -> Value {
        let row = |service: &str, url: String, id: &str, extra: Value| {
            let mut row = json!({"service": service, "url": url, "model": "m", "id": id, "group": id, "temperature": ""});
            row.as_object_mut().unwrap().extend(extra.as_object().cloned().unwrap_or_default());
            row
        };
        json!([
            // The admin said nothing: the server says it all.
            row("ollama", self.ollama.url.clone(), "auto", json!({})),
            // The admin said some: what the admin wrote wins over the server (thinking, the
            // window), and the server says the rest (an Ollama row has no images of its own).
            row("ollama", self.ollama.url.clone(), "stated", json!({"model": "m2", "thinking": "none", "context_length": 4096})),
            // llama-server: images and the window from the server, the row leaving them empty.
            row("openai", format!("{}/v1", self.llama.url), "llama", json!({})),
            // A server that says nothing: the row's, and tools unknown.
            row("openai", format!("{}/v1", self.plain.url), "plain", json!({"images": true, "context_length": 2048})),
            // Anthropic: the model's window and images, thinking always, tools unknown.
            row("anthropic", self.anthropic.url.clone(), "claude", json!({"model": "claude-x"})),
            // Found down: not asked, the row's alone.
            row("ollama", self.down.url.clone(), "down", json!({"context_length": 1024})),
            // Up, but its model missing: the row's alone.
            row("ollama", self.lacking.url.clone(), "missing", json!({"context_length": 3000})),
            // The rows the bundles hold: the same servers, and rows of their own, for the rows
            // a bundle holds are not models a caller can ask about.
            row("ollama", self.ollama.url.clone(), "auto-in", json!({})),
            row("openai", format!("{}/v1", self.llama.url), "llama-in", json!({})),
            row("openai", format!("{}/v1", self.plain.url), "plain-in", json!({"images": true, "context_length": 2048})),
        ])
    }
}

const POLICY: &str = r#"{"models": ["*"], "services": ["llm"], "external_providers": true}"#;

async fn env(servers: &Servers) -> (Env, String) {
    let env = Env::new(servers.table());
    let table = crate::endpoints::load(&env.db).unwrap();
    let bundles = json!([{"id": "pair", "members": ["auto-in", "llama-in"]}, {"id": "mixed", "members": ["auto-in", "plain-in"]}]);
    crate::bundles::replace(&env.db, &crate::bundles::parse(&bundles.to_string(), &table).unwrap()).unwrap();
    let token = env.token("app", POLICY);
    (env, token)
}

/// What a row or a bundle offers, as an entry of either answer shows it.
fn offered(entry: &Value) -> Value {
    json!({
        "context_length": entry["context_length"], "images": entry["images"], "thinking": entry["thinking"],
        "thinking_levels": entry["thinking_levels"], "tools": entry["tools"],
    })
}

fn by_id<'a>(entries: &'a Value, key: &str, id: &str) -> &'a Value {
    entries.as_array().unwrap().iter().find(|entry| entry[key] == id).unwrap_or_else(|| panic!("{id} is not in {entries}"))
}

/// What the servers said reaches both answers, field by field by the rule of
/// the calls: the server's where the admin left the field empty, the row's
/// where the admin wrote it (images, thinking, the window), tools the
/// server's alone and unknown where it says
/// nothing; a row found down or whose model is missing is the table's alone;
/// a bundle offers the least of its rows'. The two answers say the same, and
/// neither asks a server: only the round did, and nothing was pulled or
/// loaded.
#[tokio::test]
async fn the_rows_offer_what_their_servers_said_in_both_answers() {
    let servers = Servers::start().await;
    let (env, token) = env(&servers).await;
    env.hear(|id| if id == "down" { Reach::Down } else { Reach::Up }).await;
    let heard: Vec<(&str, Vec<String>)> = [&servers.ollama, &servers.llama, &servers.plain, &servers.anthropic, &servers.down, &servers.lacking]
        .into_iter()
        .zip(["ollama", "llama", "plain", "anthropic", "down", "lacking"])
        .map(|(server, name)| (name, server.asked()))
        .collect();
    let asked = |name: &str| heard.iter().find(|(of, _)| *of == name).unwrap().1.clone();
    assert_eq!(asked("ollama"), ["POST /api/show", "POST /api/show", "POST /api/show"], "a show per row, the bundle's too, and no pull, no chat, no load");
    let sorted = |mut asked: Vec<String>| {
        asked.sort();
        asked
    };
    assert_eq!(sorted(asked("llama")), ["GET /props", "GET /props", "GET /v1/models", "GET /v1/models"], "the row's, and the bundle's, side by side");
    assert_eq!(sorted(asked("plain")), ["GET /props", "GET /props", "GET /v1/models", "GET /v1/models"]);
    assert_eq!(asked("anthropic"), ["GET /v1/models/claude-x"]);
    assert!(asked("down").is_empty(), "a server found down is not asked");
    assert_eq!(asked("lacking"), ["POST /api/show"], "a missing model is not pulled");

    let models = env.get(&token, "/v1/models").await.json();
    let capabilities = env.get(&token, "/v1/capabilities").await.json();
    let row = |id: &str| offered(by_id(&models["data"], "id", id));
    let expected = [
        ("auto", json!({"context_length": 16384, "images": true, "thinking": "toggle", "thinking_levels": null, "tools": true})),
        ("stated", json!({"context_length": 4096, "images": true, "thinking": "none", "thinking_levels": null, "tools": true})),
        ("llama", json!({"context_length": 8192, "images": false, "thinking": "toggle", "thinking_levels": null, "tools": true})),
        ("plain", json!({"context_length": 2048, "images": true, "thinking": null, "thinking_levels": null, "tools": null})),
        ("claude", json!({"context_length": 200000, "images": true, "thinking": "always", "thinking_levels": null, "tools": null})),
        ("down", json!({"context_length": 1024, "images": null, "thinking": null, "thinking_levels": null, "tools": null})),
        ("missing", json!({"context_length": 3000, "images": null, "thinking": null, "thinking_levels": null, "tools": null})),
        ("pair", json!({"context_length": 8192, "images": false, "thinking": "toggle", "thinking_levels": null, "tools": true})),
        ("mixed", json!({"context_length": 2048, "images": true, "thinking": null, "thinking_levels": null, "tools": null})),
    ];
    for (id, offers) in &expected {
        assert_eq!(&row(id), offers, "{id} in /v1/models");
        let in_capabilities = offered(by_id(&capabilities["rows"], "id", id));
        assert_eq!(&in_capabilities, offers, "{id} in /v1/capabilities");
    }
    assert_eq!(by_id(&models["data"], "id", "down")["state"], "down");
    // A bundle is one model: its rows are in neither answer.
    for held in ["auto-in", "llama-in", "plain-in"] {
        assert!(models["data"].as_array().unwrap().iter().all(|entry| entry["id"] != held), "{held} in /v1/models");
        assert!(capabilities["rows"].as_array().unwrap().iter().all(|entry| entry["id"] != held), "{held} in /v1/capabilities");
    }

    // The answers asked no server.
    for _ in 0..3 {
        env.get(&token, "/v1/models").await;
        env.get(&token, "/v1/models/auto").await;
        env.get(&token, "/v1/capabilities").await;
    }
    for (name, before) in &heard {
        assert_eq!(&asked_now(&servers, name), before, "{name} was asked by a request");
    }
}

/// The admin's table shows, by each LLM row, what its server said as the row
/// would read it with the window, images and thinking left empty: what the
/// admin screen shows beside the fields left to the server. A row the round
/// did not hear shows nothing.
#[tokio::test]
async fn the_admin_table_shows_what_each_server_said() {
    let servers = Servers::start().await;
    let (env, _) = env(&servers).await;
    let admin = env.token("admin", r#"{"admin": true, "models": ["*"]}"#);
    let server_of = |body: &Value, id: &str| by_id(&body["status"], "id", id)["server"].clone();
    let before = env.get(&admin, "/admin/endpoints").await.json();
    assert_eq!(server_of(&before, "auto"), Value::Null, "not heard yet");
    env.hear(|id| if id == "down" { Reach::Down } else { Reach::Up }).await;
    let body = env.get(&admin, "/admin/endpoints").await.json();
    // The depths a server lists, and its aliases, are empty where it lists none (sskrc/ai-router#20).
    let said = json!({"context_length": 16384, "images": true, "thinking": "toggle", "tools": true, "thinking_levels": [], "thinking_aliases": {}});
    assert_eq!(server_of(&body, "auto"), said);
    assert_eq!(server_of(&body, "stated"), said, "the server's word, not the window and thinking the admin wrote");
    assert_eq!(server_of(&body, "llama"), json!({"context_length": 8192, "images": false, "thinking": "toggle", "tools": true, "thinking_levels": [], "thinking_aliases": {}}));
    assert_eq!(server_of(&body, "claude"), json!({"context_length": 200000, "images": true, "thinking": "always", "tools": null, "thinking_levels": [], "thinking_aliases": {}}));
    assert_eq!(server_of(&body, "down"), Value::Null, "found down: not heard");
    assert_eq!(server_of(&body, "missing"), Value::Null, "its model missing: not heard");
}

/// How a request with an image to `model` is answered: its status and code.
async fn image_to(env: &Env, token: &str, model: &str) -> (u16, String) {
    let body = json!({"model": model, "messages": [{"role": "user", "content": [{"type": "text", "text": "what"}, {"type": "image_url", "image_url": {"url": "data:image/png;base64,iVBORw0KGgo="}}]}]});
    let answer = env.post_json(token, "/v1/chat/completions", &[], body).await;
    (answer.status.as_u16(), answer.code())
}

async fn offered_by(env: &Env, token: &str, id: &str) -> Value {
    offered(by_id(&env.get(token, "/v1/models").await.json()["data"], "id", id))
}

fn asked_now(servers: &Servers, name: &str) -> Vec<String> {
    match name {
        "ollama" => servers.ollama.asked(),
        "llama" => servers.llama.asked(),
        "plain" => servers.plain.asked(),
        "anthropic" => servers.anthropic.asked(),
        "down" => servers.down.asked(),
        _ => servers.lacking.asked(),
    }
}

/// Before any round, and for a row whose server or model the admin changed
/// since the round, the answer is the table's alone; the next round hears it
/// again. A field the admin writes (the window, thinking) is read over what
/// the server said without asking again. A round that does not hear a row
/// (its server since found down) does not carry the earlier word over.
#[tokio::test]
async fn a_row_not_heard_as_it_stands_is_the_tables() {
    let servers = Servers::start().await;
    let (env, token) = env(&servers).await;
    let table_alone = json!({"context_length": null, "images": null, "thinking": null, "thinking_levels": null, "tools": null});
    assert_eq!(offered_by(&env, &token, "auto").await, table_alone, "not asked yet");
    env.hear(|_| Reach::Up).await;
    assert_eq!(offered_by(&env, &token, "auto").await["tools"], true);

    let mut table = servers.table();
    table[0]["context_length"] = json!(6000);
    table[0]["thinking"] = json!("none");
    crate::endpoints::replace(&env.db, &crate::endpoints::parse(&table.to_string()).unwrap()).unwrap();
    let heard = json!({"context_length": 6000, "images": true, "thinking": "none", "thinking_levels": null, "tools": true});
    assert_eq!(offered_by(&env, &token, "auto").await, heard, "the admin's word over the server's");
    table[0]["model"] = json!("m2");
    crate::endpoints::replace(&env.db, &crate::endpoints::parse(&table.to_string()).unwrap()).unwrap();
    let changed = json!({"context_length": 6000, "images": null, "thinking": "none", "thinking_levels": null, "tools": null});
    assert_eq!(offered_by(&env, &token, "auto").await, changed, "another model: the server was asked of the row as it was");
    env.hear(|_| Reach::Up).await;
    assert_eq!(offered_by(&env, &token, "auto").await, heard);

    env.hear(|id| if id == "auto" || id == "stated" { Reach::Down } else { Reach::Up }).await;
    assert_eq!(offered_by(&env, &token, "auto").await, changed, "found down: the earlier word is not kept");

    // The Ollama that lacks its model was asked once in four rounds: a row whose
    // server did not answer is asked again after a minute, as one that did.
    assert_eq!(servers.lacking.asked(), ["POST /api/show"]);
    assert_eq!(offered_by(&env, &token, "missing").await["context_length"], 3000, "and is the table's meanwhile");
}

/// What a server said holds while the row's server, key and model stay: a
/// temperature that is no number does not stop it, and another way of
/// thinking or window written on the row is read over it.
#[tokio::test]
async fn a_servers_word_holds_while_what_it_was_asked_of_stays() {
    let servers = Servers::start().await;
    let (env, token) = env(&servers).await;
    let mut table = servers.table();
    table[2]["temperature"] = json!("NaN");
    crate::endpoints::replace(&env.db, &crate::endpoints::parse(&table.to_string()).unwrap()).unwrap();
    env.hear(|_| Reach::Up).await;
    let llama = json!({"context_length": 8192, "images": false, "thinking": "toggle", "thinking_levels": null, "tools": true});
    assert_eq!(offered_by(&env, &token, "llama").await, llama);

    table[2]["thinking"] = json!("none");
    crate::endpoints::replace(&env.db, &crate::endpoints::parse(&table.to_string()).unwrap()).unwrap();
    let thinking_none = json!({"context_length": 8192, "images": false, "thinking": "none", "thinking_levels": null, "tools": true});
    assert_eq!(offered_by(&env, &token, "llama").await, thinking_none, "the row's thinking, the server's word on the rest");

    table[2]["context_length"] = json!(2000);
    crate::endpoints::replace(&env.db, &crate::endpoints::parse(&table.to_string()).unwrap()).unwrap();
    let windowed = json!({"context_length": 2000, "images": false, "thinking": "none", "thinking_levels": null, "tools": true});
    assert_eq!(offered_by(&env, &token, "llama").await, windowed, "the row's window over the server's");
}

/// The compatible API takes an image to a row as `/v1/models` says the row
/// takes images: the row's `images` where the admin wrote it, else what its
/// server said in the last round, and not known is tried; a bundle by the row
/// that takes the request.
#[tokio::test]
async fn an_image_goes_where_the_models_say_images_go() {
    let reply = json!({"id": "c", "object": "chat.completion", "choices": [{"index": 0, "message": {"role": "assistant", "content": "ok"}, "finish_reason": "stop"}], "usage": {"prompt_tokens": 1, "completion_tokens": 1}});
    let server = |vision: Option<bool>| {
        let mut answers = vec![("/v1/chat/completions", reply.clone())];
        if let Some(vision) = vision {
            answers.push(("/props", json!({"default_generation_settings": {"n_ctx": 8192}, "modalities": {"vision": vision}})));
        }
        Server::start(answers)
    };
    let (seeing, blind, silent) = (server(Some(true)).await, server(Some(false)).await, server(None).await);
    let row = |url: &str, id: &str, images: Value| json!({"service": "openai", "url": format!("{url}/v1"), "model": "m", "id": id, "group": id, "temperature": "", "images": images});
    let env = Env::new(json!([
        row(&seeing.url, "seeing", Value::Null),
        row(&blind.url, "blind", Value::Null),
        row(&seeing.url, "said-no", json!(false)),
        row(&blind.url, "said-yes", json!(true)),
        row(&silent.url, "silent", json!(false)),
        row(&silent.url, "unsaid", Value::Null),
        // What the bundles hold: rows no caller names.
        row(&seeing.url, "seeing-in", Value::Null),
        row(&blind.url, "blind-in", Value::Null),
    ]));
    let table = crate::endpoints::load(&env.db).unwrap();
    let bundles = json!([{"id": "seers", "members": ["seeing-in"]}, {"id": "blinds", "members": ["blind-in"]}]);
    crate::bundles::replace(&env.db, &crate::bundles::parse(&bundles.to_string(), &table).unwrap()).unwrap();
    let token = env.token("app", POLICY);
    let refused = (400, "images_not_supported".to_string());
    let served = (200, String::new());

    // Before a round: the rows' own, and not known is tried.
    assert_eq!(image_to(&env, &token, "said-no").await, refused);
    assert_eq!(image_to(&env, &token, "blind").await, served);
    // After: the servers' word where the row says nothing, the row's where it does.
    env.hear(|_| Reach::Up).await;
    assert_eq!(image_to(&env, &token, "seeing").await, served);
    assert_eq!(image_to(&env, &token, "blind").await, refused);
    assert_eq!(image_to(&env, &token, "said-no").await, refused);
    assert_eq!(image_to(&env, &token, "said-yes").await, served);
    assert_eq!(image_to(&env, &token, "seers").await, served);
    assert_eq!(image_to(&env, &token, "blinds").await, refused);
    // A server that says nothing: the row's, and not known is tried.
    assert_eq!(image_to(&env, &token, "silent").await, refused);
    assert_eq!(image_to(&env, &token, "unsaid").await, served);
    let models = env.get(&token, "/v1/models").await.json();
    assert_eq!(by_id(&models["data"], "id", "seeing")["images"], true);
    assert_eq!(by_id(&models["data"], "id", "said-no")["images"], false);
    assert_eq!(by_id(&models["data"], "id", "blinds")["images"], false);
    assert!(seeing.asked().contains(&"POST /v1/chat/completions".to_string()));
}

/// The server's own round asks the LLM servers it found up, after it has
/// published their states, and fills the register the answers read.
#[tokio::test]
async fn the_liveness_round_hears_the_llm_servers() {
    let ollama = Server::start(ollama_show()).await;
    let db = Db::open_in_memory();
    let table = json!([
        {"service": "ollama", "url": ollama.url, "model": "m", "id": "auto", "group": "gpu1"},
        {"service": "ollama", "url": "http://127.0.0.1:9", "model": "m", "id": "gone", "group": "gpu1"},
    ]);
    crate::endpoints::replace(&db, &crate::endpoints::parse(&table.to_string()).unwrap()).unwrap();
    let clients = ai_router_core::http::Clients::new().unwrap();
    let liveness = Arc::new(Liveness::default());
    let probes = Probes { llm: clients.llm(), ai: clients.ai.clone(), catalog: Default::default(), search: None };
    tokio::spawn(crate::liveness::run(liveness.clone(), db, probes));
    tokio::time::timeout(Duration::from_secs(10), async {
        while !liveness.row_facts().heard("auto") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the round heard the row");
    assert!(!liveness.row_facts().heard("gone"), "a server found down is not asked");
    let asked = ollama.asked();
    assert!(asked.contains(&"POST /api/show".to_string()), "{asked:?}");
    assert!(asked.iter().all(|asked| ["GET /api/version", "GET /api/ps", "POST /api/show"].contains(&asked.as_str())), "{asked:?}");
}
