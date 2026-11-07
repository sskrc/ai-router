# shellcheck shell=bash
# Packages and toolchains: apt and its keys (Docker's among them), ImageMagick's
# policy, yt-dlp, uv, Rust, pnpm.

url_hostport() {
  python3 - "$1" <<'PY'
from urllib.parse import urlparse
import sys
parsed = urlparse(sys.argv[1])
print(parsed.netloc or "")
PY
}

url_scheme() {
  python3 - "$1" <<'PY'
from urllib.parse import urlparse
import sys
print(urlparse(sys.argv[1]).scheme or "http")
PY
}

# The signing keys of the apt repositories the setup adds are checked against
# their primary key fingerprints (security-review-fixes-2026-10-06.md SR-80; Caddy's
# since PA-164). The file must hold that key and no other, since apt trusts
# every key in a signed-by keyring. A keyring an earlier setup installed is
# checked again too. To check a fingerprint again, see docs/setup.md
# (固定した版とハッシュの更新).
APT_FAST_REPO_KEY_FINGERPRINT=BC5934FD3DEBD4DAEA544F791E2824A7F22B44BD

# The primary key fingerprints in an OpenPGP key file (armored or not), one
# per line.
key_file_fingerprints() {
  gpg --show-keys --with-colons "$1" 2>/dev/null |
    awk -F: '$1 == "pub" { want = 1; next } $1 == "fpr" && want { print $10; want = 0 }'
}

key_file_is() {
  [[ "$(key_file_fingerprints "$1" | tr '\n' ' ')" == "$2 " ]]
}

# Fetch a repository's signing key, check it and install it at $3: as it came
# (armored) when the name ends in .asc, as a binary keyring otherwise.
install_apt_key() {
  local url="$1" fingerprint="$2" keyring="$3" what="$4" tmp found
  tmp="$(mktemp -d)"
  if ! curl -fsSL "$url" -o "$tmp/key"; then
    rm -rf "$tmp"
    die "$what のリポジトリの鍵を取得できません ($url)"
  fi
  if ! key_file_is "$tmp/key" "$fingerprint"; then
    found="$(key_file_fingerprints "$tmp/key" | tr '\n' ' ')"
    rm -rf "$tmp"
    die "$what のリポジトリの鍵の指紋が固定値 ($fingerprint) と違います (読めた鍵: ${found:-なし})"
  fi
  install -m 0755 -d /etc/apt/keyrings
  if [[ "$keyring" == *.asc ]]; then
    install -m 0644 "$tmp/key" "$keyring"
  else
    gpg --dearmor <"$tmp/key" >"$tmp/key.gpg"
    install -m 0644 "$tmp/key.gpg" "$keyring"
  fi
  rm -rf "$tmp"
}

check_installed_apt_key() {
  local keyring="$1" fingerprint="$2" what="$3"
  [[ -e "$keyring" ]] || return 0
  key_file_is "$keyring" "$fingerprint" ||
    die "$keyring ($what) の鍵の指紋が固定値 ($fingerprint) と違います (読めた鍵: $(key_file_fingerprints "$keyring" | tr '\n' ' '))。鍵の出所を確かめ、違えば消してから再実行してください"
}

ensure_apt_fast() {
  if command -v apt-fast >/dev/null 2>&1; then
    check_installed_apt_key /etc/apt/keyrings/apt-fast.gpg "$APT_FAST_REPO_KEY_FINGERPRINT" apt-fast
    return 0
  fi

  log "Bootstrapping apt-fast from the official PPA"
  if ! command -v curl >/dev/null 2>&1 || ! command -v gpg >/dev/null 2>&1; then
    log "Installing bootstrap packages required for apt-fast"
    apt-get update
    DEBIAN_FRONTEND=noninteractive apt-get install -y ca-certificates curl gnupg lsb-release
  fi

  install_apt_key "https://keyserver.ubuntu.com/pks/lookup?op=get&search=0x${APT_FAST_REPO_KEY_FINGERPRINT}" \
    "$APT_FAST_REPO_KEY_FINGERPRINT" /etc/apt/keyrings/apt-fast.gpg apt-fast
  # shellcheck source=/dev/null
  . /etc/os-release
  cat >/etc/apt/sources.list.d/apt-fast.sources <<EOF
Types: deb
URIs: https://ppa.launchpadcontent.net/apt-fast/stable/ubuntu/
Suites: ${VERSION_CODENAME}
Components: main
Signed-By: /etc/apt/keyrings/apt-fast.gpg
EOF

  if command -v debconf-set-selections >/dev/null 2>&1; then
    printf '%s\n' \
      'debconf apt-fast/maxdownloads string 16' \
      'debconf apt-fast/dlflag boolean true' \
      'debconf apt-fast/aptmanager string apt-get' \
      | debconf-set-selections
  fi

  apt-get update
  if ! DEBIAN_FRONTEND=noninteractive apt-get install -y apt-fast; then
    log "apt-fast bootstrap failed; falling back to apt-get"
    return 1
  fi
}

