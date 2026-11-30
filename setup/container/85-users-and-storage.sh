# shellcheck shell=bash
# The services' users, and what each unit may see of the data directory.

# The processes that parse files the callers sent (OCR / face / CLIP, the
# whisper service and the embedding server) run as a user of their own instead
# of root. None of them opens a database: what they work on reaches them over
# HTTP, from AI-Router. What they write is their HOME (model caches), the
# directories of the data directory bound into their unit, and
# /run/ai-router/native-backends.
AI_SERVICE_USER=ai-service
AI_SERVICE_HOME=/var/lib/ai-service

ensure_service_user() {  # <user> <home>
  if ! id "$1" >/dev/null 2>&1; then
    useradd --system --user-group --home-dir "$2" --shell /usr/sbin/nologin "$1"
  fi
}

# The user AI-Router runs its converters as: ffmpeg, ffprobe, ImageMagick,
# exiftool, heif-thumbnailer, JxrDecApp, rsvg-convert and realesrgan-ncnn-vulkan
# (apps/backend-rs/core/src/converter.rs,
# security-review-2026-10-06.md SR-44). AI-Router is root and starts them on
# whatever a caller sent. As this user they cannot open the data directory
# (root's, 0700) and are handed the files as descriptors. No login and no
# home: a converter's HOME is its workspace, a directory the router makes
# under AI_ROUTER_CONVERT_WORKSPACES (root's 0711) and gives this user (0700).
# video / render for a GPU whose device nodes are not 0666 (the LXD ones are,
# ensure_lxd_gpu_device). The name and the place (AI_ROUTER_CONVERT_USER,
# AI_ROUTER_CONVERT_WORKSPACES) are setup/constants.json's, which the router reads too.

# The group that may connect to the converter broker's socket (ai-convert.socket,
# mode 0660): the ai service user, which calls it for the Whisper service's
# ffmpeg. Open to every local user, the socket let any of them hold its 32
# connections and stop every conversion (security-review-2026-10-10.md SD-16).
# The name (AI_ROUTER_CONVERT_CLIENTS_GROUP) is setup/constants.json's.

ensure_convert_clients_group() {
  getent group "$AI_ROUTER_CONVERT_CLIENTS_GROUP" >/dev/null 2>&1 || groupadd --system "$AI_ROUTER_CONVERT_CLIENTS_GROUP"
  usermod -a -G "$AI_ROUTER_CONVERT_CLIENTS_GROUP" "$AI_SERVICE_USER"
}

# The user SearXNG's container runs as (93-searxng.sh): a system user of its own,
# whose uid and gid own SearXNG's settings and nothing else. Not the image's
# own user (977 in its Dockerfile): that number is whatever system user this
# machine gave it to (on a new container, another system user's group was 977), and the owner
# of the settings could point SearXNG's outgoing proxy at itself and read every
# search.
SEARXNG_USER=ai-searxng

ensure_searxng_user() {
  if ! id "$SEARXNG_USER" >/dev/null 2>&1; then
    useradd --system --user-group --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin "$SEARXNG_USER"
  fi
}

# dev only: BUILD_USER, the user that builds what the tree holds (the Python
# environment of the AI workers, the Rust programs with cargo, the admin
# screen) in place of root (as_build_user). It owns the build outputs and its
# own home; the tree only reads. Its home is under the dev state directory, as
# the venv and the cargo target are.
ensure_dev_build_user() {
  if ! id "$BUILD_USER" >/dev/null 2>&1; then
    useradd --system --user-group --no-create-home --home-dir "$BUILD_HOME" --shell /usr/sbin/nologin "$BUILD_USER"
  fi
  # root touches only the home itself (its parent is root's). What is inside
  # is the user's, so the temporary directory is made as that user: an
  # `install -d` as root would follow a link the user put there.
  install -d -o "$BUILD_USER" -g "$BUILD_USER" -m 0700 "$BUILD_HOME"
  as_build_user mkdir -p -m 0700 "$BUILD_HOME/tmp"
}

