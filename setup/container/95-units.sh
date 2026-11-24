# shellcheck shell=bash
# The systemd units.

# PrivatePIDs=yes (systemd 257) is what keeps the converter broker's runs, which
# share one dynamic uid, from seeing each other in /proc. An older systemd only
# logs "Unknown key name" and starts the run without it; the run checks that it
# is alone in its PID namespace and refuses otherwise, but the setup stops
# before it comes to that (security-review-fixes-2026-10-10.md SD-62). The version is
# the one in the container, where the units run.
require_private_pids() {
  local version
  version="$(systemctl --version 2>/dev/null | awk 'NR==1 { print $2 }')"
  if ! [[ "$version" =~ ^[0-9]+$ ]] || (( version < 257 )); then
    die "systemd ${version:-?} では ai-convert@.service の PrivatePIDs=yes が効きません (257 以上が要ります)。LXD_IMAGE を ubuntu:26.04 のような新しい版にしてください"
  fi
}

# The install step: the users the units name, the units, the guard, then each
# unit enabled and started.
write_systemd_services() {
  log "Writing systemd services"
  require_private_pids
  ensure_ai_service_user
  # AI-Router starts its converters (ffmpeg, the picture child, the upscaler)
  # from root, as this user.
  ensure_converter_user
  if [[ "${DEV_MODE:-false}" == "true" ]]; then
    ensure_dev_build_user
  fi
  mkdir -p "$AI_WORKER_RUNTIME_DIR"
  prepare_ai_router_data_dir
  write_app_units
  install_ai_router_cli

  write_loopback_guard
  start_loopback_guard
  # A dev setup builds what the units run in its dev phase, from the tree
  # mounted after this one, and starts them there.
  [[ "${DEV_MODE:-false}" == "true" ]] || start_app_units
}

