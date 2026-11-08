//! The turn API (chat-product-split-2026-11-07.md section 1, "the app's own
//! tools"): the harness's loop run for an app, with the app's tools asked over
//! the stream the app opened. Copied from AI-Router's turn API
//! (`router/src/turns`, which stays until A1) and made the chat's: the chat's
//! tokens, the chat's database, and the model called through the connections
//! the token may use (`upstream`): AI-Router with the AI-Router token bound to
//! the chat token, or an external API.
//!
//! - `POST /v1/turns` runs a turn and streams its events (`api::create`).
//! - `GET /v1/turns/{id}/stream?after=` follows one again (`api::stream`).
//! - `POST /v1/turns/{id}/host-results` answers a call of a caller's tool.
//! - `POST /v1/turns/{id}/decisions` answers the card that stopped a turn and
//!   goes on with the turn (a turn of its own, streamed as the first is).
//! - `POST /v1/turns/{id}/stop` ends a running turn.
//!
//! The server keeps no conversation: what a turn adds to what the model reads
//! (`transcript_append`, in its `turn_end`) is the caller's to keep and send
//! back as `messages`. What it keeps of a turn is the card that waits for a
//! click (`chat.db`) and, for a while after it ends, the turn's events, for a
//! reader that comes back.

pub mod api;
pub mod events;
pub mod live;
pub mod media;
pub mod own;
pub mod ports;
pub mod remote;
pub mod request;
pub mod run;
pub mod services;
pub mod settings;
pub mod transcript;
pub mod upstream;
pub mod users;
pub mod wire;
pub mod ytdlp;

use crate::config::{Config, RouterConfig, TurnsConfig};
use crate::connections::Connections;
use ai_contract::lease::LeaseClass;
use ai_harness::{ChatCatalog, ChatState};
use ai_chat_base::http::Clients;
use live::LiveTurn;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;

/// How long the events of a turn that ended are kept for a reader that comes
/// back.
pub const RETAIN: Duration = Duration::from_secs(10 * 60);

/// How many ended turns are kept at most, whatever their age: each holds its
/// events, which a token that runs turns fast could pile up in ten minutes.
pub const KEEP_ENDED: usize = 1_000;

/// How often the sandbox broker is asked whether a run of `run_code` can start
/// ([`Turns::watch_sandbox`]).
pub const SANDBOX_ROUND: Duration = Duration::from_secs(30);

/// What the turns share: the harness's state that outlives a turn (the MCP
/// servers' connections), the HTTP clients, the numbers the harness knows the
/// holders by, and the turns themselves.
pub struct Turns {
    pub config: TurnsConfig,
    /// AI-Router's base URL (`[router] url`), which a connection of the kind
    /// `ai_router` calls.
    pub router: Option<String>,
    /// Where a turn's model is called (`[[connections]]`, the keys read).
    pub connections: Connections,
    pub clients: Clients,
    /// The MCP servers' connections are shared; the rest of a turn's state
    /// (the runs of its cards, the caller's tools) is made for the turn.
    pub chat: Arc<ChatState>,
    /// What the machine says to the harness (`[harness]`).
    pub deployment: Arc<ai_harness::FixedDeployment>,
    /// What the external APIs' servers said of their models: no model is ever
    /// fetched (`ChatCatalog`).
    pub models: Arc<ChatCatalog>,
    pub users: Arc<users::Users>,
    /// What the round last heard of AI-Router and of the external APIs
    /// (`liveness`): what a turn and `/v1/capabilities` read of them.
    pub liveness: crate::liveness::Liveness,
    /// What makes the copy of a picture a model is shown (SC-25): a child that reads
    /// pictures, which the installer brings (I1). Until then `own::NoPictures`, and a
    /// picture a caller gives a turn is not shown to the model.
    pub pictures: Arc<dyn ai_harness::ImageCopies>,
    /// Whether there is such a child (`view_image` is offered only then).
    pub sees_pictures: bool,
    /// Whether the media programs (ffmpeg, yt-dlp) run confined: as a converter's
    /// user of its own, with no network of the server's, out of reach of the
    /// server's data. Only a server that runs as root, on a machine with the
    /// converter user, can make them so (`ai_chat_base::converter`); one that is
    /// not root would run them as itself, and one without the user starts none:
    /// their tools are not offered ([`confines_children`]).
    pub confines_children: bool,
    /// Whether the sandbox broker said, when it was last asked, that a run of
    /// `run_code` can start here ([`Self::watch_sandbox`]): `run_code` is offered
    /// only then ([`Self::runs_code`]).
    sandbox_ready: AtomicBool,
    /// The places of the calls of each AI-Router token, by its fingerprint and the
    /// class AI-Router serves them in: as many as AI-Router lets the token have at
    /// once (`router_places`).
    router_places: Mutex<Places>,
    /// The runs of the media programs (ffmpeg, yt-dlp) at once: the machine's
    /// (`[turns] media_runs`) and each token's (`media_runs_per_token`).
    media_runs: Arc<Semaphore>,
    media_runs_of: Mutex<HashMap<String, Arc<Semaphore>>>,
    live: Mutex<HashMap<String, Arc<LiveTurn>>>,
}

