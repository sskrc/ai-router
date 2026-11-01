//! The temporary files (ai-router-2026-11-01.md section 8): what a call is
//! given by an id instead of by its bytes, and what a job makes. The router
//! keeps them for the token's period and no longer; what is to stay, the
//! caller saves.

use crate::client::{RouterClient, CONTROL_TIMEOUT, WORK_TIMEOUT};
use crate::error::{Error, Result};
use bytes::Bytes;
use reqwest::multipart::{Form, Part};
use reqwest::Method;
use serde::{Deserialize, Serialize};

/// A file of the store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredFile {
    pub id: String,
    pub bytes: u64,
    /// Seconds since the epoch.
    pub created_at: i64,
    pub expires_at: i64,
    pub filename: String,
    /// `input` (the caller put it) or `output` (a job made it).
    pub purpose: String,
    pub mime_type: String,
    /// What the router found it to be from its first bytes: `audio`, `video`, `image`.
    pub kind: String,
    pub sha256: String,
}

#[derive(Deserialize)]
struct Listing {
    data: Vec<StoredFile>,
}

impl RouterClient {
    /// Put a file in the store. The same bytes put again are the same file (its
    /// period starts again).
    pub async fn upload_file(&self, name: &str, bytes: impl Into<Bytes>) -> Result<StoredFile> {
        let part = Part::stream(bytes.into()).file_name(name.to_string());
        self.call(self.request(Method::POST, "/v1/files").multipart(Form::new().part("file", part)), WORK_TIMEOUT).await
    }

    /// Put a file in the store from a body the caller streams (a recording or a
    /// picture too large to hold in memory). `length` is the body's size in bytes.
    pub async fn upload_file_body(&self, name: &str, length: u64, body: reqwest::Body) -> Result<StoredFile> {
        let part = Part::stream_with_length(body, length).file_name(name.to_string());
        self.call(self.request(Method::POST, "/v1/files").multipart(Form::new().part("file", part)), WORK_TIMEOUT).await
    }

    pub async fn file(&self, id: &str) -> Result<StoredFile> {
        self.call(self.request(Method::GET, &format!("/v1/files/{id}")), CONTROL_TIMEOUT).await
    }

    /// Every file of the token, the newest first.
    pub async fn files(&self) -> Result<Vec<StoredFile>> {
        let listing: Listing = self.call(self.request(Method::GET, "/v1/files"), CONTROL_TIMEOUT).await?;
        Ok(listing.data)
    }

    /// The bytes of a file, up to `max_bytes` (a longer one is an error: the caller names what it will keep in memory).
    pub async fn file_content(&self, id: &str, max_bytes: usize) -> Result<Vec<u8>> {
        let response = self.send(self.request(Method::GET, &format!("/v1/files/{id}/content")), WORK_TIMEOUT).await?;
        if response.content_length().is_some_and(|length| length > max_bytes as u64) {
            return Err(Error::Unreadable(rag_core::http::body_too_large(max_bytes)));
        }
        let body = rag_core::http::read_capped(response, max_bytes).await.map_err(Error::Unreachable)?;
        if body.truncated {
            return Err(Error::Unreadable(rag_core::http::body_too_large(max_bytes)));
        }
        Ok(body.bytes)
    }

    /// The answer to a file's content, its status checked, for the caller to read in
    /// pieces (a job's output that goes to a file of the caller's, not into memory).
    pub async fn file_content_response(&self, id: &str) -> Result<reqwest::Response> {
        self.send(self.request(Method::GET, &format!("/v1/files/{id}/content")), WORK_TIMEOUT).await
    }

    /// Remove a file. One the router does not have is an error (`file_not_found`).
    pub async fn delete_file(&self, id: &str) -> Result<()> {
        self.send(self.request(Method::DELETE, &format!("/v1/files/{id}")), CONTROL_TIMEOUT).await.map(|_| ())
    }
}
