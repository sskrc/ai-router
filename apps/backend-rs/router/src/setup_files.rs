//! What the setup writes for this crate (`ai-router-setup.sh`, setup/container/92-ai-router.sh,
//! setup/host/65-tokens.sh), read by the crate that reads it: the configuration the setup renders
//! is a file `Config` takes, the policies of the tokens it makes for a calling app are ones `Policy`
//! takes, and the first table is rows `endpoints::parse` takes.

use crate::config::Config;
use crate::policy::Policy;
use ai_router_core::setup_script::{rendered_file, setup_sources};

fn config_of(extra: &str) -> Config {
    let text = rendered_file(extra, "/etc/ai-router/ai-router.toml");
    Config::parse(&text).unwrap_or_else(|error| panic!("the rendered configuration is not one the router takes ({error}):\n{text}"))
}

/// The defaults, and a node that has its own groups and tables, and the options of the table: each
/// is a file `Config` reads, and says what the setup meant.
#[test]
fn the_configuration_the_setup_renders_is_one_the_router_takes() {
    let config = config_of("");
    assert_eq!(config.listen.to_string(), "127.0.0.1:8700");
    assert_eq!(config.data_dir, std::path::Path::new("/srv/ai-data/router"));
    assert_eq!(config.public_url.as_deref(), Some("http://127.0.0.1:28090"), "the router is opened, and says its URL");
    assert!(config.admin_ui_dir.as_deref().is_some_and(|dir| dir.ends_with("ai-router-admin/current")));
    assert_eq!(config.upscale.tile_sizes, Some(vec![128, 96, 64]));
    assert!(config.upscale.helper.as_deref().is_some_and(|helper| helper.ends_with("release/ai_router_image")), "the picture child is beside the router");
    assert!(config.upscale.binary.is_some() && config.upscale.model_dir.is_some());
    // The setup's own SearXNG, on the loopback.
    assert_eq!(config.search.searxng_url.as_deref(), Some("http://127.0.0.1:8790"), "the Web search is this machine's SearXNG");
    assert!(config.hide_paths.is_empty(), "the data directory hides itself; the rest is the operator's: {:?}", config.hide_paths);

    let node = config_of(
        "AI_ROUTER_PUBLIC_URL = \"https://ai.example.com/\"\nAI_ROUTER_LISTEN_PORT = \"8701\"\nAI_ROUTER_SEARXNG_URL = \"http://search.internal:8888\"\n\
         AI_ROUTER_EXTRA_TOML = \"\"\"\n[groups.gpu1]\nvram_mb = 12288\n[arbiter]\nembedding_mb = 0\n\"\"\"",
    );
    assert_eq!(node.listen.to_string(), "127.0.0.1:8701");
    assert_eq!(node.public_url.as_deref(), Some("https://ai.example.com"), "the opened router says its URL");
    assert_eq!(node.search.searxng_url.as_deref(), Some("http://search.internal:8888"), "the operator's SearXNG");
    assert_eq!(node.groups["gpu1"].vram_mb, Some(12288));
    assert_eq!(node.arbiter.embedding_mb, 0);

    // The switch off: no Web search, and `capabilities` says `search` is unavailable.
    let off = config_of("INSTALL_SEARXNG = false");
    assert_eq!(off.search.searxng_url, None);
    // Another port for this machine's SearXNG.
    assert_eq!(config_of("SEARXNG_PORT = \"8791\"").search.searxng_url.as_deref(), Some("http://127.0.0.1:8791"));
}