/// A run of a media program's place: the token's and the machine's, held until it
/// is dropped.
pub struct MediaRun {
    _token: tokio::sync::OwnedSemaphorePermit,
    _machine: tokio::sync::OwnedSemaphorePermit,
}

/// The places of the AI-Router tokens' calls: by the token's fingerprint and the
/// class, how many and the places.
type Places = HashMap<(String, LeaseClass), (usize, Arc<Semaphore>)>;

/// Whether the media programs run confined (`Turns::confines_children`): the
/// server is root, and converters can start (`can_start`: the converter user,
/// which the installer makes, is there). Before the installer has made the user,
/// a root server offered ffmpeg and yt-dlp, and every call of them failed.
fn confines_children(root: bool, can_start: impl FnOnce() -> bool) -> bool {
    root && can_start()
}

/// Why a turn was not taken among the running ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Full {
    /// The machine runs `[turns] max_running` turns already.
    Machine,
    /// The token runs as many as its policy's `concurrency`.
    Token,
    /// The end user runs as many of the token's as the policy lets one
    /// (`concurrency_per_user`).
    User,
}

impl Turns {
    /// `hidden`: the places the stdio MCP servers do not see (what the configuration
    /// hides from the converters). `pictures`: what makes the copy of a picture a
    /// model is shown, when the machine has it.
    pub fn new(clients: Clients, config: &Config, connections: Connections, hidden: Vec<PathBuf>, pictures: Option<Arc<dyn ai_harness::ImageCopies>>) -> Arc<Self> {
        // SAFETY: no arguments.
        let root = unsafe { libc::geteuid() } == 0;
        let confined = confines_children(root, ai_chat_base::converter::can_start);
        Self::made(clients, config, connections, hidden, pictures, confined)
    }

    /// [`Self::new`] for the tests, which do not run as root: whether the media
    /// programs are taken to be confined is the test's to say.
    #[cfg(test)]
    pub fn for_tests(clients: Clients, config: &Config, connections: Connections, pictures: Option<Arc<dyn ai_harness::ImageCopies>>, confines_children: bool) -> Arc<Self> {
        Self::made(clients, config, connections, Vec::new(), pictures, confines_children)
    }

    fn made(clients: Clients, config: &Config, connections: Connections, hidden: Vec<PathBuf>, pictures: Option<Arc<dyn ai_harness::ImageCopies>>, confines_children: bool) -> Arc<Self> {
        // What the machine says, from the file; the harness reads no variable.
        let deployment: Arc<ai_harness::FixedDeployment> = Arc::new(config.harness.deployment(config.turns.card_ttl(), hidden));
        let chat = ChatState::new(deployment.clone());
        Arc::new(Self {
            config: config.turns.clone(),
            router: config.router.as_ref().map(|router| router.url.clone()),
            connections,
            clients,
            chat: Arc::new(chat),
            deployment,
            models: Arc::default(),
            users: Arc::default(),
            liveness: match &config.router {
                Some(router) => crate::liveness::Liveness::new(router.poll(), router.stale()),
                // No AI-Router: the round asks only the external APIs, at the default times.
                None => crate::liveness::Liveness::new(Duration::from_secs(RouterConfig::DEFAULT_POLL_SECONDS), Duration::from_secs(RouterConfig::DEFAULT_STALE_SECONDS)),
            },
            sees_pictures: pictures.is_some(),
            confines_children,
            sandbox_ready: AtomicBool::new(false),
            pictures: pictures.unwrap_or_else(|| Arc::new(own::NoPictures)),
            router_places: Mutex::default(),
            media_runs: Arc::new(Semaphore::new(config.turns.media_runs.max(1))),
            media_runs_of: Mutex::default(),
            live: Mutex::default(),
        })
    }

