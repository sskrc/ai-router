//! The jobs a token asked for (router-holds-no-files-2026-11-20.md J3, J4): a
//! job lives in one request. Nothing of it is written to `router.db`: the
//! router only counts the jobs it is running (`Jobs`), and a job tells how far
//! it is through the [`Run`] it is given, which `job_api` turns into the
//! `progress` parts of its answer.
//!
//! A job that is cut off (the caller went away, or the router stopped) is not
//! followed or resumed: there is no record of it, and what it was making was
//! only ever in the work directory, which goes with it.

use rand::RngCore;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Separation,
    Upscale,
    Music,
    Cover,
    /// A picture from a prompt (`image-gen`).
    Image,
    /// A video with its sound (`hyperflow`).
    Video,
    /// A 3D mesh from a picture (`triposr`).
    Mesh,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Separation => "separation",
            Kind::Upscale => "upscale",
            Kind::Music => "music",
            Kind::Cover => "cover",
            Kind::Image => "image",
            Kind::Video => "video",
            Kind::Mesh => "mesh",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "separation" => Kind::Separation,
            "upscale" => Kind::Upscale,
            "music" => Kind::Music,
            "cover" => Kind::Cover,
            "image" => Kind::Image,
            "video" => Kind::Video,
            "mesh" => Kind::Mesh,
            _ => return None,
        })
    }
}

/// What a job says as it goes: its state, the stage it is in, how far (0 to
/// 1), and how many are ahead of it when it waits.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    /// `queued`, `loading` or `running`.
    pub state: &'static str,
    pub stage: Option<String>,
    pub progress: Option<f64>,
    pub ahead: Option<usize>,
}

/// A job as it runs: its id (what the engines are told it by) and the way it
/// says how far it is.
pub struct Run {
    pub id: String,
    events: mpsc::UnboundedSender<Progress>,
}

impl Run {
    /// A run and the receiver of what it says.
    pub fn new() -> (Self, mpsc::UnboundedReceiver<Progress>) {
        let (events, rx) = mpsc::unbounded_channel();
        (Self { id: new_id(), events }, rx)
    }

    /// The job is at work: `stage`, and how far if it is known.
    pub fn progress(&self, progress: Option<f64>, stage: Option<&str>) {
        let _ = self.events.send(Progress { state: "running", stage: stage.map(str::to_string), progress, ahead: None });
    }

    /// The job waits (`queued`, `loading`).
    pub fn waiting(&self, state: &'static str, ahead: Option<usize>) {
        let _ = self.events.send(Progress { state, stage: Some(state.to_string()), progress: None, ahead });
    }
}

/// `job_` and 96 random bits: a job's id cannot be guessed.
fn new_id() -> String {
    let mut bytes = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    format!("job_{}", hex::encode(bytes))
}

/// The jobs running in this process: a count, which the tests wait on.
pub struct Jobs {
    running: Arc<AtomicUsize>,
    heartbeat: Duration,
}

/// How often a job that has nothing to say says so (`heartbeat`): often enough
/// that no hop in front of the router takes the stream for a dead one.
pub const HEARTBEAT: Duration = Duration::from_secs(15);

impl Default for Jobs {
    fn default() -> Self {
        Self { running: Arc::default(), heartbeat: HEARTBEAT }
    }
}

/// A running job's place in the count, given back when it is dropped.
pub struct Counted(Arc<AtomicUsize>);

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Jobs {
    /// Note a job that is about to run.
    pub fn start(&self) -> Counted {
        self.running.fetch_add(1, Ordering::SeqCst);
        Counted(self.running.clone())
    }

    /// The tests' jobs say they are alive sooner.
    #[cfg(test)]
    pub fn with_heartbeat(heartbeat: Duration) -> Self {
        Self { running: Arc::default(), heartbeat }
    }

    pub fn heartbeat(&self) -> Duration {
        self.heartbeat
    }

    pub fn running(&self) -> usize {
        self.running.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kind has one spelling, the client's `JobKind` and the request's.
    #[test]
    fn every_kind_has_one_spelling() {
        for kind in [Kind::Separation, Kind::Upscale, Kind::Music, Kind::Cover, Kind::Image, Kind::Video, Kind::Mesh] {
            assert_eq!(Kind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(Kind::parse("model"), None);
    }

    #[test]
    fn a_job_is_counted_while_it_runs() {
        let jobs = Jobs::default();
        let first = jobs.start();
        let second = jobs.start();
        assert_eq!(jobs.running(), 2);
        drop(first);
        assert_eq!(jobs.running(), 1);
        drop(second);
        assert_eq!(jobs.running(), 0);
    }

    #[test]
    fn a_run_says_how_far_it_is_and_its_id_is_not_a_counter() {
        let (run, mut events) = Run::new();
        assert!(run.id.starts_with("job_") && run.id.len() == 28);
        run.waiting("queued", Some(2));
        run.progress(Some(0.4), Some("separating"));
        assert_eq!(events.try_recv().unwrap(), Progress { state: "queued", stage: Some("queued".into()), progress: None, ahead: Some(2) });
        assert_eq!(events.try_recv().unwrap(), Progress { state: "running", stage: Some("separating".into()), progress: Some(0.4), ahead: None });
        assert_ne!(Run::new().0.id, run.id);
    }
}