/// The Web search's settings that cannot be: the operator's SearXNG and this machine's at once, a URL
/// the router would refuse at its start, a port that is another's.
#[test]
fn impossible_web_search_settings_stop_the_setup() {
    let both = render_refusal("sx-both", "AI_ROUTER_SEARXNG_URL = \"http://search.internal:8888\"\nINSTALL_SEARXNG = true").expect("it stops");
    assert!(both.contains("INSTALL_SEARXNG = true は一緒に書けません"), "{both}");
    for (name, url) in [("sx-scheme", "ftp://search.internal"), ("sx-query", "http://search.internal/?q=1"), ("sx-bare", "search.internal:8888")] {
        assert!(render_refusal(name, &format!("AI_ROUTER_SEARXNG_URL = \"{url}\"")).is_some(), "{url} was taken");
    }
    for (name, port) in [("sx-listen", "8700"), ("sx-proxy", "18403"), ("sx-ollama", "11434"), ("sx-service", "8601"), ("sx-zero", "0")] {
        let said = render_refusal(name, &format!("SEARXNG_PORT = \"{port}\"")).unwrap_or_else(|| panic!("{port} was taken"));
        assert!(said.contains("SEARXNG_PORT"), "{port}: {said}");
    }
    assert!(render_refusal("sx-off", "AI_ROUTER_SEARXNG_URL = \"http://search.internal:8888\"\nINSTALL_SEARXNG = false").is_none());
    // The embedding service's port is the list's, and no setting moves it.
    let embedding = ai_router_core::ai_services::port("embedding").unwrap().to_string();
    assert!(render_refusal("sx-embedding", &format!("SEARXNG_PORT = \"{embedding}\"")).is_some_and(|said| said.contains("SEARXNG_PORT")));
}

/// The extra text is merged over what the setup writes, table by table: a
/// table both have keeps the keys of each, and the extra text wins where they
/// say the same key (the setup's [search] searxng_url and the extra text's
/// [search] keys are one table); the values come through the merge as they were
/// written.
#[test]
fn the_extra_text_is_merged_over_the_tables_the_setup_writes() {
    let config = config_of(
        "AI_ROUTER_SEARXNG_URL = \"http://search.local:8080\"\nAI_ROUTER_EXTRA_TOML = \"\"\"\n[search]\nsearxng_url = \"http://search.internal:8888\"\ntimeout_seconds = 45\n\
         [upscale]\nvram_mb = 2048\ntile_sizes = [64]\n\"\"\"",
    );
    assert_eq!(config.search.searxng_url.as_deref(), Some("http://search.internal:8888"), "the extra text wins");
    assert_eq!(config.search.timeout_seconds, 45, "the setup's key and the extra text's one are in the same table");
    assert_eq!(config.upscale.vram_mb, Some(2048));
    assert_eq!(config.upscale.tile_sizes, Some(vec![64]), "the extra text's list replaces the setup's");
    assert!(config.upscale.binary.is_some(), "what the setup wrote of [upscale] stays");
}

/// A table of the chat's host (`[turns]`, `[harness]`) is not one the router takes any more, and the setup
/// says so where it renders the file, with the words of where the settings went, not at the unit's first
/// start (chat-product-split-2026-11-07.md A1). The router's own parser refuses it too
/// (`chat_removed::the_configuration_refuses_the_chats_tables`).
#[test]
fn an_extra_text_with_a_table_of_the_chats_host_stops_the_setup() {
    for (name, table) in [("turns", "[turns]\nhttp_request = true"), ("harness", "[harness]\nweb_search = false"), ("mcp", "[harness.mcp_servers.docs]\ncommand = \"/usr/local/bin/docs-mcp\""), ("turns-yt", "[turns]\nyt_dlp = true")] {
        let said = render_refusal(&format!("chat-{name}"), &format!("AI_ROUTER_EXTRA_TOML = \"\"\"\n{table}\n\"\"\"")).unwrap_or_else(|| panic!("{table} was taken"));
        let wanted = if table.starts_with("[turns]") { "[turns]" } else { "[harness]" };
        assert!(said.contains(&format!("AI_ROUTER_EXTRA_TOML の {wanted} は、AI-Router にはもうありません")) && said.contains("sskrc/ai-chat"), "{table}: {said}");
    }
    // The tables the router has are still taken.
    assert!(render_refusal("chat-ok", "AI_ROUTER_EXTRA_TOML = \"\"\"\n[arbiter]\nembedding_mb = 0\n\"\"\"").is_none());
}

