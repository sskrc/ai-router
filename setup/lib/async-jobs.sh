# shellcheck shell=bash
# Parallel jobs with a log each, shown in tmux (or with prefixed lines) while
# they run, for the host's setup and the container's installer (the host and
# the container had the same 258 lines twice, and the dev steps a reduced
# third copy; architecture-review-setup-split-2026-10-18.md).

ASYNC_LOG_DIR=""
ASYNC_TMUX_SESSION=""
ASYNC_JOB_NAMES=()
ASYNC_JOB_PIDS=()
ASYNC_JOB_PANES=()
ASYNC_VIEWER_PIDS=()

# A new set of jobs; their logs in a new directory, named after $1
# (ai-router-setup when not given), with a "-current" link to it.
async_prepare_logs() {
  local name="${1:-ai-router-setup}"
  ASYNC_LOG_DIR="$(mktemp -d "${TMPDIR:-/tmp}/${name}-$(date +'%Y%m%d-%H%M%S').XXXXXX")"
  ASYNC_JOB_NAMES=()
  ASYNC_JOB_PIDS=()
  ASYNC_JOB_PANES=()
  ASYNC_VIEWER_PIDS=()
  ASYNC_TMUX_SESSION=""
  ln -sfn "$ASYNC_LOG_DIR" "${TMPDIR:-/tmp}/${name}-current"
  : >"$ASYNC_LOG_DIR/status.log"
  log "Parallel setup logs: $ASYNC_LOG_DIR"
}

async_job_log() {
  printf '%s/%s.log\n' "$ASYNC_LOG_DIR" "$1"
}

run_async_job() {
  local name="$1"
  shift
  local logfile statusfile pid
  logfile="$(async_job_log "$name")"
  statusfile="$ASYNC_LOG_DIR/${name}.status"
  ASYNC_JOB_NAMES+=("$name")

  (
    set -Eeuo pipefail
    ASYNC_JOB_NAME="$name"
    ASYNC_LOG_FILE="$logfile"
    ASYNC_STATUS_FILE="$statusfile"

    # shellcheck disable=SC2329 # run by the EXIT trap below
    async_job_exit() {
      local rc="$?"
      local ended_ns elapsed_ns ended state
      ended_ns="$(now_ns)"
      elapsed_ns=$((ended_ns - ASYNC_JOB_STARTED_NS))
      ended="$(date +'%Y-%m-%dT%H:%M:%S%z')"
      if (( rc == 0 )); then
        state="completed"
      else
        state="failed"
      fi
      printf '\n[%s] job %s %s in %s (rc=%s)\n' "$ended" "$ASYNC_JOB_NAME" "$state" "$(format_duration_ns "$elapsed_ns")" "$rc"
      printf '%s\t%s\t%s\t%s\n' "$rc" "$ASYNC_JOB_STARTED_NS" "$ended_ns" "$elapsed_ns" >"$ASYNC_STATUS_FILE"
      printf '%s %s rc=%s duration=%s log=%s\n' "$ended" "$ASYNC_JOB_NAME" "$rc" "$(format_duration_ns "$elapsed_ns")" "$ASYNC_LOG_FILE" >>"$ASYNC_LOG_DIR/status.log"
    }
    trap async_job_exit EXIT

    ASYNC_JOB_STARTED_NS="$(now_ns)"
    printf '[%s] job %s started\n' "$(date +'%Y-%m-%dT%H:%M:%S%z')" "$ASYNC_JOB_NAME"
    "$@"
  ) >"$logfile" 2>&1 &
  pid="$!"
  ASYNC_JOB_PIDS+=("$pid")
  log "Started $name job (pid $pid, log $logfile)"
}

write_tmux_tail_script() {
  cat >"$ASYNC_LOG_DIR/tail-pane.sh" <<'EOF'
#!/usr/bin/env bash
set -Eeuo pipefail
name="$1"
logfile="$2"
printf '\033]2;%s\033\\' "$name" 2>/dev/null || true
printf '[%s] %s\n' "$name" "$logfile"
while [[ ! -f "$logfile" ]]; do
  sleep 0.2
done
exec tail -n +1 -F "$logfile"
EOF
  chmod +x "$ASYNC_LOG_DIR/tail-pane.sh"
}

tmux_tail_command() {
  local name="$1"
  local cmd
  printf -v cmd '%q %q %q' "$ASYNC_LOG_DIR/tail-pane.sh" "$name" "$(async_job_log "$name")"
  printf '%s\n' "$cmd"
}

