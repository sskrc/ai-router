//! The client of haru-server against its mock (`mock_haru_server`): what it asks, what it does not
//! believe, and the key it sends.

use super::super::mock_haru_server::{HaruBehavior, MockHaru};
use super::*;
use futures::{SinkExt, StreamExt};

const QUICK: Duration = Duration::from_secs(5);
const KEY: &str = "a-key-of-sixteen-chars";

#[tokio::test]
async fn the_state_is_read_from_health_and_voices_are_believed_in_part() {
    let mock = MockHaru::start().await;
    let engine = HaruServer::new(mock.client(), &mock.url, None);
    let state = engine.state(QUICK).await.unwrap();
    assert_eq!(state, EngineState { busy: Some(false), loaded: Some(true), vram_bytes: Some(12_000_000_000) });
    mock.set(HaruBehavior {
        voices: vec!["haru".into(), "haru".into(), "a/b".into(), "x".repeat(65), "".into(), "ok voice".into()],
        default_voice: Some("missing".into()),
        ..Default::default()
    });
    let health = engine.health(QUICK).await.unwrap();
    assert_eq!(health.voices, ["haru", "ok voice"], "twice, a path, too long and empty are not voices");
    assert_eq!(health.default_voice, None, "a default that is not a voice is dropped");
    mock.set(HaruBehavior { ready: false, ..Default::default() });
    assert_eq!(engine.state(QUICK).await.unwrap().vram_bytes, None, "an unloaded model takes nothing");
}

#[tokio::test]
async fn the_key_goes_as_x_api_key_and_a_wrong_one_is_refused() {
    let mock = MockHaru::start_keyed(KEY).await;
    assert!(HaruServer::new(mock.client(), &mock.url, Some(KEY)).state(QUICK).await.is_ok());
    assert!(HaruServer::new(mock.client(), &mock.url, None).state(QUICK).await.is_err_and(|error| error.contains("401")));
    assert!(HaruServer::new(mock.client(), &mock.url, Some(KEY)).open_dialogue().await.is_ok());
    assert!(HaruServer::new(mock.client(), &mock.url, Some("wrong")).open_dialogue().await.is_err_and(|error| error.contains("401")));
}

/// A session is `start`, `ready`, the model's frame 0, then a frame and a text for each frame sent; an
/// unload while it runs is refused, and after it the server is free.
#[tokio::test]
async fn a_dialogue_is_opened_and_talked() {
    let mock = MockHaru::start().await;
    let engine = HaruServer::new(mock.client(), &mock.url, None);
    let mut socket = engine.open_dialogue().await.unwrap();
    socket.send(Message::Text(r#"{"type":"start"}"#.into())).await.unwrap();
    assert!(matches!(socket.next().await, Some(Ok(Message::Text(text))) if text.contains("\"ready\"")));
    assert!(matches!(socket.next().await, Some(Ok(Message::Binary(frame))) if frame.len() == FRAME_BYTES));
    socket.send(Message::Binary(vec![0; FRAME_BYTES])).await.unwrap();
    assert!(matches!(socket.next().await, Some(Ok(Message::Binary(_)))));
    assert!(matches!(socket.next().await, Some(Ok(Message::Text(text))) if text.contains("\"text\"")));
    assert!(engine.unload(QUICK).await.is_err_and(|error| error.contains("409")), "a session runs");
    assert!(engine.state(QUICK).await.unwrap().busy == Some(true));
    drop(socket);
    for _ in 0..50 {
        if mock.open_sessions() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(mock.open_sessions(), 0);
    assert!(engine.unload(QUICK).await.is_ok());
}

#[tokio::test]
async fn a_row_that_is_not_http_is_not_opened() {
    let engine = HaruServer::new(reqwest::Client::new(), "https://10.0.0.5:8200", None);
    assert!(engine.open_dialogue().await.is_err_and(|error| error.contains("http only")));
}

#[test]
fn the_dialogue_connects_to_the_host_and_port_of_the_address() {
    assert_eq!(dialogue_address("http://127.0.0.1:8000").unwrap(), "127.0.0.1:8000");
    assert_eq!(dialogue_address("http://haru.local/base").unwrap(), "haru.local:80");
    assert_eq!(dialogue_address("http://[::1]").unwrap(), "[::1]:80", "an IPv6 address without a port");
    assert_eq!(dialogue_address("http://[::1]:8000/").unwrap(), "[::1]:8000");
    assert_eq!(dialogue_address("http://user:pass@haru.local").unwrap(), "haru.local:80", "the user is not the host");
}
