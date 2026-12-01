# shellcheck shell=bash
# The builds and installs: the Rust programs, the admin screen, the AI worker,
# Real-ESRGAN, Ollama.

# cargo build --release --locked <arguments> in the Rust workspace, into
# RUST_TARGET_DIR, as the build user (--locked: a Cargo.lock that is out of
# date is an error, not a file cargo rewrites in the tree). For a dev tree,
# what the build needs of root's toolchain (rustup's, in /root, which only
# root can enter) is copied where the build user can read it: hard links
# where the disk is the same one, so the copy costs nothing and a later
# `rustup update` (which puts new files beside the old) leaves it as it was.
cargo_build() {
  install_rust
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
  cd /opt/ai-router/apps/backend-rs
  if [[ "$BUILD_USER" == root ]]; then
    CARGO_TARGET_DIR="$RUST_TARGET_DIR" cargo build --release --locked "$@"
    return
  fi
  local toolchain="$BUILD_STATE_DIR/rust-toolchain" sysroot stamp
  sysroot="$(rustc --print sysroot)"
  stamp="$(rustc -vV | sha256sum | awk '{print $1}')"
  if [[ "$(cat "$toolchain/.stamp" 2>/dev/null || true)" != "$stamp" ]]; then
    rm -rf "$toolchain"
    cp -al "$sysroot" "$toolchain" 2>/dev/null || { rm -rf "$toolchain"; cp -a "$sysroot" "$toolchain"; }
    printf '%s\n' "$stamp" >"$toolchain/.stamp"
  fi
  mkdir -p "$RUST_TARGET_DIR"
  # What a root build left in the target (a cargo run by hand) is the user's again.
  if [[ -n "$(find "$RUST_TARGET_DIR" ! -user "$BUILD_USER" -print -quit)" ]]; then
    chown -R -h "$BUILD_USER:$BUILD_USER" "$RUST_TARGET_DIR"
  fi
  as_build_user env PATH="$toolchain/bin:/usr/local/bin:/usr/bin:/bin" \
    CARGO_HOME="$BUILD_HOME/cargo" CARGO_TARGET_DIR="$RUST_TARGET_DIR" \
    cargo build --release --locked "$@"
}

# What the node runs, built without the crates it does not use. ai-router-core's: the
# embedding service, the Whisper service and the converter broker's
# run (the Whisper service's ffmpeg runs through it, SC-18). AI-Router's
# (router/): ai_router and its picture child ai_router_image, which it takes from
# beside itself.
build_rust() {
  local -a core_bins=(--bin embedding_service) router_bins=(--bin ai_router --bin ai_router_image) selection
  [[ "$INSTALL_AI_WHISPER" == "true" ]] && core_bins+=(--bin whisper_service --bin ai_convert_run)
  selection=(-p ai-router-core "${core_bins[@]}" -p ai-router "${router_bins[@]}")
  log "Building the programs: ${selection[*]}"
  cargo_build "${selection[@]}"
}

# AI-Router's admin screen, published for the router to serve at /ui/. The tree
# is one pnpm workspace (pnpm-workspace.yaml, one pnpm-lock.yaml at its root):
# the install is narrowed to the admin screen and what it uses
# (`--filter ai-router-admin...`: the app and the workspace package it depends
# on, ai-types).
#
# A production tree is root's, and root builds it in place, skipping the build
# when nothing that feeds it changed (the hash is the content of everything the
# bundle depends on; git is not available in the container, so the files
# themselves). A dev tree is the host's repository, which this container's uid
# 1000 can write and root must not (security-review-fixes-2026-10-10.md SD-93):
# a copy of the web packages is built as the build user, in a directory of its own
# outside the tree.
admin_sources_hash() {
  (cd /opt/ai-router && find apps/ai-router-admin/src apps/ai-router-admin/index.html \
    apps/ai-router-admin/vite.config.ts apps/ai-router-admin/package.json apps/ai-router-admin/tsconfig*.json \
    apps/ai-types/src apps/ai-types/package.json apps/ai-types/tsconfig*.json \
    package.json pnpm-workspace.yaml pnpm-lock.yaml .npmrc \
    -type f -print0 2>/dev/null | sort -z | xargs -0 sha256sum | sha256sum | awk '{print $1}')
}

