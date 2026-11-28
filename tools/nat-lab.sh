#!/usr/bin/env bash
# A lab of routers in Linux network namespaces, to check that apps reach a
# server through Flaq Connect the way docs/CONNECT.md says, and that nobody
# learns more than it should. Needs root (sudo) and the release binaries:
#
#   cargo build --release -p flaq-gate -p flaq-connect -p flaq-relay
#   cargo build --release -p flaq-core --example reach
#   tools/nat-lab.sh run      # build the lab, run every case, take it down
#   tools/nat-lab.sh up|down  # just build it, or take it down
#   tools/nat-lab.sh one fl-hb nat nat   # one case, left up to look into
#
# The internet is 203.0.113.0/24: Connect at .10, the relay at .30. Home A
# (router .21, network 10.1.0.0/24) has the server: its gate at 10.1.0.2,
# beside a stand-in for the Flaq server (nat-lab/server.py), and a second
# app at 10.1.0.3. Home B (router .22, 10.2.0.0/24) has an app at 10.2.0.2.
# Each case sets how the two routers translate addresses, restarts the gate
# and asks the app which way it got through.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
BIN=$ROOT/target/release
LAB=/tmp/flaq-lab
NS=(fl-inet fl-ra fl-rb fl-ha fl-ha2 fl-hb fl-relay)
SECRET=$(printf 'lab-invite-secret-32-bytes-long!' | base64 | tr '+/' '-_' | tr -d '=')
RELAY_KEY=lab-relay-key
ME=$(id -un)

in_ns() { local ns=$1; shift; sudo ip netns exec "$ns" "$@"; }
# As this user, not root, inside a namespace, in the background, logging
# to NAME.log: run_bg NAMESPACE NAME COMMAND...
run_bg() {
    local ns=$1 name=$2; shift 2
    sudo ip netns exec "$ns" sudo -u "$ME" env FLAQ_CONNECT_ROOTS="$LAB/ca.pem" "$@" >"$LAB/$name.log" 2>&1 &
    echo $! >"$LAB/$name.pid"
}
# A process and everything under it, by PID: sudo runs what it starts in a
# session of its own, out of reach of a process-group kill.
tree() {
    local pid
    for pid in "$@"; do
        echo "$pid"
        tree $(ps -o pid= --ppid "$pid")
    done
}
stop() {
    [ -f "$LAB/$1.pid" ] || return 0
    local pids
    pids=$(tree "$(cat "$LAB/$1.pid")")
    # shellcheck disable=SC2086  # one PID per word
    sudo kill $pids 2>/dev/null || true
    rm -f "$LAB/$1.pid"
}

link() { # link NS_A IF_A NS_B IF_B
    sudo ip link add "$2" netns "$1" type veth peer name "$4" netns "$3"
}

certs() {
    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -keyout "$LAB/ca.key" -out "$LAB/ca.pem" \
        -subj "/CN=Flaq lab CA" -days 2 -addext basicConstraints=critical,CA:TRUE \
        -addext keyUsage=critical,keyCertSign 2>/dev/null
    openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -keyout "$LAB/leaf.key" -out "$LAB/leaf.csr" \
        -subj "/CN=connect.lab" 2>/dev/null
    printf 'subjectAltName=DNS:connect.lab,DNS:relay.lab\nextendedKeyUsage=serverAuth\nbasicConstraints=CA:FALSE\n' \
        >"$LAB/ext.cnf"
    openssl x509 -req -in "$LAB/leaf.csr" -CA "$LAB/ca.pem" -CAkey "$LAB/ca.key" -CAcreateserial \
        -out "$LAB/leaf.pem" -days 2 -extfile "$LAB/ext.cnf" 2>/dev/null
    cat "$LAB/leaf.pem" "$LAB/ca.pem" >"$LAB/chain.pem"
    mkdir -p "$LAB/data"
    openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$LAB/data/server-key.pem" 2>/dev/null
    head -c 24 /dev/urandom | base64 | tr '+/' '-_' >"$LAB/data/gate-token"
}