start_tmux_dashboard() {
  [[ "${ASYNC_SETUP_TMUX:-auto}" != "false" ]] || return 1
  [[ -t 1 ]] || return 1
  [[ -z "${TMUX:-}" || "${ASYNC_SETUP_TMUX:-auto}" == "force" ]] || return 1
  command -v tmux >/dev/null 2>&1 || return 1

  local index name cmd first pane_id
  ASYNC_TMUX_SESSION="ai-router-setup-$$"
  ASYNC_JOB_PANES=()
  write_tmux_tail_script
  tmux kill-session -t "$ASYNC_TMUX_SESSION" >/dev/null 2>&1 || true

  first=true
  for index in "${!ASYNC_JOB_NAMES[@]}"; do
    name="${ASYNC_JOB_NAMES[$index]}"
    cmd="$(tmux_tail_command "$name")"
    if [[ "$first" == "true" ]]; then
      pane_id="$(tmux new-session -d -P -F '#{pane_id}' -s "$ASYNC_TMUX_SESSION" -n "$name" "$cmd")" || return 1
      first=false
    else
      pane_id="$(tmux split-window -d -P -F '#{pane_id}' -t "${ASYNC_TMUX_SESSION}:0" "$cmd")" || return 1
      tmux select-layout -t "${ASYNC_TMUX_SESSION}:0" tiled >/dev/null || true
    fi
    ASYNC_JOB_PANES+=("$pane_id")
  done

  tmux set-option -t "$ASYNC_TMUX_SESSION" status-left ' ai-router async ' >/dev/null || true
  tmux set-option -t "$ASYNC_TMUX_SESSION" status-right ' %H:%M ' >/dev/null || true
  (
    declare -A seen_panes=()
    all_done=0
    index=""
    name=""
    pane=""
    statusfile=""
    while :; do
      all_done=1
      for index in "${!ASYNC_JOB_NAMES[@]}"; do
        name="${ASYNC_JOB_NAMES[$index]}"
        pane="${ASYNC_JOB_PANES[$index]}"
        statusfile="$ASYNC_LOG_DIR/${name}.status"
        if [[ -z "${seen_panes[$index]:-}" && -f "$statusfile" ]]; then
          tmux kill-pane -t "$pane" >/dev/null 2>&1 || true
          tmux select-layout -t "${ASYNC_TMUX_SESSION}:0" tiled >/dev/null 2>&1 || true
          seen_panes["$index"]=1
        fi
        if [[ -z "${seen_panes[$index]:-}" ]]; then
          all_done=0
        fi
      done
      (( all_done == 0 )) || break
      sleep 1
    done
    sleep 3
    tmux kill-session -t "$ASYNC_TMUX_SESSION" >/dev/null 2>&1 || true
  ) &

  log "Attaching tmux dashboard. Detach with Ctrl-b d to keep setup running in this console."
  tmux attach-session -t "$ASYNC_TMUX_SESSION" || true
  return 0
}

start_prefixed_log_viewer() {
  local name logfile viewer_pid index color reset
  local -a colors=(
    $'\033[38;5;39m'
    $'\033[38;5;208m'
    $'\033[38;5;45m'
    $'\033[38;5;213m'
    $'\033[38;5;82m'
    $'\033[38;5;220m'
  )
  reset=$'\033[0m'
  ASYNC_VIEWER_PIDS=()
  log "Streaming parallel logs with prefixes"
  for index in "${!ASYNC_JOB_NAMES[@]}"; do
    name="${ASYNC_JOB_NAMES[$index]}"
    logfile="$(async_job_log "$name")"
    color="${colors[$((index % ${#colors[@]}))]}"
    (
      viewer_pid="$BASHPID"
      while [[ ! -f "$logfile" ]]; do
        sleep 0.2
      done
      tail --pid="$viewer_pid" -n +1 -F "$logfile" 2>/dev/null | awk -v prefix="$name" -v color="$color" -v reset="$reset" '{printf "%s[%s]%s %s\n", color, prefix, reset, $0; fflush();}'
    ) &
    ASYNC_VIEWER_PIDS+=("$!")
  done
}

stop_prefixed_log_viewer() {
  if (( ${#ASYNC_VIEWER_PIDS[@]} == 0 )); then
    return 0
  fi
  kill "${ASYNC_VIEWER_PIDS[@]}" >/dev/null 2>&1 || true
  wait "${ASYNC_VIEWER_PIDS[@]}" >/dev/null 2>&1 || true
  ASYNC_VIEWER_PIDS=()
}

cleanup_async_view() {
  stop_prefixed_log_viewer
  if [[ -n "$ASYNC_TMUX_SESSION" ]] && command -v tmux >/dev/null 2>&1; then
    tmux kill-session -t "$ASYNC_TMUX_SESSION" >/dev/null 2>&1 || true
    ASYNC_TMUX_SESSION=""
  fi
}

abort_async_jobs() {
  local pid
  cleanup_async_view
  for pid in "${ASYNC_JOB_PIDS[@]}"; do
    kill "$pid" >/dev/null 2>&1 || true
  done
}

wait_async_jobs() {
  local index name pid logfile statusfile rc failed elapsed_ns
  failed=0
  for index in "${!ASYNC_JOB_PIDS[@]}"; do
    name="${ASYNC_JOB_NAMES[$index]}"
    pid="${ASYNC_JOB_PIDS[$index]}"
    logfile="$(async_job_log "$name")"
    statusfile="$ASYNC_LOG_DIR/${name}.status"
    elapsed_ns=""
    if wait "$pid"; then
      if [[ -f "$statusfile" ]]; then
        IFS=$'\t' read -r _ _ _ elapsed_ns <"$statusfile" || true
      fi
      if [[ -n "${elapsed_ns:-}" ]]; then
        log "$name job completed in $(format_duration_ns "$elapsed_ns")"
      else
        log "$name job completed"
      fi
    else
      rc="$?"
      failed=1
      if [[ -f "$statusfile" ]]; then
        IFS=$'\t' read -r _ _ _ elapsed_ns <"$statusfile" || true
      fi
      if [[ -n "${elapsed_ns:-}" ]]; then
        log "$name job failed after $(format_duration_ns "$elapsed_ns") with exit code $rc. Last 80 log lines:"
      else
        log "$name job failed with exit code $rc. Last 80 log lines:"
      fi
      tail -n 80 "$logfile" >&2 || true
      abort_async_jobs
      break
    fi
  done

  if (( failed != 0 )); then
    log "Parallel setup failed. Full logs are in $ASYNC_LOG_DIR"
    return 1
  fi

  log "Parallel setup jobs completed"
}
