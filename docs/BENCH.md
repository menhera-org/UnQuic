# UnQuic performance

This page gives the daemon's throughput and CPU cost as measured up to
December 2026. Each figure comes from a dated entry in
[bench-log.md](archive/bench-log.md), which also records the experiments that
failed. The raw rows are in [benches/](../benches/).

Two runs of one build differ by several percent, and by up to 0.5 Gbit/s
on TCP, so treat a small difference as noise. The test hosts are shared
virtual machines and containers.

## Method

### Load

`examples/udp_load.rs` sends UDP through the tunnel and counts what
arrives. `iperf3` supplies TCP. UDP is offered in two forms, because they
cost very different amounts of CPU:

- A *train* is 44 segments handed to the TAP in one piece. TCP
  segmentation offload and a card's receive coalescing produce trains.
- A *single frame* reaches the TAP alone.

### Test beds

| Bed | Description | Used for |
| --- | --- | --- |
| Local | Two daemons in one container, joined by a veth pair or by a user-space relay that adds delay and loss | Regressions, CPU comparisons, lossy paths |
| Real path | Two hosts across a routed IPv6 access network with a 1500-byte MTU and a 7–9 ms round trip. Each host reaches its card through a macvlan | Every figure marked "real path" |
| Kernel suites | Linux 6.8 and 7.0 in containers, Linux 5.0 in QEMU | Correctness |

Unless a row says otherwise, both directions carry load at once and a
rate is for one direction. CPU is the time of the daemon's own threads,
as a share of one core.

### Reproducing a run

`benches/tap_transport.sh` runs one point on the local bed.
`benches/pair_side.sh` runs one side of a two-host point.
[benches/udp_load.md](udp_load.md) documents the load tool.

## Throughput

| Case | Delivered |
| --- | --- |
| Local, sixteen workers a daemon, 21 Gbit/s offered | 20.1–20.7 Gbit/s each way in all five 60 s runs, on 8–10 cores a daemon |
| Real path, four workers, one direction alone, 6–7 Gbit/s offered | 5.5–6.0 Gbit/s |
| Real path, four workers, 4 Gbit/s offered each way | 3.2–3.7 Gbit/s one way and 1.9–2.5 the other |
| Real path, four TCP streams each way | 1.9–3.8 Gbit/s one way and 2.4–3.7 the other |
| Real path, one TCP stream each way | 2.3–2.4 Gbit/s |
| Real path, single frames, 2 Gbit/s offered each way | 1.9 Gbit/s each way |
| Local with 1% loss and 4.5–7.5 ms of delay, four workers, 6 Gbit/s offered | 5.1–5.9 Gbit/s each way |
| 64-byte frames, eight to sixteen workers | 12–14 million frames a second each way |

The path itself limits the weaker direction of the real path: plain UDP
without a tunnel gets at most 4.3 Gbit/s there.

### Against kernel L2TPv3

A static L2TPv3 pseudowire has to fragment full-size frames. On the same
real path it delivered 1.5–1.6 Gbit/s one way. The other way it delivered
nothing above 1 Gbit/s offered, because fragments carry no ports and the
receiving card put them all on one queue. With 3 Gbit/s offered the
daemon delivered 3.0 and 2.9.

### Against direct TCP

Across the lossy direction of the real path, one TCP stream without the
tunnel got 0.40 Gbit/s and four got 1.60. Through the tunnel one stream
got 2.3 Gbit/s and four got 2.8–3.0.

## CPU cost

These are the real path's figures with four workers a daemon. The first
number is the left host's daemon and the second the right's.

| Load each way | Daemon CPU |
| --- | --- |
| Trains, 2 Gbit/s | 128–134%, 88–100% |
| Trains, 4 Gbit/s offered, 3.4 and 2.2 delivered | 198–215%, 149–162% |
| Single frames, 1 Gbit/s | 111–117%, 94–104% |
| Single frames, 2 Gbit/s | 180–188%, 168–183% |

Trains therefore cost about half a core per Gbit/s, and single frames
about twice that.

### Where the time goes

Most of it is kernel time. Stack samples on the real path put 64–74% of
a daemon's CPU in the kernel for single frames and 78–86% for trains,
in TAP reads and writes and in UDP sends and receives. UDP sends alone
take 23–58%.