up() {
    down 2>/dev/null || true
    mkdir -p "$LAB"
    rm -rf "$LAB/data" "$LAB"/connect.db*
    certs
    for ns in "${NS[@]}"; do
        sudo ip netns add "$ns"
        in_ns "$ns" ip link set lo up
        sudo mkdir -p "/etc/netns/$ns"
        printf '127.0.0.1 localhost\n203.0.113.10 connect.lab\n203.0.113.30 relay.lab\n' |
            sudo tee "/etc/netns/$ns/hosts" >/dev/null
    done
    # The internet: one bridge, with Connect's own address on it.
    in_ns fl-inet ip link add br0 type bridge
    in_ns fl-inet ip addr add 203.0.113.10/24 dev br0
    in_ns fl-inet ip link set br0 up
    for side in ra:21 rb:22 relay:30; do
        local name=${side%%:*} host=${side##*:} ns=fl-${side%%:*}
        link "$ns" wan fl-inet "p-$name"
        in_ns fl-inet ip link set "p-$name" master br0 up
        in_ns "$ns" ip addr add "203.0.113.$host/24" dev wan
        in_ns "$ns" ip link set wan up
    done
    # Two homes: a router, its network, and the computers on it.
    for home in a:1 b:2; do
        local n=${home##*:} r=fl-r${home%%:*}
        in_ns "$r" sysctl -qw net.ipv4.ip_forward=1
        in_ns "$r" ip link add lan type bridge
        in_ns "$r" ip addr add "10.$n.0.1/24" dev lan
        in_ns "$r" ip link set lan up
    done
    for host in ha:a:2 ha2:a:3 hb:b:2; do
        IFS=: read -r name home last <<<"$host"
        local n=$([ "$home" = a ] && echo 1 || echo 2)
        link "fl-$name" eth0 "fl-r$home" "p-$name"
        in_ns "fl-r$home" ip link set "p-$name" master lan up
        in_ns "fl-$name" ip addr add "10.$n.0.$last/24" dev eth0
        in_ns "fl-$name" ip link set eth0 up
        in_ns "fl-$name" ip route add default via "10.$n.0.1"
    done
    run_bg fl-inet connect env CONNECT_HOST=connect.lab CONNECT_CERT="$LAB/chain.pem" CONNECT_KEY="$LAB/leaf.key" \
        CONNECT_HTTPS=203.0.113.10:8443 CONNECT_QUIC=203.0.113.10:8444 CONNECT_DB="$LAB/connect.db" "$BIN/flaq-connect"
    if [ -x "$BIN/flaq-relay" ]; then
        run_bg fl-relay relay env RELAY_BIND=203.0.113.30:7443 RELAY_CERT="$LAB/chain.pem" \
            RELAY_KEY="$LAB/leaf.key" RELAY_KEYS="$RELAY_KEY 1000000000" RELAY_USAGE="$LAB/relay-usage.json" \
            "$BIN/flaq-relay"
    fi
}

down() {
    for log in gate server connect relay; do stop "$log"; done
    for ns in "${NS[@]}"; do sudo ip netns del "$ns" 2>/dev/null || true; sudo rm -rf "/etc/netns/$ns"; done
}

# How a home's router translates: nat (port kept where it can be, replies
# only), symmetric (a new random port for every destination), or forward
# (nat, with UDP 4433 forwarded to the gate).
router() {
    local r=$1 mode=$2 home=${1#fl-r}
    local random="" forward=""
    [ "$mode" = symmetric ] && random="fully-random"
    [ "$mode" = forward ] && forward="iifname \"wan\" udp dport 4433 dnat to 10.1.0.2"
    in_ns "$r" nft flush ruleset
    in_ns "$r" nft -f - <<EOF
table ip nat {
    chain pre {
        type nat hook prerouting priority -100;
        $forward
    }
    chain post {
        type nat hook postrouting priority 100;
        oifname "wan" masquerade $random
    }
}
# A home router's firewall: nothing comes in from outside that wasn't
# asked for (or forwarded), so a dropped packet leaves no translation behind.
table inet filter {
    chain input {
        type filter hook input priority 0;
        iifname "wan" ct state established,related accept
        iifname "wan" drop
    }
    chain forward {
        type filter hook forward priority 0;
        iifname "wan" ct state established,related accept
        iifname "wan" ct status dnat accept
        iifname "wan" drop
    }
}
EOF
}

# Starts the server and its gate in home A, and waits until it is listed.
gate() {
    stop gate
    stop server
    local relay=()
    [ "${1:-}" = relay ] && relay=("relay.lab:7443" "$RELAY_KEY")
    run_bg fl-ha server python3 "$ROOT/tools/nat-lab/server.py" 8000 "$SECRET" "${relay[@]}"
    run_bg fl-ha gate env DATA_DIR="$LAB/data" FLAQ_UPSTREAM=127.0.0.1:8000 FLAQ_GATE_UPNP=0 "$BIN/flaq-gate"
    for _ in $(seq 60); do
        grep -q '"state":"listed"' "$LAB/data/gate-status.json" 2>/dev/null && { sleep 6; return 0; }
        sleep 1
    done
    echo "the gate never got listed:" >&2
    cat "$LAB/gate.log" >&2
    return 1
}

server_id() { grep -o 'as [a-z2-7]*' "$LAB/gate.log" | tail -1 | cut -c4-; }

# case NAME APP_NAMESPACE ROUTER_A ROUTER_B WANT [relay|name]. Each case has
# a lab of its own, so no router remembers a translation from the one before.
# "name" follows the invite link by the server's name rather than its id.
case_() {
    local name=$1 app=$2 a=$3 b=$4 want=$5
    up
    router fl-ra "$a"
    router fl-rb "$b"
    rm -f "$LAB/data/gate-status.json"
    gate "${6:-}"
    local link="https://connect.lab:8443/s/$(server_id)#k=$SECRET" got
    [ "${6:-}" = name ] && link="https://connect.lab:8443/lab-server#k=$SECRET"
    got=$(in_ns "$app" sudo -u "$ME" env FLAQ_DEBUG=1 FLAQ_CONNECT_ROOTS="$LAB/ca.pem" timeout 60 \
        "$BIN/examples/reach" "$link" 2>"$LAB/app.log" || true)
    if grep -q -- "$want" <<<"$got"; then
        echo "ok    $name: $got"
    else
        echo "FAIL  $name: wanted $want, got: $got"
        FAILED=1
    fi
    privacy "$name"
    # Behind a relay, nothing the app hears names home A's address.
    if [ "${6:-}" = relay ] && grep -q '203\.0\.113\.21' "$LAB/app.log"; then
        echo "FAIL  $name: the app learned home A's address"
        FAILED=1
    fi
}

# Nobody keeps or tells what it shouldn't: Connect's database and log never
# hold home A's address.
privacy() {
    if grep -aq '203\.0\.113\.21' "$LAB"/connect.db* "$LAB/connect.log" 2>/dev/null; then
        echo "FAIL  $1: Connect wrote down home A's address"
        FAILED=1
    fi
}

run() {
    FAILED=0
    trap down EXIT
    case_ "same network"         fl-ha2 nat       nat       "by Lan"
    case_ "port forwarded"       fl-hb  forward   nat       "by Direct"
    case_ "both behind NAT"      fl-hb  nat       nat       "by Punch"
    case_ "both symmetric"       fl-hb  symmetric symmetric "Can't reach"
    case_ "by its name"          fl-hb  forward   nat       "by Direct" name
    if [ -x "$BIN/flaq-relay" ]; then
        case_ "hidden by the relay" fl-hb nat symmetric "by Relay" relay
    fi
    [ "$FAILED" = 0 ] && echo "ok    privacy: in every case, Connect wrote down no server's address"
    return $FAILED
}

case "${1:-}" in
    up) up ;;
    down) down ;;
    run) run ;;
    # One case, left up to look into: one APP_NAMESPACE ROUTER_A ROUTER_B [relay]
    one) FAILED=0; case_ "$2" "$2" "$3" "$4" "by" "${5:-}"; echo "lab left up in $LAB" ;;
    *) sed -n '2,10p' "$0"; exit 2 ;;
esac
