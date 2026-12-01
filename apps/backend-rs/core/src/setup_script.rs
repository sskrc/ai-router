//! Guards of the setup script: tests that read ai-router-setup.sh and the files
//! it runs (setup/), and hold them to what the security reviews decided.
//! The configuration the installer writes for AI-Router is held to what the
//! router reads in `ai-router`'s `setup_files`.

/// The setup's shell, as one text: ai-router-setup.sh and every file of setup/
/// (the libraries, the host's steps, the container's installer), each directory
/// in the order of its names. Tests read a function or a line wherever the
/// split put it.
#[cfg(any(test, feature = "test-support"))]
pub fn setup_sources() -> String {
    let root = std::path::Path::new(crate::source_scan::BACKEND_DIR).join("../..");
    let mut text = std::fs::read_to_string(root.join("ai-router-setup.sh")).expect("ai-router-setup.sh");
    for dir in ["setup/lib", "setup/host", "setup/container"] {
        let mut files: Vec<_> = std::fs::read_dir(root.join(dir))
            .unwrap_or_else(|error| panic!("{dir}: {error}"))
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "sh"))
            .collect();
        files.sort();
        for file in files {
            text.push('\n');
            text.push_str(&std::fs::read_to_string(&file).unwrap());
        }
    }
    text.push('\n');
    text.push_str(&std::fs::read_to_string(root.join("setup/bundle-container.sh")).unwrap());
    text
}

