//! `GET /v1/dialogue` against the real router served on a port, the typed client calling it, and a mock
//! `haru-server` behind it: the order of a session, what is relayed and what is refused, and that every
//! way a session ends gives the row's slot back.

use crate::testing::Env;
use ai_router_client::dialogue::{DialogueOptions, EndReason, Start, WaitStage, FRAME_BYTES};
use ai_router_client::{DialogueEvent, RouterClient};
use ai_router_core::ai_service_client::mock_haru_server::{HaruBehavior, MockHaru};
use futures::StreamExt;
use serde_json::json;
use std::time::Duration;

const POLICY: &str = r#"{"models": ["*"], "services": ["dialogue"], "max_class": "interactive", "concurrency": {"interactive": 8, "user_job": 4, "batch": 4}, "rate_per_minute": 100000}"#;
const WITHOUT: &str = r#"{"models": ["*"], "services": ["llm", "tts"], "max_class": "interactive", "concurrency": {"interactive": 8, "user_job": 4, "batch": 4}, "rate_per_minute": 100000}"#;
const PATIENCE: Duration = Duration::from_secs(10);

async fn serve(env: &Env, token: &str) -> RouterClient {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = env.app.clone();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let clients = ai_router_core::http::Clients::new().unwrap();
    RouterClient::of(&clients.ai, &format!("http://{address}"), token).expect("an address and a token")
}

fn env_with(mock: &MockHaru, extra: serde_json::Value) -> Env {
    let mut row = json!({"service": "haru-server", "url": mock.url, "id": "haru", "group": "gpu1", "max_session_seconds": 1});
    row.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    Env::new(json!([row]))
}

async fn next(events: &mut ai_router_client::DialogueEvents) -> Option<DialogueEvent> {
    tokio::time::timeout(PATIENCE, events.next()).await.expect("an event in time").map(|event| event.expect("an event"))
}

