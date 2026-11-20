//! What a call is given to work on: a file in the request (a multipart part)
//! or a file the token kept before (`file_id`, `files`). Either way it is looked
//! at before it is used: what it is, from its bytes (`sniff`), and how large.
//!
//! A file in the request is written to the store's temporary directory as it
//! comes (a recording is more than should be held in memory), hashed on the
//! way, and removed when the call is over. The request is read under the guard
//! of the router's multipart bodies (`upload_guard::Parts`), as an upload to
//! keep is (chat-product-split-v1b-2026-11-08.md).

use crate::api::{ApiError, AppState};
use crate::chat_request::invalid;
use crate::files::{owner_of, FileError, Spooled};
use crate::sniff::Kind;
use crate::upload_guard::{Parts, MAX_PARTS};
use axum::extract::Request;
use axum::http::StatusCode;
use std::path::PathBuf;

/// A file part of a request, received.
pub struct Upload {
    pub field: String,
    pub name: String,
    pub spooled: Spooled,
}

/// What a multipart request carried: its text fields and its files.
pub struct Form {
    texts: Vec<(String, String)>,
    pub files: Vec<Upload>,
}

/// What may be read of a multipart request.
pub struct FormLimits {
    /// The names of the fields that are files.
    pub file_fields: &'static [&'static str],
    pub max_files: usize,
    /// All the files together, in bytes.
    pub max_total: u64,
    /// Text fields that may be longer than the usual (a job's `spec`): the name and its most bytes.
    pub long_texts: &'static [(&'static str, usize)],
}

impl Form {
    /// The text field `name`, trimmed; none when it is empty.
    pub fn text(&self, name: &str) -> Option<&str> {
        self.texts.iter().find(|(field, _)| field == name).map(|(_, value)| value.trim()).filter(|value| !value.is_empty())
    }

    /// Every text field `name` (a field that may be given again).
    pub fn texts_of(&self, name: &str) -> Vec<&str> {
        self.texts.iter().filter(|(field, _)| field == name).map(|(_, value)| value.trim()).filter(|value| !value.is_empty()).collect()
    }

    pub fn has(&self, name: &str) -> bool {
        self.texts.iter().any(|(field, _)| field == name)
    }

    /// The files of the field `name`, taken out.
    pub fn take_files(&mut self, name: &str) -> Vec<Upload> {
        let (taken, kept): (Vec<Upload>, Vec<Upload>) = std::mem::take(&mut self.files).into_iter().partition(|upload| upload.field == name);
        self.files = kept;
        taken
    }
}

/// Read a multipart request: the parts that are files are written down as they
/// come, the others are text. The request's place among the token's is taken
/// before anything of its body is read (`FileStore::begin`), and what its files
/// hold in the temporary directory counts in the token's share of it.
pub async fn read_form(state: &AppState, token: &str, request: Request, limits: FormLimits) -> Result<Form, ApiError> {
    let mut parts = Parts::of(request, state.files.config().upload_idle(), limits.max_files + MAX_PARTS).await?;
    // One place for the whole request, however many files it has (a batch of pictures is one upload).
    let place = state.files.begin(token).map_err(|error| error.api())?;
    let (mut texts, mut files) = (Vec::new(), Vec::new());
    let mut left = limits.max_total;
    while let Some(mut part) = parts.next().await? {
        let name = part.name().unwrap_or_default().to_string();
        if !limits.file_fields.contains(&name.as_str()) {
            let max = limits.long_texts.iter().find(|(field, _)| *field == name).map(|(_, max)| *max);
            texts.push((name, part.text_up_to(max).await?));
            continue;
        }
        if files.len() >= limits.max_files {
            return Err(invalid("too_many_files"));
        }
        let file_name = part.file_name().unwrap_or("file").to_string();
        // Past the room the request has left is a file too large, not a store
        // that is full (nothing is being stored).
        let mut spool = state.files.spool_under(&place, left).await.map_err(|error| error.api())?;
        while let Some(chunk) = part.chunk().await? {
            spool.write(&chunk).await.map_err(|error| if matches!(error, FileError::Full) { FileError::TooLarge.api() } else { error.api() })?;
        }
        let spooled = spool.finish().await.map_err(|error| error.api())?;
        left = left.saturating_sub(spooled.bytes);
        files.push(Upload { field: name, name: file_name, spooled });
    }
    Ok(Form { texts, files })
}

/// A file to work on, with what it is.
pub struct Input {
    pub path: PathBuf,
    pub sha256: String,
    pub bytes: u64,
    pub name: String,
    pub mime: String,
    pub kind: Kind,
    /// The received file, removed when the input is dropped.
    _received: Option<Spooled>,
}

impl Input {
    /// A file of the request: refused when its bytes are not a kind the
    /// router works on.
    pub fn from_upload(upload: Upload) -> Result<Input, ApiError> {
        let sniffed = upload.spooled.sniffed().ok_or_else(|| FileError::Unsupported.api())?;
        Ok(Input {
            path: upload.spooled.path().to_path_buf(),
            sha256: upload.spooled.sha256.clone(),
            bytes: upload.spooled.bytes,
            name: crate::files::clean_name(&upload.name),
            mime: sniffed.mime.to_string(),
            kind: sniffed.kind,
            _received: Some(upload.spooled),
        })
    }

    /// A file the token kept: its own, or "not found".
    pub async fn stored(state: &AppState, owner: &str, id: &str) -> Result<Input, ApiError> {
        let record = state.files.get(owner, id).await.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "file_not_found"))?;
        Ok(Input { path: state.files.path_of(&record), sha256: record.sha256, bytes: record.bytes, name: record.name, mime: record.mime, kind: record.kind, _received: None })
    }

    /// The file a call is about, named in `form`: the part `field`, or the
    /// stored file `file_id`; not both, and one of them.
    pub async fn of_form(state: &AppState, token: &crate::tokens::TokenRecord, form: &mut Form, field: &str) -> Result<Input, ApiError> {
        let mut uploads = form.take_files(field);
        let stored = form.text("file_id").map(str::to_string);
        match (uploads.pop(), stored) {
            (Some(_), Some(_)) => Err(invalid("input_twice")),
            (Some(upload), None) if uploads.is_empty() => Self::from_upload(upload),
            (Some(_), None) => Err(invalid("file_twice")),
            (None, Some(id)) => Self::stored(state, &owner_of(token), &id).await,
            (None, None) => Err(invalid("file_missing")),
        }
    }

    /// The name the file is sent on under: the services pick a decoder by it.
    pub fn sent_as(&self, stem: &str) -> String {
        format!("{stem}.{}", crate::sniff::extension(&self.mime))
    }

    /// The bytes, when they are no more than `max`.
    pub async fn read(&self, max: u64) -> Result<Vec<u8>, ApiError> {
        if self.bytes > max {
            return Err(FileError::TooLarge.api());
        }
        tokio::fs::read(&self.path).await.map_err(|_| ApiError::new(StatusCode::NOT_FOUND, "file_not_found"))
    }

    /// Refuse a file that is not one of `kinds`.
    pub fn must_be(&self, kinds: &[Kind]) -> Result<(), ApiError> {
        if kinds.contains(&self.kind) {
            Ok(())
        } else {
            Err(FileError::Unsupported.api())
        }
    }
}

#[cfg(test)]
mod tests;
