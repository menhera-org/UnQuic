# UnQuic Encapsulation

UnQuic carries Ethernet frames between two Linux hosts over IPv6 UDP. Each
host gets a TAP device, and a frame written to one comes out of the other.
The daemon runs in user space, repairs lost packets and paces its sending
with BBRv3 congestion control.

It was written for routed IPv6 access lines such as NTT NGN: a 1500-byte
MTU, a few milliseconds of delay and some loss. On such a line a kernel
L2TPv3 tunnel must fragment every full-size frame, and UnQuic never
fragments. It works on any IPv6 path.

UnQuic borrows ideas from QUIC and is not QUIC, hence the name. It does
not encrypt, which is why it is called an encapsulation and not a VPN.
Read [Security](#security) before you deploy it.

## Features

- An ordinary layer-2 link. Bridge it, attach it to Open vSwitch or a
  macvlan, and run VLANs over it: two tags and an inner MTU up to 9000.
- Path-MTU discovery from 1280 to 9000 bytes on every lane.
- Several UDP lanes per peer, so that the receiving card spreads the load
  over its queues and cores.
- Repair of lost packets within a bounded frame lifetime.
- One static binary without runtime dependencies. It runs with or without
  systemd.
- Reloads and restarts that keep each TAP device, its addresses and its
  bridge membership.

## Requirements

- Linux 5.0 or later. The test suites run on 5.0, 6.8 and 7.0.
- An IPv6 path between the hosts. IPv4 is unsupported as an underlay.
- Root, or `CAP_NET_ADMIN`, `CAP_NET_RAW` and `CAP_NET_BIND_SERVICE`.
- To build from source: Rust 1.89 or later and a `*-unknown-linux-musl`
  target.

## Install

`sh packaging/build.sh` writes three kinds of release file to the
repository root, each for x86_64 and for aarch64. Use whichever suits the
host.

### Standalone binary with installer

On any distribution that runs systemd:

```sh
tar -xzf unquic-0.1.0-x86_64-unknown-linux-musl.tar.gz
sudo ./unquic --setup-systemd
```

The archive holds one file, the static binary. `unquic --notices` prints
its licence notices.

The installer copies the binary to `/usr/local/sbin/unquic` and writes
`/usr/local/lib/systemd/system/unquic.service`. If
`/etc/unquic/unquic.toml` is absent it installs a default one that
configures nothing. Then it enables and starts the service, which idles
until you edit that file and reload. Run the installer again to upgrade
the binary. It keeps an existing configuration and never restarts a
running daemon.

### DEB or RPM

```sh
sudo dpkg -i unquic_0.1.0-1_amd64.deb      # or _arm64
sudo rpm -i unquic-0.1.0-1.x86_64.rpm      # or .aarch64
```

A package installs `/usr/bin/unquic`, the unit and the same default
configuration. The DEB enables and starts the service. The RPM applies
the distribution's systemd preset, which on Fedora and its relatives
leaves a new service disabled until you run
`systemctl enable --now unquic`. An upgrade keeps your configuration and
leaves the running daemon alone. The packaged binary omits the
`--setup-systemd` installer.

### From source

```sh
cargo build --release --target x86_64-unknown-linux-musl --features bin
```

## Configure

Each session needs a cookie that both hosts share. Generate one:

```sh
unquic gen-uuid
```

Then edit `/etc/unquic/unquic.toml`. As installed, every line of it is a
comment, and the daemon starts on it without creating a TAP. This is a
complete file:

```toml
[[endpoints]]
name = "default"
listen_address = "::"
listen_port = 40000

[[peers]]
name = "site-b"
endpoint = "default"
host = "site-b.example.net"   # or an IPv6 literal
peer_port = 40000
tx_lanes = 4

[[sessions]]
name = "unquic0"              # also the TAP's name
peer = "site-b"
cookie = "<the uuid from gen-uuid>"
inner_mtu = 1500
queue_count = 4
```

The other host uses the same file with the first host's name and address
as its peer. Check a file before you use it:

```sh
unquic check-config /etc/unquic/unquic.toml
```

`queue_count` sets how many worker threads the session uses, and
`tx_lanes` how many UDP flows it sends on. Both default to one, which is
enough for light use; a host that carries a gigabit or more wants four of
each. [config-model.md](docs/config-model.md) describes every field, the DNS
resolver modes and the tuning switches.

The daemon also reads every `*.toml` file in
`/etc/unquic/unquic.toml.d/`, after the main file and in file-name order,
so each peer or session can have a file of its own.

UnQuic creates the TAP and sets its MTU and MAC address. Your network
manager brings it up, gives it addresses and adds it to a bridge.

## Run

With systemd:

```sh
sudo systemctl enable --now unquic
sudo systemctl reload unquic      # apply an edited configuration
```

Without systemd:

```sh
unquic run config.toml                               # foreground
unquic start /etc/unquic/unquic.toml /run/unquic.pid # daemon
unquic restart /run/unquic.pid                       # reload
unquic status /run/unquic.pid                        # report
```

`unquic start` exits 0 as soon as every TAP exists, so any init system can
wait for it. Readiness needs neither a reachable peer nor DNS.

A reload first has the binary check the edited file, then re-executes the
daemon on it. A session whose name and queue count are unchanged keeps
its TAP device. Every session reconnects, so forwarding pauses for the
length of a handshake.

`unquic status` reports the host, every worker, every peer, and every
session with its state and counters. Look there first when something is
wrong.

## Security

UnQuic provides no confidentiality and no authentication. Cookies and
connection tags travel in cleartext; they admit a session and reject
stale connections, and anyone on the path can read frames and inject
them.

Run it over a network you trust. Otherwise protect the traffic yourself,
with MACsec or WireGuard inside the tunnel or IPsec underneath it.

## Firewall

Each host listens on its configured port and sends from other ports,
chosen at run time, to the peer's configured port. Because replies go to
the configured port and never to the sender's source port, a stateful
firewall does not open the way by itself. Allow UDP from the peer's
address to the listen port.

## Performance

With four workers on each host, across a routed access path with a
1500-byte MTU:

- One direction alone carries 5.5–6.0 Gbit/s. With both directions loaded
  the better one carries 3–4 Gbit/s.
- Four TCP streams each way get 2–4 Gbit/s through the tunnel.
- Bulk traffic costs about half a core per Gbit/s. Traffic that arrives
  one frame at a time costs about twice that.

The kernel's TAP and UDP work accounts for most of that CPU.
[BENCH.md](docs/BENCH.md) has the figures and the method, and
[config-model.md](docs/config-model.md) explains how to size a small box.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| The service does not start | Run `unquic check-config`. Is the TAP name free? Does the daemon have its three capabilities? |
| The session never becomes active | The firewall rule above, the cookie on both hosts, and name resolution: the log says `peer ... lookup found no address` when a lookup fails |
| Loss rises with load while CPU is free | `socket_overflow` in the status report. Without `CAP_NET_ADMIN` the receive buffers stay small |
| One direction stops near 2 Gbit/s | The receiving card hashes UDP by address alone. `ethtool -N DEV rx-flow-hash udp6 sdfn` adds the ports |
| Light traffic uses a lot of CPU | `queue_count` and `tx_lanes` are larger than the load needs |
| The TAP drops frames | Someone shortened its `txqueuelen`. Restore the default: 64 entries lose frames |

[implementation-notes.md](docs/archive/implementation-notes.md#operational-checks)
lists more cases and names the counters to read for each.

## Use as a library

The crate is a library, and its default build depends on `libc` alone.
Four optional features add the rest:

| Feature | Adds |
| --- | --- |
| `dns` | Hostname resolution through `iphost` |
| `uuid-compat` | Conversions to and from the `uuid` crate |
| `bin` | The `unquic` daemon |
| `setup-systemd` | The `--setup-systemd` installer in the daemon |

## Develop

```sh
cargo test --target x86_64-unknown-linux-musl
cargo clippy --target x86_64-unknown-linux-musl --all-targets -- -D warnings
cargo fmt --all -- --check
```

Tests that create TAP devices and network namespaces are ignored by
default. Run them in a disposable container, or in a QEMU guest with
`tests/qemu-kernel.sh`. `tests/systemd.sh` exercises the unit under
systemd, and `tests/resolvers.sh` runs the DNS discovery modes against
radvd and dnsmasq.

## More documentation

| File | Contents |
| --- | --- |
| [config-model.md](docs/config-model.md) | Every configuration field and resolver mode |
| [BENCH.md](docs/BENCH.md) | Performance figures and how to reproduce them |
| [initial-design.md](docs/initial-design.md) | The protocol and daemon specification |
| [udp_load.md](docs/udp_load.md) | The load tool and the benchmark harnesses |
| [ROADMAP.md](docs/ROADMAP.md) | Status, open work, decisions and the rules for a change |

The long and dated documents are in [docs/archive](docs/archive):

| File | Contents |
| --- | --- |
| [implementation-notes.md](docs/archive/implementation-notes.md) | The implementation in detail: lifecycle, counters, MTU discovery, kernel fallbacks and the full troubleshooting table |
| [design-log.md](docs/archive/design-log.md) | The full design text with its dated amendments |
| [bench-log.md](docs/archive/bench-log.md) | Every measurement and experiment, by date |
| [roadmap-log.md](docs/archive/roadmap-log.md) | The dated checkpoints and the plan of each stage |
| [udp-load-notes.md](docs/archive/udp-load-notes.md) | Every option of the load tool and the harnesses |
| `2026110*-perf-audit.md` | Two early performance audits |

## License

Dual-licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- Mozilla Public License, Version 2.0 ([LICENSE-MPL](LICENSE-MPL))

at your option.

The BBR sampler and controller include code derived from the IETF draft
under the Revised BSD License; its notice is in [LICENSE-BBR](LICENSE-BBR).