async fn until_closed(mock: &MockHaru) {
    for _ in 0..100 {
        if mock.open_sessions() == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    panic!("the engine's session is still open");
}

/// start, ready, a frame back, a frame round trip and its text, the caller's end: the `start` reaches the engine as it
/// came, and the slot is free after (a second session is let in at once).
#[tokio::test]
async fn a_session_is_relayed_and_gives_its_slot_back() {
    let mock = MockHaru::start_keyed("engine-key-of-sixteen").await;
    let env = env_with(&mock, json!({"api_key": "engine-key-of-sixteen", "max_session_seconds": 60}));
    let token = env.token("app", POLICY);
    let client = serve(&env, &token).await;
    for round in 0..2 {
        let mut start = Start::default();
        start.card.language = Some("ja".to_string());
        let (mut sender, mut events) = client.dialogue(&start, &DialogueOptions::default()).await.expect("opened").split();
        // A caller that streams its microphone from the moment the socket is open is not refused while the router waits and connects.
        for _ in 0..3 {
            sender.audio(&vec![0u8; FRAME_BYTES]).await.unwrap();
        }
        assert!(matches!(next(&mut events).await, Some(DialogueEvent::Ready { sample_rate: 24000, frame_samples: 3200, max_seconds: 1800 })));
        assert!(matches!(next(&mut events).await, Some(DialogueEvent::Audio(frame)) if frame.len() == FRAME_BYTES), "the model's frame 0");
        sender.audio(&vec![0u8; FRAME_BYTES]).await.unwrap();
        assert!(matches!(next(&mut events).await, Some(DialogueEvent::Audio(frame)) if frame[0] == 1));
        assert!(matches!(next(&mut events).await, Some(DialogueEvent::Text(text)) if !text.is_empty()), "the model's words follow its frame");
        assert!(sender.audio(&[0u8; 10]).await.is_err(), "the client does not send a frame of the wrong length");
        if round == 0 {
            sender.end().await.unwrap();
        } else {
            drop((sender, events));
        }
        until_closed(&mock).await;
    }
    assert_eq!(mock.sessions(), 2);
    let starts = mock.starts();
    assert_eq!(starts.len(), 2);
    assert_eq!(serde_json::from_str::<serde_json::Value>(&starts[0]).unwrap()["card"]["language"], "ja", "the start as it came");
    assert_eq!(mock.ends(), ["client"], "the caller's end reached the engine");
}

/// While the row's only slot is held, a second session is told `wait` (slot) and is let in when the first leaves.
#[tokio::test]
async fn a_second_session_waits_for_the_slot() {
    let mock = MockHaru::start().await;
    let env = env_with(&mock, json!({"max_session_seconds": 60}));
    let token = env.token("app", POLICY);
    let client = serve(&env, &token).await;
    let (first_sender, mut first) = client.dialogue(&Start::default(), &DialogueOptions::default()).await.unwrap().split();
    assert!(matches!(next(&mut first).await, Some(DialogueEvent::Ready { .. })));
    let (second_sender, mut second) = client.dialogue(&Start::default(), &DialogueOptions::default()).await.unwrap().split();
    assert!(matches!(next(&mut second).await, Some(DialogueEvent::Wait { stage: WaitStage::Slot, ahead: 0 })));
    drop((first_sender, first));
    assert!(matches!(next(&mut second).await, Some(DialogueEvent::Ready { .. })));
    drop((second_sender, second));
    until_closed(&mock).await;
}

/// A frame of another length from the caller is `invalid`; a token without `dialogue` is `not_allowed`; a token the
/// router does not know is refused before the upgrade.
#[tokio::test]
async fn a_wrong_frame_and_a_token_without_the_kind_are_refused() {
    let mock = MockHaru::start().await;
    let env = env_with(&mock, json!({"max_session_seconds": 60}));
    let client = serve(&env, &env.token("app", POLICY)).await;
    let (mut sender, mut events) = client.dialogue(&Start::default(), &DialogueOptions::default()).await.unwrap().split();
    assert!(matches!(next(&mut events).await, Some(DialogueEvent::Ready { .. })));
    // The client refuses a frame of the wrong length; one that is sent by hand is the router's to refuse.
    sender.send_raw_binary(vec![0u8; 100]).await.unwrap();
    let mut told = None;
    while let Some(event) = next(&mut events).await {
        if let DialogueEvent::Error { code, .. } = event {
            told = Some(code);
        }
    }
    assert_eq!(told.as_deref(), Some("invalid"));
    until_closed(&mock).await;

    let narrow = serve(&env, &env.token("old", WITHOUT)).await;
    let (_sender, mut events) = narrow.dialogue(&Start::default(), &DialogueOptions::default()).await.unwrap().split();
    assert!(matches!(next(&mut events).await, Some(DialogueEvent::Error { code, .. }) if code == "not_allowed"));
    assert!(next(&mut events).await.is_none());
    assert_eq!(mock.sessions(), 1, "the engine was not reached for the token without the kind");

    let stranger = serve(&env, "air_not-a-token").await;
    let refused = stranger.dialogue(&Start::default(), &DialogueOptions::default()).await.err().expect("refused");
    assert!(refused.is_invalid_token());
}

/// The row's `max_session_seconds` ends the session with `end` (`time_limit`), at the router, and the engine's session ends too.
#[tokio::test]
async fn the_time_limit_ends_the_session() {
    let mock = MockHaru::start().await;
    let env = env_with(&mock, json!({}));
    let client = serve(&env, &env.token("app", POLICY)).await;
    let (_sender, mut events) = client.dialogue(&Start::default(), &DialogueOptions::default()).await.unwrap().split();
    assert!(matches!(next(&mut events).await, Some(DialogueEvent::Ready { .. })));
    let mut ended = None;
    while let Some(event) = next(&mut events).await {
        if let DialogueEvent::End(reason) = event {
            ended = Some(reason);
        }
    }
    assert_eq!(ended, Some(EndReason::TimeLimit));
    until_closed(&mock).await;
    assert_eq!(mock.ends(), ["time_limit"], "the engine is told too");
}

/// An engine that goes away takes the caller's session with it, with `engine_failed`, and the slot is given back; one that
/// is not there is `model_down`.
#[tokio::test]
async fn an_engine_that_goes_away_ends_the_session() {
    let mock = MockHaru::start().await;
    mock.set(HaruBehavior { close_after_frames: Some(1), ..Default::default() });
    let env = env_with(&mock, json!({"max_session_seconds": 60}));
    let client = serve(&env, &env.token("app", POLICY)).await;
    let (mut sender, mut events) = client.dialogue(&Start::default(), &DialogueOptions::default()).await.unwrap().split();
    assert!(matches!(next(&mut events).await, Some(DialogueEvent::Ready { .. })));
    sender.audio(&vec![0u8; FRAME_BYTES]).await.unwrap();
    let mut told = None;
    while let Some(event) = next(&mut events).await {
        if let DialogueEvent::Error { code, .. } = event {
            told = Some(code);
        }
    }
    assert_eq!(told.as_deref(), Some("engine_failed"));
    // The engine is gone: the next session cannot reach it.
    let gone = Env::new(json!([{"service": "haru-server", "url": "http://127.0.0.1:9", "id": "haru", "group": "gpu1"}]));
    let client = serve(&gone, &gone.token("app", POLICY)).await;
    let (_sender, mut events) = client.dialogue(&Start::default(), &DialogueOptions::default()).await.unwrap().split();
    assert!(matches!(next(&mut events).await, Some(DialogueEvent::Error { code, .. }) if code == "model_down"));
}

/// `GET /v1/engines` says what a dialogue is like, from the engine's `/health`.
#[tokio::test]
async fn the_engines_answer_for_dialogue() {
    let mock = MockHaru::start().await;
    let env = env_with(&mock, json!({"max_session_seconds": 600}));
    let token = env.token("app", POLICY);
    env.learn().await;
    let answer = env.get(&token, "/v1/engines").await.json();
    assert_eq!(answer["dialogue"], json!({"rows": 1, "sample_rate": 24000, "frame_samples": 3200, "max_seconds": 600, "voices": ["haru"], "default_voice": "haru"}));
    let text = answer.to_string();
    assert!(!text.contains("127.0.0.1") && !text.contains("gpu1"));
    let narrow = env.token("old", WITHOUT);
    assert!(env.get(&narrow, "/v1/engines").await.json().get("dialogue").is_none());
}