apt_fast_update() {
  if command -v apt-fast >/dev/null 2>&1; then
    apt-fast update
  else
    apt-get update
  fi
}

apt_fast_install() {
  # The setup writes its own Caddyfile / policy.xml; on
  # an upgrade keep them instead of stopping at dpkg's conffile prompt (the
  # Caddy package from Caddy's repository replaces Ubuntu's, PA-164).
  local -a keep_config=(-o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold)
  if command -v apt-fast >/dev/null 2>&1; then
    DEBIAN_FRONTEND=noninteractive apt-fast install -y "${keep_config[@]}" "$@"
  else
    DEBIAN_FRONTEND=noninteractive apt-get install -y "${keep_config[@]}" "$@"
  fi
}

# Caddy comes from Caddy's own apt repository (PA-164): Ubuntu 26.04 ships
# 2.6.2, which has no proxy_protocol listener wrapper (2.7+), and without it
# Caddy cannot learn the real client address behind the LXD proxy device. The
# signing key is checked against its primary key fingerprint.
CADDY_REPO_KEY_FINGERPRINT=65760C51EDEA2017CEA2CA15155B6D79CA56EA34

ensure_caddy_repo() {
  local keyring=/etc/apt/keyrings/caddy-stable.gpg list=/etc/apt/sources.list.d/caddy-stable.list
  if [[ -s "$keyring" && -f "$list" ]]; then
    check_installed_apt_key "$keyring" "$CADDY_REPO_KEY_FINGERPRINT" Caddy
    return 0
  fi
  log "Adding Caddy's apt repository"
  install_apt_key https://dl.cloudsmith.io/public/caddy/stable/gpg.key "$CADDY_REPO_KEY_FINGERPRINT" "$keyring" Caddy
  printf 'deb [signed-by=%s] https://dl.cloudsmith.io/public/caddy/stable/deb/debian any-version main\n' "$keyring" >"$list"
}

# Docker comes from Docker's own apt repository, as Docker's install guide
# for Ubuntu writes it (the key at /etc/apt/keyrings/docker.asc, the source in
# /etc/apt/sources.list.d/docker.sources), so another installer that follows
# the guide on this machine (the chat's, for run_code) writes the same two
# files. Its signing key is checked against the primary key fingerprint. Only
# the SearXNG of the Web search needs it here (INSTALL_SEARXNG, 93-searxng.sh).
# The packages are not held to a version: like Caddy's they are the
# repository's newest, so two installers on one machine never take Docker back
# and forth between their pins (ai-router-web-search-w3-2026-11-08.md).
DOCKER_REPO_KEY_FINGERPRINT=9DC858229FC7DD38854AE2D88D81803C0EBFCD88
DOCKER_PACKAGES=(docker-ce docker-ce-cli containerd.io docker-compose-plugin)

ensure_docker_repo() {
  local keyring=/etc/apt/keyrings/docker.asc list=/etc/apt/sources.list.d/docker.sources codename
  # shellcheck source=/dev/null
  codename="$(. /etc/os-release && printf '%s' "${UBUNTU_CODENAME:-$VERSION_CODENAME}")"
  if [[ -s "$keyring" ]]; then
    check_installed_apt_key "$keyring" "$DOCKER_REPO_KEY_FINGERPRINT" Docker
  else
    log "Adding Docker's apt repository"
    install_apt_key https://download.docker.com/linux/ubuntu/gpg "$DOCKER_REPO_KEY_FINGERPRINT" "$keyring" Docker
  fi
  printf 'Types: deb\nURIs: https://download.docker.com/linux/ubuntu\nSuites: %s\nComponents: stable\nArchitectures: %s\nSigned-By: %s\n' \
    "$codename" "$(dpkg --print-architecture)" "$keyring" >"$list"
}

