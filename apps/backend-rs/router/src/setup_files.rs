//! What the setup writes for this crate (`async-setup.sh`, setup/container/92-ai-router.sh,
//! setup/host/65-ai-router.sh), read by the crate that reads it: the
//! configuration the setup renders is a file `Config` takes, the policy of the
//! token it makes for the RAG-System of the machine is one `Policy` takes, and
//! the first table is rows `endpoints::parse` takes (ai-router-setup-2026-11-01.md).

use crate::config::Config;
use crate::policy::Policy;
use rag_core::setup_script::{rendered_file, setup_sources};

fn config_of(extra: &str) -> Config {
    let text = rendered_file(extra, "/etc/rag-system/ai-router.toml");
    Config::parse(&text).unwrap_or_else(|error| panic!("the rendered configuration is not one the router takes ({error}):\n{text}"))
}

/// The defaults, an AI node that opens the router with its own groups and
/// tables, and the options of the table: each is a file `Config` reads, and
/// says what the setup meant.
#[test]
fn the_configuration_the_setup_renders_is_one_the_router_takes() {
    let config = config_of("");
    assert_eq!(config.listen.to_string(), "127.0.0.1:8700");
    assert_eq!(config.data_dir, std::path::Path::new("/var/lib/ai-router"));
    assert_eq!(config.public_url, None, "a router that is not opened has no public URL to say");
    assert!(config.admin_ui_dir.as_deref().is_some_and(|dir| dir.ends_with("ai-router-admin/current")));
    assert_eq!(config.upscale.tile_sizes, Some(vec![128, 96, 64]));
    assert!(config.upscale.helper.as_deref().is_some_and(|helper| helper.ends_with("release/ai_router_image")), "the picture child is beside the router");
    assert!(config.upscale.binary.is_some() && config.upscale.model_dir.is_some());
    assert_eq!(config.harness.searxng_url.as_deref(), Some("http://127.0.0.1:8080"), "the SearXNG of the machine, on a node with the support services");
    assert!(!config.turns.yt_dlp);
    // The RAG-System beside it: its data directory and the parent of its FUSE mount are not for the
    // router's converters and MCP servers to see (RS-4). An AI node has no RAG-System here.
    assert!(config.hide_paths.iter().any(|place| place == std::path::Path::new("/srv/rag-data")), "{:?}", config.hide_paths);
    assert!(config.hide_paths.iter().any(|place| place == std::path::Path::new("/mnt")), "the parent of /mnt/rag: {:?}", config.hide_paths);
    assert!(config_of("RAG_NODE_ROLE = \"ai\"\nINSTALL_BACKEND = \"false\"").hide_paths.is_empty(), "a node without the backend has nothing of it to hide");

    let node = config_of(
        "RAG_NODE_ROLE = \"ai\"\nAI_ROUTER_PUBLIC_URL = \"https://ai.example.com/\"\nAI_ROUTER_YT_DLP = \"true\"\nAI_ROUTER_LISTEN_PORT = \"8701\"\n\
         AI_ROUTER_EXTRA_TOML = \"\"\"\n[groups.gpu1]\nvram_mb = 12288\n[harness.mcp_servers.docs]\ncommand = \"/usr/local/bin/docs-mcp\"\n[arbiter]\nembedding_mb = 0\n\"\"\"",
    );
    assert_eq!(node.listen.to_string(), "127.0.0.1:8701");
    assert_eq!(node.public_url.as_deref(), Some("https://ai.example.com"), "the opened router says its URL");
    assert_eq!(node.harness.searxng_url, None, "an AI node has no SearXNG of its own");
    assert!(node.turns.yt_dlp);
    assert_eq!(node.groups["gpu1"].vram_mb, Some(12288));
    assert_eq!(node.arbiter.embedding_mb, 0);
    assert!(node.harness.mcp_servers.contains_key("docs"));
}

/// The extra text is merged over what the setup writes, table by table: a
/// table both have keeps the keys of each, and the extra text wins where they
/// say the same key (the setup's [harness] searxng_url and the extra text's
/// [harness] keys are one table); the values and the nested tables come through
/// the merge as they were written.
#[test]
fn the_extra_text_is_merged_over_the_tables_the_setup_writes() {
    let config = config_of(
        "AI_ROUTER_YT_DLP = \"true\"\nAI_ROUTER_EXTRA_TOML = \"\"\"\n[harness]\nsearxng_url = \"http://search.internal:8888\"\nmcp_timeout_seconds = 45\nmcp_roots = [\"/srv/shared\"]\n\
         [harness.mcp_servers.docs]\ncommand = \"/usr/local/bin/docs-mcp\"\nargs = [\"--stdio\", \"日本語\"]\n[harness.mcp_servers.docs.env]\nTOKEN_FILE = \"/etc/x\"\n\
         [turns]\nhttp_request = true\n[upscale]\nvram_mb = 2048\n\"\"\"",
    );
    assert_eq!(config.harness.searxng_url.as_deref(), Some("http://search.internal:8888"), "the extra text wins");
    assert_eq!(config.harness.mcp_timeout_seconds, 45);
    let docs = &config.harness.mcp_servers["docs"];
    assert_eq!(docs["args"], serde_json::json!(["--stdio", "日本語"]));
    assert_eq!(docs["env"]["TOKEN_FILE"], "/etc/x");
    assert!(config.turns.yt_dlp && config.turns.http_request, "the setup's key and the extra text's one are in the same table");
    assert_eq!(config.upscale.vram_mb, Some(2048));
    assert!(config.upscale.binary.is_some(), "what the setup wrote of [upscale] stays");
}

