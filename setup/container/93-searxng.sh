# shellcheck shell=bash
# The Web search's SearXNG (docs/setup.md「Web 検索 (SearXNG)」): Docker's
# compose runs it on this machine for AI-Router alone, which reaches it on
# 127.0.0.1 (`[search] searxng_url`, ai-router-web-search-2026-11-07.md §4).
# INSTALL_SEARXNG says whether it is installed; the host makes it false when the
# operator names a SearXNG of their own (AI_ROUTER_SEARXNG_URL), and then nothing
# of this file runs but the removal of what an earlier setup started.

# The image, pinned by its digest (the index of every machine's image): a tag is
# whatever it points to when it is pulled. A newer one is taken by hand
# (docs/setup.md「固定した版とハッシュの更新」): SearXNG has no stable channel, every
# build of its main branch is a tag, and engines that a site broke are mended in
# new builds, so the pin is moved now and then.
SEARXNG_IMAGE=docker.io/searxng/searxng:2026.11.6-ac11e14c5@sha256:c750ee1d859b26d3aeae51c07f6a48c3a0bfbaa9195d71a18b258862d88c4c3c
SEARXNG_DIR=/etc/ai-router/searxng
# What SearXNG reads as /etc/searxng: settings.yml, which holds its secret_key.
SEARXNG_CONFIG_DIR=$SEARXNG_DIR/config
SEARXNG_COMPOSE=$SEARXNG_DIR/compose.yml
# The compose project, and the unit that starts and stops it.
SEARXNG_PROJECT=ai-searxng
SEARXNG_UNIT=ai-searxng
# The bridge of SearXNG's Docker network, named so that the loopback guard's rules
# can name it (write_loopback_guard).
SEARXNG_BRIDGE=ai-searxng

# Whether this machine runs SearXNG (the host has settled INSTALL_SEARXNG against
# AI_ROUTER_SEARXNG_URL).
searxng_local() {
  [[ "${INSTALL_SEARXNG:-false}" == "true" ]]
}

# The SearXNG AI-Router asks: this machine's, the operator's, or nothing.
searxng_url() {
  if searxng_local; then
    printf 'http://127.0.0.1:%s' "$SEARXNG_PORT"
  else
    printf '%s' "${AI_ROUTER_SEARXNG_URL:-}"
  fi
}

# "uid:gid" of the user SearXNG runs as (SEARXNG_USER, ensure_searxng_user),
# made here where there is none yet. The image starts as root; the compose file
# runs it as this user instead, and SearXNG's settings are this user's. The
# image's files are readable by every user, and what SearXNG writes is in its
# own tmpfs. Rendering, a stand-in.
searxng_ids() {
  local uid
  if rendering; then
    uid="$(rendered_uid "$SEARXNG_USER")"
    printf '%s:%s' "$uid" "$uid"
    return 0
  fi
  ensure_searxng_user
  printf '%s:%s' "$(id -u "$SEARXNG_USER")" "$(id -g "$SEARXNG_USER")"
}

# SearXNG's secret_key (it signs what it hands out and reads back: the
# preferences' and the image proxy's links). Made at the first install and kept
# from the file after that; a new container makes a new one, which loses nothing
# (AI-Router keeps nothing SearXNG signed). Rendering, a stand-in.
searxng_secret_key() {
  local key="" settings="$SEARXNG_CONFIG_DIR/settings.yml"
  if rendering; then
    printf 'rendered-searxng-secret-key'
    return 0
  fi
  [[ -f "$settings" ]] && key="$(sed -n 's/^  secret_key: "\([0-9a-f]\{64\}\)"$/\1/p' "$settings")"
  [[ -n "$key" ]] || key="$(head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n')"
  printf '%s' "$key"
}

