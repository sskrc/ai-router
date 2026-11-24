# shellcheck shell=bash
# The bootstrap and the workers phases, and main.

bootstrap_container() {
  local repo_unpack_pid

  (run_timed_step "Unpacking repository" unpack_repo) &
  repo_unpack_pid="$!"
  run_timed_step "Installing base packages" install_base_packages
  if searxng_local; then
    run_timed_step "Checking Docker (for SearXNG)" check_docker
  fi
  run_timed_step "Hardening the ImageMagick policy" write_imagemagick_policy
  run_timed_step "Configuring timezone" configure_timezone
  wait "$repo_unpack_pid"
  run_timed_step "Preparing persistent data directories" prepare_data_dirs
}

workers_container() {
  run_timed_step "Unpacking the native stack" unpack_assets
  run_timed_step "Running parallel setup phase" run_parallel_setup_phase
  run_timed_step "Writing the service environments" write_service_envs
  run_timed_step "Writing the AI worker environment" write_ai_env
  run_timed_step "Writing the loopback guard" write_loopback_guard_early
  # After the guard, whose rules keep SearXNG's port to root; before AI-Router,
  # which asks it.
  run_timed_step "Setting up SearXNG (the Web search)" setup_searxng
  run_timed_step "Writing Caddy configuration" install_caddy_config
  run_timed_step "Writing systemd services" write_systemd_services
  run_timed_step "Narrowing the services' data directories" secure_data_work_dirs
  run_timed_step "Narrowing the data mount's top directory" secure_data_mount_top
  run_timed_step "Quieting container units" quiet_container_units
}

# A dev setup's last phase, after the host mounted its tree in place of the
# payload's: the builds (as the build user, BUILD_JOBS), then the units.
dev_container() {
  run_timed_step "Building from the mounted tree" run_container_jobs "${BUILD_JOBS[@]}"
  run_timed_step "Starting the units" start_app_units
}

install_caddy_config() {
  write_caddyfile || return 1
  reload_caddy
}

# Every configuration file the setup writes from the settings, and nothing
# else: no package, no build, no service touched. The install writes the same
# files, step by step; this is what apply_config writes again and what
# `./ai-router-setup.sh render` writes under a directory of its own.
render_config() {
  write_imagemagick_policy
  write_ai_env
  write_service_envs
  write_tmpfiles_conf
  write_caddyfile || return 1
  write_ollama_units
  write_app_units
  write_searxng_config
  write_loopback_guard
}

# The files render_config may write, with their sha256, one per line. Only the
# places that are there go to find: one that is not (Ollama's unit where
# INSTALL_OLLAMA is false) made find answer 1, and errexit with pipefail ended
# apply-config before it wrote anything (ai-router-web-search-w3-2026-11-08.md).
config_checksums() {
  local -a paths=()
  local path
  for path in /etc/ai-router /etc/caddy/Caddyfile /etc/tmpfiles.d/ai-router.conf \
    /etc/systemd/system/ollama.service /etc/systemd/system/ollama.service.d \
    /etc/systemd/system/caddy.service.d /etc/systemd/system/ai-*; do
    [[ -e "$path" ]] && paths+=("$path")
  done
  (( ${#paths[@]} > 0 )) || return 0
  { find "${paths[@]}" -type f -exec sha256sum {} + 2>/dev/null || true; } | sort -k2
}

# What reads <file>, as the action that makes it read the file again:
# "unit <name>" (restarted), "reload <name>" (reloaded), "caddy", "tmpfiles",
# or nothing (read at every use). Argument: <file>.
config_reader() {
  local file="$1" unit
  case "$file" in
    /etc/ai-router/whisper.env) printf 'unit ai-whisper\n' ;;
    /etc/ai-router/embedding.env) printf 'unit ai-embedding\n' ;;
    /etc/ai-router/ai-router.toml | /etc/ai-router/ai-router.env) printf 'unit ai-router\n' ;;
    # Every mode of the ai-worker reads it, whatever protocol it speaks (the
    # runtime, not the family: Kokoro and the separator are modes too).
    /etc/ai-router/ai-worker.env)
      while read -r unit; do printf 'unit %s\n' "$unit"; done < <(ai_services | awk '$7 == "ai-worker" { print $3 }')
      ;;
    # The guard is reloaded, not restarted: the services Require= it, and a
    # restart stopped them all; its ExecReload loads the file again, a table
    # replaced in one transaction (issue-audit-fixes-2026-11-24.md).
    /etc/ai-router/loopback-guard/static.nft | /etc/systemd/system/ai-loopback-guard.service) printf 'reload ai-loopback-guard\n' ;;
    /etc/ai-router/loopback-guard/ollama.nft) printf 'unit ollama\n' ;;
    /etc/ai-router/loopback-guard/whisper.nft) printf 'unit ai-whisper\n' ;;
    /etc/ai-router/loopback-guard/embedding.nft) printf 'unit ai-embedding\n' ;;
    /etc/ai-router/loopback-guard/owner-*.nft) printf 'unit %s\n' "$(guard_owner_unit "${file##*/owner-}")" ;;
    # SearXNG's settings and compose file: its unit takes the project down and up.
    /etc/ai-router/searxng/*) printf 'unit ai-searxng\n' ;;
    # The router's token files are read when a token is asked for.
    /etc/ai-router/tokens/*) ;;
    /etc/caddy/Caddyfile) printf 'caddy\n' ;;
    /etc/tmpfiles.d/ai-router.conf) printf 'tmpfiles\n' ;;
    /etc/systemd/system/caddy.service.d/*) printf 'unit caddy\n' ;;
    /etc/systemd/system/ollama.service | /etc/systemd/system/ollama.service.d/*) printf 'unit ollama\n' ;;
    # A converter's run reads its unit when it starts; the socket starts them.
    /etc/systemd/system/ai-convert@.service) printf 'unit ai-convert.socket\n' ;;
    /etc/systemd/system/*.service | /etc/systemd/system/*.socket)
      unit="${file##*/}"
      printf 'unit %s\n' "${unit%.service}"
      ;;
  esac
}

