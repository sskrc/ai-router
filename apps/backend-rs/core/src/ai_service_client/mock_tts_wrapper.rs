//! A server that speaks the VOICEVOX/COEIROINK wrapper's API (`:50031`), for the tests only: the backend's side of a `tts-wrapper` row is
//! tried against it (`tts_wrapper::TtsWrapper`).
//!
//! **A skeleton**: step T1 writes the routes (`/health`, `/engines`, `/speakers`, `/tts`, `/unload`; VOICEVOX started by `/speakers`, counted) and the
//! misbehaviours a test turns on (a 409 on `/unload`, a WAV that is not one, a list that is too long), the way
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

/// A running mock of the wrapper.
pub struct MockTtsWrapper {
    /// Its base URL (a row's `url`).
    pub url: String,
    server: Arc<Server>,
}

async fn not_written(State(server): State<Arc<Server>>, uri: Uri) -> impl IntoResponse {
    *server.requests.lock().entry(uri.path().to_string()).or_default() += 1;
    StatusCode::NOT_IMPLEMENTED
}

impl MockTtsWrapper {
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
        let mock = MockTtsWrapper::start().await;
        let response = mock.client().get(format!("{}/health", mock.url)).send().await.unwrap();
        assert_eq!(response.status(), 501);
        assert_eq!((mock.requests("/health"), mock.requests("/other")), (1, 0));
    }
}