# SearXNG's settings, its compose file and its unit, or none of them where it is
# not installed.
#
# settings.yml: SearXNG's defaults (its engines, safe search, autocomplete and
# outgoing: direct, 3 s for an engine, which fits AI-Router's 20 s for the up
# to three pages of one search) and what AI-Router needs: the JSON answer
# (`search.formats`), no limiter (its one client is AI-Router, which has its
# own limits), and no Valkey: without the limiter SearXNG reads it only for
# the HTML page's /client<token>.css, which then answers 500, and the JSON API
# does not ask it (ai-router-web-search-w3-2026-11-08.md). Bing and Yahoo are
# turned on besides the defaults: of the defaults only duckduckgo, google cse and
# brave give results, all three read their sites' pages, and the sites refused
# this machine (429, CAPTCHA) together; a search then found nothing and AI-Router
# answered unavailable (web-search-engines-blocked-2026-12-01.md). Where it listens is
# not here: granian (the image's server) takes GRANIAN_HOST and GRANIAN_PORT
# (`::`, 8080 in the container), not `server.bind_address` and `server.port`,
# which only SearXNG's development server reads; the one port that leaves the
# container is the one the compose file publishes, on 127.0.0.1.
#
# The container keeps no search: SearXNG writes the words of a search into its
# log when an engine fails (its network module logs the URL), so the log goes
# nowhere (`logging: driver: none`); /stats/errors keeps the engines' errors in
# memory for whoever asks on the loopback (root). Its file system is read-only
# but for two small tmpfs (its caches), it has no capability and cannot gain
# one, and its tasks and memory are capped (measured in ai-router-web-search-w3-2026-11-08.md).
# Docker never starts it by itself (`restart: "no"`): only its unit does, after
# the loopback guard and with the owner table of its port loaded.
write_searxng_config() {
  local unit="/etc/systemd/system/${SEARXNG_UNIT}.service" key ids uid gid
  if ! searxng_local; then
    drop_file "$SEARXNG_CONFIG_DIR/settings.yml" "$SEARXNG_COMPOSE" "$unit"
    rmdir "${RENDER_ROOT}${SEARXNG_CONFIG_DIR}" "${RENDER_ROOT}${SEARXNG_DIR}" 2>/dev/null || true
    return 0
  fi
  key="$(searxng_secret_key)"
  ids="$(searxng_ids)"
  uid="${ids%:*}"
  gid="${ids#*:}"
  # The directory is SearXNG's user's and no one else's (the file holds the
  # key), made before the file goes in it.
  if rendering; then
    mkdir -p "${RENDER_ROOT}${SEARXNG_CONFIG_DIR}"
  else
    install -d -o root -g root -m 0755 "$SEARXNG_DIR"
    install -d -o "$uid" -g "$gid" -m 0700 "$SEARXNG_CONFIG_DIR"
  fi
  emit_file "$SEARXNG_CONFIG_DIR/settings.yml" 0600 "$uid" "$gid" <<EOF
# GENERATED by ai-router-install.sh -- do not edit: the next setup writes it again
# (and keeps secret_key). docs/setup.md「Web 検索 (SearXNG)」
use_default_settings: true

server:
  secret_key: "${key}"
  limiter: false

search:
  formats:
    - html
    - json

engines:
  - name: bing
    disabled: false
  - name: yahoo
    disabled: false
EOF
  emit_file "$SEARXNG_COMPOSE" 0644 <<EOF
# GENERATED by ai-router-install.sh -- do not edit (setup/container/93-searxng.sh).
# Started, watched and stopped by ${SEARXNG_UNIT}.service, never by Docker itself.
name: ${SEARXNG_PROJECT}

services:
  searxng:
    image: ${SEARXNG_IMAGE}
    restart: "no"
    user: "${uid}:${gid}"
    cap_drop:
      - ALL
    security_opt:
      - "no-new-privileges:true"
    read_only: true
    tmpfs:
      - /tmp:size=128m,mode=0700,uid=${uid},gid=${gid},noexec,nosuid,nodev
      - /var/cache/searxng:size=16m,mode=0700,uid=${uid},gid=${gid},noexec,nosuid,nodev
    volumes:
      - ${SEARXNG_CONFIG_DIR}:/etc/searxng:ro
    pids_limit: 256
    mem_limit: 1g
    memswap_limit: 1g
    ports:
      - "127.0.0.1:${SEARXNG_PORT}:8080"
    networks:
      - searxng
    logging:
      driver: none

networks:
  searxng:
    driver_opts:
      com.docker.network.bridge.name: ${SEARXNG_BRIDGE}
EOF
  # The unit is what starts SearXNG, after the guard it requires (whose rules keep
  # the port to root) and with the table that keeps the port to Docker's own
  # listener, loaded at every start, as it names the cgroup of docker.service,
  # new at each of its starts: PartOf restarts this unit with Docker (whether it
  # is restarted or comes back by itself, seen in a scratch container). Its
  # main process waits on the container, so a SearXNG that dies is started again
  # by Restart=, the way Docker's restart policy would have, but never ahead of
  # the guard. The stop asks Docker only while Docker runs: after dockerd died,
  # its restart waits for this stop, and a compose call queued on docker.socket
  # waited for that restart (90 s, then killed). SearXNG answers a moment after
  # the container runs (start_searxng waits for /healthz, AI-Router's round
  # marks it up).
  emit_file "$unit" 0644 <<EOF
[Unit]
Description=AI-Router: SearXNG of the Web search (Docker compose, 127.0.0.1:${SEARXNG_PORT})
Requires=docker.service ai-loopback-guard.service
After=docker.service ai-loopback-guard.service network-online.target
Wants=network-online.target
PartOf=docker.service

[Service]
Type=simple
ExecStartPre=+/usr/sbin/nft -f ${LOOPBACK_GUARD_DIR}/owner-searxng.nft
ExecStart=/bin/sh -c '/usr/bin/docker compose --project-name ${SEARXNG_PROJECT} --file ${SEARXNG_COMPOSE} up --detach --wait --remove-orphans && exec /usr/bin/docker compose --project-name ${SEARXNG_PROJECT} --file ${SEARXNG_COMPOSE} wait searxng'
ExecStop=-/bin/sh -c 'systemctl is-active --quiet docker.service || exit 0; exec /usr/bin/docker compose --project-name ${SEARXNG_PROJECT} --file ${SEARXNG_COMPOSE} down'
Restart=always
RestartSec=5

[Install]
WantedBy=multi-user.target
EOF
}

