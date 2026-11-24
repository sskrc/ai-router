# shellcheck shell=bash
# The loopback guard: which uids may reach which local ports (nftables).

# Who may connect to what, on the loopback. The services here ask for no key
# of whoever connects, and a converter or a parser in the ai service user that
# a crafted file took over is a local user like any other. The kernel lets
# only those that talk to a service connect: IPAddressDeny= in the units
# cannot, it goes by address, and the ai service user reaches other services
# on the loopback. The uids are the ones there when the setup runs.
#
# - Ollama (SC-24, SD-91): root (AI-Router) and Ollama itself. Not only
#   the API's port: a model's runner listens on a port of its own that nothing
#   fixes, so every port of a socket in ollama.service's cgroup is covered.
# - whisper-server (SD-17): the ai service user (the Whisper service that
#   starts it) and root. It takes no key; a path of the start's own stands in
#   for one, and that is on its command line, which any user reads in /proc.
#   Its port is not fixed either, so the cgroup again; the Whisper service's
#   own port is left out, AI-Router calls it.
# - llama-server of the embedding service: the same as whisper-server. It asks
#   for no key of its own accord (the service gives it one at every start, in
#   memory), and its port is a random one of the loopback, picked at every
#   start: the cgroup again, with the embedding service's own port left out. The
#   service's own port is root's (the AI services' rule below) and its listener
#   the unit's (owner-embedding.nft).
# - Caddy's port for the LXD proxy device (SD-89): root only. It reads a PROXY
#   header from 127.0.0.1, and whoever writes one names the client.
# - SearXNG's port and its Docker bridge (93-searxng.sh): root (AI-Router) only,
#   the port checked ahead of Docker's nat (write_loopback_guard).
#
# A packet's sender (its uid) is known going out, the receiving socket (its
# cgroup) coming in. So the output chain marks the first packet of a
# connection from a uid that may not connect, and the input chain turns away a
# marked one that is bound for a socket of the service. A cgroup is matched by
# its id, and a restarted service has a new one: the service's own table is
# loaded by its ExecStartPre (a service that started before the table was
# refreshed would be open), and the setup loads it again where it runs. The
# level is the depth of the cgroup, from the root of this container's cgroups
# on the kernels tried; a few more are written, as only the true one matches.
#
# Tables are made in three statements (add, delete, define) because "destroy
# table" is nftables 1.0.8 and Linux 6.3 or newer, and the container runs on
# the host's kernel: where it is not understood, nothing of the file loaded
# and Ollama stayed open to everyone, with the setup saying it was done
# (security-review-2026-10-10.md SD-92). The services need the guard to start,
# and the setup looks at the tables after loading them.
LOOPBACK_GUARD_DIR=/etc/ai-router/loopback-guard
LOOPBACK_GUARD_MARK_OLLAMA=0x10000000
LOOPBACK_GUARD_MARK_WHISPER=0x20000000
LOOPBACK_GUARD_MARK_EMBEDDING=0x80000000
# Set on a packet to an AI port whose listener is the unit that owns the port
# (guard_owner_table); every port's rule uses it, as each is bound to its port.
LOOPBACK_GUARD_MARK_OWNER=0x40000000

# A uid, or nothing when there is no such user (yet). Rendering, a stand-in.
guard_uid() {  # <user>
  if rendering; then
    rendered_uid "$1"
    return 0
  fi
  id -u "$1" 2>/dev/null || true
}

# "0, 993, ..." for the users of <names> that exist, after root.
guard_uid_list() {  # <user>...
  local list="0" user uid
  for user in "$@"; do
    uid="$(guard_uid "$user")"
    [[ -n "$uid" ]] && list+=", $uid"
  done
  printf '%s' "$list"
}

# The input chain's rules for the sockets of one service.
guard_cgroup_rules() {  # <mark> <cgroup path from /sys/fs/cgroup> [<port the service itself serves>]
  local mark="$1" path="$2" served="${3:-}" depth level except=""
  depth="$(awk -F/ '{ print NF }' <<<"$path")"
  [[ -n "$served" ]] && except="tcp dport != ${served} "
  for level in $(seq "$depth" "$((depth + 3))"); do
    printf '    iifname "lo" tcp flags & (syn | ack) == syn meta mark & %s != 0 %ssocket cgroupv2 level %s "%s" reject with tcp reset\n' \
      "$mark" "$except" "$level" "$path"
  done
}