/// What the setup says when it is given `settings` (the lines of `[deploy]`) and cannot render: its
/// output, or `None` when it rendered.
fn render_refusal(name: &str, settings: &str) -> Option<String> {
    let dir = std::env::temp_dir().join(format!("ai-router-setup-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("bad.toml"), format!("[deploy]\nPUBLIC_BIND_ADDRESS = \"127.0.0.1\"\n{settings}\n")).unwrap();
    let setup = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../async-setup.sh");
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
    let said = render_refusal("toml", "AI_ROUTER_EXTRA_TOML = \"\"\"\n[turns\nyt_dlp = \n\"\"\"").expect("it stops");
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
    let config = config_of("AI_ROUTER_EXTRA_TOML = \"\"\"\nlisten = \"127.0.0.1:8700\"\n[turns]\nhttp_request = true\n\"\"\"");
    assert!(config.turns.http_request, "a key that is not the setup's is merged; the same value for a fixed key is no change");
}

/// The data directory may not be a place the converters need or one that holds one: `/var/lib` would
/// have its mode changed and could not be hidden (RS-15).
#[test]
fn the_data_directory_may_not_be_a_parent_of_what_the_converters_need() {
    for dir in ["/", "/var", "/var/lib", "/opt", "/usr/share/ai", "/var/lib/rag-convert", "/opt/rag-system/data"] {
        let said = render_refusal("dir", &format!("AI_ROUTER_DATA_DIR = \"{dir}\"")).unwrap_or_else(|| panic!("{dir} was taken"));
        assert!(said.contains("AI_ROUTER_DATA_DIR") && said.contains("変換用の子から隠せない場所"), "{dir}: {said}");
    }
    for dir in ["/var/lib/ai-router", "/srv/ai-router", "/data/ai/router"] {
        assert!(render_refusal("ok", &format!("AI_ROUTER_DATA_DIR = \"{dir}\"")).is_none(), "{dir} was refused");
    }
}

/// The token the setup makes for the RAG-System of this machine: a policy the
/// router takes, with every kind of service, and not the admin's.
#[test]
fn the_policy_of_the_rag_system_token_is_one_the_router_takes() {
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
    assert!(policy.skip_confirmation, "the chat of RAG-System skips confirmation as its setting says");
    let kinds: Vec<&str> = policy.services.iter().map(|kind| kind.as_str()).collect();
    for kind in ["llm", "embedding", "whisper", "ocr", "faces", "clip", "tts", "separation", "upscale", "image-gen", "music"] {
        assert!(kinds.contains(&kind), "{kind} in {kinds:?}");
    }
    assert!(policy.concurrency.batch > 0, "it asks for windows for its background work");
    for provider in ["builtin:agent", "builtin:media", "builtin:web", "builtin:generate", "builtin:code"] {
        assert_eq!(policy.tools.providers.get(provider), Some(&true), "the router's own tools of the turn are on for the app: {provider}");
    }
    assert!(!policy.tools.providers.contains_key("builtin:files"), "the files' tools are the app's own");
    // The admin's policy is the one in the setup's host steps.
    let tokens = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../setup/host/65-ai-router.sh")).unwrap();
    assert!(tokens.contains("printf '%s' '{\"admin\": true}'"));
    assert!(Policy::parse("{\"admin\": true}").expect("the admin's policy").admin);
}

/// No converter's uid sends anything out of the machine: yt-dlp keeps the host's network and is
/// held to the router's proxy by nothing but its own `--proxy`, so the kernel holds the uids to the
/// loopback (RS-5). The range is the pool `rag_core::converter` hands out.
#[test]
fn a_converters_uid_may_use_the_loopback_only() {
    use rag_core::converter::{CONVERTER_UID_BASE, CONVERTER_UID_COUNT};
    let rules = rendered_file("", "/etc/rag-system/loopback-guard/static.nft");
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
/// for the places it writes (RS-6). What it keeps was found by taking each away in rag-system-dev
/// and running a converter and an MCP server under it; this holds the unit to that list, and to what
/// it must not lose (the GPU's nodes, the cgroups it delegates).
#[test]
fn the_router_unit_keeps_only_what_its_children_need() {
    let unit = rendered_file("", "/etc/systemd/system/rag-ai-router.service");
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
    ] {
        assert!(unit.lines().any(|found| found == line), "{line} is not in the unit:\n{unit}");
    }
    let writable = unit.lines().find_map(|line| line.strip_prefix("ReadWritePaths=")).expect("what it writes in");
    for place in ["/var/lib/ai-router", "/var/lib/rag-convert", "/var/lib/rag-mcp", "/run"] {
        assert!(writable.split(' ').any(|path| path.trim_start_matches('-') == place), "{place} in {writable}");
    }
    // A place that is not there is not a reason for the unit not to start.
    assert!(writable.split(' ').filter(|path| path.starts_with('-')).count() >= 2, "{writable}");
    // What the upscaler and the delegated cgroups need.
    for line in ["PrivateDevices=yes", "ProtectControlGroups=yes", "ProtectProc=invisible", "RestrictNamespaces=yes"] {
        assert!(!unit.lines().any(|found| found == line), "{line} breaks a child of the router");
    }
}