# python3 is the setup's own scripts' (the standard library and requests).
# The venvs run the Python uv installs (managed_python), not this one.
install_base_packages() {
  local -a docker=()
  log "Installing base packages with apt-fast"
  ensure_apt_fast || true
  ensure_caddy_repo
  if searxng_local; then
    ensure_docker_repo
    docker=("${DOCKER_PACKAGES[@]}")
  fi
  apt_fast_update
  apt_fast_install \
    ca-certificates curl gnupg lsb-release jq python3 python3-requests \
    nodejs npm \
    build-essential pkg-config cmake ninja-build libssl-dev libxml2-dev libxslt1-dev zlib1g-dev git \
    ffmpeg exiftool imagemagick librsvg2-bin heif-thumbnailer libjxr-tools libheif-plugin-libde265 poppler-utils \
    libespeak-ng1 \
    va-driver-all vainfo \
    caddy tmux acl zstd nftables \
    libgl1 libglib2.0-0 libvulkan1 libvulkan-dev mesa-vulkan-drivers vulkan-tools glslc spirv-headers libgomp1 tzdata \
    "${docker[@]}"
}

# ImageMagick のポリシー (PA-154)。サムネイル・プレビュー・高解像度化は、利用者が
# アップロードしたファイルを root の ImageMagick に渡す。パッケージの既定はコーダを
# 何も絞らないので、拡張子が .heic でも中身が SVG なら SVG として描かれ、
# <image href="text:/root/..."> で root だけが読めるファイルの文字がサムネイルに
# 描き込まれた。コーダは既定で全部切り、呼び手が読む形式と、出力の PNG / WebP だけを
# 許す。SVG は ImageMagick の中で MVG を通るので、TEXT・MSL・MVG と一緒に切る
# (SVG は rsvg-convert が標準入力から描く)。呼び手は入力に形式を明示する
# (common/imagemagick.rs。その表がここで読める形式に入っていることをテストが見る)。
write_imagemagick_policy() {
  local dir dirs=(/etc/ImageMagick-7 /etc/ImageMagick-6)
  # Rendered, for the version the container's image has.
  rendering && dirs=(/etc/ImageMagick-7)
  for dir in "${dirs[@]}"; do
    rendering || [[ -d "$dir" ]] || continue
    log "Writing the ImageMagick security policy ($dir/policy.xml)"
    emit_file "$dir/policy.xml" 0644 <<'POLICY'
<policymap>
  <policy domain="Undefined" rights="none"/>
  <!-- Resource limits (the packaged values, plus a time limit). -->
  <policy domain="resource" name="memory" value="1024MiB"/>
  <policy domain="resource" name="map" value="2048MiB"/>
  <policy domain="resource" name="area" value="256MP"/>
  <policy domain="resource" name="disk" value="2GiB"/>
  <policy domain="resource" name="width" value="32KP"/>
  <policy domain="resource" name="height" value="32KP"/>
  <policy domain="resource" name="time" value="120"/>
  <policy domain="resource" name="list-length" value="1024"/>
  <!-- No indirect reads (@file) and no network. -->
  <policy domain="path" rights="none" pattern="@*"/>
  <policy domain="delegate" rights="none" pattern="{URL,HTTP,HTTPS,FTP}"/>
  <!-- Every coder is off unless listed: only what the thumbnail, preview and
       upscale code reads, plus PNG / WebP for their output and JPEG for the
       chat's copies of an image (common/imagemagick.rs's test holds the
       writers to this list). -->
  <policy domain="coder" rights="none" pattern="*"/>
  <policy domain="coder" rights="read|write" pattern="{PNG,PNG8,PNG24,PNG32,PNG48,PNG64,PNG00,WEBP,JPEG,JPG}"/>
  <policy domain="coder" rights="read" pattern="{JPE,JFIF,PJPEG,GIF,GIF87,BMP,BMP2,BMP3,DIB,ICO,ICON,CUR,TIFF,TIF,TIFF64,PTIF,HEIC,HEIF,AVIF,JXL,JP2,J2C,J2K,JPC,JPT,JPM,PSD,PSB,XCF,XPM,PM,XBM,PNM,PBM,PGM,PPM,PAM,PFM,EXR,DDS,DXT1,DXT5,TGA,ICB,VDA,VST,HDR,DNG,ARW,CR2,CR3,NEF,ORF,RAF,RW2}"/>
  <!-- Named again so that widening the list above cannot turn them back on:
       they read other files or run scripts (SVG goes through MVG here), and
       PostScript and its kin run Ghostscript in this root process
       (security-review-2026-10-06.md SR-29). -->
  <policy domain="coder" rights="none" pattern="{TEXT,TXT,MSL,MVG,MSVG,SVG,SVGZ,EPHEMERAL,URL,HTTP,HTTPS,FTP,INLINE,MPC,MIFF,CACHE,PDF,XPS}"/>
  <policy domain="coder" rights="none" pattern="{PS,PS2,PS3,EPS,EPI,EPSF,EPSI,EPT,EPT2,EPT3,EPDF,PDFA,AI}"/>