# Docker, once its packages are in (install_base_packages): its daemon runs and
# compose is there. Docker runs nested in this LXD container, which the host
# made with security.nesting (setup/host/40-lxd.sh).
check_docker() {
  systemctl enable --now docker >/dev/null 2>&1 || true
  docker info >/dev/null 2>&1 ||
    die "Docker が動いていません (systemctl status docker・journalctl -u docker)。Web 検索の SearXNG に要ります。LXD のコンテナの中の Docker には security.nesting が要ります (setup/host/40-lxd.sh が付ける)。Web 検索を入れないなら INSTALL_SEARXNG = false、自分の SearXNG を使うなら AI_ROUTER_SEARXNG_URL を書いて、流し直してください"
  docker compose version >/dev/null 2>&1 ||
    die "docker compose (docker-compose-plugin) がありません。Docker の apt のリポジトリから入れてください (ensure_docker_repo)"
}

# The pinned image, ahead of the start (a parallel job of the workers phase).
pull_searxng_image() {
  log "Pulling SearXNG ($SEARXNG_IMAGE)"
  docker pull --quiet "$SEARXNG_IMAGE" >/dev/null
}

# The workers phase's step, after the loopback guard is loaded: SearXNG started
# (and its configuration written), or what an earlier setup started stopped and
# removed.
setup_searxng() {
  if searxng_local; then
    write_searxng_config
    start_searxng
  else
    stop_searxng
    write_searxng_config
  fi
}

# Started again (its unit takes the compose project down and up), and waited for
# on the port AI-Router asks, as AI-Router (root) asks it.
start_searxng() {
  local url
  url="$(searxng_url)"
  systemctl daemon-reload
  systemctl enable "$SEARXNG_UNIT" </dev/null >/dev/null 2>&1
  systemctl restart "$SEARXNG_UNIT" </dev/null ||
    die "SearXNG を起こせません (journalctl -u $SEARXNG_UNIT。docker compose -p $SEARXNG_PROJECT -f $SEARXNG_COMPOSE ps)"
  log "Waiting for SearXNG ($url/healthz)"
  for _ in $(seq 1 90); do
    curl -fsS "$url/healthz" >/dev/null 2>&1 && return 0
    sleep 1
  done
  die "SearXNG が 90 秒たっても $url/healthz に答えません (journalctl -u $SEARXNG_UNIT。ログは残さないので、docs/setup.md の「Web 検索 (SearXNG)」の手順で前に出して見ます)"
}

# SearXNG stopped, where an earlier setup started it: its compose project down
# (its unit's stop), the unit off, and the owner table of its port taken out.
# Docker stays: another installer of this machine may use it.
stop_searxng() {
  if [[ -f "/etc/systemd/system/${SEARXNG_UNIT}.service" ]]; then
    log "Stopping SearXNG (INSTALL_SEARXNG is false)"
    systemctl disable --now "$SEARXNG_UNIT" </dev/null >/dev/null 2>&1 || true
  fi
  if command -v docker >/dev/null 2>&1 && [[ -f "$SEARXNG_COMPOSE" ]]; then
    docker compose --project-name "$SEARXNG_PROJECT" --file "$SEARXNG_COMPOSE" down >/dev/null 2>&1 || true
  fi
  nft delete table inet ai_own_searxng >/dev/null 2>&1 || true
}
