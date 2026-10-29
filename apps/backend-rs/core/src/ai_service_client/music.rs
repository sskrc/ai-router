//! Music generation on either of its two protocols
//! (yue2-music-backends-2026-10-29.md): an engine of `music-gen`
//! (docs/ai-service-protocols.md, a job of the heavy services) or a
//! YuE2-Turbo server (`yue2-turbo`, its own API).
//!
//! The two differ in what they are asked and how their jobs end. Everything
//! above this module — the user's job, the chat's tools, the benchmark —
//! works with one [`MusicEngine`] and never looks at which it is: the
//! family of the row picks it here, once.

use super::heavy::{MusicRequest, OutputShape, RemoteOutput, SCORE_OUTPUT_MAX_BYTES};
use super::yue2_turbo::{TurboCover, TurboJob, TurboRequest, Yue2Turbo};
use super::AiService;
use crate::ai_services::Family;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// How the engine plans a piece: a score of melody and chords first, of the
/// melody only, or none (YuE2's `cot`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum MusicPlan {
    Full,
    Melody,
    Off,
}

impl MusicPlan {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "full" => Some(Self::Full),
            "melody" => Some(Self::Melody),
            "off" => Some(Self::Off),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Melody => "melody",
            Self::Off => "off",
        }
    }
}

/// What decides a piece's length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum MusicLength {
    /// The seconds it is asked for.
    Duration,
    /// Its lyrics and score (YuE2): it is asked for no length.
    Lyrics,
}

/// The kinds of score there are: YuE2's dialect of ABC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub enum ScoreDialect {
    #[serde(rename = "abc-yue2")]
    AbcYue2,
}

/// What a music engine makes (`music-gen`'s `GET /api/ai/music`; fixed for
/// YuE2-Turbo).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS))]
pub struct MusicCapabilities {
    pub length: MusicLength,
    /// The longest piece, in seconds.
    pub max_seconds: u32,
    pub score: Option<ScoreDialect>,
    /// The plans it takes; none when it makes no scores.
    #[serde(default)]
    pub plans: Vec<MusicPlan>,
    /// It makes an instrumental when given no lyrics.
    #[serde(default)]
    pub instrumental: bool,
}

impl MusicCapabilities {
    /// What YuE2-Turbo makes: YuE2's songs and scores, about six minutes at
    /// the most (9,000 semantic tokens), lyrics required.
    pub fn yue2_turbo() -> Self {
        Self {
            length: MusicLength::Lyrics,
            max_seconds: 360,
            score: Some(ScoreDialect::AbcYue2),
            plans: vec![MusicPlan::Full, MusicPlan::Melody, MusicPlan::Off],
            instrumental: false,
        }
    }

    /// Kept only when it says something the protocol allows.
    pub(super) fn checked(mut self) -> Result<Self, String> {
        if !(5..=3_600).contains(&self.max_seconds) {
            return Err("the engine's longest piece is outside 5 to 3600 seconds".to_string());
        }
        if self.score.is_none() {
            self.plans.clear();
        }
        self.plans.dedup();
        Ok(self)
    }

    /// Whether it takes and makes scores.
    pub fn scores(&self) -> bool {
        self.score.is_some()
    }
}

/// What one request asks the engine for.
#[derive(Debug, Clone, PartialEq)]
pub struct MusicAskWire {
    pub tags: String,
    /// `None` only for an engine that makes an instrumental of its own.
    pub lyrics: Option<String>,
    pub duration: Option<u32>,
    pub seed: u32,
    pub plan: Option<MusicPlan>,
    pub score: Option<String>,
    pub only_score: bool,
    /// Songs from one request (YuE2-Turbo's `n`); 1 elsewhere.
    pub candidates: u8,
}

/// One song of a finished job, to fetch.
#[derive(Debug, Clone, PartialEq)]
pub struct MusicSong {
    /// Which of the songs asked for it is (0, or 1 of a pair).
    pub index: usize,
    /// Its seed, when the engine says it (a candidate of a pair).
    pub seed: Option<u64>,
    pub audio: Option<SongPart>,
    pub score: Option<SongPart>,
    pub truncated: bool,
}

