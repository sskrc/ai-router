# shellcheck shell=bash
# The LXD container: GPUs, launching, the data mount and the proxy device.

gpu_attach_plan_from_setting() {
  python3 "$SCRIPT_DIR/scripts/setup/gpu_attach_plan.py" "$ENABLE_GPU"
}

ensure_lxd_gpu_device() {
  local device_name="$1"
  local device_id="${2:-}"
  local current_type

  current_type="$(lxc config device get "$LXD_CONTAINER_NAME" "$device_name" type 2>/dev/null || true)"
  if [[ -n "$current_type" && "$current_type" != "gpu" ]]; then
    die "LXD device '$device_name' already exists as type '$current_type'; rename or remove it before enabling GPUs."
  fi

  if [[ -n "$current_type" ]]; then
    lxc config device remove "$LXD_CONTAINER_NAME" "$device_name" >/dev/null 2>&1 || true
  fi

  # mode=0666: the AI services, whisper and the embedding server run as the
  # ai-router's service user (ensure_ai_service_user), and LXD creates /dev/dri/* as root:root 0660 by
  # default, which would leave Vulkan / VA-API on AMD and Intel to root only
  # (/dev/nvidia* is 0666 either way).
  if [[ -n "$device_id" ]]; then
    lxc config device add "$LXD_CONTAINER_NAME" "$device_name" gpu gputype=physical id="$device_id" mode=0666 >/dev/null
  else
    lxc config device add "$LXD_CONTAINER_NAME" "$device_name" gpu gputype=physical mode=0666 >/dev/null
  fi
}

cleanup_lxd_gpu_devices_from() {
  local first_index="${1:-0}"
  local device_name
  local index

  if (( first_index <= 0 )); then
    lxc config device remove "$LXD_CONTAINER_NAME" gpu >/dev/null 2>&1 || true
    first_index=1
  fi

  for ((index = first_index; index <= 127; index++)); do
    device_name="gpu${index}"
    lxc config device remove "$LXD_CONTAINER_NAME" "$device_name" >/dev/null 2>&1 || true
  done
}

sync_lxd_gpu_devices() {
  local device_ids=("$@")
  local index device_name

  for index in "${!device_ids[@]}"; do
    if [[ "$index" == "0" ]]; then
      device_name="gpu"
    else
      device_name="gpu${index}"
    fi
    ensure_lxd_gpu_device "$device_name" "${device_ids[$index]}"
  done

  cleanup_lxd_gpu_devices_from "${#device_ids[@]}"
}

# Whether the container's GPU devices are already the ones sync_lxd_gpu_devices
# would write for these ids (scripts/setup/lxd_gpu_devices.py).
lxd_gpu_devices_same() {
  lxc query "/1.0/instances/$LXD_CONTAINER_NAME" |
    python3 -I "$SCRIPT_DIR/scripts/setup/lxd_gpu_devices.py" same "$@"
}

lxd_container_status() {
  lxc query "/1.0/instances/$LXD_CONTAINER_NAME/state" 2>/dev/null |
    python3 -Ic 'import json, sys; print(json.load(sys.stdin).get("status", ""))' 2>/dev/null || true
}

# Stop the container as a shutdown does, giving its services time to end (no
# unit sets TimeoutStopSec, so systemd's 90 s is the longest one waits); only
# one that has not stopped by then is stopped by force. Fails when it is still
# not stopped: LXD refuses a GPU device on a running container
# (lxd-keep-running-2026-11-30.md).
LXD_STOP_TIMEOUT_SECONDS=120
stop_lxd_container_gently() {
  [[ "$(lxd_container_status)" == "Stopped" ]] && return 0
  log "Stopping LXD container to change its devices or settings: $LXD_CONTAINER_NAME"
  if ! lxc stop --timeout "$LXD_STOP_TIMEOUT_SECONDS" "$LXD_CONTAINER_NAME" >/dev/null 2>&1; then
    log "The container did not stop within ${LXD_STOP_TIMEOUT_SECONDS}s; stopping it by force"
    lxc stop --force "$LXD_CONTAINER_NAME" >/dev/null 2>&1 || true
  fi
  [[ "$(lxd_container_status)" == "Stopped" ]] && return 0
  log "LXD container '$LXD_CONTAINER_NAME' did not stop"
  return 1
}

