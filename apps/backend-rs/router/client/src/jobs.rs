//! The long jobs (ai-router-2026-11-01.md section 6): a separation, a song, a
//! cover, an upscale, a video, a 3D mesh. Asked for with the files they read by id; the state is
//! asked again until it is `done`, and the outputs are files of the store.

use crate::client::{RouterClient, CONTROL_TIMEOUT};
use crate::extensions::class_name;
use crate::error::Result;
use reqwest::Method;
use ai_contract::ai_services::Family;
use ai_contract::lease::LeaseClass;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Separation,
    Music,
    Cover,
    Upscale,
    /// A picture from a prompt: an `image-gen` engine.
    Image,
    /// A video with its sound, from a prompt and, optionally, a first picture
    /// (`input.file_id`): a `hyperflow` engine.
    Video,
    /// A 3D mesh from a picture (`input.file_id`): a `triposr` engine.
    Mesh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Running,
    Done,
    Failed,
}

impl JobState {
    pub fn is_over(self) -> bool {
        matches!(self, JobState::Done | JobState::Failed)
    }
}

/// What a job is asked for. `params` is the kind's own (`docs/ai-router.md`,
/// the table of the jobs).
#[derive(Debug, Clone, PartialEq)]
pub struct JobRequest {
    pub kind: JobKind,
    /// The file a separation, a cover or an upscale reads.
    pub input_file_id: Option<String>,
    /// A row's id or model name; none lets the router pick a row of the kind.
    pub model: Option<String>,
    /// The family of engine that makes a song (`music-gen`, `yue2-turbo`):
    /// none takes any the token may use (a cover is YuE2-Turbo's alone). The
    /// router picks the row among those of the family, one that takes what is asked.
    pub engine: Option<Family>,
    pub params: Value,
    pub class: Option<LeaseClass>,
}

impl JobRequest {
    pub fn new(kind: JobKind) -> Self {
        Self { kind, input_file_id: None, model: None, engine: None, params: Value::Object(Default::default()), class: None }
    }

    fn body(&self) -> Value {
        let mut body = json!({"kind": self.kind, "params": self.params});
        if let Some(file_id) = &self.input_file_id {
            body["input"] = json!({"file_id": file_id});
        }
        if let Some(model) = &self.model {
            body["model"] = json!(model);
        }
        if let Some(engine) = self.engine {
            body["engine"] = json!(engine);
        }
        if let Some(class) = self.class {
            body["priority"] = json!(class_name(class));
        }
        body
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct JobError {
    /// `engine_failed`, `conversion_failed`, `model_busy`, `files_full`, ...
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct JobOutput {
    pub file_id: String,
    pub name: String,
    pub mime_type: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Job {
    pub id: String,
    pub kind: JobKind,
    pub state: JobState,
    /// 0 to 1, or none when the engine does not say.
    #[serde(default)]
    pub progress: Option<f64>,
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default)]
    pub error: Option<JobError>,
    #[serde(default)]
    pub outputs: Vec<JobOutput>,
    #[serde(default)]
    pub warnings: Vec<String>,
    pub created_at: i64,
    pub expires_at: i64,
}

#[derive(Deserialize)]
struct Listing {
    data: Vec<Job>,
}

impl RouterClient {
    /// Start a job. The router refuses what it can tell is wrong before it waits
    /// for anything (`invalid_params`, `file_not_found`, ...).
    pub async fn create_job(&self, request: &JobRequest) -> Result<Job> {
        self.call(self.request(Method::POST, "/v1/jobs").json(&request.body()), CONTROL_TIMEOUT).await
    }

    pub async fn job(&self, id: &str) -> Result<Job> {
        self.call(self.request(Method::GET, &format!("/v1/jobs/{id}")), CONTROL_TIMEOUT).await
    }

    /// The token's jobs, the newest first.
    pub async fn jobs(&self) -> Result<Vec<Job>> {
        let listing: Listing = self.call(self.request(Method::GET, "/v1/jobs"), CONTROL_TIMEOUT).await?;
        Ok(listing.data)
    }

    /// Stop a job that is running and remove its record and outputs; remove those of one that is over.
    pub async fn delete_job(&self, id: &str) -> Result<()> {
        self.send(self.request(Method::DELETE, &format!("/v1/jobs/{id}")), CONTROL_TIMEOUT).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kind is spelled as the router's table and `POST /v1/jobs` spell it, and a
    /// request carries the picture of a video or a mesh as its input.
    #[test]
    fn the_kinds_are_spelled_as_the_router_spells_them() {
        for (kind, spelled) in [
            (JobKind::Separation, "separation"),
            (JobKind::Music, "music"),
            (JobKind::Cover, "cover"),
            (JobKind::Upscale, "upscale"),
            (JobKind::Image, "image"),
            (JobKind::Video, "video"),
            (JobKind::Mesh, "mesh"),
        ] {
            assert_eq!(serde_json::to_value(kind).unwrap(), spelled);
            assert_eq!(serde_json::from_value::<JobKind>(json!(spelled)).unwrap(), kind);
        }
        let mut request = JobRequest::new(JobKind::Mesh);
        request.input_file_id = Some("file_1".into());
        request.params = json!({"format": "glb"});
        assert_eq!(request.body(), json!({"kind": "mesh", "params": {"format": "glb"}, "input": {"file_id": "file_1"}}));
        let job: Job = serde_json::from_value(json!({"id": "job_1", "kind": "video", "state": "queued", "created_at": 1, "expires_at": 2})).unwrap();
        assert_eq!(job.kind, JobKind::Video);
    }
}