/// Where a part of a song is on its engine.
#[derive(Debug, Clone, PartialEq)]
pub enum SongPart {
    /// An output of a `music-gen` job.
    Output { job: String, index: usize, output: RemoteOutput },
    /// A YuE2-Turbo song's artifact.
    Turbo { song: String },
}

/// A job that ended with something made.
#[derive(Debug, Clone, PartialEq)]
pub struct MusicDone {
    pub songs: Vec<MusicSong>,
    /// What went wrong with a song that was not made, the others being.
    pub failures: Vec<String>,
}

/// How far a job is.
#[derive(Debug, Clone, PartialEq)]
pub struct MusicProgress {
    /// 0 to 1, when the engine knows.
    pub fraction: Option<f32>,
    pub stage: Option<String>,
}

/// The music engine of a row.
#[derive(Debug, Clone)]
pub enum MusicEngine {
    Protocol(AiService),
    Turbo(Yue2Turbo),
}

impl MusicEngine {
    /// The engine of `row`, by its family; `None` for a row that makes no
    /// music.
    pub fn for_row(client: reqwest::Client, row: &crate::config::AiEndpoint) -> Option<Self> {
        match crate::ai_services::family_of(&row.service)? {
            Family::MusicGen => Some(Self::Protocol(AiService::for_row(client, row))),
            Family::Yue2Turbo => Some(Self::Turbo(Yue2Turbo::for_row(client, row))),
            _ => None,
        }
    }

    /// Whether it is YuE2-Turbo, which has no instrumental, covers, makes
    /// pairs and keeps its jobs.
    pub fn is_turbo(&self) -> bool {
        matches!(self, Self::Turbo(_))
    }

    /// What it makes: a `music-gen` engine says (`GET /api/ai/music`);
    /// YuE2-Turbo's is fixed.
    pub async fn capabilities(&self, timeout: Duration) -> Result<MusicCapabilities, String> {
        match self {
            Self::Protocol(service) => service.music_capabilities(timeout).await,
            Self::Turbo(_) => Ok(MusicCapabilities::yue2_turbo()),
        }
    }

    /// The `music-gen` engine's service, which loads and lets its model go
    /// (`/api/ai/load`, `/api/ai/unload`); none for YuE2-Turbo, whose weights
    /// stay.
    pub fn loadable(&self) -> Option<&AiService> {
        match self {
            Self::Protocol(service) => Some(service),
            Self::Turbo(_) => None,
        }
    }

    /// Start the job `ask`. `key` names it for an engine that takes a
    /// request sent twice as one (YuE2-Turbo's `Idempotency-Key`).
    pub async fn start(&self, ask: &MusicAskWire, key: &str, cancel: &CancellationToken) -> Result<String, String> {
        const START_TIMEOUT: Duration = Duration::from_secs(120);
        match self {
            Self::Protocol(service) => {
                if ask.candidates != 1 {
                    return Err("this engine makes one piece a request".to_string());
                }
                let request = MusicRequest {
                    tags: ask.tags.clone(),
                    lyrics: ask.lyrics.clone(),
                    duration: ask.duration,
                    seed: ask.seed,
                    plan: ask.plan,
                    score: ask.score.clone(),
                    only_score: ask.only_score,
                };
                tokio::select! {
                    job = service.generate_music(&request, START_TIMEOUT) => Ok(job?.id),
                    _ = cancel.cancelled() => Err("cancelled".to_string()),
                }
            }
            Self::Turbo(turbo) => {
                let lyrics = ask.lyrics.clone().ok_or("YuE2-Turbo makes no song without lyrics")?;
                if ask.only_score || ask.duration.is_some() {
                    return Err("YuE2-Turbo makes no score alone and no asked length".to_string());
                }
                let request = TurboRequest {
                    n: ask.candidates,
                    style: ask.tags.clone(),
                    lyrics,
                    cot: ask.plan.unwrap_or(MusicPlan::Full),
                    seed: u64::from(ask.seed),
                    abc: ask.score.clone(),
                };
                Ok(turbo.submit(&request, key, cancel).await?.id)
            }
        }
    }

