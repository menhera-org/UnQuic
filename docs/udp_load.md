# Load tool and test harnesses

The benchmarks in [BENCH.md](BENCH.md) use three programs from this
repository and three shell scripts that drive them.

| Program | Purpose |
| --- | --- |
| `examples/udp_load.rs` | Sends and receives numbered UDP datagrams on many flows and counts what arrived |
| `examples/path_relay.rs` | Emulates a path with delay and loss in user space |
| `examples/sweep_report.rs` | Merges the reports of a run into one record per point |

| Script | Purpose |
| --- | --- |
| `benches/tap_transport.sh` | Runs two daemons and the load on one host, in private namespaces |
| `benches/pair_side.sh` | Runs one daemon of a pair on a real host |
| `benches/pair_merge.sh` | Joins the two hosts' results for `sweep_report` |

None of them changes the host's networking outside its own namespaces,
apart from the two exceptions listed under
[Two hosts](#two-hosts-over-a-real-path). Run them only on paths you are
allowed to load. [archive/udp-load-notes.md](archive/udp-load-notes.md) has
every option and the reasoning behind the harness.

## The load tool

```sh
cargo build --release --target x86_64-unknown-linux-musl --example udp_load
```

```text
udp_load send|recv LOCAL_IP PEER_IP LOCAL_PORT PEER_PORT FLOWS PAYLOAD_BYTES SECONDS BITS_PER_FLOW RUN_ID SEGMENTS
```

Flow `j` adds `j` to both ports. One process serves up to 64 flows from one
thread, so pin it with `taskset`. A rate of 0 means no limit.

`SEGMENTS` sets how many datagrams a sender submits in one call, up to 64.
With 1 it sends ordinary UDP, one frame at a time. With more it uses
`UDP_SEGMENT`, which reaches a TAP as one super-frame, as TCP's
segmentation offload would. The tool fails when the kernel refuses the
offload, and never falls back silently.

The receiver checks each datagram's run ID, sequence number, length and
whole payload, and prints a JSON report:

| Field | Meaning |
| --- | --- |
| `unique` | Datagrams received once. Sender `sent` minus this is the loss |
| `duplicates`, `reordered` | Counted apart from loss. Reordering within 16 million sequence numbers is not loss |
| `too_old` | Datagrams outside that window. A nonzero count voids an exact loss figure |
| `invalid` | Corrupt, truncated or foreign datagrams |
| `wrong_run` | The part of `invalid` that belongs to another run, such as late packets of the previous point |
| `latency` | A histogram of one-way delay, from a send time carried in each payload of 22 bytes or more. Sender and receiver must share a clock |
| `bins` | Frames sent and received in each 100 ms, with the largest delay |

An acceptance run needs `invalid` and `too_old` at zero.

`sweep_report` reads a `ROOT/BUILD/COMBO/REPEAT/POINT` tree and gives each
point's delivered rate, missing share, CPU, and delay at p50, p99 and
p99.9. It marks a 100 ms bin as stalled when its largest delay exceeds
20 ms or three times the median bin's, and also reports loss outside
stalled bins. A host that freezes for tens of milliseconds otherwise shows
as loss in a light run.

## One host: `tap_transport.sh`

The script builds two namespaces with a TAP each, starts both daemons and
runs the load through them. One invocation can run several rates in turn
on the same daemons. Its settings are environment variables.

| Variable | Default | Meaning |
| --- | --- | --- |
| `UDP_LOAD` | unset | Absolute path of the load tool. Unset, the script uses iperf3 |
| `BITRATE` | | Bits per second for each flow, one value a point. 16 flows at `1312500000` offer 21 Gbit/s each way |
| `SEGMENTS` | 64 | As for the load tool |
| `WORKERS` | 4 | 2, 4, 8 or 16. Sets queues, lanes and the default CPU layout |
| `TX_LANES` | `WORKERS` | Lanes for each peer |
| `GENERATOR_PROCESSES` | 1 | 1, 2, 4 or 8 load processes a direction. One sender of single frames stops near 2.5 Gbit/s |
| `VLAN_DEPTH` | 0 | 0, 1 or 2 VLAN tags on the inner frames |
| `INNER_BRIDGE` | 0 | 1 puts the generator behind a veth and a bridge, as a real host's LAN would be |
| `IPERF_PROTOCOL` | `udp` | `tcp` runs iperf3 TCP streams both ways |
| `REVERSE_PORT_OFFSET` | 0 | Moves the reverse flows to other ports. Without it both directions of a flow share a TAP queue, and TCP rows show reordering the daemon did not cause |
| `TAP_TXQUEUELEN` | 10000 | Queue length of the test TAPs |
| `DAEMON_TOML` | unset | Text placed at the start of both configurations, such as a `[daemon]` table |
| `DAEMON_LEFT_CPUS`, `DAEMON_RIGHT_CPUS` | by `WORKERS` | CPUs for each daemon. Check the host's topology before you trust a default |

The outer path is loopback unless `OUTER_ROUTED=1`, which puts the daemons
in separate namespaces joined through a router. These variables shape that
path:

| Variable | Meaning |
| --- | --- |
| `OUTER_PAYLOAD_LIMIT` | UDP payload the path carries, 1232–8952 |
| `OUTER_DELAY_US` | One-way delay. 2250 gives a 4.5 ms round trip, 3750 gives 7.5 ms |
| `OUTER_LOSS_PERMILLE` | Random loss. 10 is 1% |
| `OUTER_LOSS_BURST` | Mean length of a loss burst, with the same mean loss |
| `OUTER_REORDER_PERMILLE` | Share of datagrams that skip the delay |
| `OUTER_RATE_MBIT`, `OUTER_QUEUE_PACKETS` | A bottleneck and its queue |
| `COMPETING_TCP` | 1 runs a TCP stream through the same bottleneck |
| `KERNEL_TUNNEL=vxlan` | Runs a kernel VXLAN tunnel in the daemons' place, as a baseline |
| `OUTER_RELAY` | Absolute path of `path_relay`, which then emulates the path |
| `OUTER_RELAY_CPUS` | Four CPUs for the relay's threads. They spin, so give them idle cores |
| `OUTER_SUBIF` | `vlan`, `macvlan` or `l3`: puts the daemon behind a sub-interface or a routing namespace |

By default netem emulates the path, and its work runs inside the sending
daemon's system calls and on whichever core delivers the datagram. That
charges the daemons for the path. With `OUTER_RELAY` the relay's own CPUs
carry it, as the interrupt cores of a network card would. The relay offers
delay and independent loss only; the other impairments need netem.

Without `OUTER_ROUTED=1` the impairments act on loopback and can drop
whole GSO aggregates, which measures something else. Compare a lossy run
only with a zero-loss run on the same topology.

Each point directory holds the load reports and three snapshots: `before`,
`sent` when the senders exit, and `after` when the receivers do. Use `sent`
for CPU and `after` for drops. A snapshot records thread CPU, memory,
socket and IPv6 counters, qdisc drops and the relay's totals. Read the
relay's `overflow` first: it counts datagrams the test bed lost before the
relay saw them.

## Two hosts over a real path

Start `pair_side.sh` as root on both hosts with the same settings and the
same `START`:

```sh
unshare -m --propagation private sh pair_side.sh left /abs/unquic /abs/udp_load /abs/out \
    LOCAL_IPV6 PEER_IPV6 START
```

The other host runs `right` with the addresses swapped. `START` is the
epoch second at which both sides begin the first point; ten seconds ahead
is enough. Each later point begins `DURATION + 10` seconds after the last.
The hosts need no connection besides the path under test, and clocks that
agree within a fraction of a second.

The settings are `WORKERS`, `FLOWS`, `DURATION`, `BITRATE`, `SEGMENTS`,
`VLAN_DEPTH`, `GENERATOR_PROCESSES`, `DAEMON_TOML`, `OUTER_PAYLOAD_LIMIT`,
`PORT` (40100), `TAP_TXQUEUELEN` (500), `TX_LANES`, and the CPU lists
`DAEMON_CPUS`, `GENERATOR_CPUS` and `RECEIVER_CPUS`. `BITRATE_LEFT` or
`BITRATE_RIGHT` gives one side a rate list of its own.
`IPERF_PROTOCOL=tcp` runs iperf3 through the tunnel.
`KERNEL_TUNNEL=l2tp` replaces the daemon with a kernel L2TPv3 tunnel as a
baseline; it needs `SEGMENTS=1`.

The script changes the host in two ways, both undone when it exits:

- The daemon's TAP appears in the host's namespace for the moment before
  the script moves it into a private one.
- With `OUTER_UDP_GRO=1` it turns on `gro` and `rx-udp-gro-forwarding` on
  the device that routes to the peer, and restores what it found.

`sh benches/pair_merge.sh LEFT_OUT RIGHT_OUT RUN` copies both sides into
one tree for `sweep_report`. Rates then cover about half a second more
than the senders ran, so they read a few percent low on short points. The
missing shares are exact.

The output directory keeps each side's addresses and device names. Publish
the report, which has none, and keep the directory private.

## Checks

```sh
cargo test --release --target x86_64-unknown-linux-musl --example udp_load
cargo test --release --target x86_64-unknown-linux-musl --example path_relay
```

The first checks the argument bounds, pacing, the duplicate window and the
receive path. Its ignored tests need a disposable container with iproute2,
`/dev/net/tun` and network capabilities. The second checks the relay's
loss rate, delay and ordering on loopback.