    /// Whether `run_code` is offered: the operator switched it on (`[turns]
    /// code_sandbox`), and the sandbox broker said at its last asking that a run
    /// can start here. A machine without the broker, or whose broker has no
    /// docker, no gVisor or no image, does not offer it; there is no other way to
    /// run the code (chat-product-split-k2-2026-11-08.md).
    pub fn runs_code(&self) -> bool {
        self.config.code_sandbox && self.sandbox_ready.load(Ordering::Relaxed)
    }

    /// Ask the sandbox broker once whether a run can start, and hold its answer
    /// for [`Self::runs_code`]. `Err`: why not (the broker is not there, or what
    /// it lacks), for the log.
    pub async fn hear_sandbox(&self) -> Result<(), String> {
        let heard = match ai_harness::code_sandbox::broker_status(&self.deployment.sandbox.limits).await {
            Ok(status) if status.ready => Ok(()),
            Ok(status) => Err(status.problem.unwrap_or_else(|| "the sandbox broker cannot start runs".to_string())),
            Err(error) => Err(error),
        };
        self.sandbox_ready.store(heard.is_ok(), Ordering::Relaxed);
        heard
    }

    /// Ask the sandbox broker every [`SANDBOX_ROUND`] whether a run can start, and
    /// say in the log when that changes. Run only where `[turns] code_sandbox` is on.
    pub async fn watch_sandbox(self: Arc<Self>) {
        let mut said: Option<Result<(), String>> = None;
        loop {
            let heard = self.hear_sandbox().await;
            if said.as_ref() != Some(&heard) {
                match &heard {
                    Ok(()) => tracing::info!("run_code is offered: the sandbox broker can start runs"),
                    Err(problem) => tracing::warn!(%problem, "run_code is not offered: the sandbox broker cannot start runs"),
                }
                said = Some(heard);
            }
            tokio::time::sleep(SANDBOX_ROUND).await;
        }
    }

    /// A place for a run of a media program of the token `token`'s, waited for: the
    /// token's first, so one token's runs never hold the machine's places while
    /// they wait for their own. A turn stopped meanwhile drops the wait.
    pub async fn media_run(&self, token: &str) -> MediaRun {
        let mine = {
            let mut places = self.media_runs_of.lock();
            // A handful of the operator's tokens; past a thousand, those no run holds go.
            if places.len() >= 1024 {
                places.retain(|_, held| Arc::strong_count(held) > 1);
            }
            places.entry(token.to_string()).or_insert_with(|| Arc::new(Semaphore::new(self.config.media_runs_per_token.max(1)))).clone()
        };
        // Neither semaphore is ever closed.
        let token = mine.acquire_owned().await.expect("a token's media places are never closed");
        let machine = self.media_runs.clone().acquire_owned().await.expect("the machine's media places are never closed");
        MediaRun { _token: token, _machine: machine }
    }

    /// The places of the calls of the AI-Router token `binding` (its fingerprint)
    /// in `class`: `limit` of them, AI-Router's count of the token's calls at once
    /// in that class. Every turn of the token shares them, so AI-Router never has
    /// more of its calls than it takes, and none is refused in the middle of a
    /// turn. A limit that changed (the operator changed the AI-Router token's
    /// policy) makes new places; the calls holding the old ones finish on them.
    pub fn router_places(&self, binding: &str, class: LeaseClass, limit: u32) -> Arc<Semaphore> {
        let limit = (limit as usize).max(1);
        let mut places = self.router_places.lock();
        // A handful of the operator's tokens; past a thousand, those no call holds go.
        if places.len() >= 1024 {
            places.retain(|_, (_, held)| Arc::strong_count(held) > 1);
        }
        let entry = places.entry((binding.to_string(), class)).or_insert_with(|| (limit, Arc::new(Semaphore::new(limit))));
        if entry.0 != limit {
            *entry = (limit, Arc::new(Semaphore::new(limit)));
        }
        entry.1.clone()
    }

