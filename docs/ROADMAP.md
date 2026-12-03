# UnQuic roadmap

Every planned feature of the first release is built and tested. The work
that remains is measurement on hardware the project does not have, and CPU
cost on small machines.

[initial-design.md](initial-design.md) is the specification, and this file
never overrides it. [roadmap-log.md](archive/roadmap-log.md) keeps the dated
checkpoints and the plan of each stage.

## Stages

| Stage | Contents | State |
| --- | --- | --- |
| 1 | Sockets, TAP devices, wire codec, handshake, configuration, workers, daemon | Complete |
| 2 | Batched transport: segmentation offload, packing, many lanes | Complete |
| 3 | Loss recovery, path-MTU discovery, BBRv3 and pacing | Complete |
| 4 | Restart and reload, systemd, status report, bridges and VLANs | Complete, November 12 |
| 5 | Measured optimisation | Closed, November 27 |
| 6 | Protocol freeze: wire and handshake vectors, acceptance profiles | Done, November 27 |

The kernel test suites pass on Linux 5.0, 6.8 and 7.0.

## Acceptance

The design sets these targets in sections 14.2 and 16. Their profiles were
frozen on November 27. [BENCH.md](BENCH.md) has the figures.

| Target | Result |
| --- | --- |
| 20 Gbit/s each way between two daemons on one host | Met with sixteen workers a daemon, by one or two percent |
| 5 Gbit/s each way over a link with 4.5–7.5 ms of delay and 1% loss | Met with four workers on a controlled link |
| 5 Gbit/s each way over a real access path | Met in one direction at 5.5–6.0 Gbit/s. The other direction carries 2.5–2.9, and plain UDP without the daemon gets 4.3 there with 4% lost |
| 1.5 times the kernel's L2TPv3 tunnel on the same path | Met |
| The row for 5% loss | Unmet. It would need forward error correction, which is not built |

## Open work

In the order it matters:

1. CPU on small machines. Target boxes include four slow cores, and bulk
   traffic costs about half a fast core per Gbit/s. Three quarters of that
   is kernel time in the UDP and TAP calls. A stand-in that holds each
   thread to 0.4 of a fast core carries 2.9 Gbit/s each way of bulk traffic
   and 1 Gbit/s of single frames. The box itself is unmeasured because none
   was at hand.
2. Sending through a card that cannot segment UDP. The kernel then handles
   every datagram alone, which is four fifths of the sending cost on such a
   host. A send path that bypasses the kernel's would remove it, and that
   is a design decision nobody has made.
3. A host pair that carries 5 Gbit/s in both directions. The real path
   used so far is below that rate in one direction for any traffic.
4. A new session's first load on a path with random loss. Startup can end
   below the offered rate, and the climb from there has cost 5–39% of the
   first ten seconds in some runs.
5. Loss on a path with a round trip well under a millisecond. One lost
   datagram is then more than 2% of what is in flight, and the daemon
   delivers three quarters of its offer or less.
6. Small frames at overload. Eight workers lose 13–25% of 64-byte frames at
   a rate their total CPU could carry, because the TAP's hash fills two
   workers.
7. The 256 MiB default of `memory_limit`. It admits eight workers for one
   session; sixteen need about 420 MiB.
8. Runs longer than an hour. Two one-hour runs at 0.5 and 1 Gbit/s each way
   held steady on December 3.

Items 1 and 3 wait for hardware and stay documented as open.

## Decisions

Each default below was chosen on a measurement.
[roadmap-log.md](archive/roadmap-log.md) and [bench-log.md](archive/bench-log.md) record
the figures.

| Question | Decision | Date |
| --- | --- | --- |
| Forward error correction | Not built. The real path loses 0.01–0.08%, and recovered loss would hide congestion on a shared line | December 1 |
| A short TAP transmit queue | No. Sixty-four entries drop 20–54% of single frames | December 1 |
| `tx_hold_us` | Stays 0. At 200 it changes nothing now that workers hold their turns | December 1 |
| `loss_threshold_permille` | Stays 20. A value of 100 helps only where receive buffers cannot be raised | December 1 |
| `turn_hold_us` and `busy_hold_us` | 300 and 1000. CPU wins over delay once a worker is busy | November 27 |
| `fold_lanes` | On. A light session costs 8–18% less CPU on the real path | November 27 |
| `stripe_flows` | Off. A striped flow arrives with a fifth to a half of its frames out of order | November 27 |
| Privileges | The unit runs the daemon as root with three capabilities and `NoNewPrivileges=yes` | November 27 |
| `offload_frames` and `rotate_lanes` | On | November 20 |
| `balance_flows` and `control_lane` | On, together. The pair beats hash lanes wherever it was measured | November 13 |
| DNS discovery by RA and DHCPv6 | Tested against radvd and dnsmasq (`tests/resolvers.sh`). Beside systemd-networkd, `dhcpv6` needs that daemon's own DHCPv6 client off | December 3 |
| Sending ACKs from the receiving worker | Rejected on measurement | November 9 |

## Rules for every change

- The library depends on `libc` alone. The crates behind the `dns`,
  `uuid-compat` and `bin` features are the only exceptions. Write a helper
  in-tree before you add a dependency.
- Production code does not panic: no unchecked indexing or arithmetic, no
  `unwrap` and no `expect`. A failure must never cost a published TAP.
- Hot paths take no locks and allocate nothing. Protocol transitions take
  the time as an argument and make no system calls.
- The transport core reads no ordinary files or environment variables and
  writes no diagnostics.
- eBPF is excluded, because a production host may refuse to load it. So are
  an async runtime, an IPv4 underlay, encryption and wall-clock values on
  the wire.
- Integers on the wire are big-endian and encoded explicitly. Never cast a
  struct to bytes.
- A TAP survives transport failures and restarts, and only an explicit
  instruction removes it. When someone renames it, the daemon follows the
  device and leaves the new name alone.
- Readiness means every configured TAP exists, and waits for nothing else.
- Receive admission checks the cookie, the wire format and the protocol
  state, whatever address the packet came from. Transmit destinations come
  from the configuration or the resolver alone.
- A frame and its repairs stay on the lane first chosen for them.
- Every public item has a doc comment, and every `unsafe` block has a
  `// SAFETY:` comment above it.
- A new branch, parser, state machine or table gets a unit test that fails
  when it breaks. Kernel behaviour gets an ignored test that runs in a
  container.
- Measure before you claim a performance gain. Figures from one machine go
  in `docs/archive/bench-log.md`. Host names, addresses and anything else that locates a
  test host stay out of the repository.
- Before you finish a change, run:

  ```sh
  cargo test --target x86_64-unknown-linux-musl
  cargo clippy --target x86_64-unknown-linux-musl --all-targets -- -D warnings
  cargo fmt --all -- --check
  ```

  Then run the ignored tests in a disposable container that has
  `/dev/net/tun`, `CAP_SYS_ADMIN`, `CAP_NET_ADMIN` and `CAP_NET_RAW`.