    /// Start a cover of the recording at `audio` (YuE2-Turbo's: its
    /// SheetSage2 transcribes the melody).
    pub async fn start_cover(&self, audio: &Path, ask: &MusicAskWire, key: &str, cancel: &CancellationToken) -> Result<String, String> {
        let Self::Turbo(turbo) = self else { return Err("only YuE2-Turbo makes covers of a recording".to_string()) };
        let lyrics = ask.lyrics.clone().ok_or("a cover takes lyrics")?;
        let cover = TurboCover { style: ask.tags.clone(), lyrics, seed: u64::from(ask.seed) };
        Ok(turbo.cover(audio, &cover, key, cancel).await?.id)
    }

    /// The job `id` to its end, `on_progress` told how far it is. A cancel
    /// stops it on the engine.
    pub async fn await_done(&self, id: &str, cancel: &CancellationToken, mut on_progress: impl FnMut(MusicProgress)) -> Result<MusicDone, String> {
        let max_wait = super::heavy::JOB_MAX_WAIT;
        match self {
            Self::Protocol(service) => {
                let done = service
                    .await_job(id, cancel, max_wait, |job| on_progress(MusicProgress { fraction: job.progress, stage: job.stage.clone() }))
                    .await?;
                let part = |name: &str| {
                    done.outputs
                        .iter()
                        .position(|output| output.name == name)
                        .map(|index| SongPart::Output { job: done.id.clone(), index, output: done.outputs[index].clone() })
                };
                let truncated = done.warnings.iter().any(|warning| warning.code == "truncated");
                Ok(MusicDone { songs: vec![MusicSong { index: 0, seed: None, audio: part("music"), score: part("score"), truncated }], failures: Vec::new() })
            }
            Self::Turbo(turbo) => {
                let done = turbo.await_job(id, cancel, max_wait, |job| on_progress(MusicProgress { fraction: None, stage: job.stage.clone() })).await?;
                Ok(turbo_done(&done))
            }
        }
    }

    /// The song's sound written to `dest`, at most `max_bytes`: the
    /// extension of what the engine made.
    pub async fn fetch_audio(&self, part: &SongPart, dest: &Path, max_bytes: u64) -> Result<&'static str, String> {
        const FETCH_TIMEOUT: Duration = Duration::from_secs(600);
        match (self, part) {
            (Self::Protocol(service), SongPart::Output { job, index, output }) => {
                service.fetch_job_output(job, *index, output, OutputShape::Audio, dest, max_bytes, FETCH_TIMEOUT).await?;
                super::heavy::audio_extension(&output.content_type).ok_or_else(|| "the engine's music is not an audio kind".to_string())
            }
            (Self::Turbo(turbo), SongPart::Turbo { song }) => {
                turbo.fetch_audio(song, dest, max_bytes, FETCH_TIMEOUT).await?;
                Ok("flac")
            }
            _ => Err("the part is not this engine's".to_string()),
        }
    }

    /// The song's score.
    pub async fn fetch_score(&self, part: &SongPart) -> Result<String, String> {
        const FETCH_TIMEOUT: Duration = Duration::from_secs(60);
        match (self, part) {
            (Self::Protocol(service), SongPart::Output { job, index, output }) => {
                service.fetch_job_text(job, *index, output, SCORE_OUTPUT_MAX_BYTES, FETCH_TIMEOUT).await
            }
            (Self::Turbo(turbo), SongPart::Turbo { song }) => turbo.fetch_score(song, FETCH_TIMEOUT).await,
            _ => Err("the part is not this engine's".to_string()),
        }
    }

    /// Done with the job `id`: a `music-gen` engine lets its outputs go.
    /// YuE2-Turbo keeps a job until its own retention is over.
    pub async fn finish(&self, id: &str) {
        if let Self::Protocol(service) = self {
            let _ = service.delete_job(id, Duration::from_secs(30)).await;
        }
    }
}

/// What a finished YuE2-Turbo job made: each song that was made, and why
/// the other of a pair was not.
fn turbo_done(done: &TurboJob) -> MusicDone {
    let mut songs = Vec::new();
    let mut failures = Vec::new();
    for (index, song) in done.songs().into_iter().enumerate() {
        if song.status.made() {
            let has_score = song.result.as_ref().is_some_and(|result| result.score_url.is_some());
            songs.push(MusicSong {
                index,
                seed: song.seed,
                audio: Some(SongPart::Turbo { song: song.id.clone() }),
                score: has_score.then(|| SongPart::Turbo { song: song.id.clone() }),
                truncated: song.truncated(),
            });
        } else {
            failures.push(song.failure());
        }
    }
    MusicDone { songs, failures }
}