# The files apply_config wrote and not every reader has read again: kept
# until it has restarted them all, so a run that stops half way (a writer that
# dies, a restart that fails) leaves them to the next run, which would
# otherwise find the files as it writes them and restart nothing
# .
APPLY_BEFORE=$AI_STATE_DIR/apply-config.before
APPLY_PENDING=$AI_STATE_DIR/apply-config.pending

# The files that differ from the checksums in APPLY_BEFORE, and the pending
# ones, one per line. diff answers 1 when the lists differ, which is the case
# to act on.
config_changes() {
  { { diff "$APPLY_BEFORE" <(config_checksums) || true; } | sed -n 's/^[<>] [0-9a-f]\{64\}  //p'
    cat "$APPLY_PENDING" 2>/dev/null || true; } | sort -u
}

# The changes into APPLY_PENDING (also when the phase is ending: the EXIT trap).
keep_pending() {
  local changed
  changed="$(config_changes)"
  [[ -z "$changed" ]] || printf '%s\n' "$changed" >"$APPLY_PENDING"
}

# The settings again, onto a container that has everything installed: the
# configuration is written again, and what reads a file that changed is
# restarted (or reloaded), the rest left running. What to install is not a
# setting this changes (the host stops before it comes here when an INSTALL_*
# changed).
apply_config() {
  local changed file action unit units_changed=false
  local -a actions=() units=() reloads=()
  config_checksums >"$APPLY_BEFORE"
  trap keep_pending EXIT
  render_config
  trap - EXIT
  keep_pending
  changed="$(cat "$APPLY_PENDING" 2>/dev/null || true)"
  if [[ -z "$changed" ]]; then
    log "The configuration is as it was; nothing to restart"
    return 0
  fi
  while read -r file; do
    [[ -n "$file" ]] || continue
    log "Changed: $file"
    [[ "$file" == /etc/systemd/system/* ]] && units_changed=true
    while read -r action; do
      [[ -n "$action" ]] && actions+=("$action")
    done < <(config_reader "$file")
  done <<<"$changed"
  mapfile -t actions < <(printf '%s\n' "${actions[@]}" | sort -u)
  [[ "$units_changed" == "true" ]] && systemctl daemon-reload
  for action in "${actions[@]}"; do
    case "$action" in
      unit\ * | reload\ *)
        unit="${action#* }"
        # Only what runs here: a unit the settings leave out stays stopped.
        if systemctl is-enabled --quiet "$unit" 2>/dev/null || systemctl is-active --quiet "$unit" 2>/dev/null; then
          if [[ "$action" == reload\ * ]]; then
            reloads+=("$unit")
          else
            units+=("$unit")
          fi
        fi
        ;;
      caddy) reload_caddy ;;
      tmpfiles) systemd-tmpfiles --create /etc/tmpfiles.d/ai-router.conf ;;
    esac
  done
  if (( ${#reloads[@]} > 0 )); then
    log "Reloading: ${reloads[*]}"
    systemctl reload-or-restart "${reloads[@]}"
  fi
  if (( ${#units[@]} > 0 )); then
    log "Restarting: ${units[*]}"
    systemctl restart "${units[@]}"
  fi
  rm -f "$APPLY_PENDING" "$APPLY_BEFORE"
}

main() {
  local setup_started_ns
  local phase_label
  setup_started_ns="$(now_ns)"

  case "$INSTALL_PHASE" in
    bootstrap)
      phase_label="Container bootstrap"
      bootstrap_container
      ;;
    workers)
      phase_label="Container worker phase"
      workers_container
      ;;
    all)
      phase_label="Container setup"
      bootstrap_container
      workers_container
      ;;
    dev)
      phase_label="Dev phase"
      dev_container
      ;;
    config)
      phase_label="Applying the configuration"
      apply_config
      ;;
    render)
      phase_label="Rendering the configuration under $RENDER_ROOT"
      render_config
      ;;
  esac

  log "$phase_label complete in $(format_duration_ns "$(( $(now_ns) - setup_started_ns ))")"
}