</policymap>
POLICY
  done
}

# yt-dlp は apt ではなく pip で専用 venv に入れる (apt 版はディストリのリリースに
# 追従するだけで、YouTube 側の仕様変更に間に合わない)。AI-Router (root) は PATH 上の
# `yt-dlp` を起動するので、venv の実体を /usr/local/bin にシンボリックリンクする。
# 版は chat/deploy/yt-dlp (uv のプロジェクト) で依存まで固定し、そこから
# scripts/hashed-locks.py が書き出したハッシュ付きの一覧で入れる
# (security-review-fixes-2026-10-06.md SR-80、architecture-review-uv-lock-2026-10-19.md)。
# root の AI-Router が実行するものを、確かめずに PyPI から上げない。版を上げるのは
# docs/setup.md の「固定した版とハッシュの更新」の手順で、次のセットアップが venv を
# 作り直す。一覧は wheel だけを入れる (--only-binary :all:)。
YTDLP_VENV_DIR=/var/lib/ai-router-state/yt-dlp-venv
YTDLP_REQUIREMENTS=/opt/ai-router/chat/deploy/yt-dlp/requirements.txt

install_yt_dlp() {
  log "Installing yt-dlp into dedicated venv via pip ($YTDLP_VENV_DIR)"
  [[ -f "$YTDLP_REQUIREMENTS" ]] || die "$YTDLP_REQUIREMENTS がありません (リポジトリの展開の後に呼ぶ)"
  # 固定した一覧か Python が変わったときだけ venv を作り直す。
  local stamp="$YTDLP_VENV_DIR/.ai-router-requirements" want python
  python="$(managed_python /opt/ai-router/chat/deploy/yt-dlp)" || return 1
  want="$(sha256sum "$YTDLP_REQUIREMENTS" | awk '{print $1}') $("$python" -c 'import sys; print(sys.version.split()[0])')"
  if [[ -x "$YTDLP_VENV_DIR/bin/yt-dlp" && "$(cat "$stamp" 2>/dev/null)" == "$want" ]]; then
    log "yt-dlp $("$YTDLP_VENV_DIR/bin/yt-dlp" --version 2>/dev/null || echo unknown) already matches $YTDLP_REQUIREMENTS"
  else
    rm -rf "$YTDLP_VENV_DIR"
    "$python" -m venv "$YTDLP_VENV_DIR"
    "$YTDLP_VENV_DIR/bin/python" -m pip install --quiet --no-cache-dir \
      --require-hashes --no-deps -r "$YTDLP_REQUIREMENTS" ||
      die "yt-dlp を固定したハッシュで入れられません ($YTDLP_REQUIREMENTS)"
    printf '%s\n' "$want" >"$stamp"
  fi
  ln -snf "$YTDLP_VENV_DIR/bin/yt-dlp" /usr/local/bin/yt-dlp
  log "yt-dlp $("$YTDLP_VENV_DIR/bin/yt-dlp" --version 2>/dev/null || echo unknown) installed"
}

configure_timezone() {
  local timezone="${CONTAINER_TIMEZONE:-UTC}"
  local zoneinfo="/usr/share/zoneinfo/$timezone"

  if [[ ! -e "$zoneinfo" ]]; then
    die "Unknown CONTAINER_TIMEZONE '$timezone'; expected a valid zoneinfo path under /usr/share/zoneinfo"
  fi

  ln -snf "$zoneinfo" /etc/localtime
  printf '%s\n' "$timezone" >/etc/timezone
  export TZ="$timezone"
}

# Cargo.toml の rust-version: ロックした依存が求める最も古い rustc
required_rust_version() {
  sed -n 's/^rust-version *= *"\([0-9.]*\)".*/\1/p' /opt/ai-router/apps/backend-rs/Cargo.toml | head -1
}

