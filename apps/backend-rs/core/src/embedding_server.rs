//! An embedding server: the AI-Router's `embedding_service` (the setup's
//! `ai-embedding`: BGE-M3 on a `llama-server --embedding` child it starts on
//! the first call and lets go of when another model needs the room or it is
//! idle), or a hosted API that speaks OpenAI's `POST /v1/embeddings`
//! (ai-router-2026-11-01.md section 9). No other server is supported: a bare
//! `llama-server`, Ollama or TEI answers `/v1/embeddings` but has no
//! `/api/ai/*`, so it cannot be asked its status or told to unload
//! (embedding-not-resident-2026-11-15.md).
//!
//! The server has one slot (`--parallel 1`) and serves in the order calls
//! arrive, so the caller sends it [`BATCH`] texts at a time and keeps the order
//! of its own callers between the batches (the AI-Router's queue): one call of
//! thousands of texts held a search's one query behind it for minutes.
//!
//! A row is the server's address and, for a hosted API, its key
//! (`AiEndpoint::api_key_to_send`), sent to that row's URL only: the embedding
//! service asks for none (the loopback owner check guards it), and a key on a
//! row of it is not sent. The vectors
//! are asked for L2-normalised (`embd_normalize: 2`): the cosine thresholds of
//! `embedding_profile` assume it. A row on a hosted API (OpenAI's own endpoint)
//! is asked the plain OpenAI call, which takes no such field.

use crate::config::AiEndpoint;
use llm_wire::llm::LlmHttp;
use serde_json::{json, Value};
use std::time::Duration;

/// How many texts one call to the server carries. The search's query waits for
/// at most one of these.
pub const BATCH: usize = 16;

/// The longest one call may take: 16 long passages on a slow device.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(300);

/// One call's result: the vectors in the order of the texts, the model the
/// server says made them, and the tokens it read.
#[derive(Debug, Clone, PartialEq)]
pub struct Embedded {
    pub model: Option<String>,
    pub vectors: Vec<Vec<f32>>,
    pub prompt_tokens: u64,
}

/// Why a call did not give vectors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmbedError {
    /// The server refused the texts themselves (too long, not text): the
    /// caller's to fix, and the same call will not do better.
    Rejected(String),
    /// The server did not answer, or answered what is not vectors.
    Failed(String),
}

impl std::fmt::Display for EmbedError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EmbedError::Rejected(message) | EmbedError::Failed(message) => formatter.write_str(message),
        }
    }
}

/// One embedding server: an endpoint row of the `embedding` family.
#[derive(Debug, Clone)]
pub struct EmbeddingServer {
    client: reqwest::Client,
    base_url: String,
    api_key: Option<String>,
    hosted: bool,
}

impl EmbeddingServer {
    /// The server of `row`; `None` when the row is not of the `embedding`
    /// family.
    pub fn for_endpoint(row: &AiEndpoint, http: &LlmHttp) -> Option<Self> {
        if crate::ai_services::family_of(&row.service) != Some(crate::ai_services::Family::Embedding) {
            return None;
        }
        let hosted = row.is_hosted_api();
        Some(Self {
            client: if hosted { http.external.clone() } else { http.ai.clone() },
            base_url: row.url.trim().trim_end_matches('/').to_string(),
            api_key: row.api_key_to_send().filter(|_| hosted),
            hosted,
        })
    }

    /// `{base}/v1/{path}`; a base that already ends in `/v1` (a hosted API's
    /// is written so) is not given a second one.
    fn url(&self, path: &str) -> String {
        if self.base_url.ends_with("/v1") {
            format!("{}/{path}", self.base_url)
        } else {
            format!("{}/v1/{path}", self.base_url)
        }
    }

    fn keyed(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.api_key {
            Some(key) => request.bearer_auth(key),
            None => request,
        }
    }