/// What the setup says when it is given `settings` (the lines of `[deploy]`) and cannot render: its
/// output, or `None` when it rendered.
fn render_refusal(name: &str, settings: &str) -> Option<String> {
    let dir = std::env::temp_dir().join(format!("ai-router-setup-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("bad.toml"), format!("[deploy]\nPUBLIC_BIND_ADDRESS = \"127.0.0.1\"\n{settings}\n")).unwrap();
    let setup = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../ai-router-setup.sh");
    let output = std::process::Command::new("bash")
        .arg(&setup)
        .arg("render")
        .arg(dir.join("out"))
        .arg("bad.toml")
        .current_dir(&dir)
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("HOME", &dir)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout).to_string() + &String::from_utf8_lossy(&output.stderr);
    let _ = std::fs::remove_dir_all(&dir);
    (!output.status.success()).then_some(said)
}

/// A text that is not TOML stops the setup, rather than the unit's first start.
#[test]
fn an_extra_text_that_is_not_toml_stops_the_setup() {
    let said = render_refusal("toml", "AI_ROUTER_EXTRA_TOML = \"\"\"\n[search\ntimeout_seconds = \n\"\"\"").expect("it stops");
    assert!(said.contains("ai-router.toml が TOML になりません"), "{said}");
}

/// Where the router listens and keeps its data are the setup's, which it checks: an extra text that
/// writes them again would be outside those checks (RS-14). The rest of the extra text is still merged.
#[test]
fn an_extra_text_cannot_move_the_listener_or_the_data() {
    for (name, extra) in [("listen", "listen = \"0.0.0.0:8700\""), ("data", "data_dir = \"/\""), ("data2", "data_dir = \"/var/lib/ai-router-other\"")] {
        let said = render_refusal(name, &format!("AI_ROUTER_EXTRA_TOML = \"\"\"\n{extra}\n\"\"\"")).unwrap_or_else(|| panic!("{extra} was taken"));
        assert!(said.contains("AI_ROUTER_EXTRA_TOML は") && said.contains("書き換えられません"), "{extra}: {said}");
    }
    let config = config_of("AI_ROUTER_EXTRA_TOML = \"\"\"\nlisten = \"127.0.0.1:8700\"\n[search]\ntimeout_seconds = 7\n\"\"\"");
    assert_eq!(config.search.timeout_seconds, 7, "a key that is not the setup's is merged; the same value for a fixed key is no change");
}

/// The data directory may not be a place the converters need or one that holds one: `/var/lib` would
/// have its mode changed and could not be hidden (RS-15).
#[test]
fn the_data_directory_may_not_be_a_parent_of_what_the_converters_need() {
    for dir in ["/", "/var", "/var/lib", "/opt", "/usr/share/ai", "/var/lib/ai-convert", "/opt/ai-router/data"] {
        let said = render_refusal("dir", &format!("AI_ROUTER_DATA_DIR = \"{dir}\"")).unwrap_or_else(|| panic!("{dir} was taken"));
        assert!(said.contains("AI_ROUTER_DATA_DIR") && said.contains("変換用の子から隠せない場所"), "{dir}: {said}");
    }
    for dir in ["/var/lib/ai-router", "/srv/ai-router", "/data/ai/router"] {
        assert!(render_refusal("ok", &format!("AI_ROUTER_DATA_DIR = \"{dir}\"")).is_none(), "{dir} was refused");
    }
}