    /// Takes `turn` among the running turns, unless `[turns] max_running` are
    /// running already, or `per_token` of the turn's token (`LiveTurn::token`:
    /// the short tokens' turns are their token's, whatever end user holds them).
    /// A turn for an end user (`LiveTurn::end_user`) is also refused past
    /// `per_user` of that user's turns of the token. The counts and the taking are
    /// one step under the lock, so turns that start at once never pass a number
    /// together; a turn holds its place until it ends, so a token's turn is refused
    /// at its start, never in its middle.
    pub fn admit(&self, turn: Arc<LiveTurn>, per_token: u32, per_user: u32) -> Result<(), Full> {
        let mut live = self.live.lock();
        let running = || live.values().filter(|turn| turn.ended_at().is_none());
        if running().count() >= self.config.max_running {
            return Err(Full::Machine);
        }
        if running().filter(|running| running.token == turn.token).count() >= per_token as usize {
            return Err(Full::Token);
        }
        if turn.end_user.is_some() && running().filter(|running| running.token == turn.token && running.end_user == turn.end_user).count() >= per_user as usize {
            return Err(Full::User);
        }
        live.insert(turn.id.clone(), turn);
        // Past the limit, the turns that ended longest ago go (a running turn
        // is never dropped: it is counted by `max_running`).
        let ended = live.values().filter(|turn| turn.ended_at().is_some()).count();
        if ended > KEEP_ENDED {
            let mut by_age: Vec<(std::time::Instant, String)> = live.values().filter_map(|turn| turn.ended_at().map(|at| (at, turn.id.clone()))).collect();
            by_age.sort();
            for (_, id) in by_age.into_iter().take(ended - KEEP_ENDED) {
                live.remove(&id);
            }
        }
        Ok(())
    }

    /// The turn `id`, if it is `holder`'s (the token's, or a short token's end
    /// user's) and is still kept.
    pub fn get(&self, id: &str, holder: &str) -> Option<Arc<LiveTurn>> {
        self.live.lock().get(id).filter(|turn| turn.holder == holder).cloned()
    }

    /// How many turns are running.
    #[cfg(test)]
    pub fn running(&self) -> usize {
        self.live.lock().values().filter(|turn| turn.ended_at().is_none()).count()
    }

    /// The turns that ended a while ago are forgotten. How many went.
    pub fn sweep(&self) -> usize {
        let mut live = self.live.lock();
        let before = live.len();
        live.retain(|_, turn| turn.ended_at().is_none_or(|at| at.elapsed() < RETAIN));
        before - live.len()
    }
}

#[cfg(test)]
mod keeping_tests {
    use super::*;

    /// Turns that ended are kept to a number, the oldest going first; running
    /// ones stay.
    fn turns_of(config: &str) -> Arc<Turns> {
        let config = Config::parse(config).unwrap();
        Turns::new(Clients::new().unwrap(), &config, Connections::default(), Vec::new(), None)
    }

    /// `run_code` is offered only while the operator's switch is on and the
    /// sandbox broker said at its last asking that a run can start: not before it
    /// was asked, not where it is not, not when it lacks something, and never with
    /// the switch off, whatever it says (chat-product-split-k2-2026-11-08.md).
    #[tokio::test]
    async fn run_code_is_offered_only_while_the_broker_says_a_run_can_start() {
        use ai_chat_sandbox_broker::wire::{read_frame, write_frame, Reply, Request, Status};
        let dir = ai_chat_base::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "ai-chat-k2-server").unwrap();
        let socket = dir.path().join("broker.sock");
        let turns = turns_of(&format!("[server]\nlisten = \"127.0.0.1:0\"\n[turns]\ncode_sandbox = true\n[harness.sandbox]\nbroker = \"{}\"\n", socket.display()));
        assert!(!turns.runs_code(), "not asked yet");
        assert!(turns.hear_sandbox().await.is_err(), "no broker");
        assert!(!turns.runs_code());

        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let answers = [Status { ready: true, problem: None }, Status { ready: false, problem: Some("the image is not built".to_string()) }];
        tokio::spawn(async move {
            for answer in answers {
                let (mut stream, _) = listener.accept().await.unwrap();
                assert_eq!(read_frame::<_, Request>(&mut stream).await.unwrap(), Request::Status {});
                write_frame(&mut stream, &Reply::Status(answer)).await.unwrap();
            }
        });
        turns.hear_sandbox().await.expect("the broker can start runs");
        assert!(turns.runs_code());
        let problem = turns.hear_sandbox().await.unwrap_err();
        assert!(problem.contains("image"), "{problem}");
        assert!(!turns.runs_code(), "the broker's last word");

