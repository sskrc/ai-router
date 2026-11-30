//! What the engines that speak their own API have in common
//! (new-backends-2026-11-15.md section 1): the VOICEVOX/COEIROINK wrapper
//! (`tts-wrapper`), TripoSR (`triposr`), TRELLIS.2 (`trellis2`), HyperFlow (`hyperflow`) and haru-server (`haru-server`).
//!
//! Each is another protocol than `docs/ai-service-protocols.md`'s, so each has
//! a client of its own beside [`super::AiService`]: [`super::tts_wrapper`],
//! [`super::triposr`], [`super::hyperflow`]. What the code above asks of every
//! one is two things, and they are asked here, by the family of the row and
//! never by the engine's name: what it says of itself when probed ([`state_of`]:
//! the liveness round and the sizes of the arbiter's models read it), and to let
//! its model go ([`unload`]: the arbiter's evictor calls it). A family that is not
//! one of the three has `None`, and the caller goes on with its own way.
//!
//! All three clients are written (T1, M1, V1 of the plan). A row of one whose engine
//! is not reached is found down, each in its own words, and no call goes to it.

use crate::ai_services::{family_of, Family};
use crate::config::AiEndpoint;
use std::time::Duration;

/// What a client that is not written yet answers: none is any more, and the tests
/// use the text to see that no client says it. It goes to the log with the row, never
/// to a caller.
pub const NOT_YET: &str = "the client of this engine is not written yet";

/// What an engine of its own API says of itself when asked how it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EngineState {
    /// It is running something: healthy, only occupied.
    pub busy: Option<bool>,
    /// Its model is in the memory of the device.
    pub loaded: Option<bool>,
    /// What the loaded model takes of the device, when the engine says it
    /// (TripoSR's `/status`); none for an engine that does not, whose model
    /// is then loaded alone.
    pub vram_bytes: Option<u64>,
}

/// How long an engine may take to let its model go (TripoSR's answer comes
/// when its inference is over).
pub const UNLOAD_TIMEOUT: Duration = Duration::from_secs(120);

/// The state of the engine of `row` (the one request that is its liveness
/// probe, which loads nothing); `None` when the row's family speaks the
/// protocols of `docs/ai-service-protocols.md` or is not an engine of its own API.
pub async fn state_of(client: &reqwest::Client, row: &AiEndpoint, timeout: Duration) -> Option<Result<EngineState, String>> {
    Some(match family_of(&row.service)? {
        Family::TtsWrapper => super::tts_wrapper::TtsWrapper::for_row(client.clone(), row).state(timeout).await,
        Family::Triposr => super::triposr::Triposr::for_row(client.clone(), row).state(timeout).await,
        Family::Trellis2 => super::trellis2::Trellis2::for_row(client.clone(), row).state(timeout).await,
        Family::Hyperflow => super::hyperflow::Hyperflow::for_row(client.clone(), row).state(timeout).await,
        Family::HaruServer => super::haru_server::HaruServer::for_row(client.clone(), row).state(timeout).await,
        _ => return None,
    })
}

