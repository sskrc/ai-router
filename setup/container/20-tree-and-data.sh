# shellcheck shell=bash
# The tree the host pushed, unpacked to /opt/ai-router, and the data
# directories with the copy of the secrets.

# Build outputs and state live outside the source tree: the tree is replaced on
# every setup, and with it the cargo target and the ai-worker venv used to go,
# so every setup rebuilt everything while the services had nothing to run from.
AI_STATE_DIR=/var/lib/ai-router-state

# The two profiles differ in where the tree comes from and who builds it, and
# in nothing else of the build. A production tree is the payload, root's, and
# root builds it in the workers phase. A dev tree is the host's repository
# mounted in its place after the workers phase, which the container's uid 1000
# can write: what it holds (a build script, a proc-macro, a setup script) runs
# as the build user, never as root (security-review-fixes-2026-10-10.md SD-93),
# in the dev phase, into places of its own. Both run the same functions
# (BUILD_JOBS).
if [[ "${DEV_MODE:-false}" == "true" ]]; then
  BUILD_STATE_DIR=$AI_STATE_DIR/dev
  BUILD_USER=ai-dev-build
else
  BUILD_STATE_DIR=$AI_STATE_DIR
  BUILD_USER=root
fi
BUILD_HOME=$BUILD_STATE_DIR/build-home
RUST_TARGET_DIR=$BUILD_STATE_DIR/rust-target
AI_WORKER_VENV=$BUILD_STATE_DIR/ai-worker-venv
AI_WORKER_RUNTIME_DIR=$BUILD_STATE_DIR/ai-worker-runtime
# The models the setup fetches for the AI worker's modes (apps/ai-worker/models.json),
# each checked against its sha256; the services read them and fetch nothing.
AI_MODEL_DIR=$BUILD_STATE_DIR/ai-models

# A command over the tree, as BUILD_USER: root's own environment for a
# production tree; for a dev tree the build user's, with an emptied
# environment and no way to gain privileges (setpriv). Arguments: the command.
as_build_user() {
  if [[ "$BUILD_USER" == root ]]; then
    "$@"
    return
  fi
  setpriv --reuid="$BUILD_USER" --regid="$BUILD_USER" --init-groups --no-new-privs -- \
    env -i HOME="$BUILD_HOME" TMPDIR="$BUILD_HOME/tmp" PATH=/usr/local/bin:/usr/bin:/bin LANG=C.UTF-8 "$@"
}

wait_for_repo_archive() {
  while [[ ! -s /root/ai-router-tree.tar.gz ]]; do
    sleep 1
  done
}

# Unpack into a staging tree and swap it in. Running services keep the old
# tree's files open until they restart, and their binaries and venv are outside
# the tree, so nothing they use disappears.
unpack_repo() {
  log "Waiting for repository archive"
  wait_for_repo_archive
  mkdir -p "$AI_STATE_DIR" /etc/ai-router
  # A dev setup removes its host source mount before this point; swapping a
  # tree that is still the host's repository would delete the repository.
  if mountpoint -q /opt/ai-router; then
    die "/opt/ai-router is a mount point (the dev source mount?); not replacing it"
  fi
  local archive=/root/ai-router-tree.tar.gz staging=/opt/ai-router.unpack previous=/opt/ai-router.previous
  # The tree holds what root builds and runs (the server's sources, the AI
  # worker), so it belongs to root. GNU tar run by root restores the archive's
  # owners by default, and the archive carries the host user's uid, which inside
  # the container is a user of its own (ubuntu, uid 1000) that could then
  # rewrite the tree (security-review-fixes-2026-10-06.md SR-82). The modes go
  # through umask 022 as well, so nothing in the tree is writable by group or
  # others.
  local -a untar=(tar --no-same-owner --no-same-permissions -xzf "$archive" -C "$staging")
  local saved_umask
  saved_umask="$(umask)"
  umask 022
  rm -rf "$staging" "$previous"
  mkdir -p "$staging"
  log "Unpacking application into $staging"
  "${untar[@]}"
  umask "$saved_umask"
  if [[ -e /opt/ai-router ]]; then
    mv /opt/ai-router "$previous"
  fi
  mv "$staging" /opt/ai-router
  rm -rf "$previous"
}

# The bundles and files the host pushed (by sha256, only the ones the
# container did not have), unpacked where they are used: the native stack
# outside the tree (AI_ROUTER_NATIVE_STACK_ROOT), where it stays from one setup
# to the next, and the kit's tarball in the tree's vendor/, where the admin
# screen's build reads it (a new tree each setup). A bundle whose marker has its
# sha256 is left as it is (scripts/assets-dist.py). Nothing is fetched here.
# The dev tree is the host's, which has the kit already.
ASSETS_CACHE=$AI_STATE_DIR/assets-cache

unpack_assets() {
  local -a native=() selector
  for selector in ${AI_ROUTER_NATIVE_SELECT:-}; do
    native+=(--select "$selector")
  done
  if (( ${#native[@]} > 0 )); then
    python3 /opt/ai-router/scripts/assets-dist.py unpack /opt/ai-router/native-stack.manifest.json \
      "${native[@]}" --cache "$ASSETS_CACHE" --into "$AI_ROUTER_NATIVE_STACK_ROOT" || return 1
  fi
  if [[ "${DEV_MODE:-false}" != "true" ]]; then
    python3 /opt/ai-router/scripts/assets-dist.py unpack /opt/ai-router/ui-kit-assets.manifest.json \
      --cache "$ASSETS_CACHE" --into /opt/ai-router || return 1
  fi
}

# The data directory holds AI-Router's database (the tokens' hashes, the
# endpoint table, the conversations it keeps) and the models Ollama pulls. The
# server runs as root with UMask=0077, so what it creates is 0600 / 0700. The
# directories are root's and 0700; the processes that run as other users reach
# what they need another way: the ai services get their directories bound into
# an otherwise empty data directory (ai_unit_sandbox_lines), and ollama walks
# cache/ to its models. tmp/ and logs/ hold those units' directories, so they
# are narrowed only after the units are rewritten (secure_data_work_dirs).
prepare_data_dirs() {
  local dir="$AI_CONTAINER_DATA_DIR" sub
  log "Preparing persistent data directories under $dir"
  mkdir -p "$dir/cache/ollama/models"
  for sub in system tmp; do
    install -d -o root -g root -m 0700 "$dir/$sub"
  done
  # The databases themselves too, with their -wal / -shm.
  find "$dir/system" -maxdepth 1 -type f -perm /077 -exec chmod go-rwx {} +
}

# 秘密の写し (0600)。ホストの <設定名>.secrets.env が失われても、次のセットアップが
# ここから読み戻す。値は base64 で書く: ホスト側は source せずに読むので、
# 1 行 1 値で引用の規則を持たない形にしておく。
write_setup_secrets_copy() {
  local dir="$AI_CONTAINER_DATA_DIR/system" tmp name
  [[ -n "${SECRET_NAMES:-}" ]] || return 0
  mkdir -p "$dir"
  tmp="$(mktemp "$dir/.setup-secrets.XXXXXX")"
  {
    printf '# GENERATED by ai-router-install.sh -- setup secrets, base64 (ai-router-setup.sh reads them back)\n'
    for name in $SECRET_NAMES; do
      [[ -n "${!name:-}" ]] || continue
      printf '%s=%s\n' "$name" "$(printf '%s' "${!name}" | base64 -w0)"
    done
  } >"$tmp"
  chmod 0600 "$tmp"
  mv -f "$tmp" "$dir/setup-secrets.env"
}