# The table of one service: <table> <mark> <cgroup path> <uids that may connect> [<served port>]
guard_service_table() {
  local table="$1" mark="$2" path="$3" uids="$4" served="${5:-}"
  cat <<EOF
add table inet ${table}
delete table inet ${table}
table inet ${table} {
  chain output {
    type filter hook output priority filter; policy accept;
    tcp flags & (syn | ack) == syn meta skuid != { ${uids} } meta mark set meta mark | ${mark}
  }
  chain input {
    type filter hook input priority filter; policy accept;
$(guard_cgroup_rules "$mark" "$path" "$served")
  }
}
EOF
}

# Who may LISTEN on an AI service's port (open-research-priority-fixes-2026-10-26.md).
# The tables above say who may connect; the units that share the ai service
# user could still bind a port while its unit is down (before it starts, after
# an OOM, in RestartSec) and be sent every user's chunks and queries. A new
# connection to the port whose listening socket is not in the owner unit's
# cgroup is turned away. The cgroup is matched at the levels the other tables
# use, and the mark is set where it is the owner's: a wrong level never
# matches, and must not turn the owner away either. Loaded at every start of
# the unit, as its cgroup is new each time: until then the last one's is
# named, which no listener is in.
# Arguments: <table> <cgroup path from /sys/fs/cgroup> <port>
guard_owner_table() {
  local table="$1" path="$2" port="$3" depth level
  depth="$(awk -F/ '{ print NF }' <<<"$path")"
  printf 'add table inet %s\ndelete table inet %s\ntable inet %s {\n  chain input {\n' "$table" "$table" "$table"
  printf '    type filter hook input priority filter; policy accept;\n'
  for level in $(seq "$depth" "$((depth + 3))"); do
    printf '    iifname "lo" tcp flags & (syn | ack) == syn tcp dport %s socket cgroupv2 level %s "%s" meta mark set meta mark | %s\n' \
      "$port" "$level" "$path" "$LOOPBACK_GUARD_MARK_OWNER"
  done
  printf '    iifname "lo" tcp flags & (syn | ack) == syn tcp dport %s meta mark & %s == 0 reject with tcp reset\n' \
    "$port" "$LOOPBACK_GUARD_MARK_OWNER"
  printf '  }\n}\n'
}

# The unit of an owner table's service, from the file's tail ("<name>.nft", the
# argument).
guard_owner_unit() {
  local name="${1%.nft}"
  # AI-Router is not one of the list's services: its table is owner-router.nft.
  if [[ "$name" == "router" ]]; then
    printf '%s\n' ai-router
    return 0
  fi
  # Nor is Ollama (owner-ollama.nft).
  if [[ "$name" == "ollama" ]]; then
    printf '%s\n' ollama
    return 0
  fi
  # SearXNG's table names Docker's cgroup (its port's listener is Docker's) and
  # is loaded by the unit that starts SearXNG (owner-searxng.nft, 93-searxng.sh).
  if [[ "$name" == "searxng" ]]; then
    printf '%s\n' ai-searxng
    return 0
  fi
  ai_services | awk -v name="$name" '$1 == name { print $3 }'
}

