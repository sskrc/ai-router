# shellcheck shell=bash
# Logging, timing and quoting, for the host's setup and the container's
# installer alike (each had its own copy). The container's lines start with
# "container": its bundle sets LOG_PREFIX.

log() {
  printf '\n[%s%s] %s\n' "${LOG_PREFIX:-}" "$(date +'%H:%M:%S')" "$*"
}

die() {
  printf 'ERROR: %s\n' "$*" >&2
  exit 1
}

now_ns() {
  date +%s%N
}

format_duration_ns() {
  local ns="${1:-0}"
  local total_ms=$(( (ns + 500000) / 1000000 ))
  local hours=$(( total_ms / 3600000 ))
  local minutes=$(( (total_ms / 60000) % 60 ))
  local seconds=$(( (total_ms / 1000) % 60 ))
  local millis=$(( total_ms % 1000 ))

  if (( hours > 0 )); then
    printf '%dh %02dm %02d.%03ds' "$hours" "$minutes" "$seconds" "$millis"
  elif (( minutes > 0 )); then
    printf '%dm %02d.%03ds' "$minutes" "$seconds" "$millis"
  else
    printf '%d.%03ds' "$seconds" "$millis"
  fi
}

run_timed_step() {
  local label="$1"
  shift
  local started_ns ended_ns elapsed_ns rc

  started_ns="$(now_ns)"
  if "$@"; then
    rc=0
  else
    rc=$?
  fi
  ended_ns="$(now_ns)"
  elapsed_ns=$((ended_ns - started_ns))

  if (( rc == 0 )); then
    log "$label completed in $(format_duration_ns "$elapsed_ns")"
  else
    log "$label failed after $(format_duration_ns "$elapsed_ns") (rc=$rc)"
  fi

  return "$rc"
}

rand_b64() {
  local bytes="${1:-36}"
  if command -v openssl >/dev/null 2>&1; then
    openssl rand -base64 "$bytes" | tr -d '\n'
  else
    head -c "$bytes" /dev/urandom | base64 | tr -d '\n'
  fi
}

shell_quote() {
  printf '%q' "$1"
}