    /// Whether the server answers: the embedding service's `GET /api/ai/status`
    /// (which does not load the model, so a model that is not loaded is up), or
    /// a hosted API's model list.
    pub async fn probe(&self, timeout: Duration) -> crate::http::StatusProbe {
        if !self.hosted {
            return crate::ai_service_client::AiService::new(self.client.clone(), &self.base_url, None).probe(timeout).await;
        }
        let request = self.keyed(self.client.get(self.url("models")));
        let started = std::time::Instant::now();
        let outcome = match request.timeout(timeout).send().await {
            Ok(response) if response.status().is_success() => match crate::http::read_json_capped(response, crate::http::AI_STATUS_MAX_BYTES).await {
                Ok(value) => crate::http::ProbeOutcome::Answered(value),
                Err(error) => crate::http::ProbeOutcome::Unreadable(error),
            },
            Ok(response) => {
                let status = response.status();
                crate::http::ProbeOutcome::Refused(status, crate::http::read_error_body(response).await)
            }
            Err(error) => crate::http::ProbeOutcome::Down(error.to_string()),
        };
        crate::http::StatusProbe { latency_ms: started.elapsed().as_millis() as u64, outcome }
    }

    /// The vectors of `texts` (at most [`BATCH`] of them in one call: more is
    /// the caller's to split), in the order of the texts.
    pub async fn embed(&self, texts: &[String]) -> Result<Embedded, EmbedError> {
        let mut body = json!({"input": texts, "encoding_format": "float"});
        if !self.hosted {
            body["embd_normalize"] = json!(2);
        }
        let response = self
            .keyed(self.client.post(self.url("embeddings")))
            .timeout(CALL_TIMEOUT)
            .json(&body)
            .send()
            .await
            .map_err(|error| EmbedError::Failed(format!("the embedding server did not answer: {error}")))?;
        let status = response.status();
        if !status.is_success() {
            let said = crate::http::read_error_body(response).await;
            let said: String = said.trim().chars().take(300).collect();
            let message = format!("the embedding server answered {status}: {said}");
            return Err(if matches!(status.as_u16(), 400 | 413 | 422) { EmbedError::Rejected(message) } else { EmbedError::Failed(message) });
        }
        let payload = crate::http::read_json_capped(response, crate::http::AI_RESPONSE_MAX_BYTES)
            .await
            .map_err(|error| EmbedError::Failed(format!("the embedding server's answer could not be read: {error}")))?;
        parse(&payload, texts.len())
    }
}