# The owner tables of the AI services this node's units serve: <dir>/owner-<name>.nft
# for each of the list's services that has a unit of ours (the ai-worker,
# whisper and llama-server runtimes: the last is the embedding service, which
# comes with the backend), and AI-Router
# (owner-router.nft: its port is the one the callers of this machine connect to).
write_owner_guards() {  # <dir>
  local dir="$1" name unit port runtime
  while read -r name _ unit _ port _ runtime; do
    [[ "$runtime" == "ai-worker" || "$runtime" == "whisper" || "$runtime" == "llama-server" ]] || continue
    guard_owner_table "ai_own_${name//-/_}" "system.slice/${unit}.service" "$port" |
      emit_file "$dir/owner-${name}.nft" 0644
  done < <(ai_services)
  guard_owner_table ai_own_router system.slice/ai-router.service "$AI_ROUTER_LISTEN_PORT" |
    emit_file "$dir/owner-router.nft" 0644
  # Ollama's API port, as the others': while ollama.service is down no other uid takes it, and AI-Router (root)
  # would otherwise connect to whoever listens there first (ai-router-security-review-2026-11-01.md RS-11).
  # What its runners listen on is not fixed, and is not covered here (ollama.nft covers who may connect).
  if [[ "${INSTALL_OLLAMA:-true}" == "true" ]]; then
    local ollama_port="${OLLAMA_HOST##*:}"
    [[ "$ollama_port" =~ ^[0-9]+$ ]] || die "OLLAMA_HOST のポートが分かりません: $OLLAMA_HOST"
    guard_owner_table ai_own_ollama system.slice/ollama.service "$ollama_port" |
      emit_file "$dir/owner-ollama.nft" 0644
  else
    drop_file "$dir/owner-ollama.nft"
  fi
  # SearXNG's port, which Docker's proxy (docker-proxy, in docker.service's
  # cgroup) listens on: while Docker or SearXNG is down, a local user that took
  # the port would be sent AI-Router's searches (93-searxng.sh).
  if searxng_local; then
    guard_owner_table ai_own_searxng system.slice/docker.service "$SEARXNG_PORT" |
      emit_file "$dir/owner-searxng.nft" 0644
  else
    drop_file "$dir/owner-searxng.nft"
  fi
}

# The ports of Caddy that the LXD proxy device connects to (see
# caddy_proxy_ports), as an nft set body.
guard_caddy_proxy_ports() {
  local ports=() port
  while read -r port; do
    [[ -n "$port" ]] && ports+=("$port")
  done < <(caddy_proxy_ports)
  local IFS=,
  printf '%s' "${ports[*]}"
}

# The uids a converter runs as: `CONVERTER_UID_BASE` and the `CONVERTER_UID_COUNT - 1`
# above it, which ai_router_core::converter hands out (a test holds these two numbers to
# its constants).
# shellcheck disable=SC2034 # used by write_loopback_guard
CONVERTER_UID_FIRST=3000000
# shellcheck disable=SC2034
CONVERTER_UID_LAST=3004095

