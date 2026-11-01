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

/// A text that is not TOML stops the setup, rather than the unit's first start.
#[test]
fn an_extra_text_that_is_not_toml_stops_the_setup() {
    let dir = std::env::temp_dir().join(format!("ai-router-setup-bad-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("bad.toml"), "[deploy]\nPUBLIC_BIND_ADDRESS = \"127.0.0.1\"\nAI_ROUTER_EXTRA_TOML = \"\"\"\n[turns\nyt_dlp = \n\"\"\"\n").unwrap();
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
    assert!(!output.status.success() && said.contains("ai-router.toml が TOML になりません"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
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