/// The token of type `app` the setup makes for an app: a policy the router takes, with every kind of
/// service, and not the admin's.
#[test]
fn the_policy_of_the_app_token_is_one_the_router_takes() {
    let script = setup_sources();
    assert!(script.contains("\nai_router_app_policy() {\n"));
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy/ai-services.json");
    let output = std::process::Command::new("bash")
        .arg("-c")
        .arg(format!("AI_SERVICES_MANIFEST={}\n{}\nai_router_app_policy", manifest.display(), function_text(&script, "ai_router_app_policy")))
        .output()
        .unwrap();
    assert!(output.status.success());
    let policy = Policy::parse(&String::from_utf8(output.stdout).unwrap()).expect("the policy is one the router takes");
    assert!(!policy.admin, "the app's token is not the admin's");
    // Its room for files is no more than half of the router's whole store, so that it cannot fill it alone (RS-7).
    let total = crate::config::FilesConfig::default().total_bytes();
    assert!(policy.files_bytes > 0 && policy.files_bytes * 2 <= total, "{} of {total}", policy.files_bytes);
    let kinds: Vec<&str> = policy.services.iter().map(|kind| kind.as_str()).collect();
    for kind in ["llm", "embedding", "whisper", "ocr", "faces", "clip", "tts", "separation", "upscale", "image-gen", "video-gen", "mesh-gen", "music", "search"] {
        assert!(kinds.contains(&kind), "{kind} in {kinds:?}");
    }
    assert!(policy.concurrency.batch > 0, "it asks for windows for its background work");
    // The admin's policy is the one in the setup's host steps.
    let tokens = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../setup/host/65-tokens.sh")).unwrap();
    assert!(tokens.contains("printf '%s' '{\"admin\": true}'"));
    assert!(Policy::parse("{\"admin\": true}").expect("the admin's policy").admin);
}

/// No converter's uid sends anything out of the machine: a converter has an empty network of its
/// own and none keeps the host's (yt-dlp, the one that did, went with the chat), and where that
/// namespace cannot be made the kernel still holds the uids to the loopback (RS-5). The range is
/// the pool `ai_router_core::converter` hands out.
#[test]
fn a_converters_uid_may_use_the_loopback_only() {
    use ai_router_core::converter::{CONVERTER_UID_BASE, CONVERTER_UID_COUNT};
    let rules = rendered_file("", "/etc/ai-router/loopback-guard/static.nft");
    let (first, last) = (CONVERTER_UID_BASE, CONVERTER_UID_BASE + CONVERTER_UID_COUNT - 1);
    let rule = format!("meta skuid {first}-{last} oifname != \"lo\" drop");
    assert!(rules.contains(&rule), "{rule} is not in the rules:\n{rules}");
    // It is in the output chain, where a packet's uid is known.
    let output = rules.split("chain output {").nth(1).and_then(|rest| rest.split("\n  }").next()).expect("the output chain");
    assert!(output.contains(&rule));
}