/// What a server's answer holds: `data[]` with an `index` and an `embedding`
/// of numbers each, one per text, all of one size.
pub(crate) fn parse(payload: &Value, expected: usize) -> Result<Embedded, EmbedError> {
    let bad = |what: &str| EmbedError::Failed(format!("the embedding server's answer {what}"));
    let items = payload.get("data").and_then(Value::as_array).ok_or_else(|| bad("has no data"))?;
    if items.len() != expected {
        return Err(EmbedError::Failed(format!("the embedding server gave {} vectors for {expected} texts", items.len())));
    }
    let mut slots: Vec<Option<Vec<f32>>> = vec![None; expected];
    for (position, item) in items.iter().enumerate() {
        let index = item.get("index").and_then(Value::as_u64).map_or(position, |index| index as usize);
        let numbers = item.get("embedding").and_then(Value::as_array).ok_or_else(|| bad("has a vector that is not a list of numbers"))?;
        let mut vector = Vec::with_capacity(numbers.len());
        for number in numbers {
            // Finite as the f32 it is kept as: 1e300 is finite and is not.
            match number.as_f64().map(|value| value as f32) {
                Some(value) if value.is_finite() => vector.push(value),
                _ => return Err(bad("has a number that is not finite")),
            }
        }
        match slots.get_mut(index) {
            Some(slot @ None) if !vector.is_empty() => *slot = Some(vector),
            _ => return Err(bad("has an index twice, out of range, or an empty vector")),
        }
    }
    let vectors: Vec<Vec<f32>> = slots.into_iter().flatten().collect();
    if vectors.iter().any(|vector| vector.len() != vectors[0].len()) {
        return Err(bad("has vectors of different sizes"));
    }
    Ok(Embedded {
        model: payload.get("model").and_then(Value::as_str).map(str::trim).filter(|model| !model.is_empty()).map(str::to_string),
        vectors,
        prompt_tokens: payload.pointer("/usage/prompt_tokens").and_then(Value::as_u64).unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::State;
    use axum::http::HeaderMap;
    use axum::routing::{get, post};
    use axum::{Json, Router};
    use parking_lot::Mutex;
    use std::sync::Arc;

    #[derive(Default)]
    struct Seen {
        bodies: Mutex<Vec<Value>>,
        auth: Mutex<Vec<Option<String>>>,
        refuse: Mutex<Option<u16>>,
    }

    async fn serve(seen: Arc<Seen>) -> String {
        async fn embeddings(State(seen): State<Arc<Seen>>, headers: HeaderMap, Json(body): Json<Value>) -> axum::response::Response {
            use axum::response::IntoResponse;
            seen.auth.lock().push(headers.get("authorization").and_then(|value| value.to_str().ok()).map(str::to_string));
            if let Some(status) = *seen.refuse.lock() {
                return (axum::http::StatusCode::from_u16(status).unwrap(), "input is too large").into_response();
            }
            let count = body["input"].as_array().map_or(0, Vec::len);
            seen.bodies.lock().push(body);
            // Out of order, as a server may answer.
            let data: Vec<Value> = (0..count).rev().map(|index| json!({"object": "embedding", "index": index, "embedding": [index as f64, 0.5, -1.0]})).collect();
            Json(json!({"object": "list", "model": "bge-m3-file", "data": data, "usage": {"prompt_tokens": 7, "total_tokens": 7}})).into_response()
        }
        let app = Router::new().route("/v1/embeddings", post(embeddings)).route("/api/ai/status", get(|| async { Json(json!({"status": "ok", "loaded": false})) })).with_state(seen);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        url
    }

    fn http() -> LlmHttp {
        let client = reqwest::Client::new();
        LlmHttp { ai: client.clone(), external: client }
    }

    fn row(url: &str, key: Option<&str>) -> AiEndpoint {
        AiEndpoint { api_key: key.map(str::to_string), ..AiEndpoint::new("embedding", url, "gpu1") }
    }

    fn texts(count: usize) -> Vec<String> {
        (0..count).map(|index| format!("text {index}")).collect()
    }

    /// The vectors come back in the order of the texts whatever order the
    /// server wrote them in; the call asks for L2-normalised floats and carries
    /// no key (the service asks for none, so a key on the row is not sent); the
    /// model and the tokens are what the server said. The probe is the
    /// service's status, which does not load the model.
    #[tokio::test]
    async fn the_vectors_come_back_in_the_order_of_the_texts() {
        let seen = Arc::new(Seen::default());
        let url = serve(seen.clone()).await;
        let server = EmbeddingServer::for_endpoint(&row(&format!("{url}/"), Some("k")), &http()).unwrap();
        let embedded = server.embed(&texts(3)).await.unwrap();
        assert_eq!(embedded.vectors.iter().map(|vector| vector[0]).collect::<Vec<_>>(), [0.0, 1.0, 2.0]);
        assert_eq!((embedded.model.as_deref(), embedded.prompt_tokens), (Some("bge-m3-file"), 7));
        let body = seen.bodies.lock()[0].clone();
        assert_eq!((body["encoding_format"].as_str(), body["embd_normalize"].as_i64()), (Some("float"), Some(2)));
        assert_eq!(body["input"].as_array().unwrap().len(), 3);
        assert_eq!(seen.auth.lock()[0], None, "no key goes to the embedding service");
        let probe = server.probe(Duration::from_secs(2)).await;
        assert!(matches!(&probe.outcome, crate::http::ProbeOutcome::Answered(status) if status["loaded"] == false), "{:?}", probe.outcome);
    }

    /// A refusal of the texts is the caller's; any other failure is the
    /// server's. Rows of other families have no server here.
    #[tokio::test]
    async fn a_refusal_of_the_texts_is_told_from_a_failure_of_the_server() {
        let seen = Arc::new(Seen::default());
        let url = serve(seen.clone()).await;
        let server = EmbeddingServer::for_endpoint(&row(&url, None), &http()).unwrap();
        *seen.refuse.lock() = Some(400);
        assert!(matches!(server.embed(&texts(1)).await, Err(EmbedError::Rejected(message)) if message.contains("input is too large")));
        *seen.refuse.lock() = Some(500);
        assert!(matches!(server.embed(&texts(1)).await, Err(EmbedError::Failed(_))));
        assert!(EmbeddingServer::for_endpoint(&AiEndpoint::new("ollama", &url, "gpu1"), &http()).is_none());
        let down = EmbeddingServer::for_endpoint(&row("http://127.0.0.1:9", None), &http()).unwrap();
        assert!(matches!(down.embed(&texts(1)).await, Err(EmbedError::Failed(_))));
    }

    #[test]
    fn what_is_not_a_vector_per_text_is_refused() {
        let ok = json!({"data": [{"index": 0, "embedding": [1.0, 2.0]}, {"index": 1, "embedding": [3.0, 4.0]}]});
        assert_eq!(parse(&ok, 2).unwrap().vectors, [vec![1.0, 2.0], vec![3.0, 4.0]]);
        for (bad, why) in [
            (json!({}), "no data"),
            (json!({"data": [{"index": 0, "embedding": [1.0]}]}), "one vector for two texts"),
            (json!({"data": [{"index": 0, "embedding": [1.0]}, {"index": 0, "embedding": [2.0]}]}), "an index twice"),
            (json!({"data": [{"index": 0, "embedding": [1.0]}, {"index": 5, "embedding": [2.0]}]}), "an index out of range"),
            (json!({"data": [{"index": 0, "embedding": [1.0]}, {"index": 1, "embedding": [2.0, 3.0]}]}), "sizes differ"),
            (json!({"data": [{"index": 0, "embedding": []}, {"index": 1, "embedding": []}]}), "empty vectors"),
            (json!({"data": [{"index": 0, "embedding": ["x"]}, {"index": 1, "embedding": [1.0]}]}), "not numbers"),
            (json!({"data": [{"index": 0, "embedding": [[1.0]]}, {"index": 1, "embedding": [[1.0]]}]}), "nested lists"),
            (json!({"data": [{"index": 0, "embedding": [1e300]}, {"index": 1, "embedding": [1.0]}]}), "a number that is finite as f64 and not as the f32 it is kept as"),
        ] {
            assert!(parse(&bad, 2).is_err(), "{why} was taken");
        }
    }

    /// A hosted API is asked the plain OpenAI call: its base ends in `/v1`, and
    /// the field it does not know is not sent.
    #[tokio::test]
    async fn a_hosted_apis_call_is_the_plain_one() {
        let hosted = EmbeddingServer::for_endpoint(&row("https://api.openai.com/v1", Some("sk")), &http()).unwrap();
        assert!(hosted.hosted && hosted.url("embeddings") == "https://api.openai.com/v1/embeddings");
        assert_eq!(hosted.api_key.as_deref(), Some("sk"), "a hosted API's key is sent to it");
        let local = EmbeddingServer::for_endpoint(&row("http://127.0.0.1:6900", Some("old")), &http()).unwrap();
        assert!(!local.hosted && local.url("embeddings") == "http://127.0.0.1:6900/v1/embeddings");
        assert_eq!(local.api_key, None, "the embedding service asks for no key");
        // Our node under a public name, with no key, is not taken for a hosted API: it is asked
        // `/api/ai/status` and the plain call with its extra field, as a node at a private address is.
        let named = EmbeddingServer::for_endpoint(&row("http://embed.example.net:6900", None), &http()).unwrap();
        assert!(!named.hosted && named.url("embeddings") == "http://embed.example.net:6900/v1/embeddings");
    }
}
