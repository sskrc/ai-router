//! The command line: `serve`, and the admin's commands that change what the
//! server holds (tokens, the endpoint table, bundles) through the same
//! database, so they take effect while it runs.

use crate::config::{self, Config};
use crate::error::{Error, Result};
use crate::{bundles, db::Db, endpoints, policy::Policy, tokens};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: ai_router [--config <file>] <command>

commands:
  serve                                      run the server
  token create --name <name> --policy <file> make a token; it is printed once, to stdout
  token set-policy <id|name> --policy <file> give a live token another policy (its secret stays)
  token list                                 the tokens and their state
  token revoke <id|name>                     revoke a token
  token disable <id|name>                    turn a live token off for a time (refused until it is enabled; its secret stays)
  token enable <id|name>                     turn it on again
  disable group|row|bundle <name>            turn a GPU group, a row (by id) or a bundle off for a time
  enable group|row|bundle <name>             turn it on again
  disabled list                              what is turned off
  endpoints import [--if-empty] <file|->     replace the endpoint table with an AI_ENDPOINTS JSON (an app's setting)
                                             (--if-empty: only when the table has no rows; the setup's first table)
  bundles set <file|->                       replace the bundles with a JSON array of {\"id\", \"label\", \"members\": [ids]}

<file> may be - for standard input. The configuration file is /etc/ai-router/ai-router.toml
unless --config says another (see docs/ai-router.md).";

/// The most a file given to a command may be: far above any policy, table or
/// bundle list.
const MAX_INPUT_BYTES: u64 = 8 << 20;

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Serve,
    Admin(Admin),
    Help,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Admin {
    TokenCreate { name: String, policy: String },
    TokenSetPolicy { which: String, policy: String },
    TokenList,
    TokenRevoke { which: String },
    TokenDisabled { which: String, off: bool },
    Disabled { kind: crate::disabled::Kind, name: String, off: bool },
    DisabledList,
    EndpointsImport { file: String, if_empty: bool },
    BundlesSet { file: String },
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
            let (mut name, mut policy) = (None, None);
            let mut options = options.iter();
            while let Some(option) = options.next() {
                let value = options.next().ok_or_else(|| format!("{option} needs a value"))?;
                match *option {
                    "--name" => name = Some(value.to_string()),
                    "--policy" => policy = Some(value.to_string()),
                    other => return Err(format!("token create does not take {other}")),
                }
            }
            Command::Admin(Admin::TokenCreate {
                name: name.ok_or("token create needs --name")?,
                policy: policy.ok_or("token create needs --policy <file>")?,
            })
        }
        ["token", "set-policy", which, "--policy", policy] => Command::Admin(Admin::TokenSetPolicy { which: which.to_string(), policy: policy.to_string() }),
        ["token", "list"] => Command::Admin(Admin::TokenList),
        ["token", "revoke", which] => Command::Admin(Admin::TokenRevoke { which: which.to_string() }),
        ["token", verb @ ("disable" | "enable"), which] => Command::Admin(Admin::TokenDisabled { which: which.to_string(), off: *verb == "disable" }),
        [verb @ ("disable" | "enable"), kind, name] => {
            let kind = match *kind {
                "group" => crate::disabled::Kind::Group,
                "row" => crate::disabled::Kind::Row,
                "bundle" => crate::disabled::Kind::Bundle,
                other => return Err(format!("{verb} takes group, row or bundle, not {other}")),
            };
            Command::Admin(Admin::Disabled { kind, name: name.to_string(), off: *verb == "disable" })
        }
        ["disabled", "list"] => Command::Admin(Admin::DisabledList),
        ["endpoints", "import", file] => Command::Admin(Admin::EndpointsImport { file: file.to_string(), if_empty: false }),
        ["endpoints", "import", "--if-empty", file] => Command::Admin(Admin::EndpointsImport { file: file.to_string(), if_empty: true }),
        ["bundles", "set", file] => Command::Admin(Admin::BundlesSet { file: file.to_string() }),
        other => return Err(format!("not a command: {}", other.join(" "))),
    };
    Ok(Invocation { config, command })
}

pub fn main(args: &[String]) -> ExitCode {
    let invocation = match parse(args) {
        Ok(invocation) => invocation,
        Err(message) => {
            eprintln!("ai_router: {message}\n\n{USAGE}");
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
            eprintln!("ai_router: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_server(config: Config) -> Result<()> {
    // First thing of the server: what it holds in memory (the rows' keys) is
    // not to be read from `/proc` by another process of the same user.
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

fn when(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map_or_else(|| ms.to_string(), |time| time.format("%Y-%m-%d %H:%M:%SZ").to_string())
}

/// Run an admin command against the database of `config`. A new token is
/// written to `out` and nothing else is, so `TOKEN=$(ai_router token create …)`
/// holds only the token; what the admin should read goes to `err`.
pub fn execute(config: &Config, command: Admin, stdin: &mut dyn Read, out: &mut dyn Write, err: &mut dyn Write) -> Result<()> {
    let db = Db::open(&config.data_dir)?;
    match command {
        Admin::TokenCreate { name, policy } => {
            let policy = Policy::parse(&read_input(&policy, stdin)?)?;
            let (record, secret) = tokens::create(&db, &name, policy)?;
            writeln!(out, "{}", secret.expose())?;
            writeln!(err, "token {:?} made (id {}). The token is printed once, above; only its hash is kept.", record.name, record.id)?;
        }
        Admin::TokenSetPolicy { which, policy } => {
            let record = tokens::set_policy_of(&db, &which, Policy::parse(&read_input(&policy, stdin)?)?)?;
            writeln!(err, "token {:?} (id {}) has the policy it was given; the server reads it from the token's next request.", record.name, record.id)?;
        }
        Admin::TokenList => {
            writeln!(out, "{:<14}{:<24}{:<10}{:<22}SERVICES", "ID", "NAME", "STATE", "CREATED")?;
            for token in tokens::list(&db)? {
                let state = if token.revoked_at.is_some() {
                    "revoked"
                } else if token.disabled_at.is_some() {
                    "disabled"
                } else {
                    "live"
                };
                let services = token.policy.services.iter().map(|kind| kind.as_str()).collect::<Vec<_>>().join(",");
                writeln!(out, "{:<14}{:<24}{:<10}{:<22}{}", token.id, token.name, state, when(token.created_at), services)?;
            }
        }
        Admin::TokenRevoke { which } => {
            let record = tokens::revoke(&db, &which)?;
            writeln!(err, "token {:?} (id {}) revoked; the server refuses it from its next request.", record.name, record.id)?;
        }
        Admin::TokenDisabled { which, off } => {
            let record = tokens::set_disabled_of(&db, &which, off)?;
            let said = if off { "turned off; the server refuses it from its next request until it is enabled" } else { "turned on; its secret works again" };
            writeln!(err, "token {:?} (id {}) {said}.", record.name, record.id)?;
        }
        Admin::Disabled { kind, name, off } => {
            crate::disabled::set(&db, kind, &name, off)?;
            let said = if off { "turned off; it is given no new work from the next request" } else { "turned on" };
            writeln!(err, "{} {:?} {said}.", kind.as_str(), name.trim())?;
        }
        Admin::DisabledList => {
            let disabled = crate::disabled::load(&db)?;
            writeln!(out, "{:<8}NAME", "KIND")?;
            for (kind, names) in [("group", &disabled.groups), ("row", &disabled.rows), ("bundle", &disabled.bundles)] {
                for name in names {
                    writeln!(out, "{kind:<8}{name}")?;
                }
            }
        }
        Admin::EndpointsImport { file, if_empty } => {
            let rows = endpoints::parse(&read_input(&file, stdin)?)?;
            if if_empty {
                let have = endpoints::load(&db)?.len();
                if have > 0 {
                    writeln!(err, "the table has {have} rows; it is left as it is.")?;
                    return Ok(());
                }
            }
            let imported = endpoints::replace(&db, &rows)?;
            let per_service = imported.per_service.iter().map(|(service, count)| format!("{service} {count}")).collect::<Vec<_>>().join(", ");
            writeln!(err, "{} rows imported ({per_service}).", imported.rows)?;
            // A bundle names rows by id; one the table no longer has is left
            // out of the bundle when it is shown, and the admin is told.
            for (bundle, missing) in bundles::lost_members(&bundles::load(&db)?, &rows) {
                writeln!(err, "warning: bundle {bundle:?} names rows the table no longer has: {}", missing.join(", "))?;
            }
        }
        Admin::BundlesSet { file } => {
            let parsed = bundles::parse(&read_input(&file, stdin)?, &endpoints::load(&db)?)?;
            bundles::replace(&db, &parsed)?;
            writeln!(err, "{} bundles set.", parsed.len())?;
        }
    }
    Ok(())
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
        assert_eq!(one("token create --name chat --policy p.json").command, Command::Admin(Admin::TokenCreate { name: "chat".into(), policy: "p.json".into() }));
        assert_eq!(one("token create --policy - --name chat").command, Command::Admin(Admin::TokenCreate { name: "chat".into(), policy: "-".into() }));
        assert_eq!(one("token revoke abc").command, Command::Admin(Admin::TokenRevoke { which: "abc".into() }));
        assert_eq!(one("endpoints import -").command, Command::Admin(Admin::EndpointsImport { file: "-".into(), if_empty: false }));
        assert_eq!(one("endpoints import --if-empty t.json").command, Command::Admin(Admin::EndpointsImport { file: "t.json".into(), if_empty: true }));
        assert_eq!(one("bundles set b.json").command, Command::Admin(Admin::BundlesSet { file: "b.json".into() }));
        assert_eq!(one("token disable chat").command, Command::Admin(Admin::TokenDisabled { which: "chat".into(), off: true }));
        assert_eq!(one("token enable chat").command, Command::Admin(Admin::TokenDisabled { which: "chat".into(), off: false }));
        assert_eq!(one("disable group gpu1").command, Command::Admin(Admin::Disabled { kind: crate::disabled::Kind::Group, name: "gpu1".into(), off: true }));
        assert_eq!(one("enable bundle gemma").command, Command::Admin(Admin::Disabled { kind: crate::disabled::Kind::Bundle, name: "gemma".into(), off: false }));
        assert_eq!(one("disabled list").command, Command::Admin(Admin::DisabledList));
        assert_eq!(one("--help").command, Command::Help);
        assert_eq!(one("").command, Command::Help);
        for bad in ["disable server x", "disable row", "token disable", "nothing", "token create --name chat", "token create --policy p", "token create --name a --policy b --x y", "token revoke", "--config", "endpoints import a b"] {
            assert!(parse(&args(bad)).is_err(), "{bad} was taken");
        }
    }

    struct Cli {
        config: Config,
    }

    impl Cli {
        fn new() -> Self {
            Self { config: Config { listen: "127.0.0.1:0".parse().unwrap(), data_dir: crate::db::test_dir(), public_url: None, admin_ui_dir: None, hide_paths: Vec::new(), arbiter: Default::default(), files: Default::default(), upscale: Default::default(), search: Default::default(), groups: Default::default() } }
        }

        fn file(&self, name: &str, text: &str) -> String {
            let path = self.config.data_dir.join(name);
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
    }

    impl Drop for Cli {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.config.data_dir);
        }
    }

    /// The token goes alone to stdout, once; the list never shows it; what the
    /// file says is the token's policy; a revoked token is no longer live.
    #[test]
    fn a_token_is_made_listed_and_revoked() {
        let cli = Cli::new();
        let policy = cli.file("policy.json", r#"{"models": ["*"], "services": ["llm", "ocr"]}"#);
        let (outcome, out, err) = cli.run(Admin::TokenCreate { name: "chat".into(), policy });
        outcome.unwrap();
        let token = out.trim_end();
        assert!(token.starts_with("air_") && !token.contains(char::is_whitespace), "stdout is the token alone: {out:?}");
        assert!(err.contains("printed once") && !err.contains(token));

        let (_, listing, _) = cli.run(Admin::TokenList);
        assert!(listing.contains("chat") && listing.contains("live") && listing.contains("llm,ocr"), "{listing}");
        assert!(!listing.contains(token));

        let db = Db::open(&cli.config.data_dir).unwrap();
        let found = tokens::authenticate(&db, token).unwrap().unwrap();
        assert_eq!(found.name, "chat");
        drop(db);

        let (outcome, _, err) = cli.run(Admin::TokenRevoke { which: "chat".into() });
        outcome.unwrap();
        assert!(err.contains("revoked"));
        let (_, listing, _) = cli.run(Admin::TokenList);
        assert!(listing.contains("revoked"), "{listing}");
        let db = Db::open(&cli.config.data_dir).unwrap();
        assert!(tokens::authenticate(&db, token).unwrap().is_none());
        assert!(cli.run(Admin::TokenRevoke { which: "chat".into() }).0.is_err());
    }

    /// A token is turned off and on by its name and keeps its secret; a group, a
    /// row or a bundle is turned off and on, and listed while it is off.
    #[test]
    fn a_token_and_a_group_are_turned_off_and_on() {
        let cli = Cli::new();
        let policy = cli.file("policy.json", r#"{"models": ["*"], "services": ["llm"]}"#);
        let (_, out, _) = cli.run(Admin::TokenCreate { name: "chat".into(), policy });
        let token = out.trim_end().to_string();
        let (outcome, _, err) = cli.run(Admin::TokenDisabled { which: "chat".into(), off: true });
        outcome.unwrap();
        assert!(err.contains("turned off"), "{err}");
        assert!(cli.run(Admin::TokenList).1.contains("disabled"));
        assert!(tokens::authenticate(&Db::open(&cli.config.data_dir).unwrap(), &token).unwrap().is_none());
        cli.run(Admin::TokenDisabled { which: "chat".into(), off: false }).0.unwrap();
        assert!(tokens::authenticate(&Db::open(&cli.config.data_dir).unwrap(), &token).unwrap().is_some(), "the same secret works again");

        let table = cli.file("table.json", r#"[{"service": "ollama", "url": "http://127.0.0.1:11434", "group": "gpu1", "model": "gemma4", "id": "gemma"}]"#);
        cli.run(Admin::EndpointsImport { file: table, if_empty: false }).0.unwrap();
        assert!(cli.run(Admin::Disabled { kind: crate::disabled::Kind::Group, name: "gpu9".into(), off: true }).0.is_err(), "no such group");
        let (outcome, _, err) = cli.run(Admin::Disabled { kind: crate::disabled::Kind::Group, name: "gpu1".into(), off: true });
        outcome.unwrap();
        assert!(err.contains("group \"gpu1\" turned off"), "{err}");
        let (_, listing, _) = cli.run(Admin::DisabledList);
        assert!(listing.lines().any(|line| line.split_whitespace().collect::<Vec<_>>() == ["group", "gpu1"]), "{listing}");
        cli.run(Admin::Disabled { kind: crate::disabled::Kind::Group, name: "gpu1".into(), off: false }).0.unwrap();
        assert_eq!(cli.run(Admin::DisabledList).1.lines().count(), 1, "the heading alone");
    }

    /// A live token is given another policy by its name, and keeps its secret: the
    /// setup keeps the policy of the token it made as it says
    /// (`external_providers` was added to what that token has).
    #[test]
    fn a_live_token_is_given_another_policy_and_keeps_its_secret() {
        let cli = Cli::new();
        let first = cli.file("first.json", r#"{"models": ["*"], "services": ["llm"]}"#);
        let (_, out, _) = cli.run(Admin::TokenCreate { name: "chat".into(), policy: first });
        let token = out.trim_end().to_string();
        let second = cli.file("second.json", r#"{"models": ["*"], "services": ["llm"], "external_providers": true}"#);
        let (outcome, out, err) = cli.run(Admin::TokenSetPolicy { which: "chat".into(), policy: second });
        outcome.unwrap();
        assert!(out.is_empty() && err.contains("policy"), "nothing on stdout: {out:?}");
        let db = Db::open(&cli.config.data_dir).unwrap();
        let found = tokens::authenticate(&db, &token).unwrap().expect("the same secret");
        assert!(found.policy.external_providers);
        drop(db);
        let bad = cli.file("bad.json", r#"{"typo": 1}"#);
        assert!(cli.run(Admin::TokenSetPolicy { which: "chat".into(), policy: bad }).0.is_err(), "a policy that is not usable changes nothing");
        assert!(cli.run(Admin::TokenSetPolicy { which: "nobody".into(), policy: "-".into() }).0.is_err());
        assert_eq!(parse(&args("token set-policy chat --policy p.json")).unwrap().command, Command::Admin(Admin::TokenSetPolicy { which: "chat".into(), policy: "p.json".into() }));
    }

    #[test]
    fn a_policy_that_is_not_usable_makes_no_token_and_prints_none() {
        let cli = Cli::new();
        let policy = cli.file("policy.json", r#"{"services": ["llm"], "typo": 1}"#);
        let (outcome, out, _) = cli.run(Admin::TokenCreate { name: "chat".into(), policy });
        assert!(outcome.is_err() && out.is_empty());
        let (outcome, out, _) = cli.run_with(Admin::TokenCreate { name: "chat".into(), policy: "-".into() }, r#"{"services": ["llm"]}"#);
        outcome.unwrap();
        assert!(out.starts_with("air_"), "a policy may come from standard input");
        assert!(cli.run(Admin::TokenCreate { name: "x".into(), policy: "/nonexistent/policy.json".into() }).0.is_err());
    }

    #[test]
    fn the_table_and_the_bundles_are_imported_and_a_lost_row_is_said() {
        let cli = Cli::new();
        let table = cli.file(
            "table.json",
            r#"[{"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "group": "gpu1"},
                {"service": "openai", "url": "https://x.example.com/v1", "model": "gemma4", "id": "cloud", "group": "cloud"}]"#,
        );
        let (outcome, _, err) = cli.run(Admin::EndpointsImport { file: table.clone(), if_empty: false });
        outcome.unwrap();
        assert!(err.contains("2 rows imported") && err.contains("ollama 1") && err.contains("openai 1"), "{err}");

        let bundle = cli.file("bundles.json", r#"[{"id": "gemma4", "members": ["local", "cloud"]}]"#);
        let (outcome, _, err) = cli.run(Admin::BundlesSet { file: bundle });
        outcome.unwrap();
        assert!(err.contains("1 bundles set"));
        let bad = cli.file("bad.json", r#"[{"id": "x", "members": ["nobody"]}]"#);
        assert!(cli.run(Admin::BundlesSet { file: bad }).0.is_err());

        let smaller = cli.file("smaller.json", r#"[{"service": "ollama", "url": "http://127.0.0.1:11434", "model": "gemma4", "id": "local", "group": "gpu1"}]"#);
        let (outcome, _, err) = cli.run(Admin::EndpointsImport { file: smaller.clone(), if_empty: false });
        outcome.unwrap();
        assert!(err.contains("warning") && err.contains("gemma4") && err.contains("cloud"), "{err}");

        // The setup's first table is made once: a table that has rows is left as it is.
        let (outcome, _, err) = cli.run(Admin::EndpointsImport { file: table, if_empty: true });
        outcome.unwrap();
        assert!(err.contains("the table has 1 rows") && !err.contains("imported"), "{err}");
        let db = Db::open(&cli.config.data_dir).unwrap();
        assert_eq!(endpoints::load(&db).unwrap().len(), 1, "the 2-row table did not replace it");
        drop(db);
        let empty_cli = Cli::new();
        let (outcome, _, err) = empty_cli.run(Admin::EndpointsImport { file: smaller, if_empty: true });
        outcome.unwrap();
        assert!(err.contains("1 rows imported"), "an empty table takes the first one: {err}");
    }

    #[test]
    fn a_database_of_another_schema_stops_every_command() {
        let cli = Cli::new();
        {
            let conn = rusqlite::Connection::open(cli.config.data_dir.join("router.db")).unwrap();
            conn.execute_batch("CREATE TABLE tokens (id TEXT)").unwrap();
        }
        let (outcome, _, _) = cli.run(Admin::TokenList);
        assert!(matches!(outcome, Err(Error::SchemaMismatch { .. })));
    }
}