/// Ask the engine of `row` to let its model go; `None` for a row that is not
/// one of an engine of its own API.
pub async fn unload(client: &reqwest::Client, row: &AiEndpoint, timeout: Duration) -> Option<Result<(), String>> {
    Some(match family_of(&row.service)? {
        Family::TtsWrapper => super::tts_wrapper::TtsWrapper::for_row(client.clone(), row).unload(timeout).await,
        Family::Triposr => super::triposr::Triposr::for_row(client.clone(), row).unload(timeout).await,
        Family::Trellis2 => super::trellis2::Trellis2::for_row(client.clone(), row).unload(timeout).await,
        Family::Hyperflow => super::hyperflow::Hyperflow::for_row(client.clone(), row).unload(timeout).await,
        Family::HaruServer => super::haru_server::HaruServer::for_row(client.clone(), row).unload(timeout).await,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The three engines read the row's key as `X-API-Key`, sent to the row's URL only and
    /// as nothing else (no bearer); a row with no key sends no header; the protocols'
    /// engines keep their bearer.
    #[tokio::test]
    async fn an_engine_of_its_own_api_is_sent_its_key_as_x_api_key() {
        use crate::http::RowServer;
        let app = axum::Router::new().fallback(|headers: axum::http::HeaderMap| async move {
            let seen = |name: &str| headers.get(name).and_then(|value| value.to_str().ok()).map(str::to_string);
            axum::Json(serde_json::json!({"x": seen("x-api-key"), "authorization": seen("authorization")}))
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        let ask = |server: RowServer| async move { server.request(reqwest::Method::GET, "x").send().await.unwrap().json::<serde_json::Value>().await.unwrap() };
        let client = reqwest::Client::new();
        assert_eq!(ask(RowServer::x_api_key(client.clone(), &url, Some(" k1 "))).await, serde_json::json!({"x": "k1", "authorization": null}));
        assert_eq!(ask(RowServer::x_api_key(client.clone(), &url, Some(" "))).await, serde_json::json!({"x": null, "authorization": null}));
        assert_eq!(ask(RowServer::new(client, &url, Some("k2"))).await, serde_json::json!({"x": null, "authorization": "Bearer k2"}));
    }

    /// The three families are asked; every other row is left to its own way.
    /// All three clients are written: a row of them that is not reached is found down, each in its own words.
    #[tokio::test]
    async fn only_the_engines_of_their_own_api_are_asked_here() {
        let client = reqwest::Client::new();
        let quick = Duration::from_secs(1);
        // The wrapper's client is written: a row that is not there is found down for its own reason.
        let row = AiEndpoint::new("tts-wrapper", "http://127.0.0.1:9", "gpu1");
        assert!(state_of(&client, &row, quick).await.is_some_and(|state| state.is_err_and(|error| error != NOT_YET)));
        assert!(unload(&client, &row, quick).await.is_some_and(|done| done.is_err_and(|error| error != NOT_YET)));
        // HyperFlow is written too: a row nobody answers at is down, in its own words.
        let row = AiEndpoint::new("hyperflow", "http://127.0.0.1:9", "gpu1");
        assert!(state_of(&client, &row, quick).await.is_some_and(|state| state.is_err_and(|error| error.contains("did not answer"))));
        assert!(unload(&client, &row, quick).await.is_some_and(|result| result.is_err_and(|error| error.contains("did not answer"))));
        let row = AiEndpoint::new("triposr", "http://127.0.0.1:9", "gpu1");
        assert!(matches!(state_of(&client, &row, quick).await, Some(Err(error)) if error != NOT_YET));
        assert!(matches!(unload(&client, &row, quick).await, Some(Err(error)) if error != NOT_YET));
        let row = AiEndpoint::new("trellis2", "http://127.0.0.1:9", "gpu1");
        assert!(state_of(&client, &row, quick).await.is_some_and(|state| state.is_err_and(|error| error.contains("did not answer"))));
        assert!(unload(&client, &row, quick).await.is_some_and(|result| result.is_err_and(|error| error.contains("did not answer"))));
        let row = AiEndpoint::new("haru-server", "http://127.0.0.1:9", "gpu1");
        assert!(state_of(&client, &row, quick).await.is_some_and(|state| state.is_err_and(|error| error.contains("did not answer"))));
        assert!(unload(&client, &row, quick).await.is_some_and(|result| result.is_err_and(|error| error.contains("did not answer"))));
        for service in ["kokoro", "image-gen", "music-gen", "yue2-turbo", "whisper", "ollama", "embedding", "nope"] {
            let row = AiEndpoint::new(service, "http://127.0.0.1:9", "gpu1");
            assert!(state_of(&client, &row, quick).await.is_none(), "{service}");
            assert!(unload(&client, &row, quick).await.is_none(), "{service}");
        }
    }
}
