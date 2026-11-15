//! A server that speaks HyperFlow H3 Flash's API (`:7861`), for the tests only: the backend's side of a `hyperflow` row is
//! tried against it (`hyperflow::Hyperflow` and the job `video`).
//!
//! **A skeleton**: step V1 writes the routes (`/api/jobs`, `/api/status`, `/api/offload`, `/out/<id>.webm`) and the
//! misbehaviours a test turns on (a start whose answer is lost, a full queue, an output path that goes elsewhere, a body that is not a WebM), the way
//! [`super::mock_turbo::MockTurbo`] does. Until then every request is counted
//! by its path and answered `501`, so a test can see what the backend sent.

use axum::extract::State;
use axum::http::{StatusCode, Uri};
use axum::response::IntoResponse;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
struct Server {
    requests: Mutex<HashMap<String, usize>>,
}

/// A running mock of HyperFlow.
pub struct MockHyperflow {
    /// Its base URL (a row's `url`).
    pub url: String,
    server: Arc<Server>,
}

async fn not_written(State(server): State<Arc<Server>>, uri: Uri) -> impl IntoResponse {
    *server.requests.lock().entry(uri.path().to_string()).or_default() += 1;
    StatusCode::NOT_IMPLEMENTED
}

impl MockHyperflow {
    pub async fn start() -> Self {
        let server = Arc::new(Server::default());
        let app = axum::Router::new().fallback(not_written).with_state(server.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a port for the mock");
        let address = listener.local_addr().expect("the mock's address");
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { url: format!("http://{address}"), server }
    }

    /// The AI client the backend uses.
    pub fn client(&self) -> reqwest::Client {
        crate::http::Clients::new(None).expect("the AI client").ai
    }

    /// How many requests reached `path` (`/status`, ...).
    pub fn requests(&self, path: &str) -> usize {
        self.server.requests.lock().get(path).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The skeleton counts what it is sent and answers that it is not written.
    #[tokio::test]
    async fn the_skeleton_counts_and_answers_not_implemented() {
        let mock = MockHyperflow::start().await;
        let response = mock.client().get(format!("{}/api/status", mock.url)).send().await.unwrap();
        assert_eq!(response.status(), 501);
        assert_eq!((mock.requests("/api/status"), mock.requests("/other")), (1, 0));
    }
}