ensure_converter_user() {
  local group
  if ! id "$AI_ROUTER_CONVERT_USER" >/dev/null 2>&1; then
    useradd --system --user-group --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin "$AI_ROUTER_CONVERT_USER"
  fi
  for group in video render; do
    if getent group "$group" >/dev/null 2>&1; then
      usermod -a -G "$group" "$AI_ROUTER_CONVERT_USER"
    fi
  done
  install -d -o root -g root -m 0711 "$AI_ROUTER_CONVERT_WORKSPACES"
}

# A directory of the ai service user under the data directory: 0700 and its
# own, with whatever an earlier run (as another user) left in it.
service_work_dir() {  # <user> <path under the data directory>
  local path="$AI_CONTAINER_DATA_DIR/$2"
  install -d -o "$1" -g "$1" -m 0700 "$path"
  chown -R "$1:$1" "$path"
}

ensure_ai_service_user() {
  ensure_service_user "$AI_SERVICE_USER" "$AI_SERVICE_HOME"
  install -d -m 0750 -o "$AI_SERVICE_USER" -g "$AI_SERVICE_USER" "$AI_SERVICE_HOME"
  chown -R "$AI_SERVICE_USER:$AI_SERVICE_USER" "$AI_SERVICE_HOME"
  service_work_dir "$AI_SERVICE_USER" tmp/whisper
  service_work_dir "$AI_SERVICE_USER" logs/native
  write_tmpfiles_conf
  systemd-tmpfiles --create /etc/tmpfiles.d/ai-router.conf
  # The user above, in the group of the converter broker's socket. A service
  # picks the group up when it starts (the restarts below).
  ensure_convert_clients_group
}

# Backend-selection state AI-Router's services share (the native backends the
# whisper service and the embedding server pick).
write_tmpfiles_conf() {
  emit_file /etc/tmpfiles.d/ai-router.conf 0644 <<EOT
d /run/ai-router 0755 root root -
d /run/ai-router/native-backends 0775 root ${AI_SERVICE_USER} -
d /run/ai-router/native-backends/llama 0775 ${AI_SERVICE_USER} ${AI_SERVICE_USER} -
d /run/ai-router/native-backends/whisper 0775 ${AI_SERVICE_USER} ${AI_SERVICE_USER} -
EOT
}

# tmp/ and logs/ hold the ai service units' directories, which systemd binds
# into their otherwise empty data directory (ai_unit_sandbox_lines), so those
# users never walk tmp/ or logs/ themselves; root's work there is nobody
# else's (security-review-2026-10-06.md SR-16). Narrowed only once the units
# are rewritten: the units of an earlier setup reach their directories through
# these.
secure_data_work_dirs() {
  local sub
  for sub in tmp logs; do
    install -d -o root -g root -m 0700 "$AI_CONTAINER_DATA_DIR/$sub"
  done
}

# The data mount's top directory is the host's AI_DATA_DIR, the same inode, so
# its mode is what the host's other users get (security-review-2026-10-06.md
# SR-41). Everything under it is written 0755/0644, so a host account could
# read the router's database. Only root may list it. ollama opens its models
# under it, so an ACL names it and lets it pass (x) without listing it.
# systemd binds the ai service units' directories into an empty data directory
# of their own (SR-16), so none of them walks this one. Runs once ollama exists
# (install_ollama in the parallel phase); the host side (claim_data_mount_root)
# has already made the directory root's.
secure_data_mount_top() {
  local dir="$AI_CONTAINER_DATA_DIR" acl="u::rwx,g::---,o::---" named=false
  # Data kept in LXD's storage is out of the host users' reach.
  mountpoint -q "$dir" || return 0
  chown 0:0 "$dir" || die "$dir を root の物にできない (claim_data_mount_root はホストで済んだはず)"
  if id -u ollama >/dev/null 2>&1; then
    acl+=",u:ollama:x,m::x"
    named=true
  fi
  chmod 0700 "$dir" || die "$dir を 0700 にできない"
  # --set replaces the whole ACL and -k drops a default ACL someone put on the
  # host directory.
  if ! setfacl -k --set "$acl" "$dir" && [[ "$named" == "true" ]]; then
    chmod 0711 "$dir"
    log "WARNING: $dir に ACL を付けられないので 0711 にした (ファイルシステムが POSIX ACL に対応していない。ZFS なら acltype=posixacl)。ホストのほかの利用者は、名前を知っているパスを開ける"
  fi
}