# The first rustup comes from rustup-init of a fixed version, checked against
# its sha256 (security-review-fixes-2026-10-06.md SR-80), instead of piping
# sh.rustup.rs into sh as root. rustup then fetches the toolchain itself and
# checks each component against the sha256 in the channel's manifest. To move
# to another version: docs/setup.md (固定した版とハッシュの更新).
RUSTUP_INIT_VERSION=1.29.1
declare -A RUSTUP_INIT_SHA256=(
  [x86_64-unknown-linux-gnu]=dda7234360b7f578ca8b0ddcb80145646fa61a67c1720a5abc7051b35c9fcb71
  [aarch64-unknown-linux-gnu]=15f6e4ce9f583b929c996c91562bad6d4454f3281de858b02cdfdef615fac433
)

# uv, from its release tarball of a fixed version checked against its
# sha256 (as rustup-init is): it installs the Python the venvs run
# (managed_python). The packages go in with the venvs' own pip, from the
# hashed lists; uv only fetches Python, whose downloads it checks against the
# hashes it carries.
UV_VERSION=0.13.1
declare -A UV_SHA256=(
  [x86_64-unknown-linux-gnu]=eadd9d27c134ab5ac1ffd4473b97a741407f3ea238288f03121fc4deddf90220
  [aarch64-unknown-linux-gnu]=9041c73c99fdc5892cf128140beb354eca9231d502068cc36e6cb53a8e59ad14
)
# The Pythons uv installs, root's and readable by all (a dev setup's build
# user makes its venv with one).
MANAGED_PYTHON_DIR=/usr/local/lib/ai-router/python

install_uv() {
  [[ "$(/usr/local/bin/uv --version 2>/dev/null | awk '{print $2}')" == "$UV_VERSION" ]] && return 0
  local target tmp
  case "$(uname -m)" in
    x86_64) target=x86_64-unknown-linux-gnu ;;
    aarch64|arm64) target=aarch64-unknown-linux-gnu ;;
    *) die "uv の対応していないアーキテクチャです: $(uname -m)" ;;
  esac
  tmp="$(mktemp -d)"
  if ! curl --proto '=https' --tlsv1.2 -fsSL -o "$tmp/uv.tar.gz" \
    "https://github.com/astral-sh/uv/releases/download/${UV_VERSION}/uv-${target}.tar.gz"; then
    rm -rf "$tmp"
    die "uv を取得できません"
  fi
  if ! printf '%s  %s\n' "${UV_SHA256[$target]}" "$tmp/uv.tar.gz" | sha256sum --check --quiet --status -; then
    rm -rf "$tmp"
    die "uv ($UV_VERSION, $target) の sha256 が固定値と一致しません"
  fi
  tar -xzf "$tmp/uv.tar.gz" -C "$tmp" --no-same-owner "uv-${target}/uv" || { rm -rf "$tmp"; die "uv のアーカイブを展開できません"; }
  install -m 0755 -o root -g root "$tmp/uv-${target}/uv" /usr/local/bin/uv
  rm -rf "$tmp"
}

# The Python a project asks for (requires-python, ==X.Y.*, in
# <project>/pyproject.toml), installed by uv where it is missing; prints its
# path. A venv runs the version its hashed lists were written for, whatever
# python3 the distribution has (architecture-review-support-table-2026-10-19.md).
managed_python() {  # <project directory>
  local version
  version="$(python3 -c 'import re, sys, tomllib
spec = tomllib.load(open(sys.argv[1], "rb"))["project"]["requires-python"]
print(re.fullmatch(r"==(\d+\.\d+)\.\*", spec.strip()).group(1))' "$1/pyproject.toml")" ||
    die "$1/pyproject.toml の requires-python から Python の版を読めません"
  install_uv
  UV_PYTHON_INSTALL_DIR="$MANAGED_PYTHON_DIR" uv python install --quiet "$version" >&2 ||
    die "uv で Python $version を入れられません"
  UV_PYTHON_INSTALL_DIR="$MANAGED_PYTHON_DIR" uv python find --managed-python "$version"
}

