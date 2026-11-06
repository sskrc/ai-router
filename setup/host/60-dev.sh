# shellcheck shell=bash
# The dev mode: the host's tree mounted into the container after the workers
# phase, and the installer's dev phase building from it and starting the units.

# The units that run from the tree stop before the tree is mounted again.
stop_dev_units() {
  local -a units
  mapfile -t units < <(app_units; ai_service_units)
  lxc exec "$LXD_CONTAINER_NAME" -- systemctl stop "${units[@]}" >/dev/null 2>&1 || true
}

remove_dev_source_mount_if_present() {
  [[ "$DEV_MODE" == "true" ]] || return 0
  if lxc info "$LXD_CONTAINER_NAME" >/dev/null 2>&1; then
    stop_dev_units
    lxc config device remove "$LXD_CONTAINER_NAME" dev-source >/dev/null 2>&1 || true
  fi
}

mount_dev_source() {
  [[ "$DEV_MODE" == "true" ]] || return 0
  local source_dir
  source_dir="$(realpath "$DEV_SOURCE_DIR")"
  [[ -d "$source_dir/apps" ]] || die "DEV_SOURCE_DIR does not look like this repo (apps/ is missing): $source_dir"

  log "Mounting host source into LXD: $source_dir -> /opt/ai-router"
  stop_dev_units
  lxc config device remove "$LXD_CONTAINER_NAME" dev-source >/dev/null 2>&1 || true
  if ! lxc config device add "$LXD_CONTAINER_NAME" dev-source disk "source=$source_dir" path=/opt/ai-router shift=true >/dev/null 2>&1; then
    log "idmapped source mount failed; retrying without shift=true"
    lxc config device add "$LXD_CONTAINER_NAME" dev-source disk "source=$source_dir" path=/opt/ai-router >/dev/null
  fi
}

# The installer's dev phase: the same builds as a production setup's, as the
# build user and from the mounted tree, then the units. The installer is the
# copy the host pushed (/root), never a file of the mounted tree, which the
# container's uid 1000 can write (SD-93).
run_install_dev() {
  [[ "$DEV_MODE" == "true" ]] || return 0
  log "Running installer dev phase inside LXD container"
  lxc exec -t "$LXD_CONTAINER_NAME" -- env -u TMUX ASYNC_SETUP_TMUX=auto bash /root/ai-router-install.sh --phase dev
}