/// The unit of the router is not left with what it never uses: a root process that faces the network
/// and reads what strangers send keeps the capabilities and the system calls its children need, the
/// kernel's tunables, modules and clock are not its to change, and the file system is read-only but
/// for the places it writes (RS-6). What it keeps was found by taking each away under a dev container
/// and running a converter under it; this holds the unit to that list, and to what it must not lose
/// (the GPU's nodes, the cgroups it delegates).
#[test]
fn the_router_unit_keeps_only_what_its_children_need() {
    let unit = rendered_file("", "/etc/systemd/system/ai-router.service");
    for line in [
        "NoNewPrivileges=yes",
        "ProtectSystem=strict",
        "ProtectHome=yes",
        "PrivateTmp=yes",
        "ProtectKernelTunables=yes",
        "ProtectKernelModules=yes",
        "ProtectKernelLogs=yes",
        "ProtectClock=yes",
        "LockPersonality=yes",
        "RestrictSUIDSGID=yes",
        "SystemCallFilter=@system-service @mount @sandbox",
        "CapabilityBoundingSet=CAP_CHOWN CAP_DAC_OVERRIDE CAP_FOWNER CAP_KILL CAP_SETGID CAP_SETUID CAP_SYS_ADMIN",
        "Delegate=yes",
        "UMask=0077",
        "Requires=ai-loopback-guard.service",
    ] {
        assert!(unit.lines().any(|found| found == line), "{line} is not in the unit:\n{unit}");
    }
    assert!(unit.contains("ExecStartPre=+/usr/sbin/nft -f /etc/ai-router/loopback-guard/owner-router.nft\n"), "{unit}");
    let writable = unit.lines().find_map(|line| line.strip_prefix("ReadWritePaths=")).expect("what it writes in");
    // The data directory, the converters' workspaces and the converters' uid claims: and not the
    // whole of `/run`, where the services' sockets are, nor the MCP servers' home (the chat's).
    for place in ["/srv/ai-data/router", "/var/lib/ai-convert", "/run/ai-router"] {
        assert!(writable.split(' ').any(|path| path.trim_start_matches('-') == place), "{place} in {writable}");
    }
    assert_eq!(writable.split(' ').count(), 3, "{writable}");
    // `ProtectSystem=strict` leaves `/run` writable, so a place that is not read-only is the
    // line of its own that makes it so: with the one exception above.
    assert!(unit.lines().any(|found| found == "ReadOnlyPaths=/run"), "/run is writable in the unit:\n{unit}");
    assert!(!unit.contains("mcp"), "the unit names no MCP place:\n{unit}");
    // A place that is not there yet (the workspaces, made by the setup) is not a reason for the
    // unit not to start; `/run/ai-router` is made by tmpfiles at every boot, and its absence is a
    // setup that did not finish, which the unit says by not starting.
    assert!(writable.split(' ').any(|path| path == "-/var/lib/ai-convert"), "{writable}");
    assert!(writable.split(' ').any(|path| path == "/run/ai-router"), "{writable}");
    // What the upscaler and the delegated cgroups need.
    for line in ["PrivateDevices=yes", "ProtectControlGroups=yes", "ProtectProc=invisible", "RestrictNamespaces=yes"] {
        assert!(!unit.lines().any(|found| found == line), "{line} breaks a child of the router");
    }
}

/// A run of the converter broker (the Whisper service's ffmpeg) is as closed as the converters the
/// router starts itself: no network but AF_UNIX, and the sockets of the machine's services are
/// among the ones a unix socket reaches by its path, so `/run` is an empty read-only tmpfs in it,
/// like the one `converter_sandbox::MountPlan` makes for the others; its memory is capped with no
/// swap beside the cap (chat-product-split-a3-2026-11-15.md).
#[test]
fn a_run_of_the_converter_broker_has_no_run_and_no_swap() {
    let unit = rendered_file("", "/etc/systemd/system/ai-convert@.service");
    for line in ["PrivateNetwork=yes", "RestrictAddressFamilies=AF_UNIX", "PrivateDevices=yes", "PrivateTmp=yes", "TemporaryFileSystem=/run:ro", "MemoryMax=8G", "MemorySwapMax=0", "TasksMax=2048"] {
        assert!(unit.lines().any(|found| found == line), "{line} is not in the unit:\n{unit}");
    }
    // The data directory is covered the same way, by a line of its own: neither replaces the other.
    assert!(unit.lines().filter(|line| line.starts_with("TemporaryFileSystem=")).count() == 2, "{unit}");
}

/// The site that opens the router stops a body that is too large before the router reads it (RS-13).
#[test]
fn the_site_that_opens_the_router_limits_the_body() {
    let caddyfile = rendered_file("", "/etc/caddy/Caddyfile");
    let site = caddyfile.split("# --- AI-Router").nth(1).expect("the router's site");
    let site = &site[..site.find("\n}\n").unwrap_or(site.len())];
    assert!(site.contains("request_body") && site.contains("max_size 2GB"), "{site}");
}