upsert_proxy() {
  local container="$1" name="$2" listen_addr="$3" listen_port="$4" connect_port="$5" proxy_protocol="${6:-false}"
  lxc config device remove "$container" "$name" >/dev/null 2>&1 || true
  lxc config device add "$container" "$name" proxy \
    "listen=tcp:${listen_addr}:${listen_port}" \
    "connect=tcp:127.0.0.1:${connect_port}" \
    "proxy_protocol=${proxy_protocol}" >/dev/null
}

expected_ubuntu_version() {
  if [[ "$LXD_IMAGE" =~ ^ubuntu:([0-9]+\.[0-9]+)$ ]]; then
    printf '%s\n' "${BASH_REMATCH[1]}"
  fi
}

container_ubuntu_version() {
  lxc exec "$1" -- bash -lc ". /etc/os-release && printf '%s\n' \"\$VERSION_ID\"" 2>/dev/null || true
}

is_lxd_gpu_start_failure() {
  local start_output="${1:-}"
  local normalized

  normalized="${start_output,,}"
  [[ "$normalized" == *'failed to start device "gpu'* ||
     "$normalized" == *'failed to generate cdi spec'* ||
     "$normalized" == *'libcuda.so'* ||
     "$normalized" == *'libnvidia-ml.so'* ||
     "$normalized" == *'nvidia.com/gpu'* ]]
}

start_lxd_container_with_fallback() {
  local start_output_file start_rc start_output current_status

  current_status="$(
    lxc info "$LXD_CONTAINER_NAME" 2>/dev/null | awk -F': ' '/^Status:/ {print $2; exit}'
  )" || true
  if [[ "$current_status" == "RUNNING" ]]; then
    return 0
  fi

  # The status is taken from the command itself: `$?` after an `if` whose
  # condition failed is the if's own 0, and a container that did not start was
  # told to the step as one that had (lxd-keep-running-2026-11-30.md).
  start_output_file="$(mktemp)"
  start_rc=0
  lxc start "$LXD_CONTAINER_NAME" >"$start_output_file" 2>&1 || start_rc=$?
  if (( start_rc == 0 )); then
    rm -f "$start_output_file"
    return 0
  fi
  start_output="$(<"$start_output_file")"

  if is_lxd_gpu_start_failure "$start_output"; then
    log "LXD GPU passthrough failed while starting '$LXD_CONTAINER_NAME'; retrying without GPU devices"
    tail -n 20 "$start_output_file" >&2 || true
    lxc stop --force "$LXD_CONTAINER_NAME" >/dev/null 2>&1 || true
    cleanup_lxd_gpu_devices_from 0
    rm -f "$start_output_file"

    start_output_file="$(mktemp)"
    start_rc=0
    lxc start "$LXD_CONTAINER_NAME" >"$start_output_file" 2>&1 || start_rc=$?
    if (( start_rc == 0 )); then
      rm -f "$start_output_file"
      log "Started LXD container without GPU passthrough"
      return 0
    fi
    log "LXD container failed to start even after removing GPU devices"
    tail -n 80 "$start_output_file" >&2 || true
    rm -f "$start_output_file"
    return "$start_rc"
  fi

  log "LXD container start failed"
  tail -n 80 "$start_output_file" >&2 || true
  rm -f "$start_output_file"
  return "$start_rc"
}

