//! The command line: `serve`, and the admin's commands that change the tokens
//! through the same database, so they take effect while the server runs. The
//! shape is AI-Router's (`ai_router token …`).

use crate::config::{self, Config};
use crate::error::{Error, Result};
use crate::{db::Db, policy::Policy, tokens};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: ai_chat [--config <file>] <command>

commands:
  serve                                         run the server
  token create --name <name> --policy <file> [--router-token <file>]
                                                make a token, bound to the AI-Router token in <file>;
                                                it is printed once, to stdout
  token set-policy <id|name> --policy <file>    give a live token another policy (its secret stays)
  token set-router-token <id|name> <file>       bind a live token to the AI-Router token in <file>
  token list                                    the tokens and their state
  token revoke <id|name>                        revoke a token (and every short token it made)
  token rotate-session-key                      a new key for the short tokens: every one made
                                                before is refused from its next request

<file> may be - for standard input (one input of a command at most). The configuration file is
/etc/ai-chat/ai-chat.toml unless --config says another (see chat/README.md).";

/// The most a file given to a command may be: far above any policy or token.
const MAX_INPUT_BYTES: u64 = 8 << 20;

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Serve,
    Admin(Admin),
    Help,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Admin {
    TokenCreate { name: String, policy: String, router_token: Option<String> },
    TokenSetPolicy { which: String, policy: String },
    TokenSetRouterToken { which: String, file: String },
    TokenList,
    TokenRevoke { which: String },
    TokenRotateSessionKey,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Invocation {
    pub config: Option<PathBuf>,
    pub command: Command,
}

/// The arguments after the program's name.
pub fn parse(args: &[String]) -> std::result::Result<Invocation, String> {
    let mut rest = args.iter().map(String::as_str).peekable();
    let mut config = None;
    while let Some(arg) = rest.peek().copied() {
        if arg == "--config" {
            rest.next();
            config = Some(PathBuf::from(rest.next().ok_or("--config needs a file")?));
        } else if let Some(path) = arg.strip_prefix("--config=") {
            rest.next();
            config = Some(PathBuf::from(path));
        } else {
            break;
        }
    }
    let words: Vec<&str> = rest.collect();
    let command = match words.as_slice() {
        [] | ["help" | "--help" | "-h"] => Command::Help,
        ["serve"] => Command::Serve,
        ["token", "create", options @ ..] => {
            let (mut name, mut policy, mut router_token) = (None, None, None);
            let mut options = options.iter();
            while let Some(option) = options.next() {
                let value = options.next().ok_or_else(|| format!("{option} needs a value"))?;
                match *option {
                    "--name" => name = Some(value.to_string()),
                    "--policy" => policy = Some(value.to_string()),
                    "--router-token" => router_token = Some(value.to_string()),
                    other => return Err(format!("token create does not take {other}")),
                }
            }
            let policy = policy.ok_or("token create needs --policy <file>")?;
            if policy == "-" && router_token.as_deref() == Some("-") {
                return Err("token create reads one input from standard input at most: give the policy or the AI-Router token as a file".to_string());
            }
            Command::Admin(Admin::TokenCreate { name: name.ok_or("token create needs --name")?, policy, router_token })
        }
        ["token", "set-policy", which, "--policy", policy] => Command::Admin(Admin::TokenSetPolicy { which: which.to_string(), policy: policy.to_string() }),
        ["token", "set-router-token", which, file] => Command::Admin(Admin::TokenSetRouterToken { which: which.to_string(), file: file.to_string() }),
        ["token", "list"] => Command::Admin(Admin::TokenList),
        ["token", "revoke", which] => Command::Admin(Admin::TokenRevoke { which: which.to_string() }),
        ["token", "rotate-session-key"] => Command::Admin(Admin::TokenRotateSessionKey),
        other => return Err(format!("not a command: {}", other.join(" "))),
    };
    Ok(Invocation { config, command })
}

pub fn main(args: &[String]) -> ExitCode {
    let invocation = match parse(args) {
        Ok(invocation) => invocation,
        Err(message) => {
            eprintln!("ai_chat: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if invocation.command == Command::Help {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    ai_router_core::logging::init();
    let path = invocation.config.unwrap_or_else(|| PathBuf::from(config::DEFAULT_PATH));
    let outcome = Config::load(&path).and_then(|config| match invocation.command {
        Command::Serve => run_server(config),
        Command::Admin(command) => execute(&config, command, &mut std::io::stdin(), &mut std::io::stdout(), &mut std::io::stderr()),
        Command::Help => Ok(()),
    });
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ai_chat: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_server(config: Config) -> Result<()> {
    // First thing of the server: what it holds in memory (the AI-Router tokens
    // bound to the chat's) is not to be read from `/proc` by another process of
    // the same user.
    ai_router_core::process::forbid_inspection()?;
    tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(crate::server::serve(config))
}

fn read_input(file: &str, stdin: &mut dyn Read) -> Result<String> {
    let mut text = String::new();
    let read = if file == "-" {
        stdin.take(MAX_INPUT_BYTES + 1).read_to_string(&mut text)
    } else {
        std::fs::File::open(file).and_then(|opened| opened.take(MAX_INPUT_BYTES + 1).read_to_string(&mut text))
    };
    read.map_err(|error| Error::Invalid(format!("{file} cannot be read: {error}")))?;
    if text.len() as u64 > MAX_INPUT_BYTES {
        return Err(Error::Invalid(format!("{file} is larger than {} MiB", MAX_INPUT_BYTES >> 20)));
    }
    Ok(text)
}

/// The policy in `file`, its connections ones the configuration file has: a
/// token is not given a connection the server does not know (a name mistyped
/// would leave its turns refused). A connection taken out of the file later
/// refuses the turns that name it (`connection_not_configured`).
fn read_policy(config: &Config, file: &str, stdin: &mut dyn Read) -> Result<Policy> {
    let policy = Policy::parse(&read_input(file, stdin)?)?;
    let unknown: Vec<&str> = policy.connections.iter().filter(|name| !config.connections.iter().any(|connection| &connection.name == *name)).map(String::as_str).collect();
    if !unknown.is_empty() {
        return Err(Error::Invalid(format!("the policy names connections the configuration file does not have ([[connections]]): {}", unknown.join(", "))));
    }
    Ok(policy)
}

fn when(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map_or_else(|| ms.to_string(), |time| time.format("%Y-%m-%d %H:%M:%SZ").to_string())
}

/// Run an admin command against the database of `config`. A new token is
/// written to `out` and nothing else is, so `TOKEN=$(ai_chat token create …)`
/// holds only the token; what the admin should read goes to `err`. The
/// AI-Router token is read from a file (or standard input), never from the
/// command line where `ps` shows it, and is never written back.
pub fn execute(config: &Config, command: Admin, stdin: &mut dyn Read, out: &mut dyn Write, err: &mut dyn Write) -> Result<()> {
    let db = Db::open(&config.server.data_dir)?;
    match command {
        Admin::TokenCreate { name, policy, router_token } => {
            let policy = read_policy(config, &policy, stdin)?;
            let router_token = router_token.map(|file| read_input(&file, stdin).and_then(|text| tokens::RouterToken::parse(&text))).transpose()?;
            let bound = router_token.is_some();
            let (record, secret) = tokens::create(&db, &name, policy, router_token)?;
            writeln!(out, "{}", secret.expose())?;
            writeln!(err, "token {:?} made (id {}). The token is printed once, above; only its hash is kept.", record.name, record.id)?;
            if record.policy.connections.is_empty() {
                writeln!(err, "its policy names no connection (`connections`): its turns call no model until it does.")?;
            }
            let policy = &record.policy;
            writeln!(err, "its turns: {} at once, {} of them for one end user.", policy.concurrency, policy.user_concurrency())?;
            if policy.files_bytes > 0 {
                writeln!(err, "its files: {} bytes in all its end users, {} for one of them, each kept {} s.", policy.files_bytes, files_per_user(policy), policy.files_ttl_seconds)?;
            }
            if !bound {
                writeln!(err, "it is bound to no AI-Router token: its turns on AI-Router are refused until `ai_chat token set-router-token {} <file>`.", record.id)?;
            }
        }
        Admin::TokenSetPolicy { which, policy } => {
            let record = tokens::set_policy(&db, &which, read_policy(config, &policy, stdin)?)?;
            writeln!(err, "token {:?} (id {}) has the policy it was given; the server reads it from the token's next request.", record.name, record.id)?;
        }
        Admin::TokenSetRouterToken { which, file } => {
            let router_token = tokens::RouterToken::parse(&read_input(&file, stdin)?)?;
            let record = tokens::set_router_token(&db, &which, router_token)?;
            writeln!(err, "token {:?} (id {}) is bound to the AI-Router token it was given; its next turn calls AI-Router with it.", record.name, record.id)?;
        }
        Admin::TokenList => {
            writeln!(out, "{:<14}{:<24}{:<10}{:<22}{:<8}{:<24}{:<18}{:<24}PROVIDERS", "ID", "NAME", "STATE", "CREATED", "ROUTER", "CONNECTIONS", "TURNS (ALL/USER)", "FILES (ALL/USER)")?;
            for token in tokens::list(&db)? {
                let state = if token.revoked_at.is_some() { "revoked" } else { "live" };
                let router = if token.router_token.is_some() { "bound" } else { "-" };
                let connections = if token.policy.connections.is_empty() { "-".to_string() } else { token.policy.connections.join(",") };
                let providers = token.policy.tools.providers.iter().filter(|(_, on)| **on).map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(",");
                let files = if token.policy.files_bytes == 0 { "-".to_string() } else { format!("{}/{}", token.policy.files_bytes, files_per_user(&token.policy)) };
                let turns = format!("{}/{}", token.policy.concurrency, token.policy.user_concurrency());
                writeln!(out, "{:<14}{:<24}{:<10}{:<22}{:<8}{:<24}{:<18}{:<24}{}", token.id, token.name, state, when(token.created_at), router, connections, turns, files, providers)?;
            }
        }
        Admin::TokenRevoke { which } => {
            let record = tokens::revoke(&db, &which)?;
            writeln!(err, "token {:?} (id {}) revoked, with its short tokens; the server refuses them from their next request, and their running turns end.", record.name, record.id)?;
        }
        Admin::TokenRotateSessionKey => {
            let generation = crate::session_tokens::rotate_key(&db)?;
            writeln!(err, "the short tokens' key is new (generation {generation}); every short token made before is refused from its next request, and its running turns end.")?;
        }
    }
    Ok(())
}

/// What one end user of a token may keep of its files (`files::Holder::of`).
fn files_per_user(policy: &crate::policy::Policy) -> u64 {
    policy.files_bytes_per_user.unwrap_or(policy.files_bytes).min(policy.files_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn the_commands_are_read() {
        let one = |line: &str| parse(&args(line)).unwrap();
        assert_eq!(one("serve").command, Command::Serve);
        assert_eq!(one("--config /x.toml serve").config, Some(PathBuf::from("/x.toml")));
        assert_eq!(one("--config=/x.toml token list").config, Some(PathBuf::from("/x.toml")));
        assert_eq!(one("token create --name chat --policy p.json").command, Command::Admin(Admin::TokenCreate { name: "chat".into(), policy: "p.json".into(), router_token: None }));
        assert_eq!(
            one("token create --router-token - --policy p.json --name chat").command,
            Command::Admin(Admin::TokenCreate { name: "chat".into(), policy: "p.json".into(), router_token: Some("-".into()) })
        );
        assert_eq!(one("token set-policy chat --policy p.json").command, Command::Admin(Admin::TokenSetPolicy { which: "chat".into(), policy: "p.json".into() }));
        assert_eq!(one("token set-router-token chat -").command, Command::Admin(Admin::TokenSetRouterToken { which: "chat".into(), file: "-".into() }));
        assert_eq!(one("token revoke abc").command, Command::Admin(Admin::TokenRevoke { which: "abc".into() }));
        assert_eq!(one("token rotate-session-key").command, Command::Admin(Admin::TokenRotateSessionKey));
        assert_eq!(one("--help").command, Command::Help);
        assert_eq!(one("").command, Command::Help);
        for bad in [
            "nothing",
            "token create --name chat",
            "token create --policy p",
            "token create --name a --policy b --x y",
            "token create --name a --policy - --router-token -",
            "token revoke",
            "token set-router-token chat",
            "token rotate-session-key now",
            "--config",
            "tokens list",
        ] {
            assert!(parse(&args(bad)).is_err(), "{bad} was taken");
        }
    }

    struct Cli {
        config: Config,
    }

    impl Cli {
        fn new() -> Self {
            let dir = crate::db::test_dir();
            let config = Config::parse(&format!(
                "[server]\nlisten = \"127.0.0.1:0\"\ndata_dir = \"{}\"\n[router]\nurl = \"http://127.0.0.1:8700\"\n\
                 [[connections]]\nname = \"router\"\nkind = \"ai_router\"\n\
                 [[connections]]\nname = \"cloud\"\nkind = \"openai\"\nurl = \"https://api.example.com/v1\"\n[[connections.models]]\nid = \"m\"\nmodel = \"m\"\n",
                dir.display()
            ))
            .unwrap();
            Self { config }
        }

        fn file(&self, name: &str, text: &str) -> String {
            let path = self.config.server.data_dir.join(name);
            std::fs::write(&path, text).unwrap();
            path.to_string_lossy().into_owned()
        }

        fn run(&self, command: Admin) -> (Result<()>, String, String) {
            self.run_with(command, "")
        }

        fn run_with(&self, command: Admin, stdin: &str) -> (Result<()>, String, String) {
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let outcome = execute(&self.config, command, &mut stdin.as_bytes(), &mut out, &mut err);
            (outcome, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
        }

        fn db(&self) -> Db {
            Db::open(&self.config.server.data_dir).unwrap()
        }
    }

    impl Drop for Cli {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.config.server.data_dir);
        }
    }

    /// The token goes alone to stdout, once; the list never shows it nor the
    /// AI-Router token; a revoked token is no longer live.
    #[test]
    fn a_token_is_made_listed_and_revoked() {
        let cli = Cli::new();
        let policy = cli.file("policy.json", r#"{"connections": ["router", "cloud"], "concurrency": 6, "concurrency_per_user": 3, "files_bytes": 1000, "files_bytes_per_user": 100, "tools": {"providers": {"builtin:agent": true, "builtin:web": false}}}"#);
        let (outcome, out, err) = cli.run_with(Admin::TokenCreate { name: "chat".into(), policy, router_token: Some("-".into()) }, "air_bound-secret\n");
        outcome.unwrap();
        let token = out.trim_end();
        assert!(token.starts_with("aic_") && !token.contains(char::is_whitespace), "stdout is the token alone: {out:?}");
        assert!(err.contains("printed once") && !err.contains(token) && !err.contains("bound-secret"));
        assert!(err.contains("1000 bytes in all its end users, 100 for one of them") && err.contains("its turns: 6 at once, 3 of them for one end user"), "{err}");

        let (_, listing, _) = cli.run(Admin::TokenList);
        assert!(listing.contains("chat") && listing.contains("live") && listing.contains("bound") && listing.contains("router,cloud") && listing.contains("6/3") && listing.contains("1000/100") && listing.contains("builtin:agent"), "{listing}");
        assert!(!listing.contains("builtin:web"), "a provider switched off is not listed as on: {listing}");
        assert!(!err.contains("names no connection"), "{err}");
        assert!(!listing.contains(token) && !listing.contains("bound-secret"), "{listing}");

        let found = tokens::authenticate(&cli.db(), token).unwrap().unwrap();
        assert_eq!((found.name.as_str(), found.router_token.unwrap().expose()), ("chat", "air_bound-secret"));

        let (outcome, _, err) = cli.run(Admin::TokenRevoke { which: "chat".into() });
        outcome.unwrap();
        assert!(err.contains("revoked"));
        let (_, listing, _) = cli.run(Admin::TokenList);
        assert!(listing.contains("revoked"), "{listing}");
        assert!(tokens::authenticate(&cli.db(), token).unwrap().is_none());
        assert!(cli.run(Admin::TokenRevoke { which: "chat".into() }).0.is_err());
    }

    /// A token made without an AI-Router token is told so, and is bound later by
    /// its name; a live token is given another policy and keeps its secret.
    #[test]
    fn a_live_token_is_bound_and_given_another_policy_and_keeps_its_secret() {
        let cli = Cli::new();
        let first = cli.file("first.json", "{}");
        let (_, out, err) = cli.run(Admin::TokenCreate { name: "chat".into(), policy: first, router_token: None });
        assert!(err.contains("bound to no AI-Router token") && err.contains("names no connection"), "{err}");
        let token = out.trim_end().to_string();
        let (_, listing, _) = cli.run(Admin::TokenList);
        assert!(listing.lines().nth(1).unwrap().contains(" - "), "not bound: {listing}");

        let bound = cli.file("router-token", "air_later\n");
        let (outcome, out, err) = cli.run(Admin::TokenSetRouterToken { which: "chat".into(), file: bound });
        outcome.unwrap();
        assert!(out.is_empty() && err.contains("bound") && !err.contains("air_later"), "{err}");
        assert_eq!(tokens::authenticate(&cli.db(), &token).unwrap().unwrap().router_token.unwrap().expose(), "air_later");
        assert!(cli.run_with(Admin::TokenSetRouterToken { which: "chat".into(), file: "-".into() }, "  \n").0.is_err(), "a blank token binds nothing");

        let second = cli.file("second.json", r#"{"skip_confirmation": true}"#);
        let (outcome, out, err) = cli.run(Admin::TokenSetPolicy { which: "chat".into(), policy: second });
        outcome.unwrap();
        assert!(out.is_empty() && err.contains("policy"), "nothing on stdout: {out:?}");
        let found = tokens::authenticate(&cli.db(), &token).unwrap().expect("the same secret");
        assert!(found.policy.skip_confirmation && found.router_token.is_some(), "the binding stays");
        let bad = cli.file("bad.json", r#"{"typo": 1}"#);
        assert!(cli.run(Admin::TokenSetPolicy { which: "chat".into(), policy: bad }).0.is_err(), "a policy that is not usable changes nothing");
        assert!(cli.run(Admin::TokenSetPolicy { which: "nobody".into(), policy: "-".into() }).0.is_err());
    }

    /// A policy naming a connection the configuration file does not have makes no
    /// token and changes none.
    #[test]
    fn a_policy_names_only_the_connections_of_the_file() {
        let cli = Cli::new();
        let unknown = cli.file("unknown.json", r#"{"connections": ["router", "clod"]}"#);
        let (outcome, out, _) = cli.run(Admin::TokenCreate { name: "chat".into(), policy: unknown.clone(), router_token: None });
        assert!(outcome.unwrap_err().to_string().contains("clod") && out.is_empty());
        let known = cli.file("known.json", r#"{"connections": ["cloud"]}"#);
        cli.run(Admin::TokenCreate { name: "chat".into(), policy: known, router_token: None }).0.unwrap();
        assert!(cli.run(Admin::TokenSetPolicy { which: "chat".into(), policy: unknown }).0.is_err());
        assert_eq!(tokens::list(&cli.db()).unwrap()[0].policy.connections, ["cloud"], "the policy stays");
    }

    #[test]
    fn a_policy_that_is_not_usable_makes_no_token_and_prints_none() {
        let cli = Cli::new();
        let policy = cli.file("policy.json", r#"{"models": ["*"]}"#);
        let (outcome, out, _) = cli.run(Admin::TokenCreate { name: "chat".into(), policy, router_token: None });
        assert!(outcome.is_err() && out.is_empty(), "AI-Router's fields are not a chat token's");
        let (outcome, out, _) = cli.run_with(Admin::TokenCreate { name: "chat".into(), policy: "-".into(), router_token: None }, "{}");
        outcome.unwrap();
        assert!(out.starts_with("aic_"), "a policy may come from standard input");
        assert!(cli.run(Admin::TokenCreate { name: "x".into(), policy: "/nonexistent/policy.json".into(), router_token: None }).0.is_err());
        let policy = cli.file("ok.json", "{}");
        let (outcome, out, _) = cli.run(Admin::TokenCreate { name: "y".into(), policy, router_token: Some(cli.file("blank", "\n")) });
        assert!(outcome.is_err() && out.is_empty(), "a blank AI-Router token makes no token");
    }

    #[test]
    fn a_database_of_another_schema_stops_every_command() {
        let cli = Cli::new();
        {
            let conn = rusqlite::Connection::open(cli.config.server.data_dir.join(crate::db::FILE)).unwrap();
            conn.execute_batch("CREATE TABLE tokens (id TEXT)").unwrap();
        }
        let (outcome, _, _) = cli.run(Admin::TokenList);
        assert!(matches!(outcome, Err(Error::SchemaMismatch { .. })));
    }
}