#[cfg(test)]
mod tests {
    use super::super::mock::{yue2_music, Behavior, MockEngine};
    use super::super::mock_turbo::MockTurbo;
    use super::*;
    use crate::config::AiEndpoint;

    fn ask(plan: Option<MusicPlan>) -> MusicAskWire {
        MusicAskWire {
            tags: "piano pop".to_string(),
            lyrics: Some("[Verse]\nla la".to_string()),
            duration: None,
            seed: 11,
            plan,
            score: None,
            only_score: false,
            candidates: 1,
        }
    }

    /// The row's family picks the engine; a row of another family is none.
    #[test]
    fn the_family_picks_the_engine() {
        let client = reqwest::Client::new();
        assert!(matches!(MusicEngine::for_row(client.clone(), &AiEndpoint::new("music-gen", "http://10.0.0.1:1", "g")), Some(MusicEngine::Protocol(_))));
        assert!(MusicEngine::for_row(client.clone(), &AiEndpoint::new("yue2-turbo", "http://10.0.0.1:1", "g")).is_some_and(|engine| engine.is_turbo()));
        assert!(MusicEngine::for_row(client, &AiEndpoint::new("image-gen", "http://10.0.0.1:1", "g")).is_none());
    }

    /// A `music-gen` engine says what it makes; one that does not answer
    /// does not speak the protocol.
    #[tokio::test]
    async fn a_music_engine_says_what_it_makes() {
        let engine = MockEngine::start().await;
        let service = AiService::new(engine.client(), &engine.url, None);
        let capabilities = service.music_capabilities(Duration::from_secs(5)).await.unwrap();
        assert_eq!(capabilities.length, MusicLength::Lyrics);
        assert_eq!(capabilities.score, Some(ScoreDialect::AbcYue2));
        assert_eq!(serde_json::to_value(&capabilities).unwrap(), yue2_music());
        engine.set(Behavior { music: None, ..Behavior::default() });
        assert!(service.music_capabilities(Duration::from_secs(5)).await.is_err());
    }

    /// The same ask makes a song and its score on either engine; a score
    /// alone is a `music-gen` engine's.
    #[tokio::test]
    async fn either_engine_makes_a_song_and_its_score() {
        let engine = MockEngine::start().await;
        let turbo = MockTurbo::start("a-key-of-sixteen-chars").await;
        let protocol = MusicEngine::Protocol(AiService::new(engine.client(), &engine.url, None));
        let fast = MusicEngine::Turbo(Yue2Turbo::new(turbo.client(), &turbo.url, Some(turbo.key())));
        let cancel = CancellationToken::new();
        let dir = std::env::temp_dir().join(format!("rag-music-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        for (engine_of, extension) in [(&protocol, "wav"), (&fast, "flac")] {
            let id = engine_of.start(&ask(Some(MusicPlan::Full)), "key", &cancel).await.unwrap();
            let done = engine_of.await_done(&id, &cancel, |_| {}).await.unwrap();
            let song = &done.songs[0];
            let made = engine_of.fetch_audio(song.audio.as_ref().unwrap(), &dir.join("song"), 1 << 24).await.unwrap();
            assert_eq!(made, extension);
            assert!(engine_of.fetch_score(song.score.as_ref().unwrap()).await.unwrap().starts_with("X:1"));
            engine_of.finish(&id).await;
        }
        assert_eq!(engine.last_body("generate").unwrap()["plan"], "full");
        assert_eq!(turbo.last_body("submit").unwrap()["cot"], "full");

        let only = MusicAskWire { only_score: true, ..ask(Some(MusicPlan::Full)) };
        let id = protocol.start(&only, "key", &cancel).await.unwrap();
        let done = protocol.await_done(&id, &cancel, |_| {}).await.unwrap();
        assert!(done.songs[0].audio.is_none() && done.songs[0].score.is_some());
        assert!(fast.start(&only, "key", &cancel).await.is_err(), "Turbo makes no score alone");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