launch_container() {
  if lxc info "$LXD_CONTAINER_NAME" >/dev/null 2>&1; then
    if [[ "$RECREATE_CONTAINER" == "true" ]]; then
      log "Recreating existing LXD container: $LXD_CONTAINER_NAME"
      lxc delete --force "$LXD_CONTAINER_NAME"
    else
      local expected_version actual_version
      expected_version="$(expected_ubuntu_version)"
      actual_version="$(container_ubuntu_version "$LXD_CONTAINER_NAME")"
      if [[ -n "$expected_version" && -n "$actual_version" && "$actual_version" != "$expected_version" ]]; then
        die "Existing container '$LXD_CONTAINER_NAME' is Ubuntu $actual_version, but LXD_IMAGE requires Ubuntu $expected_version. Use another LXD_CONTAINER_NAME or set RECREATE_CONTAINER=true to replace it."
      fi
      # Not started here: the end of this function starts it once its devices
      # are settled, so a container that cannot start with the GPUs it has can
      # still be given others (lxd-keep-running-2026-11-30.md).
      log "Using existing LXD container: $LXD_CONTAINER_NAME"
    fi
  fi

  if ! lxc info "$LXD_CONTAINER_NAME" >/dev/null 2>&1; then
    log "Launching LXD container: $LXD_CONTAINER_NAME ($LXD_IMAGE)"
    lxc launch "$LXD_IMAGE" "$LXD_CONTAINER_NAME" \
      -c security.nesting=true \
      -c security.syscalls.intercept.mknod=true \
      -c security.syscalls.intercept.setxattr=true
  fi

  # The settings LXD reads when the container starts: set only when they differ,
  # and a change is a reason to restart it.
  local restart=false key
  for key in security.nesting security.syscalls.intercept.mknod security.syscalls.intercept.setxattr; do
    if [[ "$(lxc config get "$LXD_CONTAINER_NAME" "$key" 2>/dev/null || true)" != "true" ]]; then
      lxc config set "$LXD_CONTAINER_NAME" "$key" true
      restart=true
    fi
  done

  local gpu_plan_output gpu_device_ids
  gpu_plan_output="$(gpu_attach_plan_from_setting)"
  if [[ -n "$gpu_plan_output" ]]; then
    mapfile -t gpu_device_ids <<<"$gpu_plan_output"
  else
    gpu_device_ids=()
  fi

  # A container that already has these GPUs, as this setup writes them, keeps
  # running: a setup run used to stop it by force and write the devices again
  # every time (lxd-keep-running-2026-11-30.md).
  if lxd_gpu_devices_same "${gpu_device_ids[@]}"; then
    if [[ "$restart" == "true" ]]; then
      stop_lxd_container_gently || return 1
    fi
    start_lxd_container_with_fallback || return $?
    return 0
  fi

  stop_lxd_container_gently || return 1
  if (( ${#gpu_device_ids[@]} == 0 )); then
    cleanup_lxd_gpu_devices_from 0
  else
    log "Adding GPU passthrough to LXD container"
    sync_lxd_gpu_devices "${gpu_device_ids[@]}"
  fi
  # The step runs with errexit off (run_timed_step), so a device LXD refused
  # would go by unseen: see that they are what was written.
  if ! lxd_gpu_devices_same "${gpu_device_ids[@]}"; then
    log "LXD did not take the GPU devices for '$LXD_CONTAINER_NAME'"
    return 1
  fi
  start_lxd_container_with_fallback || return $?
}

# The GPUs the container ended up with (a GPU it would not start with is left
# out, start_lxd_container_with_fallback), found once in it by
# scripts/setup/gpu_probe.py, piped in (the tree is not there yet), and
# written to $AI_ROUTER_GPU_FILE there. In the container the installer, Ollama's
# install, the native binaries and ffmpeg read that file; the host picks the
# native bundles from it (native_selection)
# (architecture-review-gpu-probe-2026-10-19.md).
probe_container_gpus() {
  wait_for_lxd_container_ready || return 1
  lxc exec "$LXD_CONTAINER_NAME" -- python3 -I - write "$AI_ROUTER_GPU_FILE" \
    <"$SCRIPT_DIR/scripts/setup/gpu_probe.py" || return 1
  GPU_KINDS="$(lxc exec "$LXD_CONTAINER_NAME" -- cat "$AI_ROUTER_GPU_FILE" |
    python3 "$SCRIPT_DIR/scripts/setup/gpu_probe.py" kinds /dev/stdin | paste -sd' ')" || return 1
  log "GPUs in the container: ${GPU_KINDS:-none}"
}

wait_for_lxd_container_ready() {
  local _ max_attempts
  max_attempts=180
  for _ in $(seq 1 "$max_attempts"); do
    if lxc exec "$LXD_CONTAINER_NAME" -- true >/dev/null 2>&1; then
      return 0
    fi
    sleep 2
  done

  log "LXD container did not become ready in time"
  lxc info "$LXD_CONTAINER_NAME" || true
  return 1
}

configure_lxd_data_mount() {
  # 既存のデータのマウントを外す・差し替えるのは、明示したときだけ (PA-167)。
  # 設定から AI_DATA_DIR が消えた (別の設定ファイルを読んだ、など) だけで外すと、
  # 空のデータディレクトリで全サービスが作り直された。
  local existing_source existing_path
  existing_source="$(lxc config device get "$LXD_CONTAINER_NAME" ai-data source 2>/dev/null || true)"
  existing_path="$(lxc config device get "$LXD_CONTAINER_NAME" ai-data path 2>/dev/null || true)"

  if [[ "${AI_DATA_DIR_HOST_MOUNT:-false}" != "true" ]]; then
    if [[ -n "$existing_source" ]]; then
      [[ "${ALLOW_DATA_MOUNT_CHANGE:-false}" == "true" ]] ||
        die "コンテナ $LXD_CONTAINER_NAME はホストの $existing_source をデータ ($existing_path) としてマウントしていますが、$CONFIG_FILE に AI_DATA_DIR がありません。外すと、空のデータディレクトリで全サービスが作り直されます。続けるなら AI_DATA_DIR = \"$existing_source\" を書いてください。本当に外すときだけ ALLOW_DATA_MOUNT_CHANGE = true"
      log "Removing host data mount (ALLOW_DATA_MOUNT_CHANGE=true); data will be kept inside LXD at $AI_CONTAINER_DATA_DIR"
      lxc config device remove "$LXD_CONTAINER_NAME" ai-data >/dev/null
    fi
    return
  fi

  if ! mkdir -p "$AI_DATA_DIR"; then
    die "Unable to create AI_DATA_DIR '$AI_DATA_DIR'. Create it manually and make it writable, for example: sudo mkdir -p '$AI_DATA_DIR' && sudo chown \$(whoami) '$AI_DATA_DIR'"
  fi
  local unsafe
  unsafe="$(data_dir_unsafe_ancestors "$AI_DATA_DIR")"
  [[ -z "$unsafe" ]] ||
    die "AI_DATA_DIR ($AI_DATA_DIR) の上に、root と $(id -un) 以外も書けるディレクトリがあります。そこに書ける人は、データディレクトリを別の名前に移し、自分のディレクトリと差し替えられます。書き込みを絞る (例: sudo chmod go-w <ディレクトリ>) か持ち主を root にしてから、再実行してください:"$'\n'"$unsafe"

  local add_device=true
  if [[ -n "$existing_source" || -n "$existing_path" ]]; then
    if [[ "$existing_source" == "$AI_DATA_DIR" && "$existing_path" == "$AI_CONTAINER_DATA_DIR" ]]; then
      log "Using existing AI data mount: $AI_DATA_DIR -> $AI_CONTAINER_DATA_DIR"
      add_device=false
    else
      [[ "${ALLOW_DATA_MOUNT_CHANGE:-false}" == "true" ]] ||
        die "コンテナ $LXD_CONTAINER_NAME のデータのマウントは $existing_source -> $existing_path ですが、設定は $AI_DATA_DIR -> $AI_CONTAINER_DATA_DIR です。差し替えるとサービスは新しいディレクトリのデータで動きます。設定の誤りなら直してください。本当に差し替えるときだけ ALLOW_DATA_MOUNT_CHANGE = true"
      log "Replacing existing AI data mount (ALLOW_DATA_MOUNT_CHANGE=true): $existing_source -> $existing_path"
      lxc config device remove "$LXD_CONTAINER_NAME" ai-data >/dev/null
    fi
  fi

  if [[ "$add_device" == "true" ]]; then
    log "Mounting AI data directory into LXD: $AI_DATA_DIR -> $AI_CONTAINER_DATA_DIR"
    if ! lxc config device add "$LXD_CONTAINER_NAME" ai-data disk "source=$AI_DATA_DIR" "path=$AI_CONTAINER_DATA_DIR" shift=true >/dev/null 2>&1; then
      log "idmapped data mount failed; retrying without shift=true"
      lxc config device add "$LXD_CONTAINER_NAME" ai-data disk "source=$AI_DATA_DIR" "path=$AI_CONTAINER_DATA_DIR" >/dev/null
    fi
  fi
  claim_data_mount_root
}

# The directories above AI_DATA_DIR that someone other than root and the
# operator can write to, one per line (security-review-fixes-2026-10-06.md SR-41).
# Whoever can write to one of them can rename the data directory (or a
# directory above it) away and put one of their own in its place. Both the
# path as written and the path it resolves to (through symlinks) are walked.
data_dir_unsafe_ancestors() {
  local path="$1" me dir canonical owner_mode owner mode
  local -a dirs=()
  me="$(id -u)"
  canonical="$(realpath -e "$path")" || canonical="$path"
  for dir in "$path" "$canonical"; do
    while [[ "$dir" == /?* ]]; do
      dir="$(dirname "$dir")"
      dirs+=("$dir")
    done
  done
  for dir in "${dirs[@]}"; do
    if ! owner_mode="$(stat -L -c '%u %a' "$dir")"; then
      printf '  %s (stat できない)\n' "$dir"
      continue
    fi
    read -r owner mode <<<"$owner_mode"
    if [[ "$owner" != 0 && "$owner" != "$me" ]] || (( 8#$mode & 8#022 )); then
      printf '  %s (uid %s, mode %s)\n' "$dir" "$owner" "$mode"
    fi
  done | sort -u
}

# The data mount's top directory becomes the container root's (SR-41); the
# container install narrows its mode once the service users that need to pass
# through it exist (secure_data_mount_top). With shift=true (an idmapped mount)
# root inside can take it over from whoever owns it on the host. Without it,
# only a directory the host already gave to the container's root uid can be.
# Taking it over does not change the mode, so services running from the last
# setup keep working until then.
claim_data_mount_root() {
  lxc exec "$LXD_CONTAINER_NAME" -- chown 0:0 "$AI_CONTAINER_DATA_DIR" && return 0
  local host_root
  host_root="$(lxc config get "$LXD_CONTAINER_NAME" volatile.idmap.current 2>/dev/null |
    python3 -c 'import json, sys; print(next(m["Hostid"] for m in json.load(sys.stdin) if m["Isuid"] and m["Nsid"] == 0))' 2>/dev/null)" ||
    host_root=1000000
  die "コンテナの root が $AI_DATA_DIR を自分の物にできません (shift=true のマウントが使えず、ホストでの持ち主がコンテナの外の uid)。ホストで sudo chown $host_root:$host_root '$AI_DATA_DIR' (コンテナの root のホストでの uid) としてから再実行してください"
}

# The proxy device of AI-Router's port sends a PROXY protocol header, but only
# once the Caddyfile in the container understands it: a Caddy without the
# listener wrapper would read the header as a broken request. Before the
# container install has written the new Caddyfile (first setup, or an upgrade
# from an older one) the device goes without it, and main() configures it again
# after the install.
#
# The header goes to a port of its own, not to the public one: a public port is
# open to every local process, and one that put a header in front of its request
# named the client address. Caddy reads the header there from 127.0.0.1, which
# the device connects from (as root: the guard in the container lets no one else
# connect to it). The number is CADDY_PROXY_PORT_AI of setup/constants.json, as
# the container's Caddy has it. An LXD proxy device cannot send the header to a
# UNIX socket (the device is refused), so this is a TCP port.

caddy_proxy_protocol_ready() {
  lxc exec "$LXD_CONTAINER_NAME" -- grep -Eqs '^    servers 127\.0\.0\.1:[0-9]+ \{' /etc/caddy/Caddyfile
}

configure_lxd_proxies() {
  log "Configuring LXD proxy device"
  local proxy_protocol=false ai_connect="$AI_ROUTER_PORT"
  if caddy_proxy_protocol_ready; then
    proxy_protocol=true
    ai_connect="$CADDY_PROXY_PORT_AI"
  fi
  upsert_proxy "$LXD_CONTAINER_NAME" ai_router "$PUBLIC_BIND_ADDRESS" "$AI_ROUTER_PORT" "$ai_connect" "$proxy_protocol"
}