install_rustup() {
  local target tmp
  case "$(uname -m)" in
    x86_64) target=x86_64-unknown-linux-gnu ;;
    aarch64|arm64) target=aarch64-unknown-linux-gnu ;;
    *) die "rustup-init の対応していないアーキテクチャです: $(uname -m)" ;;
  esac
  tmp="$(mktemp -d)"
  if ! curl --proto '=https' --tlsv1.2 -fsSL -o "$tmp/rustup-init" \
    "https://static.rust-lang.org/rustup/archive/${RUSTUP_INIT_VERSION}/${target}/rustup-init"; then
    rm -rf "$tmp"
    die "rustup-init を取得できません"
  fi
  if ! printf '%s  %s\n' "${RUSTUP_INIT_SHA256[$target]}" "$tmp/rustup-init" | sha256sum --check --quiet --status -; then
    rm -rf "$tmp"
    die "rustup-init ($RUSTUP_INIT_VERSION, $target) の sha256 が固定値と一致しません"
  fi
  chmod 0700 "$tmp/rustup-init"
  # The same arguments sh.rustup.rs passed on (it only downloads rustup-init).
  "$tmp/rustup-init" -y || { rm -rf "$tmp"; die "rustup-init が失敗しました"; }
  rm -rf "$tmp"
}

install_rust() {
  if ! command -v cargo >/dev/null 2>&1 && [[ -f "$HOME/.cargo/env" ]]; then
    # shellcheck disable=SC1091
    source "$HOME/.cargo/env"
  fi
  if command -v cargo >/dev/null 2>&1; then
    # 既にある toolchain も、rustup で入れたものは上げる (PA-314)。最初のセットアップの
    # ときの stable のままだと、依存の rust-version が上がった後の再セットアップで、
    # 依存の側から出る分かりにくいエラーでビルドが止まった。
    if command -v rustup >/dev/null 2>&1; then
      log "Updating the Rust toolchain (rustup update stable)"
      rustup update stable || log "WARNING: rustup update stable failed; checking the installed rustc"
    fi
  else
    log "Installing latest Rust toolchain"
    install_rustup
    # shellcheck disable=SC1091
    source "$HOME/.cargo/env"
  fi
  # 足りない toolchain では、ビルドを始める前にここで止める
  local want have
  want="$(required_rust_version)"
  have="$(rustc --version 2>/dev/null | awk '{print $2}')"
  if [[ -n "$want" && "$(printf '%s\n%s\n' "$want" "${have:-0}" | sort -V | head -1)" != "$want" ]]; then
    die "rustc ${have:-(なし)} は古すぎます (apps/backend-rs/Cargo.toml の rust-version は $want)。rustup の toolchain なら rustup update stable (既定を古い版に固定していれば rustup default stable)、apt の cargo なら外して rustup で入れ直してください"
  fi
}

# package.json's pnpm version (or, with --sha512, its tarball's hash), read
# by the build user: a dev tree's script does not run as root.
frontend_pnpm_version() {
  as_build_user python3 /opt/ai-router/scripts/setup/frontend_pnpm_version.py "$@"
}

# pnpm from its tarball, checked against the sha512 in package.json's
# packageManager before npm installs it: `npm install -g pnpm@<version>` took
# whatever the registry (or the way to it) gave (security-review-2026-10-07.md
# SC-72).
install_pinned_pnpm() {
  local version sha512 dir tarball
  version="$(frontend_pnpm_version)"
  sha512="$(frontend_pnpm_version --sha512)"
  dir="$(mktemp -d)"
  (cd "$dir" && npm pack --silent "pnpm@${version}" >/dev/null)
  tarball="$dir/pnpm-${version}.tgz"
  if [[ ! -f "$tarball" || "$(sha512sum "$tarball" | awk '{print $1}')" != "$sha512" ]]; then
    rm -rf "$dir"
    die "pnpm ${version} の tarball の sha512 が package.json の packageManager と合いません"
  fi
  npm install -g "$tarball"
  rm -rf "$dir"
}

install_pnpm_toolchain() {
  # The one web app is AI-Router's admin screen.
  local node_major pnpm_version
  node_major="$(node -p 'Number(process.versions.node.split(".")[0])')"
  if [[ "$node_major" -lt 20 ]]; then
    die "Node.js 20 or newer is required for frontend; found $(node --version)"
  fi
  pnpm_version="$(frontend_pnpm_version)"
  if ! command -v pnpm >/dev/null 2>&1 || [[ "$(pnpm --version)" != "$pnpm_version" ]]; then
    log "Installing pnpm $pnpm_version"
    install_pinned_pnpm
  fi
}