# The units of the app (embedding server, AI services, whisper, the converter
# broker, AI-Router), written and nothing else: write_systemd_services starts
# them, apply_config restarts the ones whose file changed.
write_app_units() {
  local ai_user_lines ai_workdir ai_exec whisper_workdir
  local embedding_service_exec embedding_port convert_run_exec whisper_service_exec
  ai_user_lines="$(ai_service_user_lines "$AI_SERVICE_USER")"
  local data="$AI_CONTAINER_DATA_DIR"
  local ai_after="network-online.target" ai_wants="network-online.target"
  if [[ "$INSTALL_OLLAMA" == "true" ]]; then
    ai_after="ollama.service ${ai_after}"
    ai_wants="ollama.service ${ai_wants}"
  fi
  ai_workdir="$AI_WORKER_RUNTIME_DIR"
  ai_exec="$AI_WORKER_VENV/bin/python /opt/ai-router/apps/ai-worker/main.py"
  whisper_workdir="/opt/ai-router/apps/backend-rs"
  whisper_service_exec="$RUST_TARGET_DIR/release/whisper_service"
  convert_run_exec="$RUST_TARGET_DIR/release/ai_convert_run"
  embedding_service_exec="$RUST_TARGET_DIR/release/embedding_service"
  embedding_port="$(ai_service_port embedding)"
  emit_file /etc/systemd/system/ai-embedding.service 0644 <<EOF
[Unit]
Description=AI-Router AI service (embedding)
After=network-online.target ai-loopback-guard.service
Wants=network-online.target
Requires=ai-loopback-guard.service

[Service]
Type=simple
${ai_user_lines}
WorkingDirectory=/opt/ai-router/apps/backend-rs
EnvironmentFile=/etc/ai-router/embedding.env
# The table that keeps llama-server's port (a random one of the loopback, picked
# at every start) to this service's own user: loaded at every start, as the
# cgroup it names is new each time.
ExecStartPre=+/usr/sbin/nft -f ${LOOPBACK_GUARD_DIR}/embedding.nft
# And the one that keeps the service's own port to this unit's listener (41).
ExecStartPre=+/usr/sbin/nft -f ${LOOPBACK_GUARD_DIR}/owner-embedding.nft
ExecStart=${embedding_service_exec}
# The service answers at once (llama-server is started by the first request, not
# here): up is GET /api/ai/status. Each try is cut at 2 seconds, so a service that
# accepts and does not answer cannot hold the loop past the 60 tries. Run by root (+):
# the guard lets only root connect to the port. A stop that comes while it waits
# ends it with SIGTERM (the cgroup's), and a control process killed by a signal
# fails the unit (SuccessExitStatus= is for the main process only): the wait takes
# the TERM as the end it is, so a stopped start is not left as failed
# (interrupted-start-quiet-2026-11-15.md).
ExecStartPost=+/bin/sh -c 'trap "exit 0" TERM; i=0; while [ \$i -lt 60 ]; do if curl -fsS --max-time 2 http://127.0.0.1:${embedding_port}/api/ai/status >/dev/null; then exit 0; fi; i=\$((i + 1)); sleep 1; done; echo "embedding service did not become ready" >&2; exit 1'
Restart=always
RestartSec=5
# Hardening: it holds no key (its llama-server gets one of its own at every
# start, in memory), nothing of the data directory, and it writes only the
# backend's record (security-review-2026-10-06.md SR-16 / SR-37 / SR-74). A PID
# namespace of its own, so the parsers that share its user cannot signal it
# (SE-38), and its port is turned away from any other listener
# (owner-embedding.nft, 41).
$(ai_unit_sandbox_lines "$AI_SERVICE_HOME" "" "-/run/ai-router/native-backends/llama")

[Install]
WantedBy=multi-user.target
EOF

  # One unit per mode of the AI worker (the list's entries it runs: runtime
  # `ai-worker`, whatever protocol each speaks). The worker reads its port
  # from the list by its mode.
  # Not started before the guard, nor without it, as the other services of the
  # loopback (issue-audit-fixes-2026-11-24.md).
  local ai_service ai_unit ai_runtime
  while read -r ai_service _ ai_unit _ _ _ ai_runtime; do
    [[ "$ai_runtime" == "ai-worker" ]] || continue
    emit_file "/etc/systemd/system/${ai_unit}.service" 0644 <<EOF
[Unit]
Description=AI-Router AI service (${ai_service})
After=${ai_after} ai-loopback-guard.service
Wants=${ai_wants}
Requires=ai-loopback-guard.service

[Service]
Type=simple
${ai_user_lines}
WorkingDirectory=${ai_workdir}
EnvironmentFile=/etc/ai-router/ai-worker.env
Environment=AI_WORKER_MODE=${ai_service}
# Only this unit's own listener may take its port (41); loaded at every start.
ExecStartPre=+/usr/sbin/nft -f ${LOOPBACK_GUARD_DIR}/owner-${ai_service}.nft
ExecStart=${ai_exec}
Restart=always
RestartSec=5
# Hardening: model caches live under the service user's HOME (/var/lib/ai-service:
# ~/.cache, ~/.insightface), so HOME stays writable; the rest of the system
# does not, and the data directory is empty to them (SR-16).
$(ai_unit_sandbox_lines "$AI_SERVICE_HOME" "" "")

[Install]
WantedBy=multi-user.target
EOF
  done < <(ai_services)

  emit_file /etc/systemd/system/ai-whisper.service 0644 <<EOF
[Unit]
Description=AI-Router AI service (whisper)
After=ai-convert.socket network-online.target ai-loopback-guard.service
Wants=ai-convert.socket network-online.target
Requires=ai-loopback-guard.service

[Service]
Type=simple
${ai_user_lines}
WorkingDirectory=${whisper_workdir}
EnvironmentFile=/etc/ai-router/whisper.env
# The table that keeps whisper-server's port (SD-17) to this service's own
# user: loaded at every start, as the cgroup it names is new each time.
ExecStartPre=+/usr/sbin/nft -f ${LOOPBACK_GUARD_DIR}/whisper.nft
# And the one that keeps the port itself to this unit's own listener (41).
ExecStartPre=+/usr/sbin/nft -f ${LOOPBACK_GUARD_DIR}/owner-whisper.nft
ExecStart=${whisper_service_exec}
Restart=always
RestartSec=5
# Hardening: it holds no key (SR-37). It writes the media it is
# sent (tmp/whisper), the whisper.cpp log (logs/native) and whisper's state
# (SR-16).
$(ai_unit_sandbox_lines "$AI_SERVICE_HOME" "${data}/tmp/whisper ${data}/logs/native" "-/run/ai-router/native-backends/whisper")

[Install]
WantedBy=multi-user.target
EOF

  # The converter broker (security-review-2026-10-07.md SC-18): the Whisper
  # service (the ai service user) is not root, so its
  # ffmpeg and ffprobe get a uid from systemd instead. One
  # ai-convert@ unit per connection, with no network, a /tmp of its own, the
  # data directory out of sight, an empty /run (the sockets of the machine's
  # services there, the resolver's varlink, D-Bus and the journal's, are open to
  # every uid, and AF_UNIX is all the run keeps of the network: A3 of
  # chat-product-split-2026-11-07.md) and nothing else it can write; systemd removes
  # it all, with what the converter left running, when the run ends. Runs at
  # the same time share the dynamic user (systemd shares one per name; a name
  # per run would pass the 31 characters a user name may have), so each has a
  # PID namespace of its own and cannot see, signal or trace another. The
  # name is not ai-convert: systemd takes a static user of the name over a
  # dynamic one, and that one is AI-Router's converters'. The socket belongs
  # to the group of the ones that call it (ai-convert-clients, mode 0660), and
  # the run checks the peer again, before it reads a byte (--clients): a
  # socket open to every local user let any of them hold the 32 connections
  # and stop every document's conversion (security-review-2026-10-10.md SD-16).
  # No more than 24 of the 32 for one user.
  convert_clients="$AI_SERVICE_USER"
  emit_file /etc/systemd/system/ai-convert.socket 0644 <<EOF
[Unit]
Description=AI-Router converter broker (whisper)

[Socket]
ListenStream=${AI_ROUTER_CONVERT_SOCKET}
Accept=yes
SocketUser=root
SocketGroup=${AI_ROUTER_CONVERT_CLIENTS_GROUP}
SocketMode=0660
MaxConnections=32
MaxConnectionsPerSource=24

[Install]
WantedBy=sockets.target
EOF

  emit_file /etc/systemd/system/ai-convert@.service 0644 <<EOF
[Unit]
Description=AI-Router converter run
CollectMode=inactive-or-failed

[Service]
Type=simple
ExecStart=${convert_run_exec} --clients ${convert_clients}
StandardInput=socket
StandardOutput=journal
StandardError=journal
DynamicUser=yes
User=ai-convert-run
PrivatePIDs=yes
PrivateNetwork=yes
PrivateTmp=yes
PrivateDevices=yes
PrivateIPC=yes
ProtectSystem=strict
ProtectHome=yes
ProtectProc=invisible
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectKernelLogs=yes
ProtectControlGroups=yes
ProtectClock=yes
ProtectHostname=yes
NoNewPrivileges=yes
RestrictNamespaces=yes
RestrictRealtime=yes
RestrictSUIDSGID=yes
RestrictAddressFamilies=AF_UNIX
LockPersonality=yes
SystemCallArchitectures=native
SystemCallFilter=@system-service
SystemCallErrorNumber=EPERM
CapabilityBoundingSet=
UMask=0077
LimitCORE=0
# Per run (AI-Router's converters share their limits as one cgroup).
TasksMax=2048
MemoryMax=8G
MemorySwapMax=0
RuntimeMaxSec=4h
TemporaryFileSystem=${data}:ro
TemporaryFileSystem=/run:ro
EOF

  write_ai_router_unit
}

# Each unit of this node (app_units) enabled and started again; the AI
# services the settings leave out are stopped.
start_app_units() {
  local unit ai_unit ai_install
  systemctl daemon-reload
  # AI-Router's first table, while no router runs on an empty one.
  ai_router_first_table
  while read -r unit; do
    systemctl enable "$unit" </dev/null
    systemctl restart "$unit" </dev/null
  done < <(app_units)
  while read -r ai_unit ai_install; do
    if ai_service_installed "$ai_install"; then
      systemctl enable "$ai_unit" </dev/null
      systemctl restart "$ai_unit" </dev/null
    else
      systemctl disable --now "$ai_unit" </dev/null >/dev/null 2>&1 || true
    fi
  done < <(ai_services | awk '$7 == "ai-worker" || $7 == "whisper" {print $3, $4}')
}

quiet_container_units() {
  systemctl disable --now console-getty.service >/dev/null 2>&1 || true
  systemctl reset-failed console-getty.service >/dev/null 2>&1 || true
}
