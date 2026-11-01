//! A response read up to a limit. The caller's answer, or the router's, is
//! never read past what it may be (the same reading as rag-core's `http`, which
//! the client does not build on: the app that takes this crate does not take
//! rag-core with it).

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