build_admin_ui() {
  install_pnpm_toolchain
  mkdir -p "$AI_STATE_DIR/pnpm-store"
  if [[ "$BUILD_USER" == root ]]; then
    local hash marker=$AI_STATE_DIR/ai-router-admin-build.sha256
    hash="$(admin_sources_hash)"
    if [[ -f "$AI_ROUTER_ADMIN_UI_DIR/index.html" && -n "$hash" && "$hash" == "$(cat "$marker" 2>/dev/null || true)" ]]; then
      log "AI-Router admin build is up to date; skipping pnpm install/build"
      return 0
    fi
    cd /opt/ai-router
    pnpm config set store-dir "$AI_STATE_DIR/pnpm-store"
    # No package's install scripts and no .pnpmfile.cjs, as the dev build below
    # (issue-audit-fixes-2026-11-24.md).
    pnpm install --frozen-lockfile --ignore-scripts --ignore-pnpmfile --filter 'ai-router-admin...'
    (cd apps/ai-router-admin && pnpm build)
    publish_ai_router_admin /opt/ai-router/apps/ai-router-admin/dist
    printf '%s\n' "$hash" >"$marker"
    return 0
  fi
  log "Building AI-Router's admin screen from the dev tree"
  local src="$BUILD_STATE_DIR/web-src"
  install -d -o "$BUILD_USER" -g "$BUILD_USER" -m 0755 "$BUILD_STATE_DIR/pnpm-store" "$AI_ROUTER_ADMIN_STATE_DIR"
  rm -rf "$src"
  install -d -o "$BUILD_USER" -g "$BUILD_USER" -m 0755 "$src"
  # The workspace without the Rust and Python parts, as the build user's own
  # copy.
  (cd /opt/ai-router && tar --exclude=node_modules --exclude=apps/backend-rs --exclude=apps/ai-worker \
    -cf - package.json pnpm-workspace.yaml pnpm-lock.yaml .npmrc apps) |
    as_build_user tar -C "$src" --no-same-owner -xf -
  # shellcheck disable=SC2016 # $1 is for the shell that sh -c starts
  as_build_user sh -c 'cd "$1" && CI=true pnpm install --frozen-lockfile --ignore-scripts --ignore-pnpmfile --store-dir "$2" --filter "ai-router-admin..." && cd apps/ai-router-admin && pnpm build' \
    sh "$src" "$BUILD_STATE_DIR/pnpm-store"
  publish_ai_router_admin "$src/apps/ai-router-admin/dist"
}

install_ai_worker() {
  # venv が必要なのは Python 系サービスのみ (whisper は Rust バイナリ)
  if [[ "$INSTALL_AI_YOMITOKU" != "true" && "$INSTALL_AI_FACE" != "true" && "$INSTALL_AI_CLIP" != "true" && "$INSTALL_AI_KOKORO" != "true" && "$INSTALL_AI_SEPARATOR" != "true" && "$INSTALL_AI_BIREFNET" != "true" ]]; then
    log "Skipping AI Worker venv (no Python AI service enabled)"
    return 0
  fi
  log "Installing native AI Worker Python environment"
  cd /opt/ai-router/apps/ai-worker
  local venv="$AI_WORKER_VENV" python python_version
  python="$(managed_python /opt/ai-router/apps/ai-worker)" || return 1
  python_version="$("$python" -c 'import platform; print(platform.python_version())')"
  # Rebuild the venv from scratch when the requirements change: pip treats an
  # already-installed PyPI wheel (e.g. torchvision 0.28.0) as satisfying an
  # unpinned requirement, so an in-place install would keep a stale build
  # instead of pulling the +cu126 variant from the selected index. The GPUs,
  # the choice and the Python are in the hash too: another GPU can take
  # another list, and a new Python another venv.
  local req_hash marker
  req_hash="$( { sha256sum \
    /opt/ai-router/apps/ai-worker/requirements-bootstrap.txt \
    /opt/ai-router/apps/ai-worker/install_worker_requirements.py \
    /opt/ai-router/apps/ai-worker/locks/*.txt \
    "$AI_ROUTER_GPU_FILE"; printf '%s %s\n' "${AI_WORKER_LOCK:-auto}" "$python_version"; } | sha256sum | awk '{print $1}')"
  # The venv and its marker are outside the source tree (PA-168), so a new
  # tree with the same requirements keeps the venv.
  marker=$BUILD_STATE_DIR/ai-worker-requirements.sha256
  if [[ -x "$venv/bin/python" && "$req_hash" == "$(cat "$marker" 2>/dev/null || true)" ]]; then
    log "AI Worker venv is up to date; skipping reinstall"
    fetch_ai_models
    return
  fi
  rm -rf "$venv"
  install -d -o "$BUILD_USER" -g "$BUILD_USER" -m 0755 "$venv"
  as_build_user "$python" -m venv "$venv"
  # The venv's own tools from a hashed list, wheels only (SC-72).
  as_build_user "$venv/bin/python" -m pip install --require-hashes --no-deps \
    -r /opt/ai-router/apps/ai-worker/requirements-bootstrap.txt
  as_build_user "$venv/bin/python" /opt/ai-router/apps/ai-worker/install_worker_requirements.py \
    --python "$venv/bin/python" \
    --gpu-file "$AI_ROUTER_GPU_FILE" \
    --locks /opt/ai-router/apps/ai-worker/locks \
    --lock "${AI_WORKER_LOCK:-auto}"
  printf '%s\n' "$req_hash" >"$marker"
  fetch_ai_models
}

