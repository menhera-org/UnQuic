#!/bin/sh
# Runs the daemon's `ra`, `dhcpv6` and `ipv6` resolver modes against radvd and
# dnsmasq in a disposable Incus container, with systemd-networkd managing the
# daemon's side of the link.
#
#   IMAGE=<incus image with systemd-networkd and iproute2> \
#   ROUTER_ROOT=<gzipped tar of an Alpine root file system with radvd and dnsmasq> \
#       sh tests/resolvers.sh <unquic binary>
#
# `docker export` of a container made from such an Alpine image writes the tar.
# The router programs run from it through its own loader, so the container
# needs no network to install them. INCUS_INIT_ARGS adds arguments to
# `incus init`. The container gets /dev/net/tun and no network; it is deleted
# on exit, on failure too.
#
# Inside it a veth pair joins the daemon to a network namespace that holds
# the router: radvd advertises one DNS server, a stateless DHCPv6 server
# names another, and each answers the peer's name with an address of its own,
# where a second daemon listens. A session that becomes active proves the
# whole chain, and the DNS servers' logs say which one was asked.
# Prints PASS, or FAIL and the first failed check.
set -eu
[ $# -eq 1 ] && [ -n "${IMAGE:-}" ] && [ -n "${ROUTER_ROOT:-}" ] || {
    echo "usage: IMAGE=<incus image> ROUTER_ROOT=<alpine root .tar.gz> sh $0 <unquic binary>" >&2
    exit 2
}
name=unquic-resolvers-$$
# shellcheck disable=SC2086 # INCUS_INIT_ARGS is a list of arguments.
incus init "$IMAGE" "$name" ${INCUS_INIT_ARGS:-} > /dev/null
cleanup() { incus delete -f "$name" > /dev/null 2>&1 || :; }
trap cleanup 0
trap 'exit 1' HUP INT TERM
incus config device add "$name" tun unix-char path=/dev/net/tun > /dev/null
incus start "$name" > /dev/null 2>&1
i=0
until incus exec "$name" -- systemctl is-system-running 2> /dev/null | grep -Eq 'running|degraded'; do
    sleep 1
    i=$((i + 1))
    [ "$i" -lt 90 ] || {
        echo "FAIL: systemd did not come up in the container"
        exit 1
    }
done
incus -q file push --mode 0755 "$1" "$name/usr/local/bin/unquic"
incus -q file push "$ROUTER_ROOT" "$name/root/router.tgz"
incus exec "$name" -- sh -s << 'IN'
set -eu
R=/router
LOG=$R/var/log
fail() {
    echo "FAIL: $*"
    tail -n 5 /root/l.log 2> /dev/null || :
    exit 1
}
mkdir "$R"
tar -xzf /root/router.tgz -C "$R" 2> /dev/null || :
[ -x "$R/usr/sbin/radvd" ] && [ -x "$R/usr/sbin/dnsmasq" ] || fail "ROUTER_ROOT has no radvd or dnsmasq"
mkdir -p "$LOG"
# `ip netns exec` and `ip -n` remount /sys, which an unprivileged container
# refuses, so every command for the router's namespace enters it by nsenter.
ip netns add rt
ip link add up0 type veth peer name rt0 netns rt
ns() { nsenter --net=/run/netns/rt "$@"; }
# rt PROGRAM ARGUMENT...: a program of the router's root, through its loader.
rt() {
    p=$1
    shift
    ns "$R/lib/ld-musl-$(uname -m).so.1" --library-path "$R/lib:$R/usr/lib" "$R/usr/sbin/$p" "$@"
}
ns ip link set lo up
ns ip link set rt0 up
# ::1 the router, ::a and ::d the DNS servers, ::aa and ::dd their answers.
for a in 1 a d aa dd; do ns ip addr add "fd00:53::$a/64" dev rt0 nodad; done
ns sysctl -q -w net.ipv6.conf.all.forwarding=1
cat > "$R/radvd.conf" << 'EOF'
interface rt0 {
    AdvSendAdvert on;
    MinRtrAdvInterval 3;
    MaxRtrAdvInterval 4;
    AdvOtherConfigFlag on;
    prefix fd00:53::/64 { };
    RDNSS fd00:53::a { };
};
EOF
rt radvd -n -C "$R/radvd.conf" -p /run/radvd.pid -m logfile -l "$LOG/radvd.log" &
rt dnsmasq -k --conf-file=/dev/null --user=root --pid-file= --no-resolv --no-hosts \
    --listen-address=fd00:53::a --bind-interfaces --address=/peer.test/fd00:53::aa \
    --log-queries --log-facility="$LOG/dns-a.log" &
