//! Music generation on either of its two protocols
//! (yue2-music-backends-2026-10-29.md): an engine of `music-gen`
//! (docs/ai-service-protocols.md, a job of the heavy services) or a
//! YuE2-Turbo server (`yue2-turbo`, its own API).
//!
//! The two differ in what they are asked and how their jobs end. Everything
//! above this module — the user's job, the chat's tools —
//! works with one [`MusicEngine`] and never looks at which it is: the
//! family of the row picks it here, once.

use super::heavy::{MusicRequest, OutputShape, RemoteOutput, SCORE_EVENTS_MAX_BYTES, SCORE_OUTPUT_MAX_BYTES};
use super::yue2_turbo::{TurboCover, TurboJob, TurboRequest, Yue2Turbo};
use super::AiService;
use crate::ai_services::Family;
use std::path::Path;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
// What a music engine makes lives in the contract.
pub use ai_contract::music::{MusicCapabilities, MusicLength, MusicPlan, MusicQuality, ScoreDialect, ScoreFormat};

/// How long an engine may take to take a job.
const START_TIMEOUT: Duration = Duration::from_secs(120);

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
    /// Only to an engine that says it takes it (`qualities`).
    pub quality: Option<MusicQuality>,
    /// A score of a recording alone written as these, on the engine's way of transcribing
    /// (`score_formats`); `None`: ABC, the protocol's way (music-gen-transcribe-formats-2026-12-14.md).
    pub score_format: Option<ScoreFormat>,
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
    /// The events a recording was heard as (JSON), of a transcription that wrote them.
    pub events: Option<SongPart>,
    /// Those events as a MIDI file.
    pub midi: Option<SongPart>,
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
                    quality: ask.quality,
                };
                tokio::select! {
                    job = service.generate_music(&request, START_TIMEOUT) => Ok(job?.id),
                    _ = cancel.cancelled() => Err("cancelled".to_string()),
                }
            }
            Self::Turbo(turbo) => {
                let lyrics = ask.lyrics.clone().ok_or("YuE2-Turbo makes no song without lyrics")?;
                if ask.only_score || ask.duration.is_some() || ask.quality.is_some() {
                    return Err("YuE2-Turbo makes no score alone, no asked length and no asked quality".to_string());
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

    /// Start a cover of the recording at `audio`: YuE2-Turbo's own covers
    /// (its SheetSage2 transcribes the melody), or a `music-gen` engine
    /// that takes a recording (`audio_input`): the recording goes with the
    /// request and the piece follows the score the engine hears in it. A
    /// cover takes no score of the caller's and makes one piece; a cover
    /// without lyrics is an instrumental, for an engine that makes one.
    pub async fn start_cover(&self, audio: &Path, ask: &MusicAskWire, key: &str, cancel: &CancellationToken) -> Result<String, String> {
        match self {
            Self::Protocol(service) => {
                if ask.candidates != 1 {
                    return Err("this engine makes one piece a request".to_string());
                }
                if ask.score.is_some() {
                    return Err("a cover is made from the recording, not a score".to_string());
                }
                if let Some(format) = ask.score_format {
                    // A score alone, on the engine's way of transcribing; its ABC as full, unless asked.
                    if !ask.only_score {
                        return Err("a score format is of a score alone".to_string());
                    }
                    let mode = ask.plan.unwrap_or(MusicPlan::Full);
                    return tokio::select! {
                        job = service.transcribe_recording(audio, mode, format, START_TIMEOUT) => Ok(job?.id),
                        _ = cancel.cancelled() => Err("cancelled".to_string()),
                    };
                }
                let request = MusicRequest {
                    tags: ask.tags.clone(),
                    lyrics: ask.lyrics.clone(),
                    duration: ask.duration,
                    seed: ask.seed,
                    plan: ask.plan,
                    score: None,
                    only_score: ask.only_score,
                    quality: ask.quality,
                };
                tokio::select! {
                    job = service.generate_music_with_audio(&request, audio, START_TIMEOUT) => Ok(job?.id),
                    _ = cancel.cancelled() => Err("cancelled".to_string()),
                }
            }
            Self::Turbo(turbo) => {
                let lyrics = ask.lyrics.clone().ok_or("a cover takes lyrics")?;
                if ask.quality.is_some() || ask.score_format.is_some() {
                    return Err("YuE2-Turbo takes no asked quality".to_string());
                }
                let cover = TurboCover { style: ask.tags.clone(), lyrics, seed: u64::from(ask.seed) };
                Ok(turbo.cover(audio, &cover, key, cancel).await?.id)
            }
        }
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
                let part = |found: &dyn Fn(&RemoteOutput) -> bool| {
                    done.outputs.iter().position(found).map(|index| SongPart::Output { job: done.id.clone(), index, output: done.outputs[index].clone() })
                };
                // The sound by its name; a score by its kind, since a transcription names it as it
                // likes (`score` is a MIDI file when that alone was asked:
                // music-gen-transcribe-formats-2026-12-14.md).
                let shaped = |shape: OutputShape| move |output: &RemoteOutput| output.name != "music" && OutputShape::of_score(&output.content_type) == Some(shape);
                let truncated = done.warnings.iter().any(|warning| warning.code == "truncated");
                let song = MusicSong {
                    index: 0,
                    seed: None,
                    audio: part(&|output: &RemoteOutput| output.name == "music"),
                    score: part(&shaped(OutputShape::Score)),
                    events: part(&shaped(OutputShape::Events)),
                    midi: part(&shaped(OutputShape::Midi)),
                    truncated,
                };
                Ok(MusicDone { songs: vec![song], failures: Vec::new() })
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

    /// The events a recording was heard as (`events`), written to `dest`: JSON of an object whose
    /// `notes` are a list, at most [`SCORE_EVENTS_MAX_BYTES`].
    pub async fn fetch_events(&self, part: &SongPart, dest: &Path) -> Result<(), String> {
        self.fetch_written(part, OutputShape::Events, dest).await?;
        let bytes = tokio::fs::read(dest).await.map_err(|error| format!("failed to read the events: {error}"))?;
        let read: Result<serde_json::Value, _> = serde_json::from_slice(&bytes);
        if !read.as_ref().is_ok_and(|events| events.get("notes").is_some_and(serde_json::Value::is_array)) {
            let _ = tokio::fs::remove_file(dest).await;
            return Err("the engine's events are not an object of notes".to_string());
        }
        Ok(())
    }

    /// The MIDI file of a recording's events (`midi`), written to `dest`, at most
    /// [`SCORE_EVENTS_MAX_BYTES`].
    pub async fn fetch_midi(&self, part: &SongPart, dest: &Path) -> Result<(), String> {
        self.fetch_written(part, OutputShape::Midi, dest).await
    }

    async fn fetch_written(&self, part: &SongPart, shape: OutputShape, dest: &Path) -> Result<(), String> {
        const FETCH_TIMEOUT: Duration = Duration::from_secs(60);
        match (self, part) {
            (Self::Protocol(service), SongPart::Output { job, index, output }) => {
                service.fetch_job_output(job, *index, output, shape, dest, SCORE_EVENTS_MAX_BYTES, FETCH_TIMEOUT).await.map(|_| ())
            }
            _ => Err("only a music-gen engine writes these".to_string()),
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
                events: None,
                midi: None,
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
            quality: None,
            score_format: None,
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
        // What the engine leaves out is the protocol's: the shortest piece is 5 seconds, and no qualities.
        let mut said = yue2_music();
        said["min_seconds"] = serde_json::json!(5);
        said["qualities"] = serde_json::json!([]);
        said["score_formats"] = serde_json::json!([]);
        assert_eq!(serde_json::to_value(&capabilities).unwrap(), said);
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
        let dir = std::env::temp_dir().join(format!("ai-router-music-{}", uuid::Uuid::new_v4().simple()));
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

    /// A `music-gen` engine that takes a recording makes a cover of it:
    /// the recording goes with the request, and the song and the score
    /// the engine heard in it come back. One that takes no recording
    /// refuses, and a cover takes no score of the caller's.
    #[tokio::test]
    async fn a_music_gen_engine_makes_a_cover_of_a_recording() {
        let engine = MockEngine::start().await;
        let mut caps = yue2_music();
        caps["audio_input"] = serde_json::json!(true);
        caps["instrumental"] = serde_json::json!(true);
        engine.set(Behavior { music: Some(caps), ..Behavior::default() });
        let protocol = MusicEngine::Protocol(AiService::new(engine.client(), &engine.url, None));
        let cancel = CancellationToken::new();
        let dir = std::env::temp_dir().join(format!("ai-router-cover-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let recording = dir.join("recording.flac");
        std::fs::write(&recording, b"fLaC-fake").unwrap();

        let cover = MusicAskWire { lyrics: None, ..ask(Some(MusicPlan::Melody)) };
        let id = protocol.start_cover(&recording, &cover, "key", &cancel).await.unwrap();
        let done = protocol.await_done(&id, &cancel, |_| {}).await.unwrap();
        let song = &done.songs[0];
        assert!(song.audio.is_some() && song.score.is_some(), "the cover and the score heard in it");
        assert_eq!(engine.last_audio("generate").unwrap(), b"fLaC-fake".to_vec());
        assert!(engine.last_body("generate").unwrap()["lyrics"].is_null(), "an instrumental cover");
        protocol.finish(&id).await;

        let scored = MusicAskWire { score: Some("X:1\nK:C\nV: Vocal\nE2|".to_string()), ..cover.clone() };
        assert!(protocol.start_cover(&recording, &scored, "key", &cancel).await.is_err(), "a cover takes no score");
        engine.set(Behavior::default());
        assert!(protocol.start_cover(&recording, &cover, "key", &cancel).await.is_err(), "no recording taken");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A quality goes only to an engine that says it takes it; the body to one that says none has
    /// no such field (it would refuse it), and YuE2-Turbo, which has none, is never told one in
    /// silence (sskrc/ai-router#27).
    #[tokio::test]
    async fn a_quality_goes_only_to_an_engine_that_takes_it() {
        let engine = MockEngine::start().await;
        let turbo = MockTurbo::start("a-key-of-sixteen-chars").await;
        let protocol = MusicEngine::Protocol(AiService::new(engine.client(), &engine.url, None));
        let fast = MusicEngine::Turbo(Yue2Turbo::new(turbo.client(), &turbo.url, Some(turbo.key())));
        let cancel = CancellationToken::new();

        protocol.start(&ask(None), "key", &cancel).await.unwrap();
        let sent = engine.last_body("generate").unwrap();
        assert!(sent.get("quality").is_none(), "no field when none is asked: {sent}");

        let high = MusicAskWire { quality: Some(MusicQuality::High), ..ask(None) };
        assert!(protocol.start(&high, "key", &cancel).await.is_err(), "an engine that says no qualities refuses one");
        let mut caps = yue2_music();
        caps["qualities"] = serde_json::json!(["draft", "standard", "high"]);
        engine.set(Behavior { music: Some(caps), ..Behavior::default() });
        protocol.start(&high, "key", &cancel).await.unwrap();
        assert_eq!(engine.last_body("generate").unwrap()["quality"], "high");
        assert!(fast.start(&high, "key", &cancel).await.is_err(), "Turbo takes no quality");
    }

    /// A score of a recording written as events (JSON) or MIDI, on the engine's way of transcribing
    /// (music-gen-transcribe-formats-2026-12-14.md): what it writes comes from `GET
    /// /api/ai/transcribe`, the mode and the format are always sent, the outputs are told apart by
    /// their kind whatever they are named, and what lies about its kind is not kept.
    #[tokio::test]
    async fn a_recording_is_written_as_events_and_midi() {
        let engine = MockEngine::start().await;
        let service = AiService::new(engine.client(), &engine.url, None);
        assert!(service.music_capabilities(Duration::from_secs(5)).await.unwrap().score_formats.is_empty(), "no such way, none said");
        let mut caps = yue2_music();
        caps["audio_input"] = serde_json::json!(true);
        caps["score_formats"] = serde_json::json!(["midi"]);
        engine.set(Behavior { music: Some(caps.clone()), transcribe: Some(super::super::mock::yue2_transcribe()), ..Behavior::default() });
        let said = service.music_capabilities(Duration::from_secs(5)).await.unwrap();
        assert_eq!(said.score_formats, vec![ScoreFormat::All, ScoreFormat::Abc, ScoreFormat::Json, ScoreFormat::Midi], "the way of transcribing says, not the music answer");

        let protocol = MusicEngine::Protocol(service);
        let cancel = CancellationToken::new();
        let dir = std::env::temp_dir().join(format!("ai-router-transcribe-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let recording = dir.join("recording.flac");
        std::fs::write(&recording, b"fLaC-fake").unwrap();
        let ask = |format: ScoreFormat, plan: Option<MusicPlan>| MusicAskWire { lyrics: None, only_score: true, score_format: Some(format), ..ask(plan) };

        let id = protocol.start_cover(&recording, &ask(ScoreFormat::All, None), "key", &cancel).await.unwrap();
        assert_eq!(engine.last_body("transcribe").unwrap(), serde_json::json!({"mode": "full", "format": "all", "recordings": 1}));
        assert_eq!(engine.last_audio("transcribe").unwrap(), b"fLaC-fake".to_vec());
        let done = protocol.await_done(&id, &cancel, |_| {}).await.unwrap();
        let song = &done.songs[0];
        assert!(song.audio.is_none() && song.score.is_some() && song.events.is_some() && song.midi.is_some());
        assert!(protocol.fetch_score(song.score.as_ref().unwrap()).await.unwrap().starts_with("X:1"));
        protocol.fetch_events(song.events.as_ref().unwrap(), &dir.join("events.json")).await.unwrap();
        protocol.fetch_midi(song.midi.as_ref().unwrap(), &dir.join("score.mid")).await.unwrap();
        assert!(std::fs::read(dir.join("score.mid")).unwrap().starts_with(b"MThd"));

        // One format alone is named `score` by the engine: it is still what its kind says.
        let id = protocol.start_cover(&recording, &ask(ScoreFormat::Midi, Some(MusicPlan::Melody)), "key", &cancel).await.unwrap();
        assert_eq!(engine.last_body("transcribe").unwrap()["mode"], "melody");
        let done = protocol.await_done(&id, &cancel, |_| {}).await.unwrap();
        assert!(done.songs[0].score.is_none() && done.songs[0].events.is_none() && done.songs[0].midi.is_some());

        // What lies about its kind is not kept: a MIDI that is not one, events that are not an object.
        engine.set(Behavior { music: Some(caps), transcribe: Some(super::super::mock::yue2_transcribe()), wrong_magic: true, ..Behavior::default() });
        let id = protocol.start_cover(&recording, &ask(ScoreFormat::All, None), "key", &cancel).await.unwrap();
        let done = protocol.await_done(&id, &cancel, |_| {}).await.unwrap();
        let song = &done.songs[0];
        assert!(protocol.fetch_midi(song.midi.as_ref().unwrap(), &dir.join("lie.mid")).await.is_err());
        assert!(protocol.fetch_events(song.events.as_ref().unwrap(), &dir.join("lie.json")).await.is_err());
        assert!(!dir.join("lie.mid").exists() && !dir.join("lie.json").exists(), "nothing of a lie is left");

        assert!(protocol.start_cover(&recording, &MusicAskWire { only_score: false, ..ask(ScoreFormat::Json, None) }, "key", &cancel).await.is_err(), "a format is of a score alone");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