Much of the send cost belongs to the path. A plain UDP sender on the
same hosts, with no daemon, spends 29–50% of a core to send 2 Gbit/s,
which is about two thirds of what the daemon's sends cost there. The
daemon's own code takes the rest in small pieces, none above 7%.

### What lowers it

- Use fewer queues and lanes. For the same light load, four queues and
  four lanes cost up to two thirds more than two and two.
- Leave `fold_lanes` on. It closes the lanes a light session does not
  need and saves 8–18% on the real path.
- Leave `busy_hold_us` at 1000. A busy worker then gathers larger
  batches, which saves 17–22% on single frames and adds 0.7–0.9 ms of
  delay.
- Turn on receive coalescing for forwarded UDP on the card
  (`rx-udp-gro-forwarding`). On the test bed it cut the receive cost to
  about a third. Raising `gro_flush_timeout` and `napi_defer_hard_irqs`
  halved it again on the real hosts.

### Small boxes

No low-power four-core machine was available. As a stand-in, each worker
on the local bed was held to 0.4 of a fast core. Trains then passed
2.9 Gbit/s each way without loss, and single frames passed 1 Gbit/s. At
1.5 Gbit/s of single frames the TAP queues dropped 0.4–0.8%. A real card
costs more per packet than the local bed does, so a real box will carry
less.

## Loss

The real path loses 0.01–0.08% of plain UDP, and repair covers that.
After repair, trains at 2 Gbit/s each way arrive with 0.0–0.3% of their
frames missing. Single frames at 1–2 Gbit/s lose 0.2–3%, nearly all of
it dropped at the sender's TAP queue before the daemon reads it.

On the local bed with 1% random loss, four workers deliver 5.1–5.9 of
6 Gbit/s offered.

At 5% random loss less than a tenth of the offered load gets through.
`loss_threshold_permille = 100` raises that to about 0.45 Gbit/s.
Forward error correction was considered and left out, since loss on a
shared line usually signals congestion and hiding it would be wrong.

An outage longer than a frame's lifetime loses the frames in flight. A
frame lives four round trips, and at least 20 ms and at most 100 ms. One
gateway on the real path stops forwarding for 0.17 s at a time, and
every session across it loses a burst then, as plain UDP does.

## Two hours of steady load

On December 3 two daemon pairs each ran for an hour across the real path
without a restart: one carried bulk traffic and one single frames, each
alternating 0.5 and 1 Gbit/s each way in five-minute steps.

| Traffic | Offered each way | Missing | Daemon CPU, of a core |
| --- | --- | --- | --- |
| Bulk | 0.5 Gbit/s | 0.1–1.0% | 27–40% |
| Bulk | 1 Gbit/s | 0.4–1.2%, one step at 3.4% | 50–67% |
| Single frames | 0.5 Gbit/s | 0.4–1.5% | 59–86% |
| Single frames | 1 Gbit/s | 0.2–2.1% | 99–125% |

The last steps matched the first in delivery, loss and CPU. Every session
stayed active on its first connection, and no receive socket overflowed.
A daemon's resident memory rose from 246.4 to 248.4 MB over the hour of
bulk traffic and by 0.4 MB over the hour of single frames. The losses
include the path's own and its gateway's known stalls, which these runs
did not filter out. The rows are in
[soak-real-path-dec3.txt](../benches/soak-real-path-dec3.txt).

## Changes that were measured and rejected

| Change | Result |
| --- | --- |
| `stripe_flows` on | One flow reaches 2.2–2.8 Gbit/s against 1.2–2.7, with many frames out of order. TCP gains nothing |
| TAP `txqueuelen` of 64 | The TAP drops 20–54% of single frames, and TCP halves in one direction |
| `tx_hold_us = 200` | Neither delivery nor CPU changes, because workers already hold their turns |
| `loss_threshold_permille = 100` by default | Nothing changes where receive buffers are full size. It helps only where they cannot be raised |
| `turn_hold_us` above 300 | CPU falls, and frames are lost at 1 Gbit/s |

## Not yet measured

- A real low-power four-core box.
- Offload frames and partial checksums on network cards other than the
  two in the real hosts.
- The 20 Gbit/s rate between two machines. It was reached inside one
  container.
- Runs longer than an hour a daemon pair, and loads above 1 Gbit/s held
  for longer than a minute.