# The models of the AI worker's modes that have one to fetch (the speech's
# Kokoro weights, voices and UniDic, the separator's UVR model and tables,
# BiRefNet's ONNX weights:
# apps/ai-worker/models.json), into
# AI_MODEL_DIR, each against its pinned sha256. What is in place and right is
# kept, so a second setup fetches nothing. The services read the directory and
# fetch nothing themselves (chat-features-2026-10-22.md F1).
fetch_ai_models() {
  local -a sets=()
  [[ "$INSTALL_AI_KOKORO" == "true" ]] && sets+=(--set kokoro)
  [[ "$INSTALL_AI_SEPARATOR" == "true" ]] && sets+=(--set separator)
  [[ "$INSTALL_AI_BIREFNET" == "true" ]] && sets+=(--set birefnet)
  (( ${#sets[@]} )) || return 0
  log "Fetching the AI worker's model files (Kokoro about 1.1GB, the separator about 210MB, BiRefNet about 2.2GB, the first time)"
  install -d -o "$BUILD_USER" -g "$BUILD_USER" -m 0755 "$AI_MODEL_DIR"
  as_build_user "$AI_WORKER_VENV/bin/python" /opt/ai-router/apps/ai-worker/fetch_models.py \
    "${sets[@]}" --dest "$AI_MODEL_DIR"
}

# realesrgan-ncnn-vulkan, which AI-Router starts for the upscale (as the
# converter user, SR-44). It lives outside the data directory, where only root
# may write: in the data directory (tools/, before), anyone who could write to
# AI_DATA_DIR's parent on the host could swap it and have it run in the
# container (security-review-fixes-2026-10-06.md SR-43). What is in place is checked
# against the release's hashes on every run, and fetched again on any
# difference, not taken as installed for being there.
REALESRGAN_ZIP_SHA256=e5aa6eb131234b87c0c51f82b89390f5e3e642b7b70f2b9bbe95b6a285a40c96
REALESRGAN_BINARY_SHA256=22c2296a39b40cc43ac92615c827ab6d4b60b7142e8cee59f718e3f8e2cdbda9
REALESRGAN_MODELS_SHA256='548a36f9c3f4ab8da56cd3b13badf23968bee207b396dad14d04b830e5f2ab2d  realesr-animevideov3-x2.bin
b88ff4f00ebf019a7fdac17fdd45a7fd3665d37509efc5baf2e4da2e24420a04  realesr-animevideov3-x2.param
548a36f9c3f4ab8da56cd3b13badf23968bee207b396dad14d04b830e5f2ab2d  realesr-animevideov3-x3.bin
d1a5755008791d09b57e3425fc9dd0bd26b00fdf79c606210bc0e693f8230881  realesr-animevideov3-x3.param
548a36f9c3f4ab8da56cd3b13badf23968bee207b396dad14d04b830e5f2ab2d  realesr-animevideov3-x4.bin
850a248e7c14c27e5bd8cf7265113a9441036a7db63963bb8aa5169d788a435e  realesr-animevideov3-x4.param
fe01c269cfd10cdef8e018ab66ebe750cf79c7af4d1f9c16c737e1295229bacc  realesrgan-x4plus-anime.bin
2b8fb6e0ae4d2d85704ca08c119a2f5ea40add4f2ecd512eb7f4cd44b6127ed4  realesrgan-x4plus-anime.param
713ee713b0353afaa27976f0563a64a5043bd70b9bd8936c2e26e25ebcdbcddf  realesrgan-x4plus.bin
35330ececcea33b6c397a72548e788d5d53becee4734c50b7fada36e89f10a86  realesrgan-x4plus.param'

# True when the binary and every model are regular files (not symlinks) with
# the release's bytes.
realesrgan_installed_matches() {  # <binary> <model dir>
  local binary="$1" model_dir="$2" sum name
  [[ -f "$binary" && ! -L "$binary" && -x "$binary" ]] || return 1
  printf '%s  %s\n' "$REALESRGAN_BINARY_SHA256" "$binary" | sha256sum --check --quiet --status - || return 1
  while read -r sum name; do
    [[ -f "$model_dir/$name" && ! -L "$model_dir/$name" ]] || return 1
    printf '%s  %s\n' "$sum" "$model_dir/$name" | sha256sum --check --quiet --status - || return 1
  done <<<"$REALESRGAN_MODELS_SHA256"
}

# True when <path> (resolved) and every directory above it belong to root and
# only root may write them: neither the group nor others, sticky or not.
path_is_root_only() {  # <path>
  local path
  path="$(realpath -m -- "$1")"
  while :; do
    if [[ -e "$path" ]]; then
      [[ "$(stat -c '%u' -- "$path")" == 0 ]] || return 1
      (( (8#$(stat -c '%a' -- "$path") & 8#022) == 0 )) || return 1
    fi
    [[ "$path" == / ]] && return 0
    path="$(dirname -- "$path")"
  done
}

# The release has a build for x86_64 only; elsewhere nothing is installed and
# AI-Router does not offer upscaling (image_upscale::installed).
REALESRGAN_MACHINES=(x86_64)

install_realesrgan_native() {
  # The upscaler is AI-Router's (its upscale jobs).
  if [[ " ${REALESRGAN_MACHINES[*]} " != *" $(uname -m) "* ]]; then
    log "realesrgan-ncnn-vulkan has no build for $(uname -m); upscaling is not offered"
    return 0
  fi

  local binary="$AI_IMAGE_UPSCALE_BINARY" model_dir="$AI_IMAGE_UPSCALE_MODEL_DIR"
  local data path tmpdir archive staged sum name
  data="$(realpath -m -- "$AI_CONTAINER_DATA_DIR")"
  for path in "$binary" "$model_dir"; do
    [[ "$path" == /* ]] || die "AI_IMAGE_UPSCALE_BINARY / AI_IMAGE_UPSCALE_MODEL_DIR は絶対パスで書く ($path)"
    case "$(realpath -m -- "$path")/" in
      "$data"/*) die "$path はデータディレクトリの中にある。realesrgan-ncnn-vulkan は root だけが書ける場所に置く (既定は /usr/local/lib/realesrgan-ncnn-vulkan。security-review-fixes-2026-10-06.md SR-43)" ;;
    esac
  done

  # The directories first, so that nobody but root can change what is
  # checked below once it has been checked.
  install -d -m 0755 -o root -g root "$(dirname "$binary")" "$model_dir"
  for path in "$(dirname "$binary")" "$model_dir"; do
    path_is_root_only "$path" || die "$path かその上のディレクトリに、root 以外も書ける (realesrgan-ncnn-vulkan は root だけが書ける場所に置く。security-review-fixes-2026-10-06.md SR-43)"
  done
  while read -r path; do
    if [[ -f "$path" && ! -L "$path" ]]; then
      chown root:root "$path"
      chmod go-w "$path"
    fi
  done < <(printf '%s\n' "$binary"; while read -r sum name; do printf '%s\n' "$model_dir/$name"; done <<<"$REALESRGAN_MODELS_SHA256")

  if realesrgan_installed_matches "$binary" "$model_dir"; then
    log "realesrgan-ncnn-vulkan already installed (sha256 checked)"
  else
    log "Installing realesrgan-ncnn-vulkan into $(dirname "$binary")"
    tmpdir="$(mktemp -d)"
    archive="$tmpdir/realesrgan-ncnn-vulkan.zip"
    staged="$tmpdir/staged"
    curl -fsSL \
      "https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesrgan-ncnn-vulkan-20220424-ubuntu.zip" \
      -o "$archive"
    # Pinned to the release asset's hash (PA-181), and what comes out of it to
    # the hashes above.
    if ! printf '%s  %s\n' "$REALESRGAN_ZIP_SHA256" "$archive" | sha256sum --check --quiet --status -; then
      rm -rf "$tmpdir"
      die "realesrgan-ncnn-vulkan のアーカイブの sha256 が固定値と一致しません (取得先が変わったか、途中で書き換えられた)"
    fi
    python3 /opt/ai-router/scripts/setup/extract_realesrgan.py "$archive" "$staged/realesrgan-ncnn-vulkan" "$staged/models"
    chmod 0755 "$staged/realesrgan-ncnn-vulkan"
    if ! realesrgan_installed_matches "$staged/realesrgan-ncnn-vulkan" "$staged/models"; then
      rm -rf "$tmpdir"
      die "realesrgan-ncnn-vulkan のアーカイブの中身が固定の sha256 と一致しません"
    fi
    install -m 0755 -o root -g root "$staged/realesrgan-ncnn-vulkan" "$binary"
    while read -r sum name; do
      install -m 0644 -o root -g root "$staged/models/$name" "$model_dir/$name"
    done <<<"$REALESRGAN_MODELS_SHA256"
    rm -rf "$tmpdir"
    realesrgan_installed_matches "$binary" "$model_dir" || die "realesrgan-ncnn-vulkan was not installed at $binary"
  fi
}

# Ollama comes from the release tarball of a fixed version, checked against
# its sha256 (security-review-fixes-2026-10-06.md SR-80), instead of piping
# ollama.com/install.sh into sh as root with whatever version was newest.
# What install.sh did besides unpacking is done here: the ollama user and its
# groups, the unit, and the ROCm runners on a machine with an AMD GPU. Its
# NVIDIA driver install is left out: in the container the driver comes from
# the host. To move to another version: docs/setup.md (固定した版とハッシュの更新).
PINNED_OLLAMA_VERSION=0.40.12
declare -A PINNED_OLLAMA_SHA256=(
  [amd64]=f8adcb7e08d272283a4bd3abc18cf581afe37e64b2aee04fda4f407f215485ba
  [arm64]=eab411c311611fe0fcddf5ba73c68ea94a9571007b520d8708112348b87c0bd6
  [amd64-rocm]=5862ce3425b73947675659a026cf5b237bbd1774ff4f738c406ddeec517dc475
)

# Whether the container has a GPU of <kind> (nvidia, amd, intel), from the
# GPU inventory the setup wrote (probe_container_gpus).
gpu_kind_present() {
  # grep reads to the end (not -q): under pipefail an early exit fails the writer.
  python3 /opt/ai-router/scripts/setup/gpu_probe.py kinds "$AI_ROUTER_GPU_FILE" | grep -xF -- "$1" >/dev/null
}

# Download, check and unpack the tarballs ($2...) of version $1 into
# /usr/local, in place of what is there (as install.sh did: the old runners go).
install_ollama_tarballs() {
  local version="$1" flavor tmp archive
  shift
  # Not /tmp: that is a RAM-backed tmpfs here, and a tarball is 1-1.5 GB.
  tmp="$(mktemp -d /var/tmp/ollama-install.XXXXXX)"
  archive="$tmp/ollama.tar.zst"
  mkdir -p "$tmp/root"
  for flavor in "$@"; do
    log "Downloading Ollama $version (ollama-linux-${flavor}.tar.zst)"
    if ! curl -fL --retry 3 --no-progress-meter -o "$archive" \
      "https://github.com/ollama/ollama/releases/download/v${version}/ollama-linux-${flavor}.tar.zst"; then
      rm -rf "$tmp"
      die "Ollama のアーカイブ (ollama-linux-${flavor}.tar.zst) を取得できません"
    fi
    if ! printf '%s  %s\n' "${PINNED_OLLAMA_SHA256[$flavor]}" "$archive" | sha256sum --check --quiet --status -; then
      rm -rf "$tmp"
      die "Ollama のアーカイブ (ollama-linux-${flavor}.tar.zst) の sha256 が固定値と一致しません (取得先が変わったか、途中で書き換えられた)"
    fi
    if ! tar --zstd --no-same-owner -xf "$archive" -C "$tmp/root"; then
      rm -rf "$tmp"
      die "Ollama のアーカイブ (ollama-linux-${flavor}.tar.zst) を展開できません"
    fi
    rm -f "$archive"
  done
  if [[ ! -x "$tmp/root/bin/ollama" || ! -d "$tmp/root/lib/ollama" ]]; then
    rm -rf "$tmp"
    die "Ollama のアーカイブに bin/ollama と lib/ollama がありません"
  fi
  install -d -m 0755 /usr/local/bin /usr/local/lib
  rm -rf /usr/local/lib/ollama
  mv "$tmp/root/lib/ollama" /usr/local/lib/ollama
  mv -f "$tmp/root/bin/ollama" /usr/local/bin/ollama
  rm -rf "$tmp"
}

install_ollama() {
  [[ "$INSTALL_OLLAMA" == "true" ]] || return 0
  local version="${OLLAMA_VERSION:-$PINNED_OLLAMA_VERSION}" arch
  [[ "$version" == "$PINNED_OLLAMA_VERSION" ]] ||
    die "OLLAMA_VERSION=$version は sha256 を固定していない版です (固定してあるのは $PINNED_OLLAMA_VERSION)。版を変えるときは setup/container/60-builds.sh の PINNED_OLLAMA_VERSION と PINNED_OLLAMA_SHA256 を更新します (docs/setup.md「固定した版とハッシュの更新」)"
  case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64|arm64) arch=arm64 ;;
    *) die "Ollama の対応していないアーキテクチャです: $(uname -m)" ;;
  esac
  local -a flavors=("$arch")
  if [[ "$arch" == amd64 ]] && gpu_kind_present amd; then
    flavors+=("amd64-rocm")
  fi
  [[ -f /etc/nv_tegra_release ]] &&
    log "WARNING: JetPack の追加の runner (install.sh が入れていたもの) は sha256 を固定していないので入れない"

  # The tarballs installed last time, by their hashes: an unchanged pin does
  # not download 1.5 GB again.
  local stamp=/usr/local/lib/ollama/.ai-router-tarballs want="$version" flavor
  for flavor in "${flavors[@]}"; do
    want+=" ${PINNED_OLLAMA_SHA256[$flavor]}"
  done
  if [[ -x /usr/local/bin/ollama && "$(cat "$stamp" 2>/dev/null)" == "$want" ]]; then
    log "Ollama $version already installed"
  else
    log "Installing native Ollama $version (${flavors[*]})"
    install_ollama_tarballs "$version" "${flavors[@]}"
    printf '%s\n' "$want" >"$stamp"
  fi

  if ! id ollama >/dev/null 2>&1; then
    useradd -r -s /bin/false -U -m -d /usr/share/ollama ollama
  fi
  local group
  for group in render video; do
    getent group "$group" >/dev/null 2>&1 && usermod -a -G "$group" ollama
  done
  install -d -o ollama -g ollama -m 0755 "$OLLAMA_MODELS"
  write_ollama_units

  # The guard goes in before Ollama starts (and Ollama will not start without
  # it): on a first setup the later write_systemd_services comes after this.
  write_loopback_guard
  start_loopback_guard
  systemctl daemon-reload
  systemctl enable ollama >/dev/null 2>&1 || true
  systemctl restart ollama

  log "Waiting for Ollama API"
  local ollama_port ollama_url
  ollama_port="${OLLAMA_HOST##*:}"
  ollama_url="http://127.0.0.1:${ollama_port}"
  for _ in $(seq 1 60); do
    if curl -fsS "$ollama_url/api/tags" >/dev/null 2>&1; then
      break
    fi
    sleep 2
  done
  curl -fsS "$ollama_url/api/tags" >/dev/null 2>&1 || die "Ollama API did not become ready"
  log "Ollama is ready; models will be downloaded lazily by the AI worker"
}

# Ollama's unit (the one its install.sh writes) and the setup's drop-ins: its
# settings, and the ai service units' sandbox (SR-16). Ollama decodes what the
# chat sends it, images included, and sees every user's conversation.
# Writable: its home (~/.ollama) and the models, bound back over the hidden
# data directory (security-review-2026-10-07.md SC-25).
write_ollama_units() {
  [[ "$INSTALL_OLLAMA" == "true" ]] || return 0
  emit_file /etc/systemd/system/ollama.service 0644 <<'EOF'
[Unit]
Description=Ollama Service
After=network-online.target

[Service]
ExecStart=/usr/local/bin/ollama serve
User=ollama
Group=ollama
Restart=always
RestartSec=3
Environment="PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"

[Install]
WantedBy=default.target
EOF
  local ollama_service_host
  ollama_service_host="${OLLAMA_HOST#http://}"
  ollama_service_host="${ollama_service_host#https://}"
  emit_file /etc/systemd/system/ollama.service.d/override.conf 0644 <<EOF
[Service]
Environment="OLLAMA_HOST=${ollama_service_host}"
Environment="OLLAMA_MODELS=${OLLAMA_MODELS}"
Environment="OLLAMA_NO_CLOUD=${OLLAMA_NO_CLOUD}"
EOF
  emit_file /etc/systemd/system/ollama.service.d/sandbox.conf 0644 <<EOF
[Service]
$(ai_unit_sandbox_lines /usr/share/ollama "$OLLAMA_MODELS" "" keep-pids)
EOF
}