write_loopback_guard() {
  local dir="$LOOPBACK_GUARD_DIR" rules="" uids port ai_uid
  ai_uid="$(guard_uid "$AI_SERVICE_USER")"

  # A converter has an empty network of its own (a namespace with nothing in it),
  # and none keeps the host's: yt-dlp, the one that did, went with the chat
  # (chat-product-split-a3-2026-11-15.md). The namespace is made in the router
  # and, where it cannot be made (a kernel or container that refuses), the
  # converters run in the host's network, with a line in the log. This rule is what
  # is left then: no converter's uid may send anything out of the machine, the
  # loopback is all its network (ai-router-security-review-2026-11-01.md RS-5).
  rules+="    meta skuid ${CONVERTER_UID_FIRST}-${CONVERTER_UID_LAST} oifname != \"lo\" drop
"

  if [[ "${INSTALL_OLLAMA:-true}" == "true" ]]; then
    port="${OLLAMA_HOST##*:}"
    [[ "$port" =~ ^[0-9]+$ ]] || die "OLLAMA_HOST のポートが分かりません: $OLLAMA_HOST"
    uids="$(guard_uid_list ollama)"
    rules+="    tcp dport ${port} fib daddr type local meta skuid != { ${uids} } reject with tcp reset
"
    guard_service_table ai_guard_ollama "$LOOPBACK_GUARD_MARK_OLLAMA" system.slice/ollama.service "$uids" |
      emit_file "$dir/ollama.nft" 0644
  else
    drop_file "$dir/ollama.nft"
  fi

  if [[ "${INSTALL_AI_WHISPER:-true}" == "true" && -n "$ai_uid" ]]; then
    # The Whisper service's own port (the list's; whisper-server's is picked
    # at random).
    guard_service_table ai_guard_whisper "$LOOPBACK_GUARD_MARK_WHISPER" system.slice/ai-whisper.service \
      "$(guard_uid_list "$AI_SERVICE_USER")" "$(ai_service_port whisper)" | emit_file "$dir/whisper.nft" 0644
  else
    drop_file "$dir/whisper.nft"
  fi

  # The embedding service's own port is the list's (llama-server's is picked at
  # random). It comes with the backend, so this table is always written.
  if [[ -n "$ai_uid" ]]; then
    guard_service_table ai_guard_embedding "$LOOPBACK_GUARD_MARK_EMBEDDING" system.slice/ai-embedding.service \
      "$(guard_uid_list "$AI_SERVICE_USER")" "$(ai_service_port embedding)" | emit_file "$dir/embedding.nft" 0644
  else
    drop_file "$dir/embedding.nft"
  fi

  # AI-Router's port: its callers on this machine are root (the setup's tools,
  # the LXD proxy device) and Caddy (the opened port). It checks a token, but
  # whatever a crafted file has taken over (the AI services, the converters,
  # Ollama) has no business with it, so they are turned away at the connection.
  rules+="    tcp dport ${AI_ROUTER_LISTEN_PORT} fib daddr type local meta skuid != { $(guard_uid_list caddy) } reject with tcp reset
"

  # The AI services this node runs (the ai-worker's modes, the Whisper service
  # and the embedding service) ask for no key: they bind the loopback and who may connect is
  # decided here (ai-backend-api-keys-2026-10-28.md). Their one caller is
  # AI-Router (root); Caddy opens AI-Router only, and reaches none of them. The
  # services themselves call none, nor do the converters or Ollama.
  local -a ai_ports=()
  mapfile -t ai_ports < <(ai_local_service_ports)
  if ((${#ai_ports[@]} > 0)); then
    local ai_port_list
    ai_port_list="$(printf '%s, ' "${ai_ports[@]}")"
    rules+="    tcp dport { ${ai_port_list%, } } fib daddr type local meta skuid != { $(guard_uid_list) } reject with tcp reset
"
  fi

  rules+="    tcp dport { $(guard_caddy_proxy_ports) } meta skuid != 0 reject with tcp reset
"

  # SearXNG (93-searxng.sh) asks for no key, and its one caller is AI-Router
  # (root): no other uid may reach it, by its port or past it.
  # - Its port on 127.0.0.1, in the output hook at priority raw (-300), ahead
  #   of every nat chain (Docker's is at -100). Docker publishes the port
  #   through its proxy (docker-proxy, root) by default and leaves the
  #   connection as it is; a Docker without the proxy (userland-proxy false)
  #   rewrites 127.0.0.1:<port> to the container's address in its nat output
  #   chain, after which the port is not there to match. A reject here is
  #   final: Docker's rules are in tables of their own, and an accept there
  #   does not undo it.
  # - The container's address, past the port: a connection to it goes out
  #   through SearXNG's bridge from its first route, which the output chain
  #   turns away for other uids. The output hook keeps the device of that
  #   first route for every chain (lo, for a connection that nat later sends
  #   to the container), so the postrouting chain, which sees where it really
  #   leaves, drops it too.
  # - SearXNG reads what the search engines answer; one that took it over may
  #   not open a connection to this machine (its gateway, Caddy's ports), which
  #   it never needs: the input chain turns away what starts on its bridge.
  local early="" post="" input=""
  if searxng_local; then
    early+="    tcp dport ${SEARXNG_PORT} fib daddr type local meta skuid != { $(guard_uid_list) } reject with tcp reset
"
    rules+="    oifname \"${SEARXNG_BRIDGE}\" meta skuid != { $(guard_uid_list) } reject
"
    post+="    oifname \"${SEARXNG_BRIDGE}\" meta skuid != { $(guard_uid_list) } drop
"
    input+="    iifname \"${SEARXNG_BRIDGE}\" ct state new reject
"
  fi
  write_owner_guards "$dir"
  # The units that need the guard (Requires=), each started after it: the AI
  # worker's modes are the list's.
  local before="ollama.service ai-whisper.service ai-embedding.service ai-router.service ai-searxng.service caddy.service"
  before+="$(ai_services | awk '$7 == "ai-worker" { printf " %s.service", $3 }')"
  emit_file "$dir/static.nft" 0644 <<EOT
add table inet ai_loopback_guard
delete table inet ai_loopback_guard
table inet ai_loopback_guard {
  chain output_before_nat {
    type filter hook output priority raw; policy accept;
${early}  }
  chain output {
    type filter hook output priority filter; policy accept;
${rules}  }
  chain postrouting {
    type filter hook postrouting priority filter; policy accept;
${post}  }
  chain input {
    type filter hook input priority filter; policy accept;
${input}  }
}
EOT
  emit_file /etc/systemd/system/ai-loopback-guard.service 0644 <<EOT
[Unit]
Description=AI-Router: who may connect to the services on the loopback
Before=${before}

[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=/usr/sbin/nft -f ${dir}/static.nft
ExecReload=/usr/sbin/nft -f ${dir}/static.nft
ExecStop=-/usr/sbin/nft delete table inet ai_loopback_guard

[Install]
WantedBy=multi-user.target
EOT
  # Caddy does not start without the guard (its port for the proxy device takes
  # a PROXY header from 127.0.0.1), nor does Ollama; both load their cgroup
  # rules again at every start.
  emit_file /etc/systemd/system/caddy.service.d/loopback-guard.conf 0644 <<EOT
[Unit]
Requires=ai-loopback-guard.service
After=ai-loopback-guard.service
EOT
  if [[ "${INSTALL_OLLAMA:-true}" == "true" ]]; then
    emit_file /etc/systemd/system/ollama.service.d/guard.conf 0644 <<EOT
[Unit]
Requires=ai-loopback-guard.service
After=ai-loopback-guard.service

[Service]
ExecStartPre=+/usr/sbin/nft -f ${dir}/ollama.nft
ExecStartPre=+/usr/sbin/nft -f ${dir}/owner-ollama.nft
EOT
  else
    drop_file /etc/systemd/system/ollama.service.d/guard.conf
  fi
}

# The guard goes in before Caddy is written and started: its ports for the LXD
# proxy devices read a PROXY header from 127.0.0.1, and are open to every local
# user until it does. The users it names are made here (write_systemd_services
# makes them again, and writes the guard again for the ones it adds).
write_loopback_guard_early() {
  ensure_ai_service_user
  write_loopback_guard
  start_loopback_guard
}

# Whether `nft list table inet <table>` shows <needle>. Not a pipe into
# grep -q: under pipefail, grep leaves at the first match and nft, still
# writing, dies of SIGPIPE, so the table looked empty (found on dev).
guard_table_has() {  # <table> <needle>
  local listing
  listing="$(nft list table inet "$1" 2>/dev/null)" || return 1
  [[ "$listing" == *"$2"* ]]
}

# Loads what write_loopback_guard wrote, and stops the setup if a table is not
# there afterwards: a oneshot unit that failed, or one that succeeded on a
# kernel that took the file without the rule, both leave the services open.
start_loopback_guard() {
  local dir="$LOOPBACK_GUARD_DIR" entry unit file table
  systemctl daemon-reload
  systemctl enable ai-loopback-guard >/dev/null 2>&1 || true
  systemctl reload-or-restart ai-loopback-guard ||
    die "ai-loopback-guard が読み込めません (journalctl -u ai-loopback-guard)。このホストの核か nftables が表を作れないので、サービスを誰からでも使える状態のままにしないよう止めます"
  guard_table_has ai_loopback_guard 'reject with tcp reset' ||
    die "nft list table inet ai_loopback_guard に規則がありません。サービスを誰からでも使える状態のままにしないよう止めます"
  # The tables of the services that run now (the others load theirs when they
  # start). Their cgroup is there to be named only while they run.
  for entry in "ollama:ollama.service:ai_guard_ollama" "whisper:ai-whisper.service:ai_guard_whisper" "embedding:ai-embedding.service:ai_guard_embedding"; do
    file="$dir/${entry%%:*}.nft"
    unit="${entry#*:}"
    table="${unit#*:}"
    unit="${unit%%:*}"
    [[ -f "$file" ]] || continue
    systemctl is-active --quiet "$unit" || continue
    nft -f "$file" ||
      die "$file が読み込めません。核が socket cgroupv2 (Linux 5.13 以降) に対応していないと、$unit のポートを守れないので止めます"
    guard_table_has "$table" 'socket cgroupv2' ||
      die "nft list table inet $table に規則がありません"
  done
  # The owner tables of the units that run now (a unit loads its own at each
  # start; this puts the new cgroup in for the ones this run did not restart).
  for file in "$dir"/owner-*.nft; do
    [[ -f "$file" ]] || continue
    unit="$(guard_owner_unit "${file##*/owner-}")"
    [[ -n "$unit" ]] || continue
    systemctl is-active --quiet "$unit" || continue
    nft -f "$file" || die "$file が読み込めません。$unit のポートを、ほかのユニットが待ち受けられないようにできないので止めます"
  done
}
