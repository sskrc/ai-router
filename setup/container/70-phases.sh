# shellcheck shell=bash
# The jobs of the parallel phase.

# The admin screen of a production tree is built and published; a dev tree's is
# built as the build user from a copy (build_admin_ui).
admin_ui_async_job() {
  build_admin_ui
}

# The jobs of the parallel phases, by name.
declare -A CONTAINER_JOBS=(
  [realesrgan]=install_realesrgan_native
  [ollama]=install_ollama
  [rust]=build_rust
  [admin-ui]=admin_ui_async_job
  [ai-worker]=install_ai_worker
  [searxng]=pull_searxng_image
)
# The jobs that build from the tree: in the workers phase for a production
# tree, in the dev phase for the host's tree mounted after it (dev_container).
BUILD_JOBS=(rust admin-ui ai-worker)

# Runs the jobs <job>... at once, with the dashboard, until all are done.
run_container_jobs() {
  local rc=0 job
  log "Launching $# parallel container jobs: $*"
  async_prepare_logs
  for job in "$@"; do
    run_async_job "$job" "${CONTAINER_JOBS[$job]}"
  done

  trap cleanup_async_view EXIT
  trap 'abort_async_jobs; exit 130' INT
  trap 'abort_async_jobs; exit 143' TERM

  if start_tmux_dashboard; then
    :
  else
    start_prefixed_log_viewer
  fi

  wait_async_jobs || rc="$?"
  cleanup_async_view
  trap - EXIT INT TERM
  return "$rc"
}

run_parallel_setup_phase() {
  local -a jobs=(realesrgan ollama)
  if searxng_local; then
    jobs+=(searxng)
  fi
  [[ "${DEV_MODE:-false}" == "true" ]] || jobs+=("${BUILD_JOBS[@]}")
  run_container_jobs "${jobs[@]}"
}