/// The token of an app's index workers, type `index` (RS-12): a policy the router takes, for the models the indexing calls and no
/// room for files, and not the chat's.
#[test]
fn the_policy_of_the_index_token_is_only_what_the_indexing_calls() {
    let script = setup_sources();
    let output = std::process::Command::new("bash").arg("-c").arg(format!("{}\nai_router_index_policy", function_text(&script, "ai_router_index_policy"))).output().unwrap();
    assert!(output.status.success());
    let policy = Policy::parse(&String::from_utf8(output.stdout).unwrap()).expect("the policy is one the router takes");
    let mut kinds: Vec<&str> = policy.services.iter().map(|kind| kind.as_str()).collect();
    kinds.sort_unstable();
    assert_eq!(kinds, ["clip", "embedding", "faces", "llm", "ocr", "whisper"], "no tts, separation, upscale, image generation or music");
    assert_eq!(policy.files_bytes, 0, "no room for files");
    assert!(!policy.admin && !policy.external_providers);
    // The type `index` of an app's token (AI_ROUTER_APP_TOKENS) takes this policy.
    assert!(script.contains("index) ai_router_index_policy ;;"));
}

/// Ollama's port has an owner table like the others': loaded by Ollama's own start (so it is in place before Ollama listens, and
/// no other uid takes the port while the unit is down); and no such table where there is no Ollama (RS-11).
#[test]
fn ollamas_port_has_an_owner_table_loaded_at_its_start() {
    let table = rendered_file("", "/etc/ai-router/loopback-guard/owner-ollama.nft");
    assert!(table.contains("table inet ai_own_ollama") && table.contains("tcp dport 11434") && table.contains("system.slice/ollama.service"), "{table}");
    assert!(table.contains("reject with tcp reset"), "{table}");
    let dropin = rendered_file("", "/etc/systemd/system/ollama.service.d/guard.conf");
    let loads: Vec<&str> = dropin.lines().filter(|line| line.starts_with("ExecStartPre=")).collect();
    assert!(loads.iter().any(|line| line.ends_with("/owner-ollama.nft")) && loads.iter().any(|line| line.ends_with("/ollama.nft")), "both tables are loaded at its start: {dropin}");
    // The unit that a table's file belongs to is Ollama's, so a change of the file restarts it.
    let script = setup_sources();
    assert!(script.contains("[[ \"$name\" == \"ollama\" ]]") && script.contains("printf '%s\\n' ollama"));
}

/// The first table the setup imports: what `endpoints::parse` takes. No row has a
/// key, whatever an earlier setup's environment holds (the embedding service takes
/// none).
#[test]
fn the_first_table_the_setup_makes_is_one_the_router_takes() {
    let script = setup_sources();
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy/ai-services.json");
    let functions = ["ai_services", "ai_service_installed", "installed_ai_services", "ai_router_default_endpoints"].map(|name| function_text(&script, name)).concat();
    let run = |prelude: &str| {
        let output = std::process::Command::new("bash")
            .arg("-c")
            .arg(format!("set -u\nAI_SERVICES_MANIFEST={}\n{prelude}\n{functions}\nai_router_default_endpoints", manifest.display()))
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap()
    };
    let rows = crate::endpoints::parse(&run("AI_ROUTER_EMBEDDING_KEY=sekrit; export AI_ROUTER_EMBEDDING_KEY")).expect("the table is one the router takes");
    let embedding = rows.iter().find(|row| row.service == "embedding").expect("the embedding row");
    assert_eq!((embedding.api_key.as_deref(), embedding.model.as_deref()), (None, Some("bge-m3")));
    assert!(rows.iter().all(|row| row.api_key.is_none()), "no row of the setup's has a key");
    assert!(rows.iter().any(|row| row.service == "ollama" && row.model.as_deref() == Some("gemma4:e4b")));
    assert!(rows.iter().all(|row| row.id.is_some()), "each row has an id once read");
}

/// The text of one function of the setup.
fn function_text(script: &str, name: &str) -> String {
    let from = script.find(&format!("\n{name}() {{\n")).unwrap_or_else(|| panic!("{name} is not in the setup"));
    let mut at = from + 1;
    let to = loop {
        at += script[at..].find("\n}\n").expect("its end") + 3;
        if !script[at..].starts_with("EOF\n") && !script[at..].starts_with("EOT\n") {
            break at;
        }
    };
    script[from..to].to_string()
}