        let off = turns_of("[server]\nlisten = \"127.0.0.1:0\"\n");
        off.sandbox_ready.store(true, Ordering::Relaxed);
        assert!(!off.runs_code(), "the operator's switch is off");
    }

    #[test]
    fn ended_turns_are_kept_to_a_number() {
        let turns = turns_of("[server]\nlisten = \"127.0.0.1:0\"\n");
        let running = LiveTurn::new("running".into(), "h".into(), "h".into(), None);
        assert!(turns.admit(running.clone(), 2, 2).is_ok());
        for at in 0..KEEP_ENDED + 5 {
            let turn = LiveTurn::new(format!("t{at}"), "h".into(), "h".into(), None);
            turn.end();
            assert!(turns.admit(turn, 2, 2).is_ok(), "an ended turn takes no place of the running");
        }
        assert!(turns.get("running", "h").is_some());
        assert!(turns.get("running", "other").is_none(), "another holder's");
        assert!(turns.get("t0", "h").is_none(), "the oldest went");
        assert!(turns.get(&format!("t{}", KEEP_ENDED + 4), "h").is_some());
        assert_eq!(turns.running(), 1);
        assert!(turns.live.lock().len() <= KEEP_ENDED + 1);
        assert_eq!(turns.sweep(), 0, "none ended ten minutes ago");
    }

    /// No more than `max_running` turns run at once; one that ends makes room.
    #[test]
    fn no_more_turns_run_than_the_machine_says() {
        let turns = turns_of("[server]\nlisten = \"127.0.0.1:0\"\n[turns]\nmax_running = 2\n");
        let (first, second) = (LiveTurn::new("a".into(), "h".into(), "h".into(), None), LiveTurn::new("b".into(), "g".into(), "g".into(), None));
        assert!(turns.admit(first.clone(), 8, 8).is_ok() && turns.admit(second, 8, 8).is_ok());
        assert_eq!(turns.admit(LiveTurn::new("c".into(), "h".into(), "h".into(), None), 8, 8), Err(Full::Machine));
        assert!(turns.get("c", "h").is_none(), "a turn refused is not kept");
        first.end();
        assert!(turns.admit(LiveTurn::new("d".into(), "h".into(), "h".into(), None), 8, 8).is_ok());
    }

    /// No more of a token's turns run than its `concurrency`: another token's are
    /// not counted, and one that ends makes room.
    #[test]
    fn no_more_of_a_tokens_turns_run_than_its_policy_says() {
        let turns = turns_of("[server]\nlisten = \"127.0.0.1:0\"\n");
        let first = LiveTurn::new("a".into(), "app".into(), "app".into(), None);
        assert!(turns.admit(first.clone(), 2, 2).is_ok() && turns.admit(LiveTurn::new("b".into(), "app".into(), "app".into(), None), 2, 2).is_ok());
        assert_eq!(turns.admit(LiveTurn::new("c".into(), "app".into(), "app".into(), None), 2, 2), Err(Full::Token));
        assert!(turns.admit(LiveTurn::new("d".into(), "other".into(), "other".into(), None), 2, 2).is_ok(), "another token's own count");
        first.end();
        assert!(turns.admit(LiveTurn::new("e".into(), "app".into(), "app".into(), None), 2, 2).is_ok());
        // A short token's turn is held by its end user and counted among its token's.
        assert_eq!(turns.admit(LiveTurn::new("f".into(), "app/alice".into(), "app".into(), Some("alice".into())), 2, 2), Err(Full::Token), "an end user's short token takes no room its token has not got");
        assert!(turns.admit(LiveTurn::new("g".into(), "other/alice".into(), "other".into(), Some("alice".into())), 2, 2).is_ok());
        assert_eq!(turns.admit(LiveTurn::new("h".into(), "other/bob".into(), "other".into(), Some("bob".into())), 2, 2), Err(Full::Token), "another end user of the token counts with the first");
        assert!(turns.get("g", "other/alice").is_some() && turns.get("g", "other").is_none() && turns.get("g", "other/bob").is_none(), "followed by its holder alone");
    }

    /// No more of one end user's turns run than the policy lets one user
    /// (`concurrency_per_user`), whether a short token's or the app's that name the
    /// user: another user's are not counted, nor the token's own (no user named).
    #[test]
    fn no_more_of_an_end_users_turns_run_than_its_policy_says() {
        let turns = turns_of("[server]\nlisten = \"127.0.0.1:0\"\n");
        let alice = |id: &str, holder: &str| LiveTurn::new(id.into(), holder.into(), "app".into(), Some("alice".into()));
        let first = alice("a", "app/alice");
        assert!(turns.admit(first.clone(), 8, 2).is_ok() && turns.admit(alice("b", "app"), 8, 2).is_ok(), "a short token's turn and the app's that names the user");
        assert_eq!(turns.admit(alice("c", "app/alice"), 8, 2), Err(Full::User));
        assert!(turns.get("c", "app/alice").is_none());
        assert!(turns.admit(LiveTurn::new("d".into(), "app/bob".into(), "app".into(), Some("bob".into())), 8, 2).is_ok(), "another user's own count");
        assert!(turns.admit(LiveTurn::new("e".into(), "app".into(), "app".into(), None), 8, 2).is_ok(), "the token's own turn names no user");
        assert!(turns.admit(LiveTurn::new("f".into(), "other/alice".into(), "other".into(), Some("alice".into())), 8, 2).is_ok(), "another token's user of the same name");
        first.end();
        assert!(turns.admit(alice("g", "app/alice"), 8, 2).is_ok(), "one that ended makes room");
    }

    /// The places of an AI-Router token's calls are shared by its turns, as many
    /// as AI-Router's count for the class, kept apart by token and class, and made
    /// anew when the count changes.
    #[test]
    fn the_calls_of_an_ai_router_token_share_its_places() {
        let turns = turns_of("[server]\nlisten = \"127.0.0.1:0\"\n");
        let one = turns.router_places("print-a", LeaseClass::Interactive, 2);
        assert!(Arc::ptr_eq(&one, &turns.router_places("print-a", LeaseClass::Interactive, 2)));
        assert_eq!(one.available_permits(), 2);
        assert!(!Arc::ptr_eq(&one, &turns.router_places("print-a", LeaseClass::UserJob, 2)));
        assert!(!Arc::ptr_eq(&one, &turns.router_places("print-b", LeaseClass::Interactive, 2)));
        let changed = turns.router_places("print-a", LeaseClass::Interactive, 3);
        assert_eq!(changed.available_permits(), 3);
        assert_eq!(turns.router_places("print-a", LeaseClass::Batch, 0).available_permits(), 1, "AI-Router's 0 is one place: its own refusal says why");
    }

    /// The media programs are taken to run confined only by a root server whose
    /// converters can start: as root on a machine without the converter user (the
    /// installer's), ffmpeg and yt-dlp are not offered (their calls would all
    /// fail), and a server that is not root does not ask. The tests' converters
    /// become `nobody`, who is there.
    #[test]
    fn the_media_programs_are_confined_only_where_converters_start() {
        let asked = std::cell::Cell::new(0);
        let ask = |answer: bool| {
            asked.set(asked.get() + 1);
            answer
        };
        assert!(confines_children(true, || ask(true)));
        assert!(!confines_children(true, || ask(false)), "root without the converter user");
        assert!(!confines_children(false, || ask(true)), "not root");
        assert_eq!(asked.get(), 2, "a server that is not root does not ask");
        assert!(ai_chat_base::converter::can_start(), "the tests' converter user is there");
        // A server made here takes them to be confined only if it is root (the tests' user is there).
        let turns = turns_of("[server]\nlisten = \"127.0.0.1:0\"\n");
        // SAFETY: no arguments.
        assert_eq!(turns.confines_children, unsafe { libc::geteuid() } == 0);
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod ts_tests;
