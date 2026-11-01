//! Guards of the setup script: tests that read async-setup.sh and the files
//! it runs (setup/), and hold them to what the security reviews decided.
//! The defaults it writes for the settings are held to theirs in
//! `common::settings`.

/// The setup's shell, as one text: async-setup.sh and every file of setup/
/// (the libraries, the host's steps, the container's installer, the dev
/// steps), each directory in the order of its names. Tests read a function or
/// a line wherever the split put it (architecture-review-setup-split-2026-10-18.md).
#[cfg(any(test, feature = "test-support"))]
pub fn setup_sources() -> String {
    let root = std::path::Path::new(crate::source_scan::BACKEND_DIR).join("../..");
    let mut text = std::fs::read_to_string(root.join("async-setup.sh")).expect("async-setup.sh");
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

/// What `./async-setup.sh render` writes for a main node that listens on
/// the loopback (so no authentication can be, and its guards are in), with
/// the TOML lines of `extra` on top (a line `--dev` renders the dev mode):
/// the directory the files are under. Each set of settings is rendered
/// once in a test run. The tests read what the setup writes, rather than
/// the shell that writes it (architecture-review-setup-render-2026-10-18.md).
#[cfg(any(test, feature = "test-support"))]
pub fn rendered(extra: &str) -> std::path::PathBuf {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static RENDERS: OnceLock<Mutex<HashMap<String, std::path::PathBuf>>> = OnceLock::new();
    let mut renders = RENDERS.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(root) = renders.get(extra) {
        return root.clone();
    }
    let dir = std::env::temp_dir().join(format!("rag-setup-render-{}-{}", std::process::id(), renders.len()));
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
    command.arg(std::path::Path::new(crate::source_scan::BACKEND_DIR).join("../../async-setup.sh")).arg("render").arg(dir.join("out"));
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

    const COMPOSE: &str = "/etc/rag-system/support-services/docker-compose.yml";

    /// A file the setup writes a secret into (a password, a key, a token) is
    /// made private before the secret goes in: `cat >file <<EOF` under root's
    /// umask makes a new file 0644, readable until a chmod after it
    /// (security-review-2026-10-07.md SC-74; SR-37 and PA-179 for the
    /// others). Every file goes through emit_file, which sets the mode before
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
        for file in ["etc/caddy/Caddyfile", "etc/rag-system/backend.env", "etc/rag-system/searxng/settings.yml", "etc/sssd/sssd.conf"] {
            assert!(secret_files.iter().any(|found| found == file), "{file} not among {secret_files:?}");
        }
        assert!(secret_files.iter().any(|found| found.ends_with("docker-compose.yml")), "{secret_files:?}");
        // The configuration (what render_config writes) goes through emit_file,
        // not a redirection to its path.
        let script = super::setup_sources();
        let redirect = regex::Regex::new(r#"(cat|printf|echo)[^\n|]*>\s*"?/etc/(rag-system|systemd|caddy|sssd|samba|tmpfiles\.d|ImageMagick)"#).unwrap();
        let found: Vec<&str> = script.lines().filter(|line| redirect.is_match(line)).collect();
        assert!(found.is_empty(), "{found:#?}");
    }

    /// The LDAP outpost is made on a network of its own, which publishes on
    /// 127.0.0.1 only, and Authentik's server is on it too (the outpost
    /// reaches it by name). With no address, 389 / 636 were published on
    /// every address of the container (security-review-2026-10-07.md SC-73).
    #[test]
    fn the_ldap_outpost_publishes_on_the_loopback_only() {
        let compose = rendered_file("", COMPOSE);
        let networks = compose.split("\nnetworks:\n").nth(1).expect("the networks");
        assert!(
            networks.contains("  ldap:\n    driver_opts:\n      com.docker.network.bridge.host_binding_ipv4: \"127.0.0.1\""),
            "{networks}"
        );
        let server = compose.split("\n  authentik-server:\n").nth(1).unwrap();
        let server = &server[..server.find("\n  authentik-worker:\n").unwrap()];
        assert!(server.contains("    networks:\n      - identity\n") && server.contains("      - ldap\n"), "{server}");
        let authentik = repo_file("../../scripts/setup/configure_authentik.py");
        assert!(authentik.contains("\"docker_network\": \"ragstack_ldap\","), "the outpost's network");
    }

    /// Authentik is not given a bootstrap token (it made akadmin's API token
    /// from it, with no expiry, on every start); the setup makes one for its
    /// run of configure_authentik.py, which deletes it and the old one when it
    /// ends (security-review-2026-10-07.md SC-76).
    #[test]
    fn authentik_keeps_no_api_token_of_the_setup() {
        let script = super::setup_sources();
        let compose = rendered_file("", COMPOSE);
        assert!(!compose.contains("AUTHENTIK_BOOTSTRAP_TOKEN"), "the setup still hands Authentik a bootstrap token");
        assert!(!script.contains("\nAUTHENTIK_BOOTSTRAP_TOKEN|"), "the setting is gone");
        assert!(script.contains("expires=now() + timedelta(minutes=30)"), "the run's token expires");
        let authentik = repo_file("../../scripts/setup/configure_authentik.py");
        assert!(authentik.contains("token = os.environ[\"AUTHENTIK_SETUP_TOKEN\"]"));
        assert!(authentik.contains("atexit.register(revoke_tokens)"));
        assert!(authentik.contains("for identifier in (os.environ[\"AUTHENTIK_SETUP_TOKEN_IDENTIFIER\"],):"));
    }

    /// Each compose service is on the networks of what it talks to only, so
    /// Collabora (which parses documents) reaches none of the others; and
    /// Authentik takes X-Forwarded-For only from its network's gateway, where
    /// Caddy's requests come from (security-review-2026-10-07.md SC-80).
    #[test]
    fn the_support_services_are_kept_apart() {
        let script = super::setup_sources();
        let compose = rendered_file("", COMPOSE);
        let services = compose.split("\nnetworks:\n").next().unwrap();
        let expected: &[(&str, &[&str])] = &[
            ("qdrant", &["qdrant"]),
            ("core", &["search"]),
            ("valkey", &["search"]),
            ("collabora", &["office"]),
            ("authentik-postgresql", &["identity"]),
            ("authentik-server", &["identity", "ldap"]),
            ("authentik-worker", &["identity"]),
        ];
        // Each service's lines, by the `  name:` that starts it.
        let mut blocks: Vec<(String, Vec<&str>)> = Vec::new();
        for line in services.lines().skip_while(|line| *line != "services:").skip(1) {
            match line.strip_prefix("  ").and_then(|rest| rest.strip_suffix(':')) {
                Some(name) if !name.starts_with(' ') => blocks.push((name.to_string(), Vec::new())),
                _ => {
                    if let Some((_, lines)) = blocks.last_mut() {
                        lines.push(line);
                    }
                }
            }
        }
        let names: Vec<&str> = blocks.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, expected.iter().map(|(name, _)| *name).collect::<Vec<_>>(), "a service without its networks here");
        for ((name, lines), (_, networks)) in blocks.iter().zip(expected) {
            let listed: Vec<&str> = lines
                .iter()
                .skip_while(|line| **line != "    networks:")
                .skip(1)
                .take_while(|line| line.starts_with("      "))
                .filter_map(|line| line.trim().strip_prefix("- "))
                .collect();
            assert_eq!(&listed, networks, "{name}");
        }
        // The gateway the render stands in for (RENDERED_IDENTITY_GATEWAY).
        assert!(compose.contains("      AUTHENTIK_LISTEN__TRUSTED_PROXY_CIDRS: \"172.30.0.1/32\"\n"));
        assert!(compose.contains("  identity:\n    external: true\n    name: ragstack_identity\n"));
        assert!(script.contains("docker network create --label rag-system.network=identity ragstack_identity"));
    }

    /// dev's Vite runs as a user of its own, and so does the install before it:
    /// the tree is the host's repository, which the container's uid 1000 can
    /// write, and what root does in it follows a link that uid put there. The
    /// one step that is root's (`+`) touches only the state outside the tree
    /// (security-review-2026-10-07.md SC-79, security-review-2026-10-10.md
    /// SD-93).
    #[test]
    fn the_dev_frontend_does_not_run_the_tree_as_root() {
        let script = super::setup_sources();
        let unit = rendered_file("--dev", "/etc/systemd/system/rag-frontend-dev.service");
        assert!(unit.contains("\nUser=rag-frontend-dev\nGroup=rag-frontend-dev\n"), "{unit}");
        assert!(unit.contains("pnpm install --frozen-lockfile --prefer-offline --ignore-scripts --ignore-pnpmfile"));
        let pre: Vec<&str> = unit.lines().filter(|line| line.starts_with("ExecStartPre")).collect();
        let (root, user): (Vec<&str>, Vec<&str>) = pre.iter().partition(|line| line.starts_with("ExecStartPre=+"));
        // The step that is root's does not name the tree; the install, which
        // reads the tree's lock files and .npmrc, is the Vite user's.
        assert_eq!(root.len(), 1, "{pre:?}");
        assert!(!root[0].contains("/opt/rag-system"), "{}", root[0]);
        assert_eq!(user.len(), 1, "{pre:?}");
        assert!(user[0].contains("pnpm install"), "{}", user[0]);
        // Vite does not write a bundled copy of its config into node_modules
        // for root to prepare a directory for, and the preview runtime's cache
        // is in the cache directory the unit already has.
        assert!(unit.contains("pnpm dev --configLoader runner "));
        // Vite proxies to the backend's port, which the setting decides
        // (vite.config.ts reads FS_API_PORT).
        assert!(unit.contains("\nEnvironment=FS_API_PORT=3000\n"), "{unit}");
        assert!(!unit.contains("install -d -o rag-frontend-dev -g rag-frontend-dev node_modules"));
        assert!(!unit.contains(".vite-temp") && !unit.contains(".cache/tsx-preview-runtime"));
        // A missing path in ReadWritePaths= would stop the unit at NAMESPACE
        // before the root step that makes it has run.
        let paths = unit.lines().find_map(|line| line.strip_prefix("ReadWritePaths=")).expect("ReadWritePaths");
        assert!(paths.split(' ').all(|path| path.starts_with('-')), "{paths}");
        // `%s` in a unit is the user's shell.
        assert!(!unit.contains("printf \"%s"), "{unit}");
        assert!(unit.contains("\nNoNewPrivileges=yes\n") && unit.contains("\nProtectSystem=strict\n"));
        assert!(script.contains("\nRAG_FRONTEND_DEV_USER=rag-frontend-dev\n"));
        // Vite reads the same cache directory the unit sets.
        let config = repo_file("../frontend-web/vite.config.ts");
        assert!(config.contains("join(process.env.XDG_CACHE_HOME, 'tsx-preview-runtime')"));
        assert!(unit.contains("\nEnvironment=XDG_CACHE_HOME=/var/lib/rag-system/dev/frontend-cache\n"));
    }

    /// The tree is one pnpm workspace (pnpm-workspace-2026-11-01.md): the pnpm
    /// version is written once, in the root's package.json (the setup's
    /// frontend_pnpm_version.py and CI read it there); one lock file at the
    /// root names each app as an importer; and dev's Vite unit, which installs
    /// the whole workspace under ProtectSystem=strict, may write the
    /// node_modules of the root and of each app (a new app is named in the
    /// unit's ReadWritePaths=, and this fails until it is).
    #[test]
    fn the_tree_is_one_pnpm_workspace_that_the_dev_unit_can_install() {
        let root = std::path::Path::new(crate::source_scan::BACKEND_DIR).join("../..");
        let read = |relative: &str| repo_file(&format!("../../{relative}"));
        let manifest = |text: &str| serde_json::from_str::<serde_json::Value>(text).expect("package.json");
        assert!(read("pnpm-workspace.yaml").lines().any(|line| line.trim() == "- apps/*"));
        let top = manifest(&read("package.json"));
        let manager = top["packageManager"].as_str().expect("packageManager");
        assert!(manager.starts_with("pnpm@") && manager.contains("+sha512."), "{manager}");
        let lock = read("pnpm-lock.yaml");
        let unit = rendered_file("--dev", "/etc/systemd/system/rag-frontend-dev.service");
        let paths = unit.lines().find_map(|line| line.strip_prefix("ReadWritePaths=")).expect("ReadWritePaths");
        assert!(paths.split(' ').any(|path| path == "-/opt/rag-system/node_modules"), "{paths}");
        let mut apps = 0;
        for entry in std::fs::read_dir(root.join("apps")).expect("apps") {
            let dir = entry.expect("entry").path();
            let name = dir.file_name().unwrap().to_string_lossy().to_string();
            let Ok(text) = std::fs::read_to_string(dir.join("package.json")) else { continue };
            apps += 1;
            assert!(manifest(&text).get("packageManager").is_none(), "{name}: the pnpm version is the root's alone");
            assert!(!dir.join("pnpm-lock.yaml").exists(), "{name}: the lock file is the root's alone");
            assert!(lock.lines().any(|line| line == format!("  apps/{name}:")), "{name} is not an importer of pnpm-lock.yaml");
            assert!(paths.split(' ').any(|path| path == format!("-/opt/rag-system/apps/{name}/node_modules")), "{name}: {paths}");
        }
        assert!(apps >= 2);
    }

    /// dev's setup does not build what the tree holds as root: the AI workers'
    /// Python environment, the backend (cargo runs the tree's build scripts
    /// and proc-macros) and the pnpm version go through a user of its own,
    /// with an empty environment and no new privileges, and root writes in
    /// the tree only the directory that is handed to the Vite user
    /// (security-review-fixes-2026-10-10.md SD-93). They are the production setup's
    /// functions, run in the installer's dev phase on the mounted tree, with
    /// the build user and the dev places as the profile's values
    /// (architecture-review-dev-profile-2026-10-19.md).
    #[test]
    fn the_dev_setup_builds_the_tree_as_a_user_of_its_own() {
        let script = super::setup_sources();
        let body = |name: &str| -> String {
            let rest = script.split(&format!("\n{name}() {{\n")).nth(1).unwrap_or_else(|| panic!("{name}"));
            rest[..rest.find("\n}\n").unwrap()].to_string()
        };
        // The profile: the dev tree is built by its own user into its own places.
        assert!(script.contains("  BUILD_STATE_DIR=$RAG_STATE_DIR/dev\n  BUILD_USER=rag-dev-build\n"));
        assert!(script.contains("\nBACKEND_TARGET_DIR=$BUILD_STATE_DIR/backend-target\nAI_WORKER_VENV=$BUILD_STATE_DIR/ai-worker-venv\n"));
        let switch = body("as_build_user");
        assert!(switch.contains("setpriv --reuid=\"$BUILD_USER\" --regid=\"$BUILD_USER\" --init-groups --no-new-privs -- \\\n    env -i "), "{switch}");
        let user = body("ensure_dev_build_user");
        assert!(user.contains("useradd --system --user-group --no-create-home --home-dir \"$BUILD_HOME\" --shell /usr/sbin/nologin"));
        // What is inside the user's home is the user's: root does not
        // `install -d` there (it would follow a link the user left), only the
        // user makes the temporary directory.
        assert!(user.contains("install -d -o \"$BUILD_USER\" -g \"$BUILD_USER\" -m 0700 \"$BUILD_HOME\"\n"), "{user}");
        assert!(user.contains("as_build_user mkdir -p -m 0700 \"$BUILD_HOME/tmp\""), "{user}");
        // The user exists before the dev phase: the unit-writing step of the
        // worker phase makes it.
        assert!(script.contains("    ensure_frontend_dev_user\n    ensure_dev_build_user\n"));
        // Every command that reads the tree's Python is the build user's.
        let logical = script.replace("\\\n", " ");
        let tree_python = format!("{}\n{}", body("install_ai_worker"), body("frontend_pnpm_version")).replace("\\\n", " ");
        for line in tree_python.lines().filter(|line| !line.contains("sha256sum") && (line.contains("install_worker_requirements.py") || line.contains("frontend_pnpm_version.py") || line.contains("-m venv") || line.contains("-m pip"))) {
            assert!(line.contains("as_build_user "), "{line}");
        }
        // cargo: the dev tree's build is the user's, with a toolchain it can
        // read, and no build goes on past a Cargo.lock that is out of date.
        let cargo = body("cargo_build");
        assert!(cargo.contains("as_build_user env PATH=\"$toolchain/bin:"), "{cargo}");
        assert!(cargo.contains("CARGO_HOME=\"$BUILD_HOME/cargo\" CARGO_TARGET_DIR=\"$BACKEND_TARGET_DIR\""), "{cargo}");
        assert!(logical.lines().filter(|line| line.contains("cargo build")).all(|line| line.contains("cargo build --release --locked")));
        // node_modules is the Vite user's, handed over without following links.
        let frontend = body("prepare_dev_frontend");
        assert!(frontend.contains("rm -f \"$node_modules\"") && frontend.contains("chown -R -h \"$RAG_FRONTEND_DEV_USER:$RAG_FRONTEND_DEV_USER\" \"$node_modules\""));
        // The dev phase is the installer the host pushed, not a file of the
        // mounted tree, and runs the production setup's build jobs.
        assert!(body("run_install_dev").contains("bash /root/rag-container-install.sh --phase dev"));
        assert!(!script.contains("bash -s <\"$SCRIPT_DIR/setup/dev/"));
        let dev = body("dev_container");
        assert!(dev.contains("run_container_jobs \"${BUILD_JOBS[@]}\"") && dev.contains("start_app_units"), "{dev}");
        assert!(body("run_parallel_setup_phase").contains("|| jobs+=(\"${BUILD_JOBS[@]}\")"));
        // The dev units run what the dev phase built.
        let backend = rendered_file("--dev", "/etc/systemd/system/rag-backend.service");
        assert!(backend.contains("\nExecStart=/var/lib/rag-system/dev/backend-target/release/fs"), "{backend}");
        let backend = rendered_file("", "/etc/systemd/system/rag-backend.service");
        assert!(backend.contains("\nExecStart=/var/lib/rag-system/backend-target/release/fs"), "{backend}");
    }

    /// Ollama runs in the rag-ai units' sandbox, with its models bound back
    /// over the hidden data directory (security-review-2026-10-07.md SC-25).
    #[test]
    fn ollama_runs_in_the_ai_units_sandbox() {
        let script = super::setup_sources();
        let sandbox = rendered_file("", "/etc/systemd/system/ollama.service.d/sandbox.conf");
        assert!(sandbox.starts_with("[Service]\n"), "{sandbox}");
        // Its home and the models are what it writes; the data directory is hidden.
        for line in ["\nProtectSystem=strict\n", "\nNoNewPrivileges=yes\n", "\nReadWritePaths=/usr/share/ollama\n", "\nTemporaryFileSystem=/srv/rag-data:ro\n", "\nBindPaths=/srv/rag-data/cache/ollama/models\n"] {
            assert!(sandbox.contains(line), "{line} in\n{sandbox}");
        }
        let install = script.split("\ninstall_ollama() {\n").nth(1).expect("install_ollama");
        let install = &install[..install.find("\n}\n").unwrap()];
        assert!(install.find("  write_ollama_units\n").unwrap() < install.find("systemctl restart ollama").unwrap());
        // What lies outside the data directory is its drop-in too (SD-54).
        assert!(install.find("  apply_storage_hide ollama\n").unwrap() < install.find("systemctl restart ollama").unwrap());
    }

    /// Ollama asks for no key: on the node only the users that talk to it may
    /// connect (security-review-2026-10-07.md SC-24). Caddy is not one of them
    /// since the AI gateway that passed its inference through is gone: its
    /// client is AI-Router (root), the index worker and Ollama's own runners.
    #[test]
    fn ollama_is_reached_for_inference_by_its_own_clients_only() {
        let script = super::setup_sources();
        assert!(!script.contains("ai_gateway_caddy_block") && !script.contains("AI_GATEWAY"), "the AI gateway is AI-Router's now");
        let guard = script.split("\nwrite_loopback_guard() {\n").nth(1).expect("the guard");
        assert!(guard.contains("tcp dport ${port} fib daddr type local meta skuid != { ${uids} } reject with tcp reset"));
        assert!(guard.contains("uids=\"$(guard_uid_list \"$RAG_INDEX_USER\" ollama)\""));
        let services = script.split("\nwrite_systemd_services() {\n").nth(1).unwrap();
        assert!(services.contains("\n  write_loopback_guard require\n  start_loopback_guard\n"));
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
        assert!(
            script.lines().all(|line| !line.trim_start().starts_with("destroy ")),
            "an nft statement that an older kernel refuses"
        );
        let table = script.split("\nguard_service_table() {").nth(1).expect("the service table");
        assert!(table.contains("add table inet ${table}\ndelete table inet ${table}\ntable inet ${table} {"));
        let guard = script.split("\nwrite_loopback_guard() {\n").nth(1).expect("the guard");
        let guard = &guard[..guard.find("\nstart_loopback_guard() {\n").expect("the loader")];
        assert!(guard.contains("add table inet rag_loopback_guard\ndelete table inet rag_loopback_guard\ntable inet rag_loopback_guard {"));
        assert!(guard.contains("ExecStop=-/usr/sbin/nft delete table inet rag_loopback_guard"));
        // Ollama and Caddy do not start without it, and not before it.
        assert!(guard.contains("ollama.service.d/guard.conf") && guard.contains("caddy.service.d/loopback-guard.conf"));
        assert!(guard.matches("Requires=rag-loopback-guard.service\nAfter=rag-loopback-guard.service").count() >= 2);
        let loader = script.split("\nstart_loopback_guard() {\n").nth(1).expect("the loader");
        let loader = &loader[..loader.find("\n}\n").unwrap()];
        assert!(loader.contains("systemctl reload-or-restart rag-loopback-guard ||\n    die "));
        assert!(loader.contains("guard_table_has rag_loopback_guard 'reject with tcp reset' ||\n    die "));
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
        // ... and Caddy's ports open only after it has been written.
        let workers = script.split("\nworkers_container() {\n").nth(1).unwrap();
        assert!(
            workers.find("write_loopback_guard_early").unwrap() < workers.find("run_timed_step \"Writing Caddy configuration\"").unwrap()
        );
    }

    /// What each guarded service lets through (security-review-2026-10-10.md
    /// SD-91, SD-17, SD-47, SD-90, SD-89): the cgroup of the service is named
    /// for every port of its sockets, the Whisper service's own port is left
    /// out of whisper-server's rule, and the services start with their table
    /// loaded.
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
        // Ollama: root, the index worker, Caddy, Ollama; every port of its cgroup.
        assert!(guard.contains("rag_guard_ollama \"$LOOPBACK_GUARD_MARK_OLLAMA\" system.slice/ollama.service \"$uids\""));
        assert!(guard.contains("ExecStartPre=+/usr/sbin/nft -f ${dir}/ollama.nft"));
        // whisper-server: rag-ai and root, the service's own port (the list's,
        // which the service reads too) excepted.
        assert!(guard.contains("system.slice/rag-whisper.service \\\n      \"$(guard_uid_list \"$RAG_AI_USER\")\" \"$(ai_service_port whisper)\""));
        assert!(script.contains("ExecStartPre=+/usr/sbin/nft -f ${LOOPBACK_GUARD_DIR}/whisper.nft"));
        // Whose listener may take an AI service's port (41): each unit loads
        // its own table at every start, as its cgroup is new each time, and
        // the table lets only a socket in that cgroup through.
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
        // AI-Router's port on the loopback: root, Caddy (the opened port) and the
        // index worker. Authentik: root and Caddy.
        assert!(guard.contains("tcp dport ${AI_ROUTER_LISTEN_PORT} fib daddr type local meta skuid != { $(guard_uid_list \"$RAG_INDEX_USER\" caddy) } reject with tcp reset"));
        assert!(guard.contains("tcp dport { ${AUTHENTIK_HTTP_PORT}, ${AUTHENTIK_HTTPS_PORT} } meta skuid != { $(guard_uid_list caddy) } reject with tcp reset"));
        assert!(guard.contains("ip daddr { 127.0.0.0/8${subnet:+, $subnet} }"));
        // Caddy's ports for the proxy devices: root only.
        assert!(guard.contains("tcp dport { $(guard_caddy_proxy_ports) } meta skuid != 0 reject with tcp reset"));
    }

    /// Caddy listens on every address of the container. Where the app can run
    /// without a sign-in, the app's ports take connections from the loopback
    /// (the LXD proxy devices) and the Docker bridges (Collabora's call back to
    /// the app) only, not from eth0 on the LXD bridge (security-review-2026-10-10.md
    /// SD-40). Caddy is not bound to 127.0.0.1: that would shut the Docker
    /// bridges out too. Collabora's bridge is named by the setup (rag-office),
    /// not a br-*, and is let in by its name: without it every document showed
    /// "unauthorized WOPI host" (collabora-wopi-callback-reset-2026-10-27.md).
    #[test]
    fn the_apps_ports_do_not_take_connections_from_the_lxd_bridge_where_no_auth_can_be() {
        let script = super::setup_sources();
        let run = |bridge: &str, env: &str| {
            let prelude = format!(
                "office_network_bridge() {{ printf '%s' '{bridge}'; }}\nAPP_SERVICE_PORT=28080\nCADDY_PROXY_PORT_APP=28081\n{env}"
            );
            run_setup_functions(&["guard_app_input_chain"], &prelude, "guard_app_input_chain")
        };
        let rule = |interfaces: &str| format!("tcp dport {{ 28080, 28081 }} iifname != {{ {interfaces} }} reject with tcp reset");
        let (ok, chain, _) = run("rag-office", "RAG_NO_AUTH_ALLOWED=true");
        assert!(ok && chain.contains("hook input"), "{chain}");
        assert!(chain.contains(&rule(r#""lo", "docker0", "br-*", "rag-office""#)), "{chain}");
        // A network compose made keeps its br-<id>, which br-* already covers;
        // with no network yet (the parallel phase), Docker's bridges only.
        for bridge in ["br-0123456789ab", ""] {
            let (ok, chain, _) = run(bridge, "RAG_NO_AUTH_ALLOWED=true");
            assert!(ok && chain.contains(&rule(r#""lo", "docker0", "br-*""#)), "{bridge}: {chain}");
        }
        // Where no-auth cannot be, or on an AI node, nothing.
        for env in ["RAG_NO_AUTH_ALLOWED=false", "RAG_NO_AUTH_ALLOWED=true\nRAG_NODE_ROLE=ai"] {
            let (ok, chain, _) = run("rag-office", env);
            assert!(ok && chain.is_empty(), "{env}: {chain}");
        }
        // The chain is in the static table, which the guard unit loads.
        let guard = script.split("\nwrite_loopback_guard() {\n").nth(1).unwrap();
        let guard = &guard[..guard.find("\nstart_loopback_guard() {\n").unwrap()];
        assert!(guard.contains("${rules}  }\n$(guard_app_input_chain)\n}\n${office_table}\nEOF\n"));
        // What decides it: a loopback bind or the operator's ALLOW_NO_AUTH_REMOTE,
        // passed into the container.
        assert!(script.contains("\"${ALLOW_NO_AUTH_REMOTE,,}\" == \"true\" ]]; then\n    RAG_NO_AUTH_ALLOWED=true"));
        assert!(script.contains("printf 'RAG_NO_AUTH_ALLOWED=%q\\n' \"${RAG_NO_AUTH_ALLOWED:-false}\""));
        // No site of Caddy's is bound to a single address.
        let sites = script.lines().filter(|line| line.contains("http://:${")).count();
        assert!(sites >= 3);
        assert!(script.lines().filter(|line| line.contains("http://:${")).all(|line| !line.contains("127.0.0.1")));
    }

    /// With no sign-in the administrator is whoever reaches the backend, and
    /// the backend lets in only Caddy's key (api/util.rs ThroughProxy). The
    /// connection is turned away as well for the uids that have no business
    /// there (security-review-2026-10-12.md SE-14): the backend's port for all
    /// but root, Caddy and the index worker (the AI services hold no key to
    /// show it, ai-backend-api-keys-2026-10-28.md), Caddy's app port for all
    /// but root.
    /// Only where no-auth can be, and not on an AI node (no app, no backend).
    #[test]
    fn the_backends_and_the_apps_ports_turn_away_other_uids_where_no_auth_can_be() {
        let script = super::setup_sources();
        let rules = script.split("\nguard_app_output_rules() {\n").nth(1).expect("the output rules");
        let rules = &rules[..rules.find("\n}\n").unwrap()];
        assert!(rules.contains("[[ \"${RAG_NO_AUTH_ALLOWED:-false}\" == \"true\" && \"${RAG_NODE_ROLE:-full}\" != \"ai\" ]] || return 0"));
        assert!(rules.contains("tcp dport %s fib daddr type local meta skuid != { %s } reject with tcp reset"));
        assert!(rules.contains("\"$FS_API_PORT\" \"$(guard_uid_list caddy \"$RAG_INDEX_USER\")\""));
        assert!(rules.contains("tcp dport %s fib daddr type local meta skuid != 0 reject with tcp reset\\n' \"$APP_SERVICE_PORT\""));
        // Nothing of the services that a crafted file may have taken over:
        for user in ["ollama", "RAG_MCP_USER", "RAG_FRONTEND_DEV_USER", "BUILD_USER"] {
            assert!(!rules.contains(user), "{user} may connect");
        }
        // In the static table the unit loads.
        let guard = script.split("\nwrite_loopback_guard() {\n").nth(1).unwrap();
        let guard = &guard[..guard.find("\nstart_loopback_guard() {\n").unwrap()];
        assert!(guard.contains("app_rules=\"$(guard_app_output_rules)\""));
        assert!(guard.find("app_rules=\"$(guard_app_output_rules)\"").unwrap() < guard.find("emit_file \"$dir/static.nft\"").unwrap());
        // And in the rendered table, for the backend's port and the app's.
        let table = rendered_file("", "/etc/rag-system/loopback-guard/static.nft");
        assert!(table.contains("tcp dport 3000 fib daddr type local meta skuid != { 0, "), "{table}");
        assert!(table.contains("tcp dport 28080 fib daddr type local meta skuid != 0 reject with tcp reset"), "{table}");
    }

    /// The AI services this repository runs ask for no key: another node
    /// reaches them through AI-Router, which checks one, and on the node only
    /// root (AI-Router, the backend) and the index worker may connect to their
    /// ports. The services' own user (rag-ai) is not among them, and Caddy,
    /// which opens AI-Router only, is not (ai-backend-api-keys-2026-10-28.md).
    #[test]
    fn only_the_callers_of_the_ai_services_may_connect_to_them() {
        let table = rendered_file("", "/etc/rag-system/loopback-guard/static.nft");
        let ports: Vec<String> = crate::ai_services::services()
            .iter()
            .filter(|service| matches!(service.runtime, Some(crate::ai_services::Runtime::AiWorker | crate::ai_services::Runtime::Whisper)))
            .filter_map(|service| service.port.map(|port| port.to_string()))
            .collect();
        let rule = table
            .lines()
            .find(|line| line.contains(&format!("tcp dport {{ {} }}", ports.join(", "))))
            .unwrap_or_else(|| panic!("no rule for the AI services' ports {ports:?}:\n{table}"));
        assert!(rule.contains("fib daddr type local meta skuid != { 0, ") && rule.ends_with("reject with tcp reset"), "{rule}");
        assert_eq!(rule.matches(", ").count(), ports.len() - 1 + 1, "root and the index worker: {rule}");
        let script = super::setup_sources();
        let guard = script.split("\nwrite_loopback_guard() {\n").nth(1).unwrap();
        assert!(guard.contains("skuid != { $(guard_uid_list \"$RAG_INDEX_USER\") } reject with tcp reset"));
        // The services listen on the loopback, whatever the deployment.
        assert!(!script.contains("AI_WORKER_HOST") && !script.contains("WHISPER_SERVICE_HOST"));
        let worker = repo_file("../ai-worker/main.py");
        assert!(worker.contains("host=\"127.0.0.1\",") && !worker.contains("x_internal_token"));
    }

    /// AI-Router is opened by one Caddy site that goes to it on the loopback and
    /// keeps no key (the token is checked by the router, on every path but
    /// /healthz and the screen); a stream is not held back, an https public URL
    /// is kept to, and the screen and the admin API can be left off the opened
    /// port. Only a node that opens it has the site, and the keys of the old AI
    /// gateway are gone.
    #[test]
    fn ai_router_is_opened_by_one_site_that_keeps_no_key() {
        let script = super::setup_sources();
        assert!(!script.contains("AI_GATEWAY") && !script.contains("ai_gateway"), "the AI gateway and its keys are gone");
        let site_of = |extra: &str| -> Option<String> {
            let caddyfile = rendered_file(extra, "/etc/caddy/Caddyfile");
            caddyfile.split("http://:28090, ").nth(1).map(str::to_string)
        };
        assert!(site_of("").is_none(), "a node that does not open AI-Router has no site for it");
        let site = site_of("AI_ROUTER_PUBLIC = \"true\"").expect("the site");
        assert!(site.contains("reverse_proxy 127.0.0.1:8700 {\n        flush_interval -1\n"), "{site}");
        assert!(!site.contains("Authorization") && !site.contains("@unauthorized"), "no key in Caddy: {site}");
        assert!(!site.contains("Strict-Transport-Security"), "plain http: {site}");
        assert!(site.contains("@admin path /ui /ui/* /admin /admin/*"), "the screen is off the opened port unless the operator opens it: {site}");
        let open = site_of("AI_ROUTER_PUBLIC = \"true\"\nAI_ROUTER_ADMIN_PUBLIC = \"true\"").expect("the site");
        assert!(!open.contains("@admin"), "the screen open: {open}");
        let https = site_of("AI_ROUTER_PUBLIC = \"true\"\nAI_ROUTER_PUBLIC_URL = \"https://ai.example.com\"").expect("the site");
        assert!(https.contains("Strict-Transport-Security"), "{https}");
        assert!(https.contains("@admin path /ui /ui/* /admin /admin/*\n    respond @admin \"not served on this port\" 404"), "{https}");
        // The ai role opens it, and has no other site.
        let caddyfile = rendered_file("RAG_NODE_ROLE = \"ai\"", "/etc/caddy/Caddyfile");
        assert!(caddyfile.contains("http://:28090, "), "{caddyfile}");
        assert!(!caddyfile.contains("http://:28080"), "an AI node has no app site: {caddyfile}");
        // A secret of the ai role is the embedding server's key and nothing else.
        let roles = script.split("\nrole_secret_names() {\n").nth(1).unwrap();
        let roles = &roles[..roles.find("\n}\n").unwrap()];
        assert!(roles.contains("printf '%s\\n' LLAMA_CPP_EMBEDDING_SERVER_API_KEY"), "{roles}");
    }

    /// The setup's authentication switch is the operator's even when they wrote
    /// nothing (never listed in FS_ENV_DEFAULTED), and the settings screen may
    /// turn authentication off only where the setup says no-auth can be
    /// (FS_NO_AUTH_ALLOWED), the same condition as the guard above
    /// (security-review-fixes-2026-10-10.md SD-49).
    #[test]
    fn the_settings_screen_cannot_turn_authentication_off_past_the_setups_checks() {
        let script = super::setup_sources();
        assert!(script.contains("[[ \"$defaulted_name\" == FS_AUTH_ENABLED ]] && continue\n"));
        assert!(script.contains("env_line FS_NO_AUTH_ALLOWED \"${RAG_NO_AUTH_ALLOWED:-false}\"\n"));
        assert!(script.contains("\nFS_NO_AUTH_ALLOWED|x|!code|"));
        let allowed = script.split("  # 無認証に「なれる」構成か").nth(1).expect("the derivation");
        let allowed = &allowed[..allowed.find("\n  fi\n").unwrap()];
        assert!(allowed.contains("localhost|127(") && allowed.contains("ALLOW_NO_AUTH_REMOTE,,}\" == \"true\""), "{allowed}");
    }

    /// An LXD proxy device sends its PROXY header to a port of Caddy's own that
    /// only root reaches, not to the public one, where 127.0.0.1 is any local
    /// user (security-review-2026-10-10.md SD-89). The numbers are
    /// setup/constants.json's, for the host's devices and the container's Caddy.
    #[test]
    fn the_proxy_devices_connect_to_caddy_ports_that_only_root_reaches() {
        let script = super::setup_sources();
        let constants = crate::setup_constants::get();
        let ports = [constants.caddy_proxy_port_app, constants.caddy_proxy_port_auth, constants.caddy_proxy_port_ai];
        assert!(ports.iter().all(|port| ![28080, 29000].contains(port)) && ports[0] != ports[1] && ports[1] != ports[2], "{ports:?}");
        // The rendered Caddyfile reads the header on those ports only, from 127.0.0.1.
        let caddyfile = rendered_file("", "/etc/caddy/Caddyfile");
        assert!(caddyfile.contains(&format!("    servers :{} {{\n        listener_wrappers {{\n            proxy_protocol {{\n                allow 127.0.0.1/32\n", ports[0])), "{caddyfile}");
        assert!(caddyfile.contains(&format!("http://:28080, http://:{} {{", ports[0])), "{caddyfile}");
        let options = script.split("\ncaddy_global_options() {\n").nth(1).expect("the global options");
        let options = &options[..options.find("\n}\n").unwrap()];
        assert!(options.contains("servers :%s {"), "the wrapper is per port, not global");
        assert!(options.contains("allow 127.0.0.1/32"));
        assert!(!options.contains("    servers {"), "a wrapper on every server would read a header on the public ports");
        for site in [
            "http://:${APP_SERVICE_PORT}, http://:${CADDY_PROXY_PORT_APP} {",
            "http://:${AUTHENTIK_SERVICE_PORT}, http://:${CADDY_PROXY_PORT_AUTH} {",
            "http://:${AI_ROUTER_PORT}, http://:${CADDY_PROXY_PORT_AI} {",
        ] {
            assert_eq!(script.matches(site).count(), 1, "{site}");
        }
        let devices = script.split("\nconfigure_lxd_proxies() {\n").nth(1).expect("the devices");
        let devices = &devices[..devices.find("\n}\n").unwrap()];
        for connect in ["\"$app_connect\"", "\"$auth_connect\"", "\"$ai_connect\""] {
            assert!(devices.contains(connect), "{connect}");
        }
        assert!(devices.contains("app_connect=\"$CADDY_PROXY_PORT_APP\""));
        // Whether the Caddyfile has them: a port-specific servers block.
        assert!(script.contains("grep -Eqs '^    servers :[0-9]+ \\{' /etc/caddy/Caddyfile"));
    }

    /// The handles the setup writes for the three paths that go to Collabora
    /// (`/browser`, `/hosting`, `/cool`), made by the script's own function from
    /// its own tables.
    fn collabora_handles() -> String {
        let script = super::setup_sources();
        let block = |start: &str| -> String {
            let from = script.find(start).unwrap_or_else(|| panic!("{start}"));
            let to = from + script[from..].find("\n)\n").expect("the end of the table") + 3;
            script[from..to].to_string()
        };
        let function = |name: &str| -> String {
            let from = script.find(&format!("\n{name}() {{\n")).unwrap_or_else(|| panic!("{name}"));
            let to = from + script[from + 1..].find("\n}\n").expect("its end") + 4;
            script[from..to].to_string()
        };
        let program = format!(
            "set -u\nPROXY_ROUTES_MANIFEST={}/../../deploy/proxy-routes.json\n{}\n{}\n{}\n{}\nFS_API_PORT=1; app_scheme=http; app_hostport=app.test; collabora_upstream=http://127.0.0.1:9980\nstrip_client_auth_headers='            header_up -X-Internal-Token'\n\
             while read -r route; do\n  case \"$route\" in /browser*|/hosting*|/cool*) caddy_proxy_handle $route; echo ;; esac\ndone < <(caddy_proxy_routes)\n",
            crate::source_scan::BACKEND_DIR,
            function("caddy_proxy_routes"),
            block("\nCADDY_COLLABORA_ALLOWED=(\n"),
            block("\nCADDY_COLLABORA_DENIED=(\n"),
            function("caddy_proxy_handle"),
        );
        let output = std::process::Command::new("bash").arg("-c").arg(program).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap()
    }

    /// The paths Caddy proxies are the rows of deploy/proxy-routes.json, in its
    /// order, each with the body limit the row gives. Vite's dev server builds
    /// its routes from the same file (apps/frontend-web/vite.proxy.ts, checked
    /// by proxyRoutes.contract.test.ts); a path written into the setup alone
    /// would work in production and not in dev again (PA-163,
    /// architecture-review-proxy-routes-2026-10-30.md).
    #[test]
    fn caddy_proxies_the_rows_of_the_one_route_table() {
        let table: serde_json::Value = serde_json::from_str(&repo_file("../../deploy/proxy-routes.json")).unwrap();
        let rows = table["routes"].as_array().expect("routes");
        assert!(!rows.is_empty());
        for caddyfile in [rendered_file("", "/etc/caddy/Caddyfile"), rendered_file("--dev", "/etc/caddy/Caddyfile")] {
            let mut from = 0;
            for row in rows {
                let path = row["path"].as_str().unwrap();
                let at = caddyfile[from..].find(&format!("\n    handle {path}* {{\n")).unwrap_or_else(|| panic!("{path} is not a handle, or is out of order, in the Caddyfile"));
                from += at + 1;
                // The handle ends at the next one: its body limit is inside.
                let end = caddyfile[from + 1..].find("\n    handle ").map_or(caddyfile.len(), |next| from + 1 + next);
                let handle = &caddyfile[from..end];
                match row["body_limit"].as_str() {
                    Some(limit) => assert!(handle.contains(&format!("max_size {limit}\n")), "{path}: {handle}"),
                    None => assert!(!handle.contains("max_size"), "{path}: {handle}"),
                }
            }
        }
        // The Caddyfile has no route of its own that the table lacks: the
        // setup's own list is the function that reads the file.
        let script = super::setup_sources();
        assert!(!script.contains("CADDY_PROXY_ROUTES"), "the route table is deploy/proxy-routes.json alone");
    }

    /// Collabora is reached through an allow list, not a deny list
    /// (security-review-fixes-2026-10-12.md SE-51, SE-52): the public site proxies
    /// to coolwsd only what the app uses, and every other `/browser`,
    /// `/hosting` and `/cool` request is a 403. coolwsd takes the REST that
    /// converts, thumbnails and extracts an uploaded file from any private
    /// address, which is where the Docker gateway Caddy comes from. The
    /// matching is on the decoded, uncleaned path: Caddy's own `path` matcher
    /// cleans it, and coolwsd gets the raw one.
    #[test]
    fn collabora_is_proxied_to_the_allow_list_only() {
        let script = super::setup_sources();
        assert!(!script.contains("CADDY_BLOCKED_PATHS"), "the deny list is gone");
        let handles = collabora_handles();
        for family in ["browser", "hosting", "cool"] {
            let handle = handles.split(&format!("    handle /{family}* {{\n")).nth(1).unwrap_or_else(|| panic!("handle /{family}*"));
            let handle = &handle[..handle.find("\n    }\n").unwrap()];
            // What is taken out of the allowed first, and 403 for the rest.
            assert!(handle.contains(&format!("@{family}_denied vars_regexp {{http.request.uri.path}} ")), "{handle}");
            assert!(handle.contains(&format!("respond @{family}_denied 403\n")), "{handle}");
            assert!(handle.trim_end().ends_with("respond 403\n        }"), "{handle}");
            // Every proxy line has a matcher; none is a bare reverse_proxy.
            for line in handle.lines().filter(|line| line.contains("reverse_proxy")) {
                assert!(line.trim_start().starts_with(&format!("reverse_proxy @{family}_")), "{line}");
            }
            // The path is the raw one, never the cleaned `path` matcher.
            assert!(!handle.contains("path /") && !handle.contains(" path "), "{handle}");
        }
        // The allow table has one row per entrance and each is anchored.
        let table = script.split("\nCADDY_COLLABORA_ALLOWED=(\n").nth(1).unwrap();
        let table = &table[..table.find("\n)\n").unwrap()];
        for row in table.lines().filter(|row| row.trim_start().starts_with('\'')) {
            let row = row.trim().trim_matches('\'');
            let (methods, regex) = row.split_once(' ').unwrap();
            assert!(regex.starts_with('^') && regex.ends_with('$'), "unanchored: {row}");
            assert!(!regex.contains('{') && !regex.contains('}'), "Caddy reads braces as placeholders: {row}");
            assert!(methods.split(',').all(|m| matches!(m, "GET" | "HEAD" | "POST")), "{row}");
        }
    }

    /// The same, through a real Caddy (2.6 or later) in front of a stub that
    /// answers with an X-Stub header: what the app's Collabora client asks for reaches the
    /// stub, and the entrances coolwsd has for uploaded files and for
    /// administration do not, with every spelling of the path that Caddy's
    /// cleaning and decoding make a difference in (SE-51, SE-52). The requests
    /// for the allowed ones are what the client sent in a real session with
    /// the dev coolwsd (a spreadsheet opened read-only, then an export and an
    /// image insert). Skipped where there is no caddy.
    #[test]
    fn a_real_caddy_passes_what_the_collabora_client_asks_for_and_nothing_else() {
        use std::io::{Read, Write};
        use std::net::{TcpListener, TcpStream};
        if std::process::Command::new("caddy").arg("version").output().map(|o| !o.status.success()).unwrap_or(true) {
            eprintln!("no caddy on the PATH: skipped");
            return;
        }
        let free_port = || TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let (stub_port, site_port) = (free_port(), free_port());
        let stub = TcpListener::bind(("127.0.0.1", stub_port)).unwrap();
        std::thread::spawn(move || {
            for stream in stub.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut stream = stream;
                    let mut seen = Vec::new();
                    let mut chunk = [0u8; 1024];
                    while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                        match stream.read(&mut chunk) {
                            Ok(0) | Err(_) => return,
                            Ok(n) => seen.extend_from_slice(&chunk[..n]),
                        }
                    }
                    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nX-Stub: upstream\r\nContent-Length: 8\r\nConnection: close\r\n\r\nUPSTREAM");
                });
            }
        });
        let handles = collabora_handles().replace("127.0.0.1:9980", &format!("127.0.0.1:{stub_port}"));
        let caddyfile = format!(
            "{{\n    admin off\n    auto_https off\n}}\nhttp://127.0.0.1:{site_port} {{\n{handles}    handle {{\n        respond \"APP\" 200\n    }}\n}}\n"
        );
        let dir = std::env::temp_dir().join(format!("rag-caddy-se51-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Caddyfile"), caddyfile).unwrap();
        struct Caddy(std::process::Child, std::path::PathBuf);
        impl Drop for Caddy {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
                let _ = std::fs::remove_dir_all(&self.1);
            }
        }
        let child = std::process::Command::new("caddy")
            .args(["run", "--config", "Caddyfile", "--adapter", "caddyfile"])
            .current_dir(&dir)
            .env("HOME", &dir)
            .env("XDG_DATA_HOME", &dir)
            .env("XDG_CONFIG_HOME", &dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let _caddy = Caddy(child, dir);
        let ready = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            TcpStream::connect(("127.0.0.1", site_port)).is_ok()
        });
        assert!(ready, "caddy did not start");
        // (status, whether the stub answered)
        let ask = |method: &str, path: &str| -> (u16, bool) {
            let mut stream = TcpStream::connect(("127.0.0.1", site_port)).unwrap();
            stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            write!(stream, "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").unwrap();
            let mut answer = String::new();
            let _ = stream.read_to_string(&mut answer);
            let status = answer.split_whitespace().nth(1).and_then(|code| code.parse().ok()).unwrap_or(0);
            (status, answer.to_ascii_lowercase().contains("x-stub: upstream"))
        };
        let wopi = "http%3A%2F%2Fhost.docker.internal%3A28080%2Fapi%2Fwopi%2Ffiles%2F9b4ec08b-f764-46e4-b69c-16f8d6a3046f";
        // What the client asked for.
        let allowed: Vec<(&str, String)> = vec![
            ("GET", format!("/cool/ws?WOPISrc={wopi}&access_token=t&access_token_ttl=0&no_auth_header=&compat=")),
            ("GET", format!("/cool/clipboard?WOPISrc={wopi}&ServerId=A19F55B9&ViewId=0&Tag=1")),
            ("POST", format!("/cool/clipboard?WOPISrc={wopi}")),
            ("POST", format!("/cool/{wopi}/insertfile?WOPISrc={wopi}&compat=/ws")),
            ("GET", format!("/cool/{wopi}/download/T65Q5lmKyF3sgxDS1H4fMnbxOb4ASO3FQWGGHvUhLE8eBWzjKc23Ar61d4RoppoL?WOPISrc={wopi}&compat=/ws")),
            ("GET", "/hosting/discovery".into()),
            ("HEAD", "/hosting/discovery".into()),
            ("GET", "/browser/825c9caa93/bundle.js".into()),
            ("GET", "/browser/825c9caa93/images/dark/lc_shareas.svg".into()),
            ("GET", "/browser/825c9caa93/l10n/uno/ja.json".into()),
            ("GET", "/browser/825c9caa93/src/app/TaskWorker.js".into()),
        ];
        for (method, path) in &allowed {
            let (status, reached) = ask(method, path);
            assert!(reached && status == 200, "{method} {path} did not reach coolwsd: {status}");
        }
        // What coolwsd has and the app does not use, and the spellings that
        // are another entrance to coolwsd than the one Caddy sees.
        let wopi_path = format!("/cool/{wopi}");
        let denied: Vec<(&str, String)> = vec![
            ("POST", "/cool/get-thumbnail".into()),
            ("POST", "/cool/get-thumbnail/png".into()),
            ("POST", "/cool/convert-to/pdf".into()),
            ("POST", "/cool/extract-link-targets".into()),
            ("POST", "/cool/extract-document-structure".into()),
            ("POST", "/cool/transform-document-structure".into()),
            ("POST", "/cool/render-search-result".into()),
            ("GET", "/cool/adminws".into()),
            ("GET", "/cool/getMetrics".into()),
            ("GET", "/cool/status".into()),
            ("GET", "/cool/relateddocument".into()),
            ("GET", "/cool/signature".into()),
            ("GET", "/hosting/capabilities".into()),
            ("GET", "/hosting".into()),
            ("POST", "/hosting/discovery".into()),
            ("POST", "/cool/ws".into()),
            ("GET", "/cool".into()),
            ("GET", "/cool/".into()),
            ("GET", format!("{wopi_path}/ws")),
            ("GET", format!("{wopi_path}/insertfile")),
            ("POST", "/browser/825c9caa93/bundle.js".into()),
            ("GET", "/browser/dist/bundle.js".into()),
            ("GET", "/browser/dist/admin/admin.html".into()),
            ("GET", "/browser/825c9caa93/admin/admin.html".into()),
            ("GET", "/browser/825c9caa93/admin-bundle.js".into()),
            ("GET", "/browser/825c9caa93/ADMIN/admin.html".into()),
            ("GET", "/browser/825c9caa93/adminIntegratorSettings.html".into()),
            ("GET", "/browser/825c9caa93/".into()),
            // Dot segments, encoded or not: Caddy cleans them away, coolwsd does not.
            ("POST", "/cool/convert-to/../ws".into()),
            ("POST", "/cool/convert-to/%2e%2e/clipboard".into()),
            ("POST", "/cool/convert-to%2f..%2fclipboard".into()),
            ("POST", "/cool/convert-to/./../clipboard".into()),
            ("GET", "/cool/ws/../convert-to".into()),
            ("GET", "/browser/825c9caa93/../../cool/getMetrics".into()),
            ("GET", "/browser/825c9caa93/%2e%2e/%2e%2e/cool/getMetrics".into()),
            ("GET", "/browser/825c9caa93/..%2f..%2fcool/getMetrics".into()),
            ("GET", "/browser/825c9caa93/%252e%252e/x".into()),
            ("GET", "/browser/825c9caa93/./bundle.js".into()),
            ("GET", "/browser/825c9caa93//bundle.js".into()),
            ("POST", format!("{wopi_path}/../../convert-to")),
            ("POST", "/cool/http%3A%2F%2Fhost%2Fapi%2Fwopi%2Ffiles%2Fa%2F..%2F..%2F..%2Fconvert-to/insertfile".into()),
            // Doubled slashes, a trailing one, other cases and path parameters.
            ("POST", "/cool//convert-to".into()),
            ("POST", "/cool/clipboard/".into()),
            ("GET", "/cool/ws/".into()),
            ("GET", "/cool/ws;x=y".into()),
            ("GET", "/cool/WS".into()),
            ("GET", "/Cool/Ws".into()),
            ("GET", "/cool/ws%2f".into()),
        ];
        for (method, path) in &denied {
            let (status, reached) = ask(method, path);
            assert!(!reached && status == 403, "{method} {path} was not turned away: {status} (reached coolwsd: {reached})");
        }
        // Not Collabora's: the rest of the site is untouched.
        assert_eq!(ask("GET", "/"), (200, false));
    }

    /// coolwsd is also closed on its own side (security-review-2026-10-12.md
    /// SE-52): its REST that converts, thumbnails and extracts an uploaded file
    /// (`convert-to`, `get-thumbnail`) is filtered only by the client address,
    /// and what Caddy and Docker deliver comes from the bridge gateway, a
    /// private address the image's default `net.post_allow` (192.168/16,
    /// 172.16/12, 10/8 and loopback) lets in. The app never calls that REST,
    /// so the compose narrows every entry the image has to loopback. The
    /// override is by index (`host[N]`), so it names more than the 5 entries
    /// of the pinned image: an entry a newer image adds stays closed too.
    /// With the default list, `POST /cool/convert-to/pdf` from the gateway
    /// answered 200 with the PDF; with this one, 403, while the WebSocket, the
    /// export and the image insert of a spreadsheet opened through the same
    /// gateway are untouched (checked against the dev coolwsd).
    #[test]
    fn collabora_post_allow_is_loopback_only() {
        let script = super::setup_sources();
        let function = {
            let from = script.find("\ncollabora_extra_params() {\n").expect("collabora_extra_params");
            let to = from + script[from + 1..].find("\n}\n").expect("its end") + 4;
            script[from..to].to_string()
        };
        let output = std::process::Command::new("bash")
            .arg("-c")
            .arg(format!("set -u\n{function}\ncollabora_extra_params\n"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let params = String::from_utf8(output.stdout).unwrap();
        // The two it always had.
        assert!(params.contains("--o:ssl.enable=false"), "{params}");
        assert!(params.contains("--o:ssl.termination=true"), "{params}");
        let mut indexes = Vec::new();
        for word in params.split_whitespace().filter(|w| w.starts_with("--o:net.post_allow.host[")) {
            let (key, value) = word.split_once('=').expect(word);
            let index: usize = key.trim_start_matches("--o:net.post_allow.host[").trim_end_matches(']').parse().expect(word);
            // Loopback and nothing else: no private range, no wildcard.
            assert!(value == "127.0.0.1/32" || value == "::1/128", "{word}");
            indexes.push(index);
        }
        indexes.sort_unstable();
        assert_eq!(indexes, (0..indexes.len()).collect::<Vec<_>>(), "no index skipped: {params}");
        assert!(indexes.len() >= 8, "the pinned image has 5 entries; room for more: {params}");
        // And it is what the collabora service is given.
        let compose = script.split("\n  collabora:\n").nth(1).expect("the collabora service");
        let compose = &compose[..compose.find("\n  authentik-postgresql:").unwrap()];
        assert!(compose.contains("extra_params: \"$(collabora_extra_params)\""), "{compose}");
        assert!(!compose.contains("--o:ssl.enable=false"), "the flags live in one place");
    }

    /// The text of one function of async-setup.sh.
    fn setup_function_text(name: &str) -> String {
        let script = super::setup_sources();
        let from = script.find(&format!("\n{name}() {{\n")).unwrap_or_else(|| panic!("{name} is not in the setup"));
        // The first `}` in column 0 that is not the end of a heredoc's text
        // (`}` and then `EOF`, as in an nft table).
        let mut at = from + 1;
        let to = loop {
            at += script[at..].find("\n}\n").expect("its end") + 3;
            if !script[at..].starts_with("EOF\n") {
                break at;
            }
        };
        script[from..to].to_string()
    }

    /// Runs functions of async-setup.sh in bash after `prelude` (stubs, variables)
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

    /// `apply-config` restarts what reads a file that changed and leaves the
    /// rest running (architecture-review-setup-render-2026-10-18.md): every
    /// file the configuration has is read by something it names (ImageMagick's
    /// policy is read at each run), and an env file is read by its own units.
    /// apply-config restarts what reads a file that changed: under errexit
    /// and pipefail, diff's answer for "they differ" (1) does not end the
    /// phase before anything is restarted, and the files of a run that stopped
    /// after writing them are taken up by the next run, which finds them as it
    /// writes them (architecture-review-setup-verify-2026-10-19.md).
    #[test]
    fn apply_config_restarts_what_reads_a_changed_file_even_after_a_run_that_stopped() {
        let dir = crate::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "rag-apply-config").unwrap();
        let d = dir.path().display().to_string();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        let prelude = format!(
            r#"set -eo pipefail
APPLY_BEFORE={d}/apply-config.before
APPLY_PENDING={d}/apply-config.pending
SUPPORT_COMPOSE=/dev/null
STATE=before
render_config() {{ STATE=after; [ "${{DIE_WRITING:-}}" != 1 ] || exit 1; }}
config_checksums() {{ cat "{d}/$STATE"; }}
config_reader() {{ [ "$1" = /etc/rag-system/backend.env ] && echo "unit rag-backend"; return 0; }}
systemctl() {{ echo "systemctl $*" >>"{d}/calls"; [ "${{FAIL_RESTART:-}}" != 1 ] || [ "$1" != restart ]; }}
log() {{ :; }}"#
        );
        let run = |call: &str| run_setup_functions(&["apply_config", "config_changes", "keep_pending"], &prelude, call);
        let calls = || std::fs::read_to_string(dir.path().join("calls")).unwrap_or_default();
        // A changed env file, and a restart that fails: the run stops, the file is pending.
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        write("before", &format!("{a}  /etc/rag-system/backend.env\n"));
        write("after", &format!("{b}  /etc/rag-system/backend.env\n"));
        let (ok, _, error) = run("FAIL_RESTART=1 apply_config");
        assert!(!ok, "the failed restart ends the phase");
        assert!(calls().contains("systemctl restart rag-backend"), "{} {error}", calls());
        assert_eq!(std::fs::read_to_string(dir.path().join("apply-config.pending")).unwrap(), "/etc/rag-system/backend.env\n");
        // The next run finds the file as it writes it, and restarts its reader all the same.
        write("before", &format!("{b}  /etc/rag-system/backend.env\n"));
        std::fs::remove_file(dir.path().join("calls")).unwrap();
        let (ok, _, error) = run("apply_config");
        assert!(ok, "{error}");
        assert!(calls().contains("systemctl restart rag-backend"), "{}", calls());
        assert!(!dir.path().join("apply-config.pending").exists());
        // Nothing changed and nothing pending: nothing restarts.
        std::fs::remove_file(dir.path().join("calls")).unwrap();
        let (ok, _, error) = run("apply_config");
        assert!(ok, "{error}");
        assert!(!calls().contains("restart"), "{}", calls());
        // A writer that dies after writing (die exits the installer): what it
        // wrote is pending, and the next run restarts its reader.
        write("before", &format!("{a}  /etc/rag-system/backend.env\n"));
        let (ok, _, _) = run("DIE_WRITING=1 apply_config");
        assert!(!ok);
        assert_eq!(std::fs::read_to_string(dir.path().join("apply-config.pending")).unwrap(), "/etc/rag-system/backend.env\n");
        write("before", &format!("{b}  /etc/rag-system/backend.env\n"));
        let (ok, _, error) = run("apply_config");
        assert!(ok, "{error}");
        assert!(calls().contains("systemctl restart rag-backend"), "{}", calls());
    }

    #[test]
    fn apply_config_knows_what_reads_each_file() {
        let prelude = format!("AI_SERVICES_MANIFEST={}/../../deploy/ai-services.json", crate::source_scan::BACKEND_DIR);
        let reader = |file: &str| -> String {
            let (ok, out, err) = run_setup_functions(&["ai_services", "guard_owner_unit", "config_reader"], &prelude, &format!("config_reader '{file}'"));
            assert!(ok, "{err}");
            out
        };
        assert_eq!(reader("/etc/rag-system/backend.env"), "unit rag-backend\n");
        assert_eq!(reader("/etc/rag-system/whisper.env"), "unit rag-whisper\n");
        // Every mode of the ai-worker, whatever protocol it speaks: Kokoro and
        // the separator were left running on the old file.
        let ai = reader("/etc/rag-system/ai-worker.env");
        let modes: Vec<String> = crate::ai_services::services()
            .iter()
            .filter(|service| service.runtime == Some(crate::ai_services::Runtime::AiWorker))
            .filter_map(|service| service.unit.clone())
            .collect();
        assert!(modes.contains(&"rag-kokoro".to_string()) && modes.contains(&"rag-separator".to_string()), "{modes:?}");
        for unit in modes {
            assert!(ai.contains(&format!("unit {unit}\n")), "{ai}");
        }
        assert!(!ai.contains("rag-whisper"), "{ai}");
        assert_eq!(reader("/etc/caddy/Caddyfile"), "caddy\n");
        assert_eq!(reader("/etc/systemd/system/rag-convert@.service"), "unit rag-convert.socket\n");
        assert_eq!(reader("/etc/systemd/system/rag-backend.service"), "unit rag-backend\n");
        assert_eq!(reader("/etc/rag-system/loopback-guard/static.nft"), "unit rag-loopback-guard\n");
        assert_eq!(reader("/etc/rag-system/support-services/docker-compose.yml"), "compose\n");
        // AI-Router reads its file and its environment at its start, and its
        // port's owner table is its unit's (not a service of the list's).
        assert_eq!(reader("/etc/rag-system/ai-router.toml"), "unit rag-ai-router\n");
        assert_eq!(reader("/etc/rag-system/ai-router.env"), "unit rag-ai-router\n");
        assert_eq!(reader("/etc/rag-system/loopback-guard/owner-router.nft"), "unit rag-ai-router\n");
        assert_eq!(reader("/etc/rag-system/loopback-guard/owner-embedding.nft"), "unit rag-llama-embedding\n");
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

    /// AR-40: the setup writes no endpoint table of its own; it tells the
    /// backend which services it installed (`AI_INSTALLED_SERVICES`), and
    /// the backend's default table (`config::default_ai_endpoints`, the one
    /// default table) has their rows only (chat-features-2026-10-22.md W1).
    #[test]
    fn the_setup_tells_the_backend_what_it_installed() {
        let installed = |extra: &str| {
            let env = rendered_file(extra, "/etc/rag-system/backend.env");
            let line = env.lines().find(|line| line.starts_with("AI_INSTALLED_SERVICES=")).expect("the line").to_string();
            line.trim_start_matches("AI_INSTALLED_SERVICES=").trim_matches('"').to_string()
        };
        assert_eq!(installed(""), "ollama whisper yomitoku face clip kokoro separator");
        assert_eq!(installed("INSTALL_AI_FACE = false\nINSTALL_OLLAMA = false"), "whisper yomitoku clip kokoro separator");
        let env = rendered_file("", "/etc/rag-system/backend.env");
        assert!(env.lines().any(|line| line == "AI_ENDPOINTS=\"\""), "no table of the setup's own:\n{env}");
        let (ok, out, error) = run_setup_functions(&LIST_FUNCTIONS, &format!("{}\nINSTALL_AI_CLIP=false", list_prelude()), "installed_ai_services");
        assert!(ok, "{error}");
        assert_eq!(out, "ollama whisper yomitoku face kokoro separator");
    }

    /// The app's own units, one list the installer starts and a dev setup's
    /// host stops before it mounts the tree again
    /// (architecture-review-dev-profile-2026-10-19.md).
    #[test]
    fn the_app_units_are_one_list() {
        let run = |prelude: &str| {
            let (ok, out, error) = run_setup_functions(&["app_units", "embedding_server_installed", "ai_router_installed"], prelude, "app_units");
            assert!(ok, "{error}");
            out.lines().map(str::to_string).collect::<Vec<_>>()
        };
        // AI-Router is on by default, next to the backend.
        assert_eq!(run(""), ["rag-convert.socket", "rag-llama-embedding", "rag-backend", "rag-index-worker", "rag-ai-router"]);
        assert_eq!(run("INSTALL_AI_ROUTER=false"), ["rag-convert.socket", "rag-llama-embedding", "rag-backend", "rag-index-worker"]);
        assert_eq!(run("DEV_MODE=true").last().map(String::as_str), Some("rag-frontend-dev"));
        // An AI node: the embedding server (AI-Router serves it) and AI-Router, no backend.
        assert_eq!(run("RAG_NODE_ROLE=ai\nINSTALL_BACKEND=false\nINSTALL_AI_ROUTER=true"), ["rag-convert.socket", "rag-llama-embedding", "rag-ai-router"]);
        assert_eq!(run("INSTALL_BACKEND=false\nINSTALL_AI_ROUTER=false"), ["rag-convert.socket"], "neither the backend nor AI-Router searches or serves with it");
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
    /// backend reads too (architecture-review-ai-services-2026-10-18.md). The
    /// units, the AI gateway's routes and the Whisper service's port come from
    /// it; the container's install script gets the host's functions written
    /// into it, not a copy kept by hand.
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
        // loopback at the list's port, and is the backend's default table
        // (`default_ai_endpoints`, the one) for the rows they share: the same
        // services, urls, models and group.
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
        }
        let embedding = table.iter().find(|row| row["service"] == "embedding").expect("the embedding row");
        assert_eq!(embedding["model"], "bge-m3");
        assert!(embedding.get("api_key").is_none(), "no key unless the setup hands it in");
        let keyed = run("AI_ROUTER_EMBEDDING_KEY=sekrit; export AI_ROUTER_EMBEDDING_KEY", "ai_router_default_endpoints");
        assert!(keyed.contains("\"api_key\": \"sekrit\""), "the key comes in through the environment: {keyed}");
        // What the node did not install has no row.
        let fewer: Vec<serde_json::Value> = serde_json::from_str(&run("INSTALL_AI_FACE=false\nINSTALL_OLLAMA=false", "ai_router_default_endpoints")).unwrap();
        assert!(fewer.iter().all(|row| row["service"] != "face" && row["service"] != "ollama") && fewer.iter().any(|row| row["service"] == "embedding"));
        crate::env::set_for_test("OLLAMA_HOST", None);
        crate::env::set_for_test("AI_INSTALLED_SERVICES", None);
        for default in crate::config::default_ai_endpoints() {
            let row = table.iter().find(|row| row["service"] == default.service.as_str()).unwrap_or_else(|| panic!("{} is the backend's default row and not the setup's", default.service));
            assert_eq!((row["url"].as_str(), row["group"].as_str(), row["model"].as_str()), (Some(default.url.as_str()), Some(default.group.as_str()), default.model.as_deref()), "{}", default.service);
        }
        assert_eq!(run("", "ai_service_port whisper"), crate::ai_services::port("whisper").unwrap().to_string());
        // The embedding server's port is the list's too: the setting's default
        // is read from it, and the setup writes no copy.
        assert_eq!(run("", "ai_service_port embedding"), crate::ai_services::port("embedding").unwrap().to_string());
        assert!(!run("", "ai_service_units").lines().any(|unit| unit == "rag-llama-embedding"), "the embedding unit is the backend's (app_units), not an AI service's");
        let port = crate::ai_services::port("embedding").unwrap();
        let backend_env = rendered_file("", "/etc/rag-system/backend.env");
        assert!(backend_env.lines().any(|line| line.contains("LLAMA_CPP_EMBEDDING_SERVER_URL") && line.contains(&format!(":{port}"))), "the setting's default port is the list's:\n{backend_env}");
        let guard = rendered_file("", "/etc/rag-system/loopback-guard/owner-embedding.nft");
        assert!(guard.contains(&format!("tcp dport {port} ")), "the owner guard names the list's port:\n{guard}");

        let script = super::setup_sources();
        assert_eq!(script.matches("\nai_router_default_endpoints() {\n").count(), 1, "one definition, written into the container's script");
        // The container's installer takes the same file (setup/bundle-container.sh),
        // reading the list from the unpacked tree.
        let bundle = repo_file("../../setup/bundle-container.sh");
        assert!(bundle.contains(r#"for part in "$here"/lib/common.sh "$here"/lib/ai-services.sh"#), "{bundle}");
        assert!(bundle.contains("printf 'AI_SERVICES_MANIFEST=\"${RAG_TREE:-/opt/rag-system}/deploy/ai-services.json\"\\n'\n"), "{bundle}");
        for port in services().iter().filter_map(|service| service.port).filter(|port| *port != 11434) {
            assert!(!script.contains(&port.to_string()), "port {port} written in the setup");
        }
    }

    /// Runs one function of async-setup.sh in bash and gives its output.
    fn run_setup_function(name: &str, args: &[&str]) -> String {
        let function = setup_function_text(name);
        let output = std::process::Command::new("bash")
            .arg("-c")
            .arg(format!("set -u\n{function}\n{name} \"$@\"\n"))
            .arg("bash")
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap()
    }

    /// What a document can make the Office engine fetch is closed too
    /// (security-review-2026-10-12.md SE-53). coolwsd's `net.lok_allow` is the
    /// list of hosts a file's own content (a linked image, an external cell
    /// reference, WEBSERVICE) may be fetched from, and the image's default is
    /// the three private ranges, loopback and localhost: from the container,
    /// that is the Docker bridge's gateway, the LXD container's other
    /// addresses and the LAN. `post_allow` hosts (`allow="true"`) and the WOPI
    /// host are added to it by coolwsd, so all of the lists are written: the
    /// WOPI host stays (it is the app's own address), nothing else does.
    /// The key without an index is another key than `host[0]`: it is the
    /// first entry, which the default `post_allow` has as 192.168.0.0/16, so
    /// it is written too (with the indexed ones only, a Docker bridge in
    /// 192.168.x let the REST through).
    #[test]
    fn collabora_external_data_is_closed() {
        let params = run_setup_function("collabora_extra_params", &[]);
        let mut lok = Vec::new();
        let mut post_allow = Vec::new();
        for word in params.split_whitespace() {
            let (key, value) = word.split_once('=').expect(word);
            if let Some(index) = key.strip_prefix("--o:net.lok_allow.host") {
                // Matches nothing: not a range, not a name.
                assert_eq!(value, "a^", "{word}");
                lok.push(index.to_string());
            } else if let Some(index) = key.strip_prefix("--o:net.post_allow.host") {
                assert!(value == "127.0.0.1/32" || value == "::1/128", "{word}");
                post_allow.push(index.to_string());
            }
        }
        let mut expected: Vec<String> = vec![String::new()];
        expected.extend((0..8).map(|i| format!("[{i}]")));
        lok.sort();
        post_allow.sort();
        expected.sort();
        assert_eq!(lok, expected, "lok_allow: the key without an index and 0..8: {params}");
        assert_eq!(post_allow, expected, "post_allow: the key without an index and 0..8: {params}");
        // REST keeps its source filter; the hosts stop counting as data sources.
        assert!(params.split_whitespace().any(|w| w == "--o:net.post_allow[@allow]=false"), "{params}");
    }

    /// The network Collabora is on lets a new connection out to the app's port
    /// only (security-review-2026-10-12.md SE-53): the engine that parses
    /// documents could otherwise reach, through Docker's NAT, the LXD
    /// container's other listeners, the LXD bridge and the LAN. The compose
    /// uses a network the setup makes (as for Authentik's), so that its bridge
    /// is known; the rules are in the loopback guard's file, for the bridge.
    #[test]
    fn the_office_network_only_reaches_the_app_port() {
        let script = super::setup_sources();
        let compose = rendered_file("", COMPOSE);
        assert!(compose.contains("  office:\n    external: true\n    name: ragstack_office\n"), "{compose}");
        assert!(script.contains("docker network create --label rag-system.network=office"));
        // The table: what comes in from the bridge, and what is forwarded.
        let table = run_setup_function("guard_office_table", &["rag-office", "28080", "10.172.186.5,10.172.186.6"]);
        for line in [
            "add table inet rag_office_guard\n",
            "delete table inet rag_office_guard\n",
            "    iifname \"rag-office\" ct state new tcp dport 28080 fib daddr type local accept\n    iifname \"rag-office\" ct state new reject\n",
            "    iifname \"rag-office\" ct state new ip daddr { 10.172.186.5, 10.172.186.6 } tcp dport 28080 accept\n    iifname \"rag-office\" ct state new reject\n",
        ] {
            assert!(table.contains(line), "{line}\n{table}");
        }
        assert!(table.contains("hook input") && table.contains("hook forward"), "{table}");
        // No address for the app (it is this container's, reached by the gateway): nothing is forwarded.
        let local = run_setup_function("guard_office_table", &["rag-office", "28080"]);
        assert!(!local.contains("ip daddr"), "{local}");
        assert_eq!(local.matches("reject").count(), 2, "{local}");
        // The guard's file carries it, and stopping the guard removes it.
        let guard = script.split("\nwrite_loopback_guard() {\n").nth(1).expect("write_loopback_guard");
        // Up to the next function (the nft tables in it have `}` in column 0).
        let guard = &guard[..guard.find("\nwrite_loopback_guard_early() {").unwrap()];
        assert!(guard.contains("office_table=\"$(guard_office_table_for_setup \"${1:-}\")\""), "{guard}");
        assert!(guard.contains("\n${office_table}\n"), "{guard}");
        assert!(guard.contains("ExecStop=-/usr/sbin/nft delete table inet rag_office_guard"), "{guard}");
    }

    /// What the setup takes from FS_WOPI_CALLBACK_URL for the office network:
    /// the port of the table, and the address of a WOPI host that is another
    /// machine. Run with the bridge, the resolver and `die` stood in for.
    #[test]
    fn the_office_table_follows_the_wopi_url() {
        let names = ["wopi_callback_target", "wopi_host_address", "guard_office_table", "guard_office_table_for_setup"];
        let prelude = r#"
            die() { echo "DIE: $*" >&2; exit 1; }
            log() { echo "$*" >&2; }
            office_network_bridge() { printf '%s' "${TEST_BRIDGE-rag-office}"; }
            getent() { [[ "$2" == "wopi.example" ]] && printf '10.0.0.7 STREAM wopi.example\n10.0.0.7 DGRAM\n127.0.1.1 STREAM\n'; return 0; }
        "#;
        let run = |url: &str, bridge: &str, call: &str| {
            run_setup_functions(&names, &format!("{prelude}\nFS_WOPI_CALLBACK_URL='{url}'\nTEST_BRIDGE='{bridge}'"), call)
        };
        // The default: the port of the app, nothing forwarded.
        let (ok, table, _) = run("http://host.docker.internal:28080", "rag-office", "guard_office_table_for_setup");
        assert!(ok && table.contains("tcp dport 28080 fib daddr type local accept") && !table.contains("ip daddr"), "{table}");
        // No port: the scheme's.
        let (ok, table, _) = run("https://host.docker.internal", "rag-office", "guard_office_table_for_setup");
        assert!(ok && table.contains("tcp dport 443 "), "{table}");
        let (ok, table, _) = run("http://host.docker.internal", "rag-office", "guard_office_table_for_setup");
        assert!(ok && table.contains("tcp dport 80 "), "{table}");
        // Another machine, by name: its one address (loopback is not one) is forwarded.
        let (ok, table, _) = run("https://user@wopi.example:8443/x", "rag-office", "guard_office_table_for_setup");
        assert!(ok && table.contains("ip daddr { 10.0.0.7 } tcp dport 8443 accept"), "{table}");
        assert!(!table.contains("127.0.1.1"), "{table}");
        let (ok, address, _) = run("http://wopi.example", "rag-office", "wopi_host_address wopi.example");
        assert_eq!((ok, address.as_str()), (true, "10.0.0.7\n"));
        // A name that does not resolve: a warning, and nothing forwarded.
        let (ok, table, warning) = run("http://nowhere.example:80", "rag-office", "guard_office_table_for_setup");
        assert!(ok && !table.contains("ip daddr") && warning.contains("WARNING"), "{table}{warning}");
        // No network: no table where it is not asked for (the parallel phase).
        let (ok, table, _) = run("http://host.docker.internal:28080", "", "guard_office_table_for_setup");
        assert!(ok && table.is_empty(), "{table}");
        // And a stop where it is (a Docker that could not be asked must not
        // write a static.nft without the table).
        let (ok, table, message) = run("http://host.docker.internal:28080", "", "guard_office_table_for_setup require");
        assert!(!ok && table.is_empty() && message.contains("rag_office_guard"), "{table}{message}");
        // An AI node has no Docker, and is not asked for one.
        let (ok, table, _) = run("http://host.docker.internal:28080", "", "RAG_NODE_ROLE=ai guard_office_table_for_setup require");
        assert!(ok && table.is_empty(), "{table}");
    }

    /// The callers after the compose was written ask for the network; the
    /// compose names the WOPI host's address, so that Collabora does not need
    /// Docker's resolver, which the guard's forward rules would stop.
    #[test]
    fn the_office_network_is_required_where_it_has_been_made() {
        let script = super::setup_sources();
        let early = setup_function_text("write_loopback_guard_early");
        assert!(early.contains("write_loopback_guard require\n"), "{early}");
        let services = setup_function_text("write_systemd_services");
        assert!(services.contains("write_loopback_guard require\n"), "{services}");
        // install_ollama runs beside the job that makes the network.
        let ollama = setup_function_text("install_ollama");
        assert!(ollama.contains("  write_loopback_guard\n"), "{ollama}");
        let compose = rendered_file("", COMPOSE);
        // The default WOPI URL is host.docker.internal: no other host to name.
        assert!(compose.contains("      - \"host.docker.internal:host-gateway\"\n    environment:"), "{compose}");
        assert!(script.contains("      - \"host.docker.internal:host-gateway\"\n${wopi_extra_host}    environment:"));
        let setup = setup_function_text("write_support_compose");
        assert!(setup.contains("wopi_address=\"$(wopi_host_address \"$wopi_host\")\""), "{setup}");
    }

    /// Samba locks an account after wrong passwords: through the LXD proxy
    /// every try comes from 127.0.0.1, so the count per account is the one
    /// limit there is (security-review-fixes-2026-10-07.md SC-75).
    #[test]
    fn samba_locks_an_account_after_wrong_passwords() {
        let samba = setup_function_text("restart_samba");
        for policy in ["\"bad lockout attempt\" -C 10", "\"lockout duration\" -C 30", "\"reset count minutes\" -C 30"] {
            assert!(samba.contains(&format!("pdbedit -P {policy} >/dev/null\n")), "{policy}");
        }
    }

    /// Every service the setup writes, with the user it runs as and whether
    /// it has a PID namespace of its own (`PrivatePIDs=yes`, here or in a
    /// drop-in of its name): `(unit, user, private)`. A unit with no `User=`
    /// runs as root; a `DynamicUser=` one has the name `User=` gives.
    fn services_by_user(extra: &str) -> Vec<(String, String, bool)> {
        let root = rendered(extra).join("etc/systemd/system");
        let mut services = Vec::new();
        for entry in std::fs::read_dir(&root).unwrap() {
            let path = entry.unwrap().path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()).map(str::to_string) else { continue };
            if !name.ends_with(".service") || !path.is_file() {
                continue;
            }
            let mut text = std::fs::read_to_string(&path).unwrap();
            let drop_in = root.join(format!("{name}.d"));
            if let Ok(entries) = std::fs::read_dir(&drop_in) {
                for entry in entries {
                    text.push('\n');
                    text.push_str(&std::fs::read_to_string(entry.unwrap().path()).unwrap());
                }
            }
            let user = text.lines().find_map(|line| line.strip_prefix("User=")).unwrap_or("root").to_string();
            let private = text.lines().any(|line| line == "PrivatePIDs=yes");
            services.push((name, user, private));
        }
        services
    }

    /// 45b: units of one uid see each other's processes (ProtectProc=invisible
    /// hides only other users'). So a user that more than one unit runs as
    /// gives each its own PID namespace (SE-38 did it for rag-ai). The units
    /// of root are the ones that cannot: the backend's FUSE mount has to be
    /// seen by the host (no mount namespace for it, SR-16), and root's other
    /// units are one-shot steps of the setup or its own services, which hold
    /// the same rights whatever they see. A new unit under a user that
    /// another unit has, or under root, must be added here on purpose.
    #[test]
    fn units_that_share_a_user_do_not_see_each_other_in_proc() {
        use std::collections::BTreeMap;
        for extra in ["", "--dev"] {
            let services = services_by_user(extra);
            let mut by_user: BTreeMap<&str, Vec<&(String, String, bool)>> = BTreeMap::new();
            for service in &services {
                by_user.entry(service.1.as_str()).or_default().push(service);
            }
            for (user, units) in &by_user {
                let names: Vec<&str> = units.iter().map(|unit| unit.0.as_str()).collect();
                if *user == "root" {
                    // The backend (no mount namespace, so that its FUSE mount
                    // is seen by the host), AI-Router (root so that the
                    // converters and MCP servers it starts become their own
                    // users, as the backend's do; its own table of who may
                    // listen on its port, and no sandbox of the unit that
                    // would take the converter machinery's rights) and the
                    // guard's one-shot load of the nft tables, which leaves
                    // no process behind.
                    let mut names = names;
                    names.sort();
                    assert_eq!(names, ["rag-ai-router.service", "rag-backend.service", "rag-loopback-guard.service"], "the units of root ({extra:?})");
                    continue;
                }
                if units.len() > 1 {
                    for unit in units {
                        assert!(unit.2, "{} shares the user {user} with {names:?} and sees their processes ({extra:?})", unit.0);
                    }
                }
            }
        }
    }
}