/// The site that opens the router stops a body that is too large before the router reads it (RS-13).
#[test]
fn the_site_that_opens_the_router_limits_the_body() {
    let caddyfile = rendered_file("AI_ROUTER_PUBLIC = \"true\"", "/etc/caddy/Caddyfile");
    let site = caddyfile.split("# --- AI-Router").nth(1).expect("the router's site");
    let site = &site[..site.find("\n}\n").unwrap_or(site.len())];
    assert!(site.contains("request_body") && site.contains("max_size 2GB"), "{site}");
}

/// The token of the index workers (RS-12): a policy the router takes, for the models the indexing calls and nothing of the
/// router's tools or files, and not the chat's.
#[test]
fn the_policy_of_the_index_token_is_only_what_the_indexing_calls() {
    let script = setup_sources();
    let output = std::process::Command::new("bash").arg("-c").arg(format!("{}\nai_router_index_policy", function_text(&script, "ai_router_index_policy"))).output().unwrap();
    assert!(output.status.success());
    let policy = Policy::parse(&String::from_utf8(output.stdout).unwrap()).expect("the policy is one the router takes");
    let mut kinds: Vec<&str> = policy.services.iter().map(|kind| kind.as_str()).collect();
    kinds.sort_unstable();
    assert_eq!(kinds, ["clip", "embedding", "faces", "llm", "ocr", "whisper"], "no tts, separation, upscale, image generation or music");
    assert!(policy.tools.providers.is_empty() && policy.mcp_servers.is_empty(), "none of the router's tools");
    assert_eq!(policy.files_bytes, 0, "no room for files");
    assert!(!policy.skip_confirmation && !policy.admin && !policy.external_providers);
    // The tokens are made and kept as the app's is: a file each, in the setup's two places.
    let tokens = setup_sources();
    assert!(tokens.contains("ai_router_token_for_workers") && tokens.contains("AI_ROUTER_WORKER_TOKEN=\"$(ai_router_token_for_workers)\""));
}

/// Ollama's port has an owner table like the others': loaded by Ollama's own start (so it is in place before Ollama listens, and
/// no other uid takes the port while the unit is down); and no such table where there is no Ollama (RS-11).
#[test]
fn ollamas_port_has_an_owner_table_loaded_at_its_start() {
    let table = rendered_file("", "/etc/rag-system/loopback-guard/owner-ollama.nft");
    assert!(table.contains("table inet rag_own_ollama") && table.contains("tcp dport 11434") && table.contains("system.slice/ollama.service"), "{table}");
    assert!(table.contains("reject with tcp reset"), "{table}");
    let dropin = rendered_file("", "/etc/systemd/system/ollama.service.d/guard.conf");
    let loads: Vec<&str> = dropin.lines().filter(|line| line.starts_with("ExecStartPre=")).collect();
    assert!(loads.iter().any(|line| line.ends_with("/owner-ollama.nft")) && loads.iter().any(|line| line.ends_with("/ollama.nft")), "both tables are loaded at its start: {dropin}");
    // The unit that a table's file belongs to is Ollama's, so a change of the file restarts it.
    let script = setup_sources();
    assert!(script.contains("[[ \"$name\" == \"ollama\" ]]") && script.contains("printf '%s\\n' ollama"));
}

/// The first table the setup imports: what `endpoints::parse` takes, whatever
/// the key of the embedding server is.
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
    assert_eq!((embedding.api_key.as_deref(), embedding.model.as_deref()), (Some("sekrit"), Some("bge-m3")));
    assert!(rows.iter().any(|row| row.service == "ollama" && row.model.as_deref() == Some("gemma4:e4b")));
    assert!(rows.iter().all(|row| row.id.is_some()), "each row has an id once read");
}

/// The text of one function of the setup.
fn function_text(script: &str, name: &str) -> String {
    let from = script.find(&format!("\n{name}() {{\n")).unwrap_or_else(|| panic!("{name} is not in the setup"));
    let mut at = from + 1;
    let to = loop {
        at += script[at..].find("\n}\n").expect("its end") + 3;
        if !script[at..].starts_with("EOF\n") {
            break at;
        }
    };
    script[from..to].to_string()
}