# User= lines for those units. The GPU nodes are 0666 (ensure_lxd_gpu_device);
# video / render are added for devices passed in some other way.
ai_service_user_lines() {  # <user>
  local groups="" group
  for group in video render; do
    if rendering || getent group "$group" >/dev/null 2>&1; then
      groups+="${groups:+ }$group"
    fi
  done
  printf 'User=%s\nGroup=%s\n' "$1" "$1"
  [[ -n "$groups" ]] && printf 'SupplementaryGroups=%s\n' "$groups"
  return 0
}

# The sandbox of the ai service units (security-review-2026-10-06.md SR-16).
# ProtectSystem=strict leaves them their HOME and the paths given here.
# The data directory is an empty read-only tmpfs with only the directories the
# process writes bound into it, so the router's database and the models of Ollama
# are not there at all, whatever modes they have.
# ProtectProc=invisible hides other users' processes; between processes of one
# uid it does nothing. The units of the ai service user (the parsers of
# uploaded files, Whisper and the embedding server) share one uid, so each has
# a PID namespace of its own (PrivatePIDs=yes, systemd 257: require_private_pids):
# a taken-over parser sees no other unit's process, cannot signal llama-server
# and take the embedding server's loopback port before systemd starts it again
# (security-review-2026-10-12.md SE-38). Only the caller that passes keep-pids
# as the fourth argument keeps the host's: Ollama's drop-in, which a user of its
# own needs no namespace for and which is written before the version is checked.
ai_unit_sandbox_lines() {  # <home> <BindPaths= value, or ""> <more ReadWritePaths=, or ""> [keep-pids]
  local home="$1" binds="$2" writable="$3" pids="${4:-}"
  printf '%s\n' NoNewPrivileges=yes PrivateTmp=yes ProtectSystem=strict ProtectProc=invisible
  [[ "$pids" == "keep-pids" ]] || printf '%s\n' PrivatePIDs=yes
  # What these units run parses files that anyone could have made (OCR, face,
  # CLIP, whisper.cpp, the embedding server). A taken-over parser had the whole
  # of the kernel's system calls and could make itself a user namespace: now
  # the calls of a service (@system-service: no mount, no ptrace, no bpf, no
  # perf, no module, no reboot), none in another architecture, and no new
  # namespace; a refused call is an error, not a kill (security-review-2026-10-10.md
  # SD-61).
  printf '%s\n' SystemCallFilter=@system-service SystemCallErrorNumber=EPERM SystemCallArchitectures=native RestrictNamespaces=yes
  # No core dump (it would hold what was parsed), no capability (none of these
  # runs as root: the ai service user, and Ollama's own user; the + of their
  # ExecStartPre= and ExecStartPost= runs those as root all the same), no other
  # personality, no setuid or setgid file made, and the kernel's log unread
  # (issue-audit-fixes-2026-11-24.md).
  printf '%s\n' LimitCORE=0 CapabilityBoundingSet= LockPersonality=yes RestrictSUIDSGID=yes ProtectKernelLogs=yes
  # The kernel's tunables (/proc/sys, /sys) read-only, no module loaded, the
  # cgroup tree read-only, and what they write their own (0077: the router,
  # which reads their records, is root with CAP_DAC_OVERRIDE; the converter
  # gets its files as descriptors). Tried on an NVIDIA host with each of these
  # units on the GPU (ai-units-sandbox-more-2026-11-30.md); ROCm was not tried, and these only
  # take writes away, which the runtimes do not make. Not PrivateDevices,
  # ProtectClock or MemoryDenyWriteExecute: those cut the GPU's devices or a JIT.
  printf '%s\n' ProtectKernelTunables=yes ProtectKernelModules=yes ProtectControlGroups=yes UMask=0077
  printf 'ReadWritePaths=%s\n' "$home${writable:+ $writable}"
  printf 'TemporaryFileSystem=%s:ro\n' "$AI_CONTAINER_DATA_DIR"
  [[ -n "$binds" ]] && printf 'BindPaths=%s\n' "$binds"
  return 0
}