rt dnsmasq -k --conf-file=/dev/null --user=root --pid-file= --no-resolv --no-hosts \
    --listen-address=fd00:53::d --bind-interfaces --address=/peer.test/fd00:53::dd \
    --leasefile-ro --dhcp-range=fd00:53::,static --dhcp-option='option6:dns-server,[fd00:53::d]' \
    --log-queries --log-dhcp --log-facility="$LOG/dns-d.log" &
# network LINES: networkd manages the daemon's side of the link with LINES.
network() {
    printf '[Match]\nName=up0\n[Network]\nIPv6AcceptRA=yes\nAddress=fd00:53::100/64\n%s\n' "$1" \
        > /etc/systemd/network/10-up0.network
    systemctl restart systemd-networkd
    ip link set up0 down
    ip link set up0 up
    sleep 4
}
cookie=00112233-4455-4677-8899-aabbccddee01
# config NAME HOST [RESOLVER MODE]: one endpoint, peer and session.
config() {
    printf "[[endpoints]]\nname = 'rx'\nlisten_address = '::'\nlisten_port = 40000\n"
    printf "[[peers]]\nname = 'peer'\nendpoint = 'rx'\nhost = '%s'\npeer_port = 40000\nrefresh_seconds = 2\n" "$2"
    [ $# -lt 3 ] || printf "[peers.resolver]\nmode = '%s'\ninterface = 'up0'\n" "$3"
    printf "[[sessions]]\nname = '%s'\npeer = 'peer'\ncookie = '%s'\ninner_mtu = 1500\n" "$1" "$cookie"
}
config uqr fd00:53::100 > /root/r.toml
ns unquic start /root/r.toml /run/r.pid > /root/r.log 2>&1 || fail "the peer daemon did not start"
asked() { grep -c 'query\[AAAA\] peer.test' "$LOG/dns-$1.log" || :; }
# run MODE SECONDS: starts the daemon with that resolver and waits that long
# for its session; leaves `state`, and the queries each DNS server got.
run() {
    : > "$LOG/dns-a.log"
    : > "$LOG/dns-d.log"
    config uql peer.test "$1" > /root/l.toml
    unquic start /root/l.toml /run/l.pid > /root/l.log 2>&1 || fail "$1: start failed"
    i=0
    state=none
    while [ "$i" -lt $(($2 * 2)) ]; do
        state=$(unquic status /run/l.pid 2> /dev/null |
            sed -n 's/^unquic: session uql SessionStatus { state: \([A-Za-z]*\).*/\1/p')
        [ "$state" != Active ] || break
        sleep 0.5
        i=$((i + 1))
    done
    a=$(asked a)
    d=$(asked d)
    missed=$(grep -c 'lookup found no address' /root/l.log || :)
    kill "$(cat /run/l.pid)"
    sleep 1
    unquic remove-tap uql > /dev/null 2>&1 || :
}

# networkd accepts advertisements and runs no DHCPv6 client of its own.
network "$(printf 'DHCP=no\n[IPv6AcceptRA]\nDHCPv6Client=no')"
run ra 20
[ "$state" = Active ] && [ "$a" -ge 1 ] && [ "$d" = 0 ] || fail "ra: state $state, queries $a and $d"
run dhcpv6 20
[ "$state" = Active ] && [ "$a" = 0 ] && [ "$d" -ge 1 ] || fail "dhcpv6: state $state, queries $a and $d"
# With both on offer, the combined mode takes the DHCPv6 server's.
run ipv6 20
[ "$state" = Active ] && [ "$a" = 0 ] && [ "$d" -ge 1 ] || fail "ipv6: state $state, queries $a and $d"

# networkd's own DHCPv6 client takes the replies on port 546: the daemon's
# lookup finds nothing and says so once, and `ra` is unaffected.
network "$(printf 'DHCP=ipv6\n[IPv6AcceptRA]\nDHCPv6Client=always')"
run dhcpv6 12
[ "$state" != Active ] && [ "$d" = 0 ] || fail "dhcpv6 beside networkd's client: state $state, queries $d"
[ "$missed" = 1 ] || fail "dhcpv6 beside networkd's client logged $missed failures, wanted 1"
run ra 20
[ "$state" = Active ] && [ "$a" -ge 1 ] || fail "ra beside networkd's client: state $state, queries $a"

# Without a router the daemon still starts at once and reports the failure once.
for p in $(pgrep -f "$R/usr/sbin"); do kill "$p"; done
sleep 2
run ra 12
[ "$state" != Active ] && [ "$a" = 0 ] || fail "no router: state $state, queries $a"
[ "$missed" = 1 ] || fail "no router: logged $missed failures, wanted 1"
echo "PASS ($(rt radvd --version 2>&1 | head -n 1), $(rt dnsmasq --version | head -n 1 | cut -d' ' -f1-3))"
IN
