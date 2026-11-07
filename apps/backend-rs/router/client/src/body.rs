//! A response read up to a limit. The caller's answer, or the router's, is
//! never read past what it may be (the same reading as ai-router-core's `http`, which
//! the client does not build on: the app that takes this crate does not take
//! ai-router-core with it).

/// The body of a failed response, which is only read for the message in it.
pub(crate) const ERROR_BODY_MAX_BYTES: usize = 64 * 1024;

/// What [`read_capped`] read of a response (its bytes: the client reads no type
/// from it).
#[derive(Debug)]
pub(crate) struct CappedBody {
    pub bytes: Vec<u8>,
    /// The body went on past the limit; `bytes` is its first `max_bytes`.
    pub truncated: bool,
}

/// Up to `max_bytes` of `response`'s body, reading no
/// more than that off the wire.
pub(crate) async fn read_capped(mut response: reqwest::Response, max_bytes: usize) -> Result<CappedBody, String> {
    let mut bytes = Vec::new();
    let mut truncated = false;
    while let Some(chunk) = response.chunk().await.map_err(|error| error.to_string())? {
        let room = max_bytes - bytes.len();
        if chunk.len() > room {
            bytes.extend_from_slice(&chunk[..room]);
            truncated = true;
            break;
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(CappedBody { bytes, truncated })
}

pub(crate) fn body_too_large(max_bytes: usize) -> String {
    format!("the response is larger than {max_bytes} bytes")
}

/// A whole body as text, or an error when it is past `max_bytes` (stated by
/// Content-Length before anything is read, or found while reading).
async fn read_text_capped(response: reqwest::Response, max_bytes: usize) -> Result<String, String> {
    if response.content_length().is_some_and(|length| length > max_bytes as u64) {
        return Err(body_too_large(max_bytes));
    }
    let body = read_capped(response, max_bytes).await?;
    if body.truncated {
        return Err(body_too_large(max_bytes));
    }
    Ok(String::from_utf8_lossy(&body.bytes).into_owned())
}

/// A whole JSON body as `T`, with the same limit as [`read_text_capped`].
pub(crate) async fn read_json_as_capped<T: serde::de::DeserializeOwned>(response: reqwest::Response, max_bytes: usize) -> Result<T, String> {
    let text = read_text_capped(response, max_bytes).await?;
    serde_json::from_str(&text).map_err(|error| error.to_string())
}

/// `{base}/{path}`, with one slash between them whatever either brings.
pub(crate) fn join_url(base: &str, path: &str) -> String {
    format!("{}/{}", base.trim_end_matches('/'), path.trim_start_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The capped read is written three times: here, in ai-router-core's
    /// `http.rs` and in the LLM wire's `http.rs` (the client builds on neither,
    /// so the app that takes this crate does not take them with it). A
    /// repository that takes a copy cannot read the others' files, so the same
    /// test, with the same cases, is in each: a read that one keeps to and
    /// another does not shows here first. When this fails, make the same change
    /// to the other copies and to this test in each
    /// (ai-router-split-2026-11-02.md, "ずれの恐れがある写し").
    #[tokio::test]
    async fn a_capped_read_keeps_to_its_limit_and_says_so() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut request = [0u8; 4096];
                    let _ = stream.read(&mut request).await;
                    let body = br#"{"a":1}"#;
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(body).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        let client = reqwest::Client::new();
        let read = |limit: usize| {
            let (client, url) = (client.clone(), url.clone());
            async move { read_capped(client.get(url).send().await.unwrap(), limit).await.unwrap() }
        };
        let (whole, at_the_limit, cut, none) = (read(100).await, read(7).await, read(3).await, read(0).await);
        assert_eq!((whole.bytes.as_slice(), whole.truncated), (br#"{"a":1}"#.as_slice(), false));
        assert_eq!((at_the_limit.bytes.len(), at_the_limit.truncated), (7, false), "a body of exactly the limit is whole");
        assert_eq!((cut.bytes.as_slice(), cut.truncated), (b"{\"a".as_slice(), true));
        assert_eq!((none.bytes.len(), none.truncated), (0, true));

        let json = |limit: usize| {
            let (client, url) = (client.clone(), url.clone());
            async move { read_json_as_capped::<serde_json::Value>(client.get(url).send().await.unwrap(), limit).await }
        };
        assert_eq!(json(100).await.unwrap()["a"], 1);
        assert_eq!(json(3).await.unwrap_err(), "the response is larger than 3 bytes", "refused by its Content-Length, before it is read");
        assert_eq!(body_too_large(5), "the response is larger than 5 bytes");

        assert_eq!(join_url("http://a/", "/b"), "http://a/b");
        assert_eq!(join_url("http://a", "b/c"), "http://a/b/c");
        assert_eq!(join_url("http://a//", "//b"), "http://a/b");
    }
}