/// What `./ai-router-setup.sh render` writes for a node that listens on the
/// loopback, with the TOML lines of `extra` on top (a line `--dev` renders the
/// dev mode): the directory the files are under. Each set of settings is
/// rendered once in a test run. The tests read what the setup writes, rather
/// than the shell that writes it.
#[cfg(any(test, feature = "test-support"))]
pub fn rendered(extra: &str) -> std::path::PathBuf {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static RENDERS: OnceLock<Mutex<HashMap<String, std::path::PathBuf>>> = OnceLock::new();
    let mut renders = RENDERS.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(root) = renders.get(extra) {
        return root.clone();
    }
    let dir = std::env::temp_dir().join(format!("ai-router-setup-render-{}-{}", std::process::id(), renders.len()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dev = extra.lines().any(|line| line.trim() == "--dev");
    let settings: Vec<&str> = extra.lines().filter(|line| line.trim() != "--dev").collect();
    std::fs::write(
        dir.join("render-test.toml"),
        format!("[deploy]\nPUBLIC_BIND_ADDRESS = \"127.0.0.1\"\n{}\n", settings.join("\n")),
    )
    .unwrap();
    let mut command = std::process::Command::new("bash");
    command.arg(std::path::Path::new(crate::source_scan::BACKEND_DIR).join("../../ai-router-setup.sh")).arg("render").arg(dir.join("out"));
    if dev {
        command.arg("--dev");
    }
    let output = command
        .arg("render-test.toml")
        .current_dir(&dir)
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("HOME", &dir)
        .env("LANG", "C.UTF-8")
        .output()
        .expect("bash");
    assert!(
        output.status.success(),
        "render failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let root = dir.join("out");
    renders.insert(extra.to_string(), root.clone());
    root
}

/// One file of a render (see `rendered`), by its path in the container.
#[cfg(any(test, feature = "test-support"))]
pub fn rendered_file(extra: &str, path: &str) -> String {
    let file = rendered(extra).join(path.trim_start_matches('/'));
    std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{path} was not rendered: {error}"))
}

#[cfg(test)]
mod tests {
    use super::{rendered, rendered_file};

    fn repo_file(relative: &str) -> String {
        let path = std::path::Path::new(crate::source_scan::BACKEND_DIR).join(relative);
        std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    /// The text of one function of the setup (from `name() {` to the `}` in
    /// column 0 that is not the end of a heredoc's text, as in an nft table).
    fn setup_function_text(name: &str) -> String {
        let script = super::setup_sources();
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

    /// Runs functions of the setup in bash after `prelude` (stubs, variables)
    /// and gives (succeeded, stdout, stderr) of `call`.
    fn run_setup_functions(names: &[&str], prelude: &str, call: &str) -> (bool, String, String) {
        let functions: String = names.iter().map(|name| setup_function_text(name)).collect();
        let output = std::process::Command::new("bash")
            .arg("-c")
            .arg(format!("set -u\n{prelude}\n{functions}\n{call}\n"))
            .output()
            .unwrap();
        (
            output.status.success(),
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    }

    /// A file the setup writes a secret into (a key, a token) is made private
    /// before the secret goes in: `cat >file <<EOF` under root's umask makes a
    /// new file 0644, readable until a chmod after it (security-review-2026-10-07.md
    /// SC-74). Every file goes through emit_file, which sets the mode before
    /// anything is in it; the render holds the stand-in secrets
    /// ("rendered-<name>"), so the files that carry one are known.
    #[test]
    fn a_setup_file_holding_a_secret_is_made_private_before_it_is_written() {
        use std::os::unix::fs::PermissionsExt;
        let root = rendered("");
        let mut files = vec![root.clone()];
        let mut secret_files = Vec::new();
        while let Some(path) = files.pop() {
            if path.is_dir() {
                files.extend(std::fs::read_dir(&path).unwrap().map(|entry| entry.unwrap().path()));
            } else if std::fs::read_to_string(&path).unwrap_or_default().contains("rendered-") {
                let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode & 0o007, 0, "{} holds a secret and is {mode:o}", path.display());
                secret_files.push(path.strip_prefix(&root).unwrap().to_string_lossy().into_owned());
            }
        }
        secret_files.sort();
        assert_eq!(
            secret_files,
            ["etc/ai-router/searxng/config/settings.yml"],
            "SearXNG's secret_key is the setup's only secret: the embedding service takes no key (embedding-not-resident-e4-2026-11-15.md)"
        );
        // The configuration (what render_config writes) goes through emit_file,
        // not a redirection to its path.
        let script = super::setup_sources();
        let redirect = regex::Regex::new(r#"(cat|printf|echo)[^\n|]*>\s*"?/etc/(ai-router|systemd|caddy|tmpfiles\.d|ImageMagick)"#).unwrap();
        let found: Vec<&str> = script.lines().filter(|line| redirect.is_match(line)).collect();
        assert!(found.is_empty(), "{found:#?}");
    }

    /// The installer carries the values of setup/constants.json: the names
    /// the router reads (the converters' user and workspaces, the GPU
    /// inventory's file) are the names the setup makes
    /// users, directories and units with, since both take them from the file.
    #[test]
    fn the_installer_carries_the_constants() {
        let constants = crate::setup_constants::get();
        let script = super::setup_sources();
        let bundle = repo_file("../../setup/bundle-container.sh");
        assert!(bundle.contains("setup_constant_lines \"$here/constants.json\""), "{bundle}");
        let ai_main = repo_file("../../ai-router-setup.sh");
        assert!(ai_main.contains("eval \"$(setup_constant_lines \"$SCRIPT_DIR/setup/constants.json\")\""));
        // A definition in the shell would shadow the file's value.
        for name in ["AI_ROUTER_CONVERT_USER", "AI_ROUTER_CONVERT_WORKSPACES", "AI_ROUTER_CONVERT_SOCKET", "AI_ROUTER_CONVERT_CLIENTS_GROUP", "CADDY_PROXY_PORT_AI", "AI_ROUTER_GPU_FILE"] {
            assert!(!script.lines().any(|line| line.starts_with(&format!("{name}="))), "{name} is defined in the shell");
            assert!(script.contains(&format!("${name}")) || script.contains(&format!("${{{name}")), "{name} is not used by the setup");
        }
        // The unit of the broker is made with its names.
        let socket = rendered_file("", "/etc/systemd/system/ai-convert.socket");
        assert!(socket.contains(&format!("ListenStream={}\n", constants.converter_socket)), "{socket}");
        assert!(socket.contains(&format!("SocketGroup={}\n", constants.converter_clients_group)), "{socket}");
        let router = rendered_file("", "/etc/systemd/system/ai-router.service");
        assert!(router.contains(&constants.converter_workspaces), "{router}");
    }

    /// Ollama runs in the AI units' sandbox (security-review-2026-10-07.md SC-25):
    /// its home and the models are what it writes, and the data directory is
    /// hidden.
    #[test]
    fn ollama_runs_in_the_ai_units_sandbox() {
        let script = super::setup_sources();
        let sandbox = rendered_file("", "/etc/systemd/system/ollama.service.d/sandbox.conf");
        assert!(sandbox.starts_with("[Service]\n"), "{sandbox}");
        for line in ["\nProtectSystem=strict\n", "\nNoNewPrivileges=yes\n", "\nReadWritePaths=/usr/share/ollama\n", "\nTemporaryFileSystem=/srv/ai-data:ro\n", "\nBindPaths=/srv/ai-data/cache/ollama/models\n"] {
            assert!(sandbox.contains(line), "{line} in\n{sandbox}");
        }
        let install = script.split("\ninstall_ollama() {\n").nth(1).expect("install_ollama");
        let install = &install[..install.find("\n}\n").unwrap()];
        assert!(install.find("  write_ollama_units\n").unwrap() < install.find("systemctl restart ollama").unwrap());
    }

    /// Ollama asks for no key: on the node only the users that talk to it may
    /// connect (security-review-2026-10-07.md SC-24): its client is AI-Router
    /// (root) and Ollama's own runners.
    #[test]
    fn ollama_is_reached_for_inference_by_its_own_clients_only() {
        let script = super::setup_sources();
        let guard = script.split("\nwrite_loopback_guard() {\n").nth(1).expect("the guard");
        assert!(guard.contains("tcp dport ${port} fib daddr type local meta skuid != { ${uids} } reject with tcp reset"));
        assert!(guard.contains("uids=\"$(guard_uid_list ollama)\""));
        let services = script.split("\nwrite_systemd_services() {\n").nth(1).unwrap();
        assert!(services.contains("\n  write_loopback_guard\n  start_loopback_guard\n"));
    }

    /// The guard's tables are read by nft on the host's kernel, which may be
    /// older than the one `destroy table` needs (6.3), and a file that is
    /// refused loads nothing. The setup loads the tables in three statements,
    /// looks at them afterwards and stops if they are not there, and the
    /// services need the unit that loads them (security-review-2026-10-10.md
    /// SD-92).
    #[test]
    fn the_loopback_guard_loads_on_old_kernels_and_is_checked_after() {
        let script = super::setup_sources();
        assert!(script.lines().all(|line| !line.trim_start().starts_with("destroy ")), "an nft statement that an older kernel refuses");
        let table = script.split("\nguard_service_table() {").nth(1).expect("the service table");
        assert!(table.contains("add table inet ${table}\ndelete table inet ${table}\ntable inet ${table} {"));
        let guard = script.split("\nwrite_loopback_guard() {\n").nth(1).expect("the guard");
        let guard = &guard[..guard.find("\nstart_loopback_guard() {\n").expect("the loader")];
        assert!(guard.contains("add table inet ai_loopback_guard\ndelete table inet ai_loopback_guard\ntable inet ai_loopback_guard {"));
        assert!(guard.contains("ExecStop=-/usr/sbin/nft delete table inet ai_loopback_guard"));
        // Ollama and Caddy do not start without it, and not before it.
        assert!(guard.contains("ollama.service.d/guard.conf") && guard.contains("caddy.service.d/loopback-guard.conf"));
        assert!(guard.matches("Requires=ai-loopback-guard.service\nAfter=ai-loopback-guard.service").count() >= 2);
        let loader = script.split("\nstart_loopback_guard() {\n").nth(1).expect("the loader");
        let loader = &loader[..loader.find("\n}\n").unwrap()];
        assert!(loader.contains("systemctl reload-or-restart ai-loopback-guard ||\n    die "));
        assert!(loader.contains("guard_table_has ai_loopback_guard 'reject with tcp reset' ||\n    die "));
        assert!(loader.contains("guard_table_has \"$table\" 'socket cgroupv2' ||\n      die "));
        // Not `nft list ... | grep -q`: under pipefail grep leaves at the first
        // match, nft dies of SIGPIPE and the table looks empty (seen on dev).
        let has = script.split("\nguard_table_has() {").nth(1).expect("the check");
        let has = &has[..has.find("\n}\n").unwrap()];
        assert!(has.contains("listing=\"$(nft list table inet \"$1\" 2>/dev/null)\" || return 1"), "{has}");
        assert!(!has.contains("| grep"), "{has}");
        // On a first setup Ollama is started by install_ollama, ahead of
        // write_systemd_services: the guard goes in before that start.
        let install = script.split("\ninstall_ollama() {\n").nth(1).expect("install_ollama");
        let install = &install[..install.find("\n}\n").unwrap()];
        let guarded = install.find("  write_loopback_guard\n  start_loopback_guard\n").expect("the guard in install_ollama");
        assert!(guarded < install.find("systemctl restart ollama").unwrap());
        // ... and Caddy's port opens only after it has been written.
        let workers = script.split("\nworkers_container() {\n").nth(1).unwrap();
        assert!(workers.find("write_loopback_guard_early").unwrap() < workers.find("run_timed_step \"Writing Caddy configuration\"").unwrap());
    }

    /// What each guarded service lets through (security-review-2026-10-10.md
    /// SD-91, SD-17, SD-89): the cgroup of the service is named for every port
    /// of its sockets, the Whisper service's own port is left out of
    /// whisper-server's rule, and the services start with their table loaded.
    #[test]
    fn the_loopback_guard_covers_every_port_of_the_services_it_guards() {
        let script = super::setup_sources();
        let rules = script.split("\nguard_cgroup_rules() {").nth(1).expect("the cgroup rules");
        let rules = &rules[..rules.find("\n}\n").unwrap()];
        assert!(rules.contains("socket cgroupv2 level %s \"%s\" reject with tcp reset"));
        assert!(rules.contains("tcp flags & (syn | ack) == syn meta mark & %s != 0"));
        let tables = script.split("\nguard_service_table() {").nth(1).unwrap();
        assert!(tables.contains("tcp flags & (syn | ack) == syn meta skuid != { ${uids} } meta mark set meta mark | ${mark}"));
        let guard = script.split("\nwrite_loopback_guard() {\n").nth(1).unwrap();
        // Ollama: root and Ollama; every port of its cgroup.
        assert!(guard.contains("ai_guard_ollama \"$LOOPBACK_GUARD_MARK_OLLAMA\" system.slice/ollama.service \"$uids\""));
        assert!(guard.contains("ExecStartPre=+/usr/sbin/nft -f ${dir}/ollama.nft"));
        // llama-server of the embedding service, as whisper-server: the ai
        // service user and root, every port of its cgroup (its own is random),
        // the service's own port (the list's) excepted; the service takes no key.
        assert!(guard.contains("ai_guard_embedding \"$LOOPBACK_GUARD_MARK_EMBEDDING\" system.slice/ai-embedding.service \\\n      \"$(guard_uid_list \"$AI_SERVICE_USER\")\" \"$(ai_service_port embedding)\""));
        assert!(script.contains("ExecStartPre=+/usr/sbin/nft -f ${LOOPBACK_GUARD_DIR}/embedding.nft"));
        assert!(script.contains("\"embedding:ai-embedding.service:ai_guard_embedding\""), "the table is loaded again where the service runs");
        // whisper-server: the ai service user and root, the service's own port
        // (the list's, which the service reads too) excepted.
        assert!(guard.contains("system.slice/ai-whisper.service \\\n      \"$(guard_uid_list \"$AI_SERVICE_USER\")\" \"$(ai_service_port whisper)\""));
        assert!(script.contains("ExecStartPre=+/usr/sbin/nft -f ${LOOPBACK_GUARD_DIR}/whisper.nft"));
        // Whose listener may take an AI service's port: each unit loads its
        // own table at every start, as its cgroup is new each time, and the
        // table lets only a socket in that cgroup through.
        let owner = script.split("\nguard_owner_table() {").nth(1).expect("the owner table");
        let owner = &owner[..owner.find("\n}\n").unwrap()];
        assert!(owner.contains("socket cgroupv2 level %s \"%s\" meta mark set meta mark | %s"));
        assert!(owner.contains("meta mark & %s == 0 reject with tcp reset"));
        for unit_file in [
            "ExecStartPre=+/usr/sbin/nft -f ${LOOPBACK_GUARD_DIR}/owner-whisper.nft",
            "ExecStartPre=+/usr/sbin/nft -f ${LOOPBACK_GUARD_DIR}/owner-embedding.nft",
            "ExecStartPre=+/usr/sbin/nft -f ${LOOPBACK_GUARD_DIR}/owner-router.nft",
            "ExecStartPre=+/usr/sbin/nft -f ${LOOPBACK_GUARD_DIR}/owner-${ai_service}.nft",
        ] {
            assert!(script.contains(unit_file), "{unit_file}");
        }
        assert!(!script.contains("WHISPER_SERVICE_PORT"), "the port is the list's, not a setting");
        // AI-Router's port on the loopback: root and Caddy (the opened port).
        assert!(guard.contains("tcp dport ${AI_ROUTER_LISTEN_PORT} fib daddr type local meta skuid != { $(guard_uid_list caddy) } reject with tcp reset"));
        // Caddy's port for the proxy device: root only.
        assert!(guard.contains("tcp dport { $(guard_caddy_proxy_ports) } meta skuid != 0 reject with tcp reset"));
        // A converter's uid sends nothing out of the machine.
        assert!(guard.contains("meta skuid ${CONVERTER_UID_FIRST}-${CONVERTER_UID_LAST} oifname != \\\"lo\\\" drop"));
    }

    /// The AI services ask for no key: only root (AI-Router) may connect to
    /// their ports, and they listen on the loopback whatever the deployment.
    #[test]
    fn only_the_callers_of_the_ai_services_may_connect_to_them() {
        let table = rendered_file("", "/etc/ai-router/loopback-guard/static.nft");
        // The embedding service is one of them: its key is gone, so this rule is
        // all that keeps a local user from its single slot (the owner table
        // keeps its listener, and embedding.nft the port of its llama-server).
        let ports: Vec<String> = crate::ai_services::services()
            .iter()
            .filter(|service| matches!(service.runtime, Some(crate::ai_services::Runtime::AiWorker | crate::ai_services::Runtime::Whisper | crate::ai_services::Runtime::LlamaServer)))
            .filter_map(|service| service.port.map(|port| port.to_string()))
            .collect();
        let rule = table
            .lines()
            .find(|line| line.contains(&format!("tcp dport {{ {} }}", ports.join(", "))))
            .unwrap_or_else(|| panic!("no rule for the AI services' ports {ports:?}:\n{table}"));
        assert!(rule.contains("fib daddr type local meta skuid != { 0 } reject with tcp reset") && rule.ends_with("reject with tcp reset"), "root alone: {rule}");
        assert_eq!(rule.matches(", ").count(), ports.len() - 1, "{rule}");
        let script = super::setup_sources();
        let guard = script.split("\nwrite_loopback_guard() {\n").nth(1).unwrap();
        assert!(guard.contains("skuid != { $(guard_uid_list) } reject with tcp reset"));
        assert!(!script.contains("AI_WORKER_HOST") && !script.contains("WHISPER_SERVICE_HOST"));
        let worker = repo_file("../ai-worker/main.py");
        assert!(worker.contains("host=\"127.0.0.1\",") && !worker.contains("x_internal_token"));
    }

    /// AI-Router is opened by one Caddy site that goes to it on the loopback and
    /// keeps no key (the token is checked by the router, on every path but
    /// /healthz and the screen); a stream is not held back, an https public URL
    /// is kept to, and the screen and the admin API can be left off the opened
    /// port. The node has no other site.
    #[test]
    fn ai_router_is_opened_by_one_site_that_keeps_no_key() {
        let script = super::setup_sources();
        let site_of = |extra: &str| -> String {
            let caddyfile = rendered_file(extra, "/etc/caddy/Caddyfile");
            caddyfile.split("http://:28090, ").nth(1).unwrap_or_else(|| panic!("the site in\n{caddyfile}")).to_string()
        };
        let site = site_of("");
        // Only on the loopback, where the host's proxy device connects: not at the container's IP
        // from a neighbour on lxdbr0 (caddy-bind-loopback-2026-11-30.md).
        assert!(site.contains("{\n    bind 127.0.0.1\n"), "{site}");
        assert!(site.contains("reverse_proxy 127.0.0.1:8700 {\n        flush_interval -1\n"), "{site}");
        assert!(!site.contains("Authorization") && !site.contains("@unauthorized"), "no key in Caddy: {site}");
        assert!(!site.contains("Strict-Transport-Security"), "plain http: {site}");
        assert!(site.contains("@admin path /ui /ui/* /admin /admin/*"), "the screen is off the opened port unless the operator opens it: {site}");
        let open = site_of("AI_ROUTER_ADMIN_PUBLIC = \"true\"");
        assert!(!open.contains("@admin"), "the screen open: {open}");
        let https = site_of("AI_ROUTER_PUBLIC_URL = \"https://ai.example.com\"");
        assert!(https.contains("Strict-Transport-Security"), "{https}");
        assert!(https.contains("@admin path /ui /ui/* /admin /admin/*\n    respond @admin \"not served on this port\" 404"), "{https}");
        let caddyfile = rendered_file("", "/etc/caddy/Caddyfile");
        assert_eq!(caddyfile.matches("\nhttp://:").count(), 1, "one site and no other: {caddyfile}");
        // The setup keeps no secret of its own (the embedding server's key is gone): the table
        // has no generated one, and nothing reads or writes a sidecar of them.
        for gone in ["!secret", "resolve_setup_secrets", "write_setup_secrets_copy", "secrets.env", "SECRET_NAMES"] {
            assert!(!script.contains(gone), "{gone} is gone from the setup");
        }
    }

    /// An LXD proxy device sends its PROXY header to a port of Caddy's own that
    /// only root reaches, not to the public one, where 127.0.0.1 is any local
    /// user (security-review-2026-10-10.md SD-89). The number is
    /// setup/constants.json's, for the host's device and the container's Caddy.
    #[test]
    fn the_proxy_device_connects_to_a_caddy_port_that_only_root_reaches() {
        let script = super::setup_sources();
        let port = crate::setup_constants::get().caddy_proxy_port_ai;
        assert!(![28090, 28190, 8700].contains(&port), "{port}");
        // The rendered Caddyfile reads the header on that port only, from 127.0.0.1.
        let caddyfile = rendered_file("", "/etc/caddy/Caddyfile");
        assert!(caddyfile.contains(&format!("    servers 127.0.0.1:{port} {{\n        listener_wrappers {{\n            proxy_protocol {{\n                allow 127.0.0.1/32\n")), "{caddyfile}");
        assert!(caddyfile.contains(&format!("http://:28090, http://:{port} {{\n    bind 127.0.0.1\n")), "{caddyfile}");
        let options = script.split("\ncaddy_global_options() {\n").nth(1).expect("the global options");
        let options = &options[..options.find("\n}\n").unwrap()];
        assert!(options.contains("servers 127.0.0.1:%s {"), "the wrapper is per port, not global, keyed as the site binds it");
        assert!(options.contains("allow 127.0.0.1/32"));
        assert!(!options.contains("    servers {"), "a wrapper on every server would read a header on the public port");
        assert_eq!(script.matches("http://:${AI_ROUTER_PORT}, http://:${CADDY_PROXY_PORT_AI} {").count(), 1);
        let devices = script.split("\nconfigure_lxd_proxies() {\n").nth(1).expect("the device");
        let devices = &devices[..devices.find("\n}\n").unwrap()];
        assert!(devices.contains("\"$ai_connect\"") && devices.contains("ai_connect=\"$CADDY_PROXY_PORT_AI\""), "{devices}");
        // Whether the Caddyfile has it: a port-specific servers block.
        assert!(script.contains("grep -Eqs '^    servers 127\\.0\\.0\\.1:[0-9]+ \\{' /etc/caddy/Caddyfile"));
        // Only the guard lets root connect to it.
        assert!(rendered_file("", "/etc/ai-router/loopback-guard/static.nft").contains(&format!("tcp dport {{ {port} }} meta skuid != 0 reject with tcp reset")));
    }

    /// `apply-config` restarts what reads a file that changed and leaves the
    /// rest running: under errexit and pipefail, diff's answer for "they
    /// differ" (1) does not end the phase before anything is restarted, and the
    /// files of a run that stopped after writing them are taken up by the next
    /// run, which finds them as it writes them.
    #[test]
    fn apply_config_restarts_what_reads_a_changed_file_even_after_a_run_that_stopped() {
        let dir = crate::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "ai-apply-config").unwrap();
        let d = dir.path().display().to_string();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        let prelude = format!(
            r#"set -eo pipefail
APPLY_BEFORE={d}/apply-config.before
APPLY_PENDING={d}/apply-config.pending
STATE=before
render_config() {{ STATE=after; [ "${{DIE_WRITING:-}}" != 1 ] || exit 1; }}
config_checksums() {{ cat "{d}/$STATE"; }}
config_reader() {{ [ "$1" = /etc/ai-router/whisper.env ] && echo "unit ai-whisper"; [ "$1" = /etc/ai-router/loopback-guard/static.nft ] && echo "reload ai-loopback-guard"; return 0; }}
systemctl() {{ echo "systemctl $*" >>"{d}/calls"; [ "${{FAIL_RESTART:-}}" != 1 ] || [ "$1" != restart ]; }}
log() {{ :; }}"#
        );
        let run = |call: &str| run_setup_functions(&["apply_config", "config_changes", "keep_pending"], &prelude, call);
        let calls = || std::fs::read_to_string(dir.path().join("calls")).unwrap_or_default();
        // A changed env file, and a restart that fails: the run stops, the file is pending.
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        write("before", &format!("{a}  /etc/ai-router/whisper.env\n"));
        write("after", &format!("{b}  /etc/ai-router/whisper.env\n"));
        let (ok, _, error) = run("FAIL_RESTART=1 apply_config");
        assert!(!ok, "the failed restart ends the phase");
        assert!(calls().contains("systemctl restart ai-whisper"), "{} {error}", calls());
        assert_eq!(std::fs::read_to_string(dir.path().join("apply-config.pending")).unwrap(), "/etc/ai-router/whisper.env\n");
        // The next run finds the file as it writes it, and restarts its reader all the same.
        write("before", &format!("{b}  /etc/ai-router/whisper.env\n"));
        std::fs::remove_file(dir.path().join("calls")).unwrap();
        let (ok, _, error) = run("apply_config");
        assert!(ok, "{error}");
        assert!(calls().contains("systemctl restart ai-whisper"), "{}", calls());
        assert!(!dir.path().join("apply-config.pending").exists());
        // Nothing changed and nothing pending: nothing restarts.
        std::fs::remove_file(dir.path().join("calls")).unwrap();
        let (ok, _, error) = run("apply_config");
        assert!(ok, "{error}");
        assert!(!calls().contains("restart"), "{}", calls());
        // A writer that dies after writing (die exits the installer): what it
        // wrote is pending, and the next run restarts its reader.
        write("before", &format!("{a}  /etc/ai-router/whisper.env\n"));
        let (ok, _, _) = run("DIE_WRITING=1 apply_config");
        assert!(!ok);
        assert_eq!(std::fs::read_to_string(dir.path().join("apply-config.pending")).unwrap(), "/etc/ai-router/whisper.env\n");
        write("before", &format!("{b}  /etc/ai-router/whisper.env\n"));
        let (ok, _, error) = run("apply_config");
        assert!(ok, "{error}");
        assert!(calls().contains("systemctl restart ai-whisper"), "{}", calls());
        // The guard's table changed: it is reloaded, never restarted (the
        // services Require= it, and its restart stopped them all), and before
        // the units are restarted.
        write("before", &format!("{a}  /etc/ai-router/loopback-guard/static.nft\n{a}  /etc/ai-router/whisper.env\n"));
        write("after", &format!("{b}  /etc/ai-router/loopback-guard/static.nft\n{b}  /etc/ai-router/whisper.env\n"));
        std::fs::remove_file(dir.path().join("calls")).unwrap();
        let (ok, _, error) = run("apply_config");
        assert!(ok, "{error}");
        let made = calls();
        let reload = made.find("systemctl reload-or-restart ai-loopback-guard\n").unwrap_or_else(|| panic!("{made}"));
        assert!(reload < made.find("systemctl restart ai-whisper").unwrap(), "{made}");
        assert!(!made.lines().any(|line| line.starts_with("systemctl restart ") && line.contains("ai-loopback-guard")), "{made}");
    }

    #[test]
    fn apply_config_knows_what_reads_each_file() {
        let prelude = format!("AI_SERVICES_MANIFEST={}/../../deploy/ai-services.json", crate::source_scan::BACKEND_DIR);
        let reader = |file: &str| -> String {
            let (ok, out, err) = run_setup_functions(&["ai_services", "guard_owner_unit", "config_reader"], &prelude, &format!("config_reader '{file}'"));
            assert!(ok, "{err}");
            out
        };
        assert_eq!(reader("/etc/ai-router/whisper.env"), "unit ai-whisper\n");
        // Every mode of the ai-worker, whatever protocol it speaks: Kokoro and
        // the separator were left running on the old file.
        let ai = reader("/etc/ai-router/ai-worker.env");
        let modes: Vec<String> = crate::ai_services::services()
            .iter()
            .filter(|service| service.runtime == Some(crate::ai_services::Runtime::AiWorker))
            .filter_map(|service| service.unit.clone())
            .collect();
        assert!(modes.contains(&"ai-kokoro".to_string()) && modes.contains(&"ai-separator".to_string()), "{modes:?}");
        for unit in modes {
            assert!(ai.contains(&format!("unit {unit}\n")), "{ai}");
        }
        assert!(!ai.contains("ai-whisper"), "{ai}");
        assert_eq!(reader("/etc/caddy/Caddyfile"), "caddy\n");
        assert_eq!(reader("/etc/systemd/system/ai-convert@.service"), "unit ai-convert.socket\n");
        // The guard is reloaded, not restarted: the services Require= it, and a
        // restart stopped them all (issue-audit-fixes-2026-11-24.md).
        assert_eq!(reader("/etc/ai-router/loopback-guard/static.nft"), "reload ai-loopback-guard\n");
        assert_eq!(reader("/etc/systemd/system/ai-loopback-guard.service"), "reload ai-loopback-guard\n");
        // AI-Router reads its file and its environment at its start, and its
        // port's owner table is its unit's (not a service of the list's).
        assert_eq!(reader("/etc/ai-router/ai-router.toml"), "unit ai-router\n");
        assert_eq!(reader("/etc/ai-router/ai-router.env"), "unit ai-router\n");
        assert_eq!(reader("/etc/ai-router/loopback-guard/owner-router.nft"), "unit ai-router\n");
        assert_eq!(reader("/etc/ai-router/loopback-guard/owner-embedding.nft"), "unit ai-embedding\n");
        assert_eq!(reader("/etc/ai-router/loopback-guard/embedding.nft"), "unit ai-embedding\n");
        assert_eq!(reader("/etc/ai-router/embedding.env"), "unit ai-embedding\n");
        // SearXNG's files and its port's owner table are its unit's, which takes
        // the compose project down and up (not Docker's, which other users share).
        for file in ["/etc/ai-router/searxng/compose.yml", "/etc/ai-router/searxng/config/settings.yml", "/etc/ai-router/loopback-guard/owner-searxng.nft", "/etc/systemd/system/ai-searxng.service"] {
            assert_eq!(reader(file), "unit ai-searxng\n", "{file}");
        }
        let root = rendered("");
        let mut files = vec![root.clone()];
        while let Some(path) = files.pop() {
            if path.is_dir() {
                files.extend(std::fs::read_dir(&path).unwrap().map(|entry| entry.unwrap().path()));
                continue;
            }
            let file = format!("/{}", path.strip_prefix(&root).unwrap().display());
            if !file.ends_with("/policy.xml") {
                assert!(!reader(&file).is_empty(), "nothing reads {file} again");
            }
        }
    }

    /// The services the setup installed are one list (`installed_ai_services`),
    /// which AI-Router's first table is made from.
    #[test]
    fn the_setup_lists_what_it_installed_for_the_routers_table() {
        let (ok, out, error) = run_setup_functions(&LIST_FUNCTIONS, &format!("{}\nINSTALL_AI_CLIP=false", list_prelude()), "installed_ai_services");
        assert!(ok, "{error}");
        assert_eq!(out, "ollama whisper yomitoku face kokoro separator birefnet");
    }

    /// The app's own units, one list the installer starts and a dev setup's
    /// host stops before it mounts the tree again.
    #[test]
    fn the_app_units_are_one_list() {
        let (ok, out, error) = run_setup_functions(&["app_units"], "", "app_units");
        assert!(ok, "{error}");
        assert_eq!(out.lines().collect::<Vec<_>>(), ["ai-convert.socket", "ai-embedding", "ai-router"]);
        let script = super::setup_sources();
        let start = script.split("\nstart_app_units() {\n").nth(1).expect("start_app_units");
        assert!(start[..start.find("\n}\n").unwrap()].contains("done < <(app_units)"));
        let stop = script.split("\nstop_dev_units() {\n").nth(1).expect("stop_dev_units");
        assert!(stop[..stop.find("\n}\n").unwrap()].contains("< <(app_units; ai_service_units)"));
    }

    /// The setup's functions that read deploy/ai-services.json, and the list
    /// they read here.
    const LIST_FUNCTIONS: [&str; 6] = [
        "ai_services",
        "ai_service_installed",
        "ai_service_port",
        "ai_service_units",
        "installed_ai_services",
        "ai_router_default_endpoints",
    ];

    fn list_prelude() -> String {
        format!("AI_SERVICES_MANIFEST={}/../../deploy/ai-services.json", crate::source_scan::BACKEND_DIR)
    }

    /// The AI services are the list's (deploy/ai-services.json), which the
    /// router reads too. The units, the loopback guard's ports and the Whisper
    /// service's port come from it; the container's install script gets the
    /// host's functions written into it, not a copy kept by hand.
    #[test]
    fn the_setup_reads_the_ai_services_from_the_list() {
        use crate::ai_services::{services, Runtime};
        let run = |prelude: &str, call: &str| {
            let (ok, out, error) = run_setup_functions(&LIST_FUNCTIONS, &format!("{}\n{prelude}", list_prelude()), call);
            assert!(ok, "{error}");
            out
        };
        // The units are of what this repository runs (Ollama's own setup aside),
        // chosen by the runtime, whatever protocol each speaks.
        let units: Vec<String> = services()
            .iter()
            .filter(|service| matches!(service.runtime, Some(Runtime::AiWorker | Runtime::Whisper)))
            .filter_map(|service| service.unit.clone())
            .collect();
        assert_eq!(run("", "ai_service_units").lines().collect::<Vec<_>>(), units);
        // AI-Router's first table has a row for each service this repository
        // runs (and the embedding server, which AI-Router serves), on the
        // loopback at the list's port.
        let table: Vec<serde_json::Value> = serde_json::from_str(&run("", "ai_router_default_endpoints")).expect("the table is JSON");
        for service in services() {
            let row = table.iter().find(|row| row["service"] == service.name.as_str());
            let Some(runtime) = service.runtime else {
                assert!(row.is_none(), "an engine hosted elsewhere has no row of the setup's: {}", service.name);
                continue;
            };
            let row = row.unwrap_or_else(|| panic!("{} has no row in {table:?}", service.name));
            let expected = if runtime == Runtime::Ollama { "http://127.0.0.1:11434".to_string() } else { format!("http://127.0.0.1:{}", service.port.unwrap()) };
            assert_eq!(row["url"], expected.as_str(), "{}", service.name);
            assert_eq!(row["group"], "gpu1", "{}", service.name);
        }
        let embedding = table.iter().find(|row| row["service"] == "embedding").expect("the embedding row");
        assert_eq!(embedding["model"], "bge-m3");
        assert!(table.iter().all(|row| row.get("api_key").is_none()), "no row has a key, even where the environment holds one");
        let keyed = run("AI_ROUTER_EMBEDDING_KEY=sekrit; export AI_ROUTER_EMBEDDING_KEY", "ai_router_default_endpoints");
        assert!(!keyed.contains("sekrit") && !keyed.contains("api_key"), "the key of an earlier setup is not read: {keyed}");
        // What the node did not install has no row.
        let fewer: Vec<serde_json::Value> = serde_json::from_str(&run("INSTALL_AI_FACE=false\nINSTALL_OLLAMA=false", "ai_router_default_endpoints")).unwrap();
        assert!(fewer.iter().all(|row| row["service"] != "face" && row["service"] != "ollama") && fewer.iter().any(|row| row["service"] == "embedding"));
        assert_eq!(run("", "ai_service_port whisper"), crate::ai_services::port("whisper").unwrap().to_string());
        // The embedding service's port is the list's too: there is no setting
        // for it, and the setup writes no copy.
        assert_eq!(run("", "ai_service_port embedding"), crate::ai_services::port("embedding").unwrap().to_string());
        assert!(!run("", "ai_service_units").lines().any(|unit| unit == "ai-embedding"), "the embedding unit is an app unit, not an AI service's");
        let port = crate::ai_services::port("embedding").unwrap();
        let guard = rendered_file("", "/etc/ai-router/loopback-guard/owner-embedding.nft");
        assert!(guard.contains(&format!("tcp dport {port} ")), "the owner guard names the list's port:\n{guard}");
        let unit = rendered_file("", "/etc/systemd/system/ai-embedding.service");
        assert!(unit.contains(&format!("http://127.0.0.1:{port}/api/ai/status")), "the unit asks the list's port:\n{unit}");

        let script = super::setup_sources();
        assert_eq!(script.matches("\nai_router_default_endpoints() {\n").count(), 1, "one definition, written into the container's script");
        // The container's installer takes the same file (setup/bundle-container.sh),
        // reading the list from the unpacked tree.
        let bundle = repo_file("../../setup/bundle-container.sh");
        assert!(bundle.contains(r#"for part in "$here"/lib/common.sh "$here"/lib/ai-services.sh"#), "{bundle}");
        assert!(bundle.contains("printf 'AI_SERVICES_MANIFEST=\"${AI_ROUTER_TREE:-/opt/ai-router}/deploy/ai-services.json\"\\n'\n"), "{bundle}");
        for port in services().iter().filter_map(|service| service.port).filter(|port| *port != 11434) {
            assert!(!script.contains(&port.to_string()), "port {port} written in the setup");
        }
    }

    /// The embedding service (embedding-not-resident-2026-11-15.md, E4) is a
    /// unit of the service user as whisper is, and holds no key: not in its
    /// unit, its env file, the setup's settings, AI-Router's first table or
    /// the build. What stands for the key is the guard (its own port is root's,
    /// the listener of it the unit's, and llama-server's random port the
    /// service user's and root's). Its env file carries everything the service
    /// reads from the setup.
    #[test]
    fn the_embedding_service_holds_no_key_and_is_guarded_in_its_stead() {
        let unit = rendered_file("", "/etc/systemd/system/ai-embedding.service");
        assert!(unit.contains("\nExecStart=/var/lib/ai-router-state/rust-target/release/embedding_service\n"), "no arguments: {unit}");
        // Not started before the guard, and not without it: the key is gone.
        assert!(unit.contains("\nRequires=ai-loopback-guard.service\n") && unit.contains("\nAfter=network-online.target ai-loopback-guard.service\n"), "{unit}");
        let loads: Vec<&str> = unit.lines().filter(|line| line.starts_with("ExecStartPre=")).collect();
        assert_eq!(
            loads,
            ["ExecStartPre=+/usr/sbin/nft -f /etc/ai-router/loopback-guard/embedding.nft", "ExecStartPre=+/usr/sbin/nft -f /etc/ai-router/loopback-guard/owner-embedding.nft"],
            "{unit}"
        );
        // Up is the service's own status (llama-server is not started yet), asked by root:
        // the guard turns away any other user from the port.
        let post: Vec<&str> = unit.lines().filter(|line| line.starts_with("ExecStartPost=")).collect();
        assert_eq!(post.len(), 1, "{unit}");
        assert!(post[0].starts_with("ExecStartPost=+/bin/sh -c ") && post[0].contains("/api/ai/status") && post[0].contains("curl -fsS --max-time ") && !post[0].contains("/v1/models") && !post[0].contains("/health"), "{unit}");
        assert!(unit.contains("\nRestart=always\n"), "{unit}");
        // A stop that comes while the wait runs is its end, not a failure of the unit
        // (a control process killed by a signal fails it; SuccessExitStatus= does not
        // reach control processes): run, and given the TERM the cgroup sends.
        let body = post[0].split_once("-c '").and_then(|(_, rest)| rest.strip_suffix('\'')).expect("the script is one quoted word");
        assert!(body.starts_with("trap \"exit 0\" TERM; "), "{body}");
        let mut waiting = std::process::Command::new("sh").arg("-c").arg(body).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().expect("sh");
        std::thread::sleep(std::time::Duration::from_millis(300));
        // SAFETY: kill(2) of the child this test started.
        assert_eq!(unsafe { libc::kill(waiting.id() as libc::pid_t, libc::SIGTERM) }, 0);
        let began = std::time::Instant::now();
        let status = loop {
            if let Some(status) = waiting.try_wait().unwrap() {
                break status;
            }
            assert!(began.elapsed() < std::time::Duration::from_secs(10), "the wait ignored the TERM");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(status.code(), Some(0), "killed by the signal instead of ending: {status:?}");
        let env = rendered_file("", "/etc/ai-router/embedding.env");
        assert!(!env.to_lowercase().contains("api_key") && !env.contains("rendered-"), "no key in the env file: {env}");
        // Everything the service reads.
        for name in [
            "AI_EMBEDDING_NATIVE_MODEL",
            "AI_EMBEDDING_NATIVE_THREADS",
            "AI_EMBEDDING_NATIVE_CONTEXT",
            "AI_EMBEDDING_NATIVE_BATCH",
            "AI_EMBEDDING_NATIVE_UBATCH",
            "AI_EMBEDDING_NATIVE_GPU_LAYERS",
            "AI_EMBEDDING_NATIVE_BACKEND_STATE_DIR",
            "AI_EMBEDDING_MODEL_IDLE_TIMEOUT",
        ] {
            assert!(env.lines().any(|line| line.starts_with(&format!("{name}=\""))), "{name} is not in the env file:\n{env}");
        }
        assert!(env.contains("AI_EMBEDDING_MODEL_IDLE_TIMEOUT=\"600\"\n"), "ten minutes unless the operator says: {env}");
        let idle = rendered_file("AI_EMBEDDING_MODEL_IDLE_TIMEOUT = \"0\"", "/etc/ai-router/embedding.env");
        assert!(idle.contains("AI_EMBEDDING_MODEL_IDLE_TIMEOUT=\"0\"\n"), "{idle}");
        // The table of llama-server's port: the service user's and root's, the
        // service's own port excepted; every port of the cgroup otherwise.
        let port = crate::ai_services::port("embedding").unwrap();
        let table = rendered_file("", "/etc/ai-router/loopback-guard/embedding.nft");
        assert!(table.contains("tcp flags & (syn | ack) == syn meta skuid != { 0, ") && table.contains("meta mark set meta mark | 0x80000000"), "{table}");
        assert!(table.contains(&format!("meta mark & 0x80000000 != 0 tcp dport != {port} socket cgroupv2 level 2 \"system.slice/ai-embedding.service\" reject with tcp reset")), "{table}");
        // Its own port is root's alone (AI-Router), whatever the setting of the
        // setup (no setting moves it any more).
        let statics = rendered_file("", "/etc/ai-router/loopback-guard/static.nft");
        assert!(statics.lines().any(|line| line.contains(&format!("{port} }} fib daddr type local meta skuid != {{ 0 }} reject with tcp reset"))), "{statics}");
        // No key anywhere in the setup: not made, not handed in, not kept.
        let script = super::setup_sources();
        for word in ["LLAMA_API_KEY", "LLAMA_CPP_EMBEDDING_SERVER", "AI_ROUTER_EMBEDDING_KEY", "AI_EMBEDDING_NATIVE_BIN"] {
            assert!(!script.contains(word), "{word} is still in the setup");
        }
        // The programs the node builds: the service in the launcher's place.
        assert!(script.contains("core_bins=(--bin embedding_service)") && !script.contains("llama-native-launcher"));
        assert!(!std::path::Path::new(crate::source_scan::BACKEND_DIR).join("core/src/bin/llama-native-launcher.rs").exists());
    }

    /// The units that run what files of strangers reach (the AI services, the
    /// whisper service and the embedding server) share one user, so each has a
    /// PID namespace of its own and sees no other unit's process
    /// (security-review-2026-10-12.md SE-38); Ollama, with a user of its own,
    /// keeps the host's. The converter broker's runs share a dynamic user and
    /// each is alone in its namespace too.
    #[test]
    fn units_that_share_a_user_do_not_see_each_other_in_proc() {
        let units = ["ai-embedding", "ai-whisper", "ai-yomitoku", "ai-face", "ai-clip", "ai-kokoro", "ai-separator", "ai-birefnet"];
        for unit in units {
            let text = rendered_file("", &format!("/etc/systemd/system/{unit}.service"));
            assert!(text.contains("\nPrivatePIDs=yes\n"), "{unit}:\n{text}");
            assert!(text.contains("\nUser=ai-service\n"), "{unit}:\n{text}");
        }
        let ollama = rendered_file("", "/etc/systemd/system/ollama.service.d/sandbox.conf");
        assert!(!ollama.contains("PrivatePIDs"), "{ollama}");
        let run = rendered_file("", "/etc/systemd/system/ai-convert@.service");
        assert!(run.contains("\nPrivatePIDs=yes\n") && run.contains("\nDynamicUser=yes\n") && run.contains("\nUser=ai-convert-run\n"), "{run}");
        // The setup stops before it comes to an older systemd's "Unknown key name".
        assert!(super::setup_sources().contains("require_private_pids"));
    }

    /// Every service of the loopback's guard starts after it and not without it,
    /// the AI worker's modes as the others (issue-audit-fixes-2026-11-24.md):
    /// they are in the guard's Before= and have its Requires= and After=.
    #[test]
    fn the_ai_worker_units_need_the_loopback_guard() {
        let guard = rendered_file("", "/etc/systemd/system/ai-loopback-guard.service");
        let before = guard.lines().find_map(|line| line.strip_prefix("Before=")).unwrap_or_else(|| panic!("{guard}"));
        let before: Vec<&str> = before.split_whitespace().collect();
        let workers: Vec<String> = crate::ai_services::services()
            .iter()
            .filter(|service| service.runtime == Some(crate::ai_services::Runtime::AiWorker))
            .filter_map(|service| service.unit.clone())
            .collect();
        assert!(workers.contains(&"ai-kokoro".to_string()), "{workers:?}");
        let others = ["ai-embedding", "ai-whisper", "ai-router", "ai-searxng", "ollama", "caddy"];
        for unit in workers.iter().map(String::as_str).chain(others) {
            assert!(before.contains(&format!("{unit}.service").as_str()), "{unit} is not in {before:?}");
        }
        for unit in &workers {
            let text = rendered_file("", &format!("/etc/systemd/system/{unit}.service"));
            assert!(text.contains("\nRequires=ai-loopback-guard.service\n"), "{unit}:\n{text}");
            let after = text.lines().find_map(|line| line.strip_prefix("After=")).unwrap_or_else(|| panic!("{unit}:\n{text}"));
            assert!(after.split_whitespace().any(|name| name == "ai-loopback-guard.service"), "{unit}:\n{text}");
        }
    }

    /// The AI units' sandbox (ai_unit_sandbox_lines) also takes away core dumps,
    /// capabilities, personality changes, setuid and setgid files and the
    /// kernel's log: none of them runs as root (issue-audit-fixes-2026-11-24.md).
    #[test]
    fn the_ai_units_sandbox_takes_what_a_parser_has_no_use_for() {
        let lines = ["\nLimitCORE=0\n", "\nCapabilityBoundingSet=\n", "\nLockPersonality=yes\n", "\nRestrictSUIDSGID=yes\n", "\nProtectKernelLogs=yes\n",
            "\nProtectKernelTunables=yes\n", "\nProtectKernelModules=yes\n", "\nProtectControlGroups=yes\n", "\nUMask=0077\n"];
        for unit in ["ai-embedding", "ai-whisper", "ai-yomitoku", "ai-face", "ai-clip", "ai-kokoro", "ai-separator", "ai-birefnet"] {
            let text = rendered_file("", &format!("/etc/systemd/system/{unit}.service"));
            assert!(text.contains("\nUser=ai-service\n"), "{unit}:\n{text}");
            for line in lines {
                assert!(text.contains(line), "{line} in {unit}:\n{text}");
            }
        }
        let ollama = rendered_file("", "/etc/systemd/system/ollama.service.d/sandbox.conf");
        assert!(rendered_file("", "/etc/systemd/system/ollama.service").contains("\nUser=ollama\n"));
        for line in lines {
            assert!(ollama.contains(line), "{line} in\n{ollama}");
        }
    }

    /// The router's unit: root with only the capabilities its children need, an
    /// address of the loopback only, and the owner table loaded at every start.
    #[test]
    fn the_router_unit_is_confined_to_what_it_needs() {
        let unit = rendered_file("", "/etc/systemd/system/ai-router.service");
        for line in ["\nNoNewPrivileges=yes\n", "\nProtectSystem=strict\n", "\nUMask=0077\n", "\nDelegate=yes\n", "\nRequires=ai-loopback-guard.service\n"] {
            assert!(unit.contains(line), "{line} in\n{unit}");
        }
        assert!(unit.contains("ExecStartPre=+/usr/sbin/nft -f /etc/ai-router/loopback-guard/owner-router.nft\n"), "{unit}");
        assert!(unit.contains("ExecStart=/var/lib/ai-router-state/rust-target/release/ai_router --config /etc/ai-router/ai-router.toml serve\n"), "{unit}");
        assert!(unit.contains("ReadWritePaths=/srv/ai-data/router "), "{unit}");
        let config = rendered_file("", "/etc/ai-router/ai-router.toml");
        assert!(config.contains("listen = \"127.0.0.1:8700\"\n"), "{config}");
    }

    /// The Web search's SearXNG (ai-router-web-search-w3-2026-11-08.md): a pinned image, run
    /// confined as a user of its own, published on 127.0.0.1 only, keeping no log (the words of a
    /// search are in it), with the JSON answer and no limiter, started by its unit alone (never by
    /// Docker); its port and its bridge are root's (AI-Router's) alone, the port checked ahead of
    /// Docker's nat, its container opens nothing to this machine, and its port's listener is
    /// Docker's.
    #[test]
    fn searxng_runs_confined_for_the_router_alone() {
        let compose = rendered_file("", "/etc/ai-router/searxng/compose.yml");
        let image = compose.lines().find_map(|line| line.trim().strip_prefix("image: ")).expect("the image");
        let digest = image.split_once("@sha256:").map(|(_, digest)| digest).unwrap_or_else(|| panic!("{image} is not pinned by digest"));
        assert!(image.starts_with("docker.io/searxng/searxng:") && digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()), "{image}");
        for line in [
            "    restart: \"no\"\n",
            "    cap_drop:\n      - ALL\n",
            "      - \"no-new-privileges:true\"\n",
            "    read_only: true\n",
            "      - /etc/ai-router/searxng/config:/etc/searxng:ro\n",
            "    pids_limit: 256\n",
            "    mem_limit: 1g\n",
            "    memswap_limit: 1g\n",
            "    ports:\n      - \"127.0.0.1:8790:8080\"\n    networks:\n",
            "    logging:\n      driver: none\n",
            "      com.docker.network.bridge.name: ai-searxng\n",
        ] {
            assert!(compose.contains(line), "{line} in\n{compose}");
        }
        // Its user is the setup's own system user (a stand-in uid in a render), not the image's
        // 977, which another system user of the machine may have.
        let user = compose.lines().find_map(|line| line.trim().strip_prefix("user: ")).expect("the user").trim_matches('"');
        let (uid, gid) = user.split_once(':').expect("uid:gid");
        assert!(uid.parse::<u32>().is_ok() && gid.parse::<u32>().is_ok() && uid != "977", "{user}");
        assert!(!compose.contains("977"), "{compose}");
        assert!(super::setup_sources().contains("SEARXNG_USER=ai-searxng\n"));
        // Its two writable places are small tmpfs of its own user, where nothing runs.
        for place in ["/tmp", "/var/cache/searxng"] {
            let line = compose.lines().find(|line| line.trim_start().starts_with(&format!("- {place}:"))).unwrap_or_else(|| panic!("{place} in\n{compose}"));
            assert!(line.contains(&format!("uid={uid},gid={gid},noexec,nosuid,nodev")) && line.contains("mode=0700"), "{line}");
        }
        assert!(!compose.contains("valkey") && !compose.contains("privileged") && !compose.contains("cap_add"), "{compose}");
        let settings = rendered_file("", "/etc/ai-router/searxng/config/settings.yml");
        for line in ["use_default_settings: true\n", "  secret_key: \"rendered-searxng-secret-key\"\n", "  limiter: false\n", "  formats:\n    - html\n    - json\n", "engines:\n  - name: bing\n    disabled: false\n  - name: yahoo\n    disabled: false\n"] {
            assert!(settings.contains(line), "{line} in\n{settings}");
        }
        assert!(!settings.contains("valkey") && !settings.contains("bind_address"), "{settings}");
        // Only root (AI-Router) connects to the port, before any nat could send it to the
        // container; only root sends out through the bridge, before nat and after it; the
        // container starts nothing toward this machine.
        let guard = rendered_file("", "/etc/ai-router/loopback-guard/static.nft");
        let chain = |name: &str| -> String {
            guard.split(&format!("chain {name} {{\n")).nth(1).and_then(|rest| rest.split("\n  }").next()).unwrap_or_else(|| panic!("the chain {name} in\n{guard}")).to_string()
        };
        let early = chain("output_before_nat");
        assert!(early.contains("type filter hook output priority raw;"), "{guard}");
        assert!(early.contains("tcp dport 8790 fib daddr type local meta skuid != { 0 } reject with tcp reset"), "{guard}");
        assert!(!chain("output").contains("8790"), "the port is checked before nat only:\n{guard}");
        assert!(chain("output").contains("oifname \"ai-searxng\" meta skuid != { 0 } reject"), "{guard}");
        let post = chain("postrouting");
        assert!(post.contains("type filter hook postrouting priority filter;") && post.contains("oifname \"ai-searxng\" meta skuid != { 0 } drop"), "{guard}");
        assert!(chain("input").contains("iifname \"ai-searxng\" ct state new reject"), "{guard}");
        // The port's listener is Docker's proxy: no other may take it while SearXNG is down.
        let owner = rendered_file("", "/etc/ai-router/loopback-guard/owner-searxng.nft");
        assert!(owner.contains("tcp dport 8790 socket cgroupv2 level") && owner.contains("\"system.slice/docker.service\"") && owner.contains("reject with tcp reset"), "{owner}");
        // The unit starts the container, waits on it (Restart= starts a SearXNG that died again,
        // as a restart policy of Docker's would, but after the guard), and follows Docker.
        let unit = rendered_file("", "/etc/systemd/system/ai-searxng.service");
        for line in [
            "Requires=docker.service ai-loopback-guard.service\n",
            "PartOf=docker.service\n",
            "Type=simple\n",
            "Restart=always\n",
            "ExecStartPre=+/usr/sbin/nft -f /etc/ai-router/loopback-guard/owner-searxng.nft\n",
            "ExecStart=/bin/sh -c '/usr/bin/docker compose --project-name ai-searxng --file /etc/ai-router/searxng/compose.yml up --detach --wait --remove-orphans && exec /usr/bin/docker compose --project-name ai-searxng --file /etc/ai-router/searxng/compose.yml wait searxng'\n",
            // Not while Docker is down: its restart waits for this stop (93-searxng.sh).
            "ExecStop=-/bin/sh -c 'systemctl is-active --quiet docker.service || exit 0; exec /usr/bin/docker compose --project-name ai-searxng --file /etc/ai-router/searxng/compose.yml down'\n",
        ] {
            assert!(unit.contains(line), "{line} in\n{unit}");
        }
        // No user is put in the docker group, the router's unit included.
        let router = rendered_file("", "/etc/systemd/system/ai-router.service");
        assert!(!router.lines().any(|line| (line.starts_with("SupplementaryGroups=") || line.starts_with("Group=")) && line.contains("docker")), "{router}");
        assert!(!super::setup_sources().contains("-G docker"), "no user is put in the docker group");

        // Off, or the operator's own SearXNG: none of it is written.
        for settings in ["INSTALL_SEARXNG = false", "AI_ROUTER_SEARXNG_URL = \"https://search.example.com/sx\""] {
            let root = rendered(settings);
            for file in ["etc/ai-router/searxng/compose.yml", "etc/ai-router/searxng/config/settings.yml", "etc/ai-router/loopback-guard/owner-searxng.nft", "etc/systemd/system/ai-searxng.service"] {
                assert!(!root.join(file).exists(), "{settings}: {file}");
            }
            let guard = std::fs::read_to_string(root.join("etc/ai-router/loopback-guard/static.nft")).unwrap();
            assert!(!guard.contains("8790") && !guard.contains("ai-searxng"), "{settings}:\n{guard}");
        }
    }

    /// The router (root, the owner of Docker's socket whatever its groups) does not see Docker's
    /// socket or containerd's, whatever the extra text says: it runs no container (`run_code` was
    /// the chat's). It starts after the units that make them.
    #[test]
    fn the_router_does_not_see_docker() {
        let hidden = "InaccessiblePaths=-/run/docker.sock -/run/containerd\n";
        let router = rendered_file("", "/etc/systemd/system/ai-router.service");
        assert!(router.contains(hidden), "{router}");
        let after = router.lines().find_map(|line| line.strip_prefix("After=")).expect("After=");
        assert!(after.split(' ').any(|unit| unit == "docker.socket") && after.split(' ').any(|unit| unit == "containerd.service"), "{after}");
        let extra = rendered_file("AI_ROUTER_EXTRA_TOML = \"\"\"\n[arbiter]\nmargin_mb = 256\n\"\"\"", "/etc/systemd/system/ai-router.service");
        assert!(extra.contains(hidden), "{extra}");
    }

    /// apply-config's list of the files it may write leaves out a place that is not there (Ollama's
    /// unit where INSTALL_OLLAMA is false) rather than end the phase under errexit and pipefail: find
    /// answers 1 for a path that is missing (ai-router-web-search-w3-2026-11-08.md).
    #[test]
    fn the_checksums_of_the_configuration_leave_out_what_is_not_there() {
        let missing = ["/etc/ai-router", "/etc/systemd/system/ollama.service"].iter().any(|path| !std::path::Path::new(path).exists());
        let (ok, out, error) = run_setup_functions(&["config_checksums"], "set -Eeuo pipefail", "config_checksums >/dev/null\necho listed");
        assert!(ok && out == "listed\n", "{out}{error}");
        // The machine the test runs on lacks one of them, or there is nothing to show.
        if missing {
            let find = std::process::Command::new("find").args(["/etc/systemd/system/ollama.service", "/etc/ai-router", "-type", "f"]).output().unwrap();
            assert!(!find.status.success(), "find answers 1 for a missing path, as the old list made it do");
        }
    }

    /// A setting that goes to a service's env file (a, w, l) reaches the
    /// container first (c): the container's installer reads only what the host
    /// sends it, so a row with an env-file letter and no `c` writes an empty
    /// value (the image embedding model was empty on the first dev setup).
    #[test]
    fn a_setting_for_an_env_file_is_sent_to_the_container() {
        let settings = repo_file("../../setup/host/10-settings.sh");
        let table = settings.split("settings_table() {\n  cat <<'TABLE'\n").nth(1).expect("the table").split("\nTABLE\n").next().unwrap();
        let mut checked = 0;
        for line in table.lines().filter(|line| !line.is_empty() && !line.starts_with('#')) {
            let mut fields = line.splitn(4, '|');
            let (name, dests) = (fields.next().unwrap(), fields.next().unwrap());
            if dests.contains('x') {
                continue;
            }
            if dests.contains(['a', 'w', 'l']) {
                assert!(dests.contains('c'), "{name} has {dests}: the value never reaches the env file");
                checked += 1;
            }
        }
        assert!(checked > 20, "{checked}");
    }
}
