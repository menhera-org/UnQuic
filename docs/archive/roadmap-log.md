# UnQuic roadmap log

This is the roadmap as it stood on December 3, with every dated checkpoint,
decision and stage plan. [ROADMAP.md](../ROADMAP.md) has the current status and
the open work.

This file told a coding agent what to build next, in what order, and how to
prove each step works. [initial-design.md](../initial-design.md) is the
specification; this file never overrides it. Where this file names a section,
read that section before writing code. Keep the "Current status" paragraph in
section 15 of the design and the "Implementation status" section of
[implementation-notes.md](implementation-notes.md) true after every step.

## December 1 checkpoint

Five decisions listed as open under the November 12 checkpoint are
closed, on measurements across the real path with the final build
([bench-log.md](bench-log.md#five-open-decisions-on-the-real-path-december-1-closed)).
None of them would raise throughput there.

- Forward error correction (decision 1) is not built. The path loses
  0.01–0.08% of plain UDP outside two points that look like bursts, which
  repair packets do not cover, and recovered loss would hide congestion on
  a shared line. The 5% loss row stays unmet.
- The daemon sets no short TAP transmit queue (decision 2). With the busy
  hold, 64 entries drop 20–54% of single frames at 1 and 2 Gbit/s each way
  and halve TCP in one direction. implementation-notes.md no longer recommends 64.
- `daemon.tx_hold_us` stays 0 (decision 4). At 200 it changes neither
  delivery nor CPU now that workers hold their turns.
- Frames keep waiting in the sender behind a reader that only reads
  (decision 10). It needs eight workers a daemon and was not run on the
  real path.
- `daemon.loss_threshold_permille` stays 20 (decision 11). At 100 it
  changes nothing where receive buffers are full size; 100 remains the
  setting for hosts that cannot raise them.

## November 27 checkpoint

CPU for single frames. Frames that reach the TAP one at a time cost
32,800 cycles per frame carried each way where trains cost 8,900, nearly
all of it kernel calls made for about four frames each.
`daemon.turn_hold_us`, 300 by default, lets a worker that drained its
inputs and took in little wait up to that long before it polls again. At
200 it cuts a daemon's CPU 15–30% on single frames at 0.5 to 2 Gbit/s each
way across the real path, and 300 takes 4–8% more off, for 0.1 ms of delay
per 100 µs of hold; trains cost the same. In that sweep holds of 400 µs
and more saved more CPU and, with 1% loss on the path, lost more frames at
1 Gbit/s (2.8% against 1.9%); the busy hold below was measured against
that. Its first form held a worker whose
socket read had come back full and lost 6–22% of the frames in 5 of 16
points at 1.5–2 Gbit/s; the landed form does not hold then
([bench-log.md](bench-log.md#larger-worker-turns-for-single-frames-november-27-landed),
[the sweep](bench-log.md#what-is-left-of-a-daemons-cpu-november-27)).

The daemon's remaining features, all with tests:

- Reload. SIGHUP, SIGUSR2, `unquic restart` and the unit's `ExecReload=`
  re-execute the daemon on the file as it is now, after the successor
  binary has accepted it with `unquic check-config`. The new image adopts
  the TAP queues of sessions whose name and queue count are unchanged,
  closes the rest and creates what is new. Every session reconnects, so
  this preserves an unrelated session's device and not its transport
  state; design section 12 says so.
- Status. SIGUSR1 now reports the host line, every worker, every session
  with its state, totals and lanes, and every peer, by their configured
  names. A daemon with a PID file also writes the report beside it, and
  `unquic status <pid-file>` asks for one and prints it.
- The `feedback_delay_ns` gauge reports the ACK delay behind the latest
  round-trip sample. Resolver diagnostics name the peer, not its index.
- Wire vectors for the three optional extensions: DATA flags 1, 2 and 4
  and a HELLO advertising all three (`tests/vectors/wire-v1`).
- Host lines in the report: CPU model, clock and allowed CPUs, the
  kernel's socket-buffer ceilings, and for each underlay device its
  driver, MTU, channels, poll settings and offloads.
- Privileges. The printed unit runs the daemon as root with
  `CAP_NET_ADMIN`, `CAP_NET_RAW` and `CAP_NET_BIND_SERVICE` only and with
  `NoNewPrivileges=yes` (design section 12; reversible).
- systemd's notification socket and descriptor store, spoken without a
  library. The daemon stores every TAP queue with the manager, so the
  queues stay attached across a crash and across `systemctl restart`, and
  the next start adopts them. `tests/systemd.sh` runs the whole unit under
  systemd 255 in a container: links, ordering, privileges, a crash, a
  reload, a resizing restart and a clean stop.
- Packages. `packaging/build.sh` builds a DEB and an RPM with the static
  binary and the unit it prints for the installed paths. The DEB passes
  `tests/systemd.sh`; the RPM installs, verifies and runs in Rocky Linux 9.
- Path-MTU black holes from ACK and loss feedback (`pmtu::BlackHole`):
  full datagrams lost while small ones arrive restart discovery after
  about ten frames, where timed confirmation needed three seconds or more.
- Linux 5.0, the minimum kernel. All kernel tests (131 that morning, 132
  with the lane test added in the evening, 133 with the queue-count test
  on virtio cards) pass on Linux 5.0.0
  in an emulated machine (`tests/qemu-kernel.sh`). Getting there found one
  fault in the daemon: that kernel answers a GSO send above the device MTU
  with `EINVAL`, and the daemon took it for a kernel without GSO and sent
  one datagram a call from then on. It now tries the same datagrams
  plainly first and keeps GSO when they are too big as well. The tests
  learned which interfaces that kernel lacks (io_uring, `TUNGETDEVNETNS`,
  UDP segmentation on a TAP) and check the fallbacks there; implementation-notes.md
  lists them.
- Handshake state-machine vectors (`tests/vectors/handshake-v1`): six
  transcripts fix every effect and state of the exchange, simultaneous
  starts, repeats and losses, expiry, replacement and inactivity.
- The device line of the report names the header fields the card hashes
  UDP by (`udp6_hash`), which is what decides whether lanes spread over
  receive queues, and the packets each receive queue has counted
  (`rx_queue_packets`), which shows whether they did. Which queue one flow
  lands on stays out: the kernel records that only for connected UDP
  sockets.
- New frames leave a transmit lane whose path has failed its baseline for
  the next data lane whose path has not, and return when a baseline probe
  is answered. Path-MTU discovery already probes every lane, so it serves
  as the per-lane liveness check; session liveness stays the connection's
  (design section 5.3). Before this such a lane's flows stood still while
  the session stayed active. A kernel test drops everything one lane
  sends and watches its flow cross on the other data lane within seconds
  and return when the filter is gone.
- One pace for padded path-MTU probes across all workers, an atomic time
  before which none is sent, in place of the static slot each worker had.
  A worker probing alone no longer waits out the other workers' slots.
- Lane folding (`daemon.fold_lanes`, on by default; design section 8). A
  session with two or more data lanes closes those its load does not need
  after five quiet seconds and opens the next when an open lane's worker
  is busy seven tenths of its time, a lane falls behind or a frame expires
  on one. Opening or closing a lane moves that lane's flows only.
  On the relay bed a folded session costs 25–41% less CPU at 0.25 Gbit/s
  each way of single frames, 17–23% less at 0.5 and 9–17% less on trains
  at 2 Gbit/s. Across the real path, where the daemons often kept two
  lanes, it saves 8–10% at 0.5 Gbit/s of single frames and up to 18% on
  trains at 1 Gbit/s
  ([bench-log.md](bench-log.md#folding-a-light-session-onto-one-data-lane-november-27-landed)).
  A load that doubles while a session is on one lane is the cost: the
  slower real host dropped 0.1–0.3 s of single frames at its TAP queue in
  three such steps of five. Steps from two lanes, and steps of trains,
  lost nothing more than without folding.
- A longer hold for a busy worker (`daemon.busy_hold_us`, 1000 by
  default). A worker awake a twentieth of its time or more holds its small
  turns 1000 µs in place of `turn_hold_us`, until it is awake less than a
  fiftieth. On the relay bed that takes 22–30% off a daemon at 0.25 to
  1 Gbit/s each way of single frames for 0.7–0.9 ms more one-way delay and
  the same loss; with 1% loss on the path it saves as much and at 1 Gbit/s
  may lose two tenths of a percent more of the frames
  ([bench-log.md](bench-log.md#a-longer-hold-while-a-worker-is-busy-november-27-landed)).
  Across the real path it takes 21–22% off at 0.5 Gbit/s each way, 17–18%
  at 1, and about 10% off the CPU per delivered Gbit/s of four TCP streams
  each way.
- The host report's per-queue receive counts are read from a real driver.
  The Linux 5.0 guest of `tests/qemu-kernel.sh` now has two virtio cards
  joined back to back, and a kernel test brings them up and watches
  `rx_queue_packets` of one grow with what the other sends.
- The resolver discovery modes are tested end to end (November 30). A
  kernel test puts a router, a DHCPv6 server and a DNS server of its own
  on one end of a veth pair and the daemon on the other; with `ra`,
  `dhcpv6` and `ipv6`, fed by either source, the daemon finds the DNS
  server and asks it for its peer's address. On the real hosts only
  `system` can work: their advertisements carry no resolver option and
  the host's own DHCPv6 client takes the replies (implementation-notes.md). A lookup
  that finds no address is now logged once.

What is left is mostly the kernel's, and under this design that is the
floor. The daemon is a user-space process between a TAP and UDP sockets,
with no eBPF and no kernel bypass, so every frame costs one pass through
the kernel's TAP read, UDP send, UDP receive and TAP write. Those calls
already carry as many frames each as the kernel allows: GSO on the
sockets, segmentation offload on the TAP in both directions, ring reads,
and turns held until there is a batch. The final build was sampled again
on November 30, four times at each load
([rows](../../benches/stack-samples-nov27.txt)): the kernel has 66–69% of a
daemon's CPU time on single frames with two workers, 57–63% with four
workers at 1 Gbit/s each way, and 65–74% on trains. With four workers
the daemon's own share has risen to 37–43%, because the busy hold removed
kernel calls and left its own work. On the real path, sampled the same
day on both hosts four times at each load, the kernel is larger: 64–74% of a daemon on
single frames at 1 Gbit/s each way and 78–86% on trains at 2. UDP sends
alone are 23–36% and 44–58% there, where the relay bed has them at
8–13%. The hosts reach their cards through a macvlan in bridge mode
behind a container that routes, and most of that cost is the path's: a
plain UDP sender on the same hosts and route, with no daemon, spends 50%
of a core on the left host and 29% on the right to send 2 Gbit/s in
44-segment batches, where the daemon's sends take 76% and 43%
([rows](../../benches/stack-samples-nov27.txt)). Two thirds of the daemon's
send time there is what any sender pays on that path. Why the path
charges the sender so much was not traced inside the kernel. The sends already go out as GSO batches, and the
daemon's own code is 14–36% there with no item above 6%. That work is spread thin: the
worker loop itself 7%, copying frames 5%, flow keys 4%, the checksum of
coalesced writes 3%, and nothing else above 2.5%. The 2% under `memcmp`
is the header comparison that decides whether two frames may share one
TAP write and a flow comparison beside it, a dozen short ranges a frame;
it is of the same kind and size as the flow-key change. Doing those
comparisons in line, without the C library's call, was built and measured
on November 30 and changed nothing (52–57% of a core against 51–58% at
0.5 Gbit/s each way of single frames, 83–90% against 86–93% at 1), so it
is not in. The two of those that
looked cheaper to do another way, the flow-key comparison and the
checksum loop, were rewritten and measured on November 27 and moved
nothing. The list below is what else was tried; the changes that
survived the real path are in, and nothing measured since moves a daemon
by more than the rounds differ
([bench-log.md](bench-log.md#where-a-daemons-cpu-time-goes-sampled-november-27)).
Sampled without `perf` (`examples/stack_sample.rs`), a daemon spends 70–77%
of its CPU time inside system calls, under trains as under single frames:
TAP writes 28–41%, UDP sends 14–22%, TAP reads 9–17%, socket reads 2–7%,
sleeps and polls 4–7%. Its own code is the other 23–30%, spread thin: the
worker loop 4%, copies 2%, and nothing else above 2%. The phase counts of
that morning had put the kernel at four fifths and more, by counting the
daemon's work around each call as the call's. These things were measured
to find more ([bench-log.md](bench-log.md#what-is-left-of-a-daemons-cpu-november-27)):

- The TAP writer hashed every frame it looked at for more of one flow,
  2.6% of the CPU time on single frames. It now compares the flow keys.
  The gain is inside the rounds' spread.
- A checksum loop over eight bytes a step is as fast as the loop over
  pairs, which the compiler vectorizes. Not kept.
- A path's delay no longer costs the sender: 65–67% of a core with a
  7.5 ms round trip against 64–65% without, where November 20 measured
  95% against 65–67%.
- An idle daemon uses 0.03% of a core.
- Single-frame TAP writes batched through the io_uring ring save 4–6% on
  the relay bed and cost 3–5% on the real path, where the cards'
  coalescing leaves a tenth of the frames written alone. Not kept; the
  patch is in `benches/`.
- Half of all TAP read requests come back empty, 2% of a daemon on single
  frames. Sizing the batches closer, half again what the last read
  brought in place of twice, was built and measured on November 30: the
  same CPU on single frames (45–49% of a core against 46–50% at
  0.5 Gbit/s each way, 75–76% against 74–77% at 1) and a little more on
  trains (67–69% against 64–68% at 2 Gbit/s)
  ([rows](../../benches/turn-hold-light-load-four-workers-nov27.txt)). Not kept.
- The turn hold counts a worker's own reads as input and not the frames
  other workers hand it. Counting those too changes nothing: 42–43% of a
  core against 42% at 0.25 Gbit/s each way of single frames, 89–91%
  against 85–90% at 1, and 73–74% against 72–77% on trains at 2 Gbit/s,
  with the same delay and loss
  ([rows](../../benches/turn-hold-light-load-four-workers-nov27.txt)). Not kept.
- Workers and lanes beyond what the load needs cost the most: four queues
  and four lanes use two thirds more CPU than two and two on 0.5 Gbit/s
  each way of single frames. The defaults are one and one, and
  config-model.md now says how to size them.

Found by the kernel suites this day:

- A failed lane starved the lane its flows moved to. The lane failover
  test failed about one run in eight on Linux 6.8: a frame waited for a
  send grant past its 100 ms lifetime on the new lane, once the first
  frame after the failover and once the twenty-first. The failed lane's
  last packets were never answered, so they kept the path's probe timeout
  expiring, and after three unanswered expiries a path stops every
  ordinary grant until a probe is answered. A lane's owner now writes its
  flight off the moment the lane fails and ends the path's silence as an
  answered probe would, since the silence was that lane's. One strict run
  in fifteen still lost a single frame in the middle of a burst, and that
  one is the test host: on a path of a fraction of a millisecond a frame
  lives 20 ms, and this host stalls for 10–50 ms every five seconds. The
  test therefore allows two late frames in each burst of fifty and prints
  the count. In 24 runs after that, 71 bursts of 72 lost nothing and one
  lost one frame.
- The kernel suites are sensitive to a busy machine. Run side by side on
  one host on November 27 they failed one or two tests a run, a different
  one each time: a reconnect that took more than thirty seconds, a
  handover wait of two seconds. Run one at a time, each suite passed all
  133 tests with that build (134 since the resolver discovery test), on Linux 6.8, 7.0 and 5.0.0.
- The reload test's missing PID file was the harness. A container that is
  still booting empties `/tmp`, where the test keeps its PID file and the
  daemon's log, so a test started in the first seconds found both gone
  and looked as if the daemon had exited. Started after the container
  reports that it runs, the test passed twelve times of twelve where it
  had failed seven of twelve. The test now keeps the daemon's log and
  prints it on a failure, and the daemon removes its status file before
  its PID file, where the same test had once found the status file left
  behind.

Outside this repository:

1. The real path has outages, and they are the right side's gateway.
   Plain UDP without the daemon lost 1.1 s of every one of sixteen flows
   in a 300 s run right to left, and nothing in a 60 s run before it.
   Echoes sent ten times a second from both endpoints place it: in each
   event the right endpoint's own gateway answers 150–190 ms late, twice
   about 0.4 s apart, to the right endpoint beside it and to the left
   endpoint across the carrier's network at the same instants, while the
   left gateway and the hop behind it answer as usual and no echo is lost.
   It stops forwarding for about 0.17 s at a time and releases what it
   held, and each event costs every flow about 0.04 s of its datagrams at
   0.5 Gbit/s. It does this loaded or idle, on a schedule that repeats
   every half hour: 21 events at fixed seconds in the 1,600 s of the half
   hour that were watched, and a pass made to test the schedule met all
   seven events it predicted
   ([bench-log.md](bench-log.md#larger-worker-turns-for-single-frames-november-27-landed)).
   An earlier reading of this entry blamed the receiving machine, from a
   test that could not tell the two ends apart. The gateway's own logs
   are the next place to look, and that is its owner's to do. Through the
   daemon an event shows as a
   stall in both directions at once, with or without the hold, at any
   rate: 6 of 20 points without the hold and 4 of 20 with it lost more
   than 2.1% of their frames on November 27, most of them this way. Both
   senders' windows fill within 40 ms, because data and acknowledgements
   are held in both directions, and the daemon resumes when the
   path does. Read real-path results with that in mind: compare arms only
   inside one batch, and count such points before anything else. Earlier
   real-path entries that report a few percent lost in one 10 s point may
   have met the same thing.
2. Four slow cores are measured only by a stand-in, and the real thing
   needs such a box. With every daemon thread held to 0.4 of a fast core
   ([bench-log.md](bench-log.md#four-slow-cores-a-stand-in-november-27)), four
   workers carry 2.9 Gbit/s each way of trains without loss and 1 Gbit/s
   each way of single frames, and reach their limit at 1.5 Gbit/s of
   single frames with under 1% lost. That is on the relay bed's virtual
   links. Across the real path a daemon costs 39–46% of a fast core per
   Gbit/s to send trains and 15–19% to receive them, against 40% for both
   on the bed, so the same limit sits near 2.7 Gbit/s each way there, less
   whatever the card's receive work takes outside the daemon's threads.
   Light loads of single frames are the costly end on such a box:
   0.25 Gbit/s each way took two fifths of its four cores with four
   queues and lanes on the build before folding and the busy hold.
   The final build takes 36–45% of a fast core for that on the stand-in, a
   quarter of the box. Single frames at 0.5 Gbit/s cost a third less there
   and trains at 1 and 2 Gbit/s a sixth to a quarter less. The box itself
   is still unmeasured: none was at hand.

Decided on measurement, November 27:

- `stripe_flows` stays off by default. Both real hosts now have the
  buffers and the CPUs for four workers, so it was measured there
  ([bench-log.md](bench-log.md#one-flow-striped-across-the-real-path-november-27)).
  One flow of UDP trains that a lane cannot carry delivers 2.2–2.8 Gbit/s
  striped against 1.2–2.7, with a fifth to a half of its frames out of
  sequence and half again to twice the CPU. One flow of single frames and
  one TCP stream gain nothing. The design's bar was frames reordered near
  zero, and striping misses it. It remains for a tunnel whose one UDP flow
  must exceed a lane and whose receiver takes the frames out of order.

Decided on November 27 under the instruction to finish without stopping
for decisions. Each is one line to change:

- The acceptance profiles and the competitive margin of 1.5-fold are
  frozen from the profiles that were measured (design sections 14.2 and
  16).
- CPU wins over delay once a worker is busy. `turn_hold_us` stays 300 for
  a quiet worker and `busy_hold_us`, 1000, takes over when a worker is
  awake a twentieth of its time: about a quarter less CPU at 0.25 to
  1 Gbit/s each way of single frames for 0.7–0.9 ms more one-way delay.
  `tx_hold_us` stays off.
- The unit runs the daemon as root with three capabilities and
  `NoNewPrivileges=yes`.

## November 26 checkpoint

The two real-path hosts changed since the checkpoint below: the capped
host's receive sockets now reach 16 MiB, and both hosts attach to their
machines' network cards by macvlan
([bench-log.md](bench-log.md#the-real-path-after-the-hosts-changes-november-26)).

- Left to right, four workers deliver 5.49 Gbit/s at 6 offered across
  the real path, with the sender's busiest worker at 89% and its
  controller never short of window, and 4.5–4.7 at 5 offered while the
  other direction is loaded too. The gate's rate is met in the
  direction where only the daemon's own cores limit it.
- Right to left the daemon delivers 1.9 Gbit/s alone and 1.4–1.7 beside
  the other direction, and plain UDP without the daemon does no better:
  2.0 Gbit/s cleanly, 2.3–2.7 with a fifth to half lost. The receiving
  machine's card hashes UDP by addresses alone, so every lane lands on
  one receive queue. The same 4 Gbit/s split over two destination
  addresses arrives whole. This is a setting of that machine
  (`rx-flow-hash` with ports); implementation-notes.md's operational checks now name
  it.

Three sender changes landed from this work
([bench-log.md](bench-log.md#three-sender-changes-from-the-delay-and-real-path-work-november-25-and-26-landed)):

- A loss pass that follows an ACK stops below the largest acknowledged
  packet. It used to visit everything in flight and kept a sender's
  workers turning on any path with delay: 6–20% of a daemon's CPU.
- A pacing claim made late keeps its schedule, up to half its interval.
  Workers that now sleep between ACKs lost that time before.
- A probe sent while no data waits is application-limited. An idle
  session's liveness probes used to end Startup three seconds after the
  handshake, so every first load climbed from a few Mbit/s: a loaded
  direction lost 5–9% of its first ten seconds, a 16 Mbit/s flow beside
  it 42–95%, and twelve lanes on four workers never climbed at all.

Later on November 26 that card was set to hash UDP by ports, and the
direction rose from 1.9 to 2.5–2.9 Gbit/s; the path itself gives about
4.3 of plain UDP that way, with 4% lost at 4
([bench-log.md](bench-log.md#the-real-path-with-udp-hashed-by-ports-and-where-its-cpu-goes-november-26)).

A static kernel L2TPv3 pseudowire with IPv6 fragmentation was measured
on the same path as the plain alternative
([bench-log.md](bench-log.md#a-kernel-l2tpv3-pseudowire-with-ipv6-fragmentation-on-the-same-path-november-26)).
It delivers everything at 0.5 Gbit/s each way, is sender-bound at
1.5–1.6 one way, and collapses the other way: 37–78% at 1 offered and
nothing at 2, once lost fragments fill the reassembly store. The daemon
delivers 3.0 and 2.9 at 3 offered there. Fed single frames, the daemon
uses 1.7–1.9 times the pseudowire's visible CPU; fed the trains its TAP
accepts, half to two thirds of it.

TCP through the tunnel on that path
([bench-log.md](bench-log.md#tcp-through-the-tunnel-across-the-real-path-november-26)):
one iperf3 stream each way gets 2.3–2.4 Gbit/s, four 2.8–3.0 and sixteen
2.5–3.1, both directions at once. Toward the direction that loses
datagrams that is more than TCP gets without a tunnel (0.40 with one
stream, 1.60 with four), because the streams see the losses repaired.
Sixteen streams retransmit ten to twenty times as much as four for no
more delivery, which is unexamined.

Open, ahead of the list below:

1. CPU per delivered bit. Target boxes include four slow cores of the
   N5105 class, and the real-path runs spend 46% of a fast core per
   Gbit/s to send and 31% to receive. Three quarters of that is kernel
   time in `sendmmsg`, the socket read and the TAP calls, a datagram at
   a time, and plain UDP costs the same there: it needs a card that
   segments and coalesces UDP, or a host setting that lets the test
   hosts' cards do it. The daemon's own share is about 1,900 cycles a
   datagram to send and 1,300 to receive on a 7 ms path, and that is the
   part to cut here: the cold state behind every ACK first (item 3 of
   the list below). One target's card (`mlx4`) cannot segment UDP, and
   its daemon may sit behind VLAN or macvlan sub-interfaces or behind a
   container that routes to it. On the test bed those shapes cost the
   daemon nothing extra to send, and 35–50% more CPU to receive unless
   `rx-udp-gro-forwarding` is on for the card
   ([bench-log.md](bench-log.md#daemons-behind-sub-interfaces-and-a-routing-container-november-26)).
   What that card costs per datagram sent has to be measured on the box.
   With the switch on for both real-path hosts' cards, receiving costs
   22.5% and 28–29% of a core per Gbit/s where it cost 30% and 31%, and
   four workers carry 5.99 Gbit/s one way at 7 offered
   ([bench-log.md](bench-log.md#the-real-path-with-coalesced-udp-forwarded-by-the-cards-november-26)).
   The received trains were 13.8 and 3.8 datagrams long where 44 are
   sent. With the cards' `gro_flush_timeout` and `napi_defer_hard_irqs`
   set they are 32–34, and receiving costs 15–19% of a core per Gbit/s,
   for 0.6–0.9 ms more round trip on a quiet path. Sending, at 46% of a
   core per Gbit/s on one host, is now three quarters of the cost, and
   four fifths of it is the kernel segmenting and transmitting each
   datagram at a card that cannot segment UDP. That part is outside the
   daemon as it is built: it needs such a card, or a send path that
   bypasses the kernel's, which is a design decision. One of the two
   hosts has a card of the target's `mlx4` family: sending from it costs
   39% of a fast core per Gbit/s, 2.2 µs a datagram in `sendmmsg`
   whatever the train length, and receiving on it 15–18%, so such a box
   needs 2.8 fast cores for 5 Gbit/s each way. Four slow cores are
   unmeasured.
2. A new session's first load on a path with random loss. Startup can end
   on that loss below the offered rate, and the climb from there costs
   several percent of the first point in some runs (5% in one of two at
   1% loss, 39% in one earlier run).

## November 25 checkpoint

Real-path tests now run beside development. `benches/pair_side.sh` runs
one daemon of a pair on each of two real hosts, and
`benches/pair_merge.sh` lays their results out for `sweep_report`
([benches/udp_load.md](udp-load-notes.md)). Host names, addresses and
anything else that locates a test host stay out of this repository.

The first runs cross a real path of the target network between two
shared container hosts
([bench-log.md](bench-log.md#across-a-real-access-path-november-25)). The path
has an MTU of 1500, a round trip of 7.0–8.2 ms and loses 0.01–0.02% of
its datagrams.

- One way, toward the host with 16 MiB receive sockets, four workers
  deliver 4.0 Gbit/s with nothing missing and 3.6–4.7 at 5 offered, and
  eight workers deliver 5.46. The path carries the gate's rate. The
  sending host's kernel path to its bridge takes most of its workers'
  time.
- The other way the daemon stays at 1.1–1.5 Gbit/s, because that host's
  receive sockets are capped at 416 KiB and it cannot raise them from
  inside its container.

One change landed on the way: offload-frame planes follow the frame
slots under an allowance that loss halves
([bench-log.md](bench-log.md#what-a-paths-delay-costs-the-sender-and-offload-planes-for-it-november-20-to-25-landed)).
It came out of measuring delay and loss apart on the relay bed: a 7.5 ms
round trip alone costs a sender 28–45% more CPU than no delay.

Still open, in the order they now matter:

1. The test hosts. The gate's 5 Gbit/s each way needs a host pair whose
   receive buffers can be raised and whose path to the line does not run
   on the daemon's cores. Raising the capped host's buffer limit is a
   setting of the machine it runs on.
2. Loss on a path of well under a millisecond: a lost datagram is then
   more than 2% of what is in flight, every loss ends a loss round, and
   the daemon delivers three quarters of its offer or less with idle
   workers.
3. The cold state behind every ACK on a path with delay: 585 cycles per
   acknowledged packet against 130 without delay, and 520 against 220 to
   apply its pieces.
4. A receive lane's 128 slots, which bound offload frames under loss.
5. The lists of the checkpoints below.

## November 20 checkpoint

`daemon.offload_frames` and `daemon.rotate_lanes` are on by default
(decisions 8 and 9). The user's instruction of November 19 was to reach
the targets without stopping for decisions, so both were taken on their
measurements; either switch set to false restores the old behaviour.

What the two change, each against the old defaults on one binary
([bench-log.md](bench-log.md#offload-frames-and-lane-rotation-on-by-default-november-20-landed)):

- Four workers, the size of the target boxes, carry 10 Gbit/s each way on
  loopback where they carried 6.5–7, and use 18% less CPU below
  saturation. One worker used to saturate with a quarter of the cores idle
  ([bench-log.md](bench-log.md#four-workers-with-lane-rotation-and-offload-frames-november-20)).
- CPU per delivered bit falls 12.6% on the full-size efficiency point and
  13.4% on the lossy one, in six rounds of six each, with no more loss.
- Small frames: sixteen flows of 64-byte frames at 40 Mbit/s each arrive
  complete on eight workers at 43% of the CPU, where a fifth to a quarter
  was lost, and unlimited they deliver 12–13 M frames/s where they
  delivered 3–4. A small frame costs 0.44–0.57 cores per million frames/s
  where it cost 1.6–2.0.
- Sixteen workers gain 13% at 26 Gbit/s offered each way, and on the lossy
  path at 6 Gbit/s offered deliver 5.65–5.80 Gbit/s each way on 9% less
  CPU. TCP through the tunnel gains; one flow of individual frames and the
  decision workload do not move.

Later that day the lossy path got a test bed that does not run on the
daemons' cores
([bench-log.md](bench-log.md#the-lossy-path-through-a-relay-november-20-landed)).
The netem bed charged the path to the sending worker's system call, and
it dropped datagrams in runs at a veth ring that no counter showed: with
four workers 0.6% on top of the configured 1%. A relay in user space
(`examples/path_relay.rs`, `OUTER_RELAY` in the harness) applies the
delay and the loss on four CPUs of its own.

- Four workers deliver more than 5 Gbit/s each way in ten 60 s runs of
  ten at 6 Gbit/s offered, 1% loss and default settings: 5.11–5.56 at
  7.5 ms and 5.51–5.91 at 4.5 ms, on 306–329% of four cores. The netem
  bed showed about 3.
- Two workers deliver 2.5–2.7 Gbit/s each way there, up from 1.8–2.1,
  since worker 0 takes the peer's data lane in a two-worker session
  ([bench-log.md](bench-log.md#two-workers-the-peers-data-lane-goes-to-worker-0-november-20-landed)).
  On loopback they now carry 5 Gbit/s each way with a fifth of a core
  to spare.

The relay result is the second gate's rate with the gate's delay, loss
and number of cores. Two things separate it from the gate: the receive
softirq of the last hop runs on the relay's CPUs, and the line is
emulated. Both need the box.

Still open, in the order they now matter:

1. The transmit side under loss. At 1% loss a frame costs the
   transmitting worker about four times the user-space work it costs on
   a clean path, and that worker is what stops two and four workers on
   the lossy path. Profile it on the relay bed first.
2. The list of the November 19 checkpoint below, with its items 2 and 4
   further along than it says. The four-core gate over a lossy access
   line still needs the box.

## November 19 checkpoint

The local gate's rate was reached for the first time. With sixteen
workers per daemon the loopback check delivers 20.1–20.7 Gbit/s of inner
UDP payload each way at 21 Gbit/s offered in five of five 60-second runs
with `offload_frames`, and 19.9–20.5 without it in four runs of five, where
`d30cf96` delivered 12.8–17.8 / 10.3–13.4 Gbit/s
([bench-log.md](bench-log.md#one-report-per-ack-november-19-landed)). Nothing
changed on the wire. Three changes landed:

- **One report per ACK.** A lane applied an ACK in passes of 64 packets,
  and each pass was a round trip with the controller owner before the
  next could start. A lane at 1 Gbit/s needs more than 1,500 of them a
  second; with workers that sleep between events it got fewer, its ACKs
  merged and fell further behind, and every lane stopped near 1 Gbit/s
  while round-trip samples still read 0.1 ms. A lane now settles the
  whole ACK itself and sends the controller one summary. Alone this
  lifts the sixteen-worker check from about 29 to 33.5 Gbit/s in total,
  four workers past saturation by 5.6% and the decision workload at 5G
  by 4–8%, and it costs nothing on the efficiency points.
- **A control ceiling that follows received traffic**, as design section
  9 specified: 4 MiB/s plus a thirty-second of the outer bytes received.
  At 20 Gbit/s each way ACKs take about 4 MiB/s, so the fixed ceiling sat
  exactly at the gate.
- **A reader that transmits nothing.** With at least six other data
  lanes a TAP reader places no new flow on its own lane. The reader then
  reads what is offered, and the check goes from 33.5 to 40.5 Gbit/s in
  total. Four workers are unaffected. It changes where frames wait when
  the lanes are held back, which shows on the lossy path as more frames
  expired and less delay; that trade is decision 10 below.

A fourth came out of the lossy path later that day. **A frame budget
that follows the memory limit:** a session kept 8192 retained transmit
frames however much memory it was allowed, and on a 7.5 ms path at
5.5 Gbit/s the frames in flight used most of each owner's share. Startup
now takes two or four times as many where `memory_limit` pays for them.
It is item 2 of the list below.

How the cause was found is in
[bench-log.md](bench-log.md#sixteen-workers-at-the-gate-point-november-19): the
receive sockets, the control ceiling, BBR's window and wake-up latency
each looked like the limit and none was. A histogram of the time from a
packet's send to the release of its inflight charge showed two thirds of
the bytes waiting 2–10 ms inside the sender.

The rate is reached with a margin of one or two percent, which is also how
much this host varies: a set on an earlier build read 18.0–19.9 Gbit/s in
one direction without `offload_frames`. Each daemon keeps eight to ten of
its sixteen cores busy. `rotate_lanes` adds about 15% of ceiling at
26 Gbit/s offered each way (46.8–47.6 Gbit/s in total against 37.9–42.8)
and evens the directions, which bears on decision 9. A spin-before-sleep
option and a rotation that gives the reader the peer's empty lane were
measured on the way and not kept: neither adds anything once an ACK costs
one report.

Still open, in the order they now matter:

1. The acceptance profile of design section 14.2 has to be frozen by the
   user: hardware, core budget, flow count and frame mix. The runs above
   are one profile on one host. A first comparison of the kind that
   section asks for now exists: on the same routed test path a kernel
   VXLAN tunnel stops near 5 Gbit/s each way where sixteen workers carry
   10, it loses 7–22% of its frames on the lossy path at 5.5–6 Gbit/s
   where the daemon loses 0.3–9%, and it costs about half the CPU per
   bit below its ceiling
   ([bench-log.md](bench-log.md#against-a-kernel-vxlan-tunnel-on-the-same-test-bed-november-19)).
   L2TPv3, WireGuard and SoftEther, and the margin that counts as large,
   are still to do.
2. The 5 Gbit/s gate over a lossy 4.5–7.5 ms path. In a first look
   sixteen workers deliver 5.0–5.3 Gbit/s each way at 5.5 offered with 1%
   loss, with no worker above 57% of a core
   ([bench-log.md](bench-log.md#the-lossy-path-at-55-gbits-offered-november-19-first-look)).
   A trace then named what the sender loses there
   ([bench-log.md](bench-log.md#what-the-lossy-path-loses-at-55-gbits-november-19-traced)):
   bursts of loss on one lane when a receiving worker stalls for a few
   milliseconds and this container's 416 KiB socket overflows, which BBR
   reads as congestion; a frame quota that the frames in flight had mostly
   used up; BBR's wait before it probes after the warm-up point; and
   ProbeRTT. The quota is fixed: a session's retained transmit frames now
   follow `memory_limit`, 8192 times one, two or four, and at 7.5 ms that
   takes a third off the missing frames
   ([bench-log.md](bench-log.md#frame-slots-that-follow-the-memory-limit-november-19-landed)).
   The bursts yield to `loss_threshold_permille = 100`, which stays off by
   default (decision 11). With both, sixteen workers lose 0.2–2.9% of
   their frames at 6 Gbit/s offered and deliver 5.7–5.9 Gbit/s each way,
   and 6.1–6.3 at 6.5 offered. Without the threshold they deliver 5.4–5.8
   at 6 offered. In 60 s runs at 6 offered, five per arm on each delay,
   all twenty default runs deliver more than 5 Gbit/s each way, and with
   the threshold and offload frames every run delivers 5.75 or more
   ([bench-log.md](bench-log.md#sixty-second-runs-on-the-lossy-path-november-20)).
   What the gate still lacks is the box: four workers deliver
   about 2.5 Gbit/s per direction on the decision workload at 5G offered,
   CPU-bound at 96–98% of every core, and one flow stays near 1.0–1.4
   Gbit/s on one worker (2.0–2.2 with `stripe_flows`). With GSO traffic
   four workers deliver about 3 Gbit/s each way on the routed path against
   about 7 on loopback, because the emulated router runs on the daemons'
   cores: a send costs 9,400 cycles per datagram there and 1,400 on
   loopback. Routed runs with four workers are therefore a floor, and the
   four-core gate needs the box
   ([bench-log.md](bench-log.md#four-workers-on-the-lossy-path-and-what-the-routed-test-bed-costs-november-19)).
3. The per-frame budget for a four-core box (design section 13.1). A
   profile of November 19 reads about 4,200 cycles per frame event
   against 2,200–3,150, down from 5,200–5,500 three days earlier; about
   2,200 of them are sends, receives and TAP reads and writes, which the
   test bed inflates and only the box can settle
   ([bench-log.md](bench-log.md#the-per-frame-cost-on-november-19)).
   Balance matters as much as cycles there: with `rotate_lanes` and
   `offload_frames` four workers carry 10 Gbit/s each way on loopback,
   against 6.5–7 by default, and use 18% less CPU below saturation.
   Both are off by default and both now carry a recommendation to turn
   them on (decisions 8 and 9)
   ([bench-log.md](bench-log.md#four-workers-with-lane-rotation-and-offload-frames-november-20)).
4. The small-frame rows and the overload plateau were remeasured on
   November 19. On the decision workload every 5 Gbit/s total is above
   its 2 Gbit/s total, and the rows deliver 16–84% more than on
   November 12
   ([bench-log.md](bench-log.md#the-decision-workload-on-the-current-build-november-19)).
   Small frames cost 1.6–1.9 cores per million frames/s where they cost
   1.85–2.24, and sixteen workers deliver 7.5–8.5 / 5.6–6.4 M 64-byte
   frames/s unlimited
   ([bench-log.md](bench-log.md#small-frame-rows-on-the-current-build-november-19)).
   Still open there: eight workers lose 13–25% of 64-byte frames at an
   offer their total CPU could carry, with some workers at 96–97% of a
   core and the daemon at 60–65% of its eight. Untagged UDP stays on its
   reader's lane, and tun's hash fills two workers while three transmit
   nothing; spreading those flows through the balanced table was measured
   and rejected, because the handoff costs more than the balance returns
   wherever CPU is short.

## November 15 checkpoint

Per-frame cost on the full-size efficiency point fell about 12% in two
days: a split profile puts each daemon at about 5,800 and 5,500 busy
cycles per frame event, against about 6,600 and 6,000 at d0a4c5e and
7,000 on November 13. What landed, each against its stated bar:
announcing abandoned frames with FRAME_ABANDON, which cut frames lost on
the lossy path several-fold; deadlines through `epoll_pwait2` with the
worker timer slack at 1 ns (−1.5%); in-order ACKs kept as a prefix in
frame coverage (−3.8%); and partial checksums on ordinary frames (−2.5%,
decision 9, a new optional handshake feature on by default). Transmit
socket buffers are forced to 2 MiB and the TAP queue to at least 1000
where `CAP_NET_ADMIN` allows. Rejected: receive without the reassembly
copy, the same ACK prefix for receive coverage, and freeing unmapped
frames without a cleanup pass. Offload frames stay off (decision 8): on
the lossy path they still lose a little more than ordinary frames.

Of the remaining 5,800 cycles, about 3,250 are syscalls in this
container: outer `sendmmsg` with software segmentation (about 1,500
cycles per datagram at 17 segments per GSO message), TAP writes and
reads, `recvmmsg`, and the per-turn polls and eventfd wakes of an
offer-limited point, which run about 5.6 frame events per turn. The
userspace rest has no part above about 300 cycles, the largest being the
reassembly copy. Differences near 1% are now about as large as the
point's A/A noise. The kernel figures need an R86S-class box with real
NICs to confirm.

Later on November 15 the user chose sender bookkeeping. Measurement
ruled out both planned restructures (per-packet records cost about 20
cycles; per-frame state is already cached because frame slots are reused
LIFO), so the work moved to the small-frame point, where per-frame
bookkeeping is a larger share, and to skipping whole stages: retained,
fully acknowledged frames are now freed in the ACK pass (−2.8% there),
and TAP super-frames expand in runs of segments (−1.9%). The small-frame
point now costs each daemon about 2,150 and 2,000 busy cycles per frame
event. Without GSO the full-size point costs about 19,400, almost all of
it per-frame syscalls (one TAP read, send and write per frame).

In the evening, single-flow striping (decision 7) was completed behind
`daemon.stripe_flows`, off by default: sender tag insertion, flow
selection from admission refusals, and lane rotation. It misses its bar
on the lossy single-flow target. The design's 5 ms hold cap and 256-frame
window cannot keep order through repairs on a 7.5 ms path, and the stripe
writer saturates on the worker that also reads the TAP. Receive slots
were halved in size and doubled in number in the same storage, which
ended reassembly refusals on the lossy point and cut its loss, at a cost
on the clean full-size point that later sets could not tell from noise.

November 16: striping came good on the single-flow target. The writer
skips a gap as soon as every lane has passed it, batches its TAP writes
through an outbox, and writes late repairs instead of dropping them.
One flow at 7.5 ms with 0.5–1% loss now gets 2.0–2.2 Gbit/s in both
directions against 0.8–1.2 unstriped; the rotation now keeps the
reading worker out of the flow's transmit work.

The same day the loss on lossy paths found its cause. About 1% of
frames expired in the sender on a 4.5 ms path with 1% random loss, not
for want of repairs but because BBR's short-term bound held the pacing
rate at the offered load: the queue check behind `tolerate_random_loss`
compared a round's largest RTT sample with min_rtt and tripped on host
jitter in 88% of lossy rounds. Judged by the round's smallest sample,
less the receiver's ACK hold, that path loses 0.01–0.05% of its frames,
a competing TCP flow keeps its share, and the full-size point does not
move.

Per-frame cost work resumed with the budget's ACK line. A lane now
acknowledges after 64 packets instead of sixteen (or 1 ms, as before),
and ACKs due together for a session's lanes share a datagram. The
control lane carries less than half the bytes and CPU per delivered bit
on the full-size point falls 1.6–1.8% over twelve rounds, with no more
loss on the lossy path
([bench-log.md](bench-log.md#fewer-larger-acks-november-16-landed)).

Profiles of that build set the next target. A frame event costs about
the same near saturation as at light load (5,200–5,500 busy cycles, of
which the four per-frame syscalls take about 2,300), and with offload frames
on, cross-worker wakes become the largest item the daemon controls. A
daemon wakes a sleeping worker once per fifteen frame events; seven
wakes in ten serve the sender's feedback loop. Letting box returns wake
nobody was tried and rejected (+4.8%, with loss), because a lane worker
waits for its one report box. Sparing the controller owner a wake for
each Sent notice (18–19% of wakes) while it already times the lane was
built and measured: about 1% over twelve rounds, lower than both HEAD
and its copy in only six, so it was rejected at first. Wakes avoided
one message at a time mostly move to the next message
([bench-log.md](bench-log.md#where-the-wakes-come-from-november-16)); the
afternoon's work, below, removed them together.

A split of the TAP write phase then found 118 cycles per frame event in
per-turn visits to all 64 receive slots. Walking only the occupied ones
in the TAP flush, the reassembly totals and the deadline scan took 2.3–
2.4% off CPU per delivered bit; the same idea had missed its bar on
November 12 under the older paired method
([bench-log.md](bench-log.md#occupied-receive-slots-in-the-tap-flush-and-the-deadline-scan-november-16-landed)).

Silent box returns then came back in a form that works. The work
behind a lane worker's report box was the loss pass every ACK owed, and
a pass after an ACK can only act on packets below the largest
acknowledged number. When none is outstanding the pass now counts as
made, a sleeping worker says whether it waits for a box, and a returned
report or ACK box wakes it only then: 3.0–3.1% off CPU per delivered
bit, with the lossy point unchanged
([bench-log.md](bench-log.md#box-returns-that-wake-only-a-waiting-owner-november-16-landed)).
Feedback boxes followed, with the lane's ACK deadline armed while its
box is away, and with them the Sent notices rejected in the morning.
Each alone measured about 1% and missed the bar's round clause; as one
candidate they were lower than both HEAD and its copy in 6 of 6 rounds,
by 3.7–4.1%, because a worker spared one needless wake was still woken
by the other
([bench-log.md](bench-log.md#feedback-returns-and-sent-notices-that-wake-nobody-november-16-landed-together)).
The wakes left are work for their target: frames to send, ACKs to
apply, reports for the controller and ACKs for worker 0 to send.

A profile of that build showed 1.8 controller reports per ACK. A sender
reports at most 64 acknowledged packets in one pass, and the morning's
ACK count of 64 made two ACKs in three overflow it by a few packets,
which cost a second report, a second return and their wakes. With the
count at 48 an ACK fits one pass: 5.7–5.8% off CPU per delivered bit in
6 of 6 rounds, the control lane's volume unchanged
([bench-log.md](bench-log.md#an-ack-that-fits-one-report-november-16-landed)).
The same profile found that half of all worker turns end in a
non-blocking poll and that four in five of those polls find nothing,
1.7 million per daemon in a run. Skipping the first poll after a
blocking wait measured nothing and was rejected
([bench-log.md](bench-log.md#skipping-the-poll-after-a-blocking-wait-november-16-rejected));
the empty second turn itself, asked for by phases that count a message
handed to another worker as progress, was the target that remained.
It went together with two other changes of about 1% each (a Sent
notice that waits whenever any lane of its session is timed, and a
header-byte check that spares coalesced TAP writes a hash and a parse
per frame): 2.0–2.4% in 6 of 6 rounds as one candidate, where none of
them alone could clear the bar on this host
([bench-log.md](bench-log.md#three-changes-of-about-one-percent-november-16-landed-together)).
Receive admission was then the largest block left in the daemon's own
code, and three fixed costs per datagram came off it: a rescan of every
held frame each time the 65,536-frame window moved, which after two
seconds is every datagram; a fourth walk of the records to dispatch
control records that data datagrams do not carry; and a counter refresh
repeated in the same turn. Together 1.3–1.5% in 6 of 6 rounds
([bench-log.md](bench-log.md#three-trims-of-receive-admission-november-16-landed)).

One open oddity turned up beside them: about one run in eighty, on the
morning's builds as on the evening's, stalls one direction for 200 ms
or more with nothing wrong in the other, and twice it lost over a tenth
of that direction's frames.

With four workers the day's changes save 10% of CPU below saturation
and 6% near it, and leave delivery under overload where it was (13.5–
13.6 Gbit/s in total). What caps that is balance, not cycles: with
QinQ traffic one worker reads the whole TAP and still carries a full
transmit and receive lane, and it saturates while the other three are
33–55% idle
([bench-log.md](bench-log.md#four-workers-up-to-and-past-saturation-november-16)).

Three probes in the evening showed where the balance goes wrong. The
receive owner of a lane follows from the session cookie, and with this
one the worker that reads the TAP also receives a data lane, while
another worker only transmits. Emptying the transmit lane whose frames
the peer's reader receives delivered 8–10% more at 8 Gbit/s offered each
way; emptying the reader's own lane delivered 14% less. A sender cannot
tell those two lanes apart: a `daemon.balance_load` switch that moved
flows by each worker's busy share, and then by lanes refusing frames,
gained 2% in both forms and was rejected. A receiver can: rotating its
receive owners so that the reader gets only the peer's control lane
delivered 7.7% more at 8 Gbit/s offered and 12.6% more at 10, moving no
flow. As a constant that is no candidate, because the reading worker is
known only once traffic flows. So the rotation now happens at run time,
behind `daemon.rotate_lanes`: when one worker makes nine tenths of a
session's TAP reads, the session's receive lanes move one owner on, each
with its reassembly and ACK state, until that worker holds the peer's
control lane, and the steering program follows. On, it delivered 7.0%
more at the overload point in a first set and 3.2% more in a repeat on
the committed code, and 16.1% more at 10 Gbit/s offered each way
([bench-log.md](bench-log.md#which-worker-receives-which-lane-with-four-workers-november-16)).
It is off by default; whether to turn it on is decision 9 below. Open
beside it: it covers only a session alone on its endpoint with a TAP
queue for each worker, and with the reader relieved the limit is a worker
that both transmits and receives.

Next targets in the daemon's own code, by cycles per frame event in
that profile: output coalescing around the TAP write (about 320, the
`flush_taps` phase less its syscall), the reassembly copy and slot scan
in receive admission (260–285 and 123–133), recovery staging (225–240)
and TAP input expansion (190–210). The first is not wasted attempts:
with offload frames off a write carries twenty frames (13.6 million
frames in 665,000–682,000 writes), so the 320 cycles are what building
those runs costs, about 640 for each frame written. `uso::write`
passes payloads by reference and no longer verifies checksums, so the
phase needs a finer split (run building, ready-frame collection,
counters, buffer release) before a change is chosen. Each is small
against the syscalls,
so each needs the small-frame point as well as the full-size one to
show.

## November 13 checkpoint

Balanced lanes' loopback loss came from ACKs waiting for packet numbers.
ACKs and other control records number from lane 0's sent history, which
spans 65,536 numbers. Under loss its floor waits behind lost data packets,
which keep their sample handles until a retire report, and retire reports
wait until no ACK is being applied. With balanced lanes a steady ACK stream
keeps it that way, lane 0's data fills the history, ACKs wait, and the
added loss pins the floor further
([bench-log.md](bench-log.md#a-control-lane-for-acks-november-13)). Four changes to
retirement missed their bars. Keeping data off lane 0 met its bar: the
`daemon.control_lane` switch, off by default, removes every deferred ACK
send on the loopback check, and with balanced lanes the 21G total rises
to 13.7–15.9 Gbit/s, 11–29% above hash lanes. On the four-lane decision
workload it removes every deferral as well, leaves balanced lanes level and
costs hash lanes up to 10%, because data loses one of four lanes. Balanced
lanes with the control lane beat hash lanes on both workloads, which makes
decision 5 a question about turning on both switches. The flow table every
TAP reader shares then replaced the per-reader tables under
`balance_flows`: a flow keeps its lane when the kernel moves it between
queues, and the worst decision-workload reordering falls from 1.03 million
frames per direction to 45,000 with delivery level or higher. It also ends
the lift balanced lanes gave one lossy flow, which came only from that flow
changing lanes; one flow is back near 0.9 Gbit/s on one transmit worker.
That worker holds one flow near 1 Gbit/s even without loss, and its
userspace share is only about a quarter, so the single-flow 5 Gbit/s gate
needs a design decision (decision 7) rather than more small changes.

Per-frame cost now leads the work, because targets include low-power
four-core boxes (R86S class) carrying tens of Gbit/s. An offer-limited
profile costs each daemon about 7,000 busy cycles per frame event, half of
it syscalls, the userspace half spread over about ten parts
([bench-log.md](bench-log.md#the-per-frame-cost-budget-november-13)). The first
structural cut landed: per-frame repair coverage keeps only its
acknowledged plane until a frame's first loss, touching three cache lines
per ACK instead of nine passes over nine, for 3–6% less CPU per delivered
bit ([bench-log.md](bench-log.md#coverage-planes-that-stay-idle-without-loss-november-13-landed)).

Later on November 13 the user decided two more: the remote Linux 7.0 test
host stands in for the R86S as the kernel-cost reference until such a box
is available, and large frames (TAP GSO super-frames as one DATA frame) and
deferred checksums may change the wire behind an optional handshake
feature, after the compact per-packet record.

The user decided both. Decision 5: `balance_flows` and `control_lane` are
on by default. Decision 7: one flow should be striped across transmit
workers with a receive-side reorder stage so inner TCP still sees order;
that starts with a design amendment. The user also asked for continued work
on userspace per-frame cost.

Offload frames then landed in four steps behind `daemon.offload_frames`,
off by default: the wire flag and negotiation, the receiver, the sender and
the measurement. With both daemons on it, each TAP super-frame travels as
runs of up to 12 segments instead of one frame per segment, and CPU per
delivered bit fell 14.7% on the full-size efficiency point
([bench-log.md](bench-log.md#sending-offload-frames-november-13-landed)). On a
lossy path it loses more frames than ordinary traffic, so the user decided
to keep it off by default (decision 8) and to continue with receive without
the reassembly copy.

On November 15 the user decided that ordinary frames may carry partial
checksums behind their own optional handshake feature, on by default
(decision 9). Frames the sender cuts from TAP GSO super-frames leave their
TCP or UDP checksum as the pseudo-header sum, and the receiving TAP's
kernel completes it, so neither daemon sums the payload. CPU per delivered
bit fell 2.5% on the full-size point with no rise in loss on the lossy path
([bench-log.md](bench-log.md#partial-checksums-for-ordinary-frames-november-15-landed)).

## November 12 checkpoint

Stage 4 is done. An OVS system-port test now runs on Linux 6.8 and 7.0, with
Open vSwitch userspace unpacked into a private tree rather than installed, and
the encoders and batch planner use checked access everywhere Clippy's
`indexing_slicing` lint looked. The first no-regression check of that change
failed; a micro-benchmark traced it to an iterator chain and a slice
comparison, both rewritten, after which the rerun passed on loopback. On the
decision workload one point failed by 0.03 points of share. An A/A run of
identical binaries failed the same criterion at one point by a full point, so
side-effect bars now allow one failing direction-point
([bench-log.md](bench-log.md#checked-indexing-in-the-encoders-and-batch-planner-november-12)).

A/A runs of identical binaries now calibrate the bars. On the loopback check a
copy run second wins six of eight pairs with a +1.4% median, and single
directions swing by up to 18%, so throughput at overload cannot show a gain
of a few percent. Efficiency changes are judged instead by CPU per delivered
Gbit/s at an offer-limited load, in pairs that alternate order. On that
metric two changes landed: arming the worker timer only before blocking
(−2.0% at the loopback check's 4G point) and sweeping only occupied receive
slots when collecting ACKs (−4.1% at 0.5G on the decision workload).
Masking the TAP flush and deadline scans missed its bar.

`daemon.loss_threshold_permille` (default 20, draft 07's 2%) landed: at 100
one flow at 5% loss rises from under 10 Mbit/s to about 0.45 Gbit/s with a
competing TCP flow's share unchanged, but it costs 3% at 1% loss, so the
default stays. A trace places the remaining 5% limit in BBR's long-term
bound, which makes that row a job for FEC. FEC only lifts it if packets it
recovers are acknowledged as received, hiding their loss from congestion
control, congestion losses included; whether that is acceptable is a
policy decision still open.

A 9000-byte outer path nearly halves the per-bit cost. On the loopback check
at an 8952-byte payload limit the 21G total rises 70–126% (24–29 Gbit/s
over both directions; one direction reaches 18.4 Gbit/s) at 34–45% less CPU
per bit, and eight workers do as well as sixteen
([bench-log.md](bench-log.md#a-9000-byte-outer-path-on-the-loopback-check-november-12)).
No configuration gives 20 each way, and no thread saturates; reordering and
socket overflows rise instead. The 1500-byte NGN path cannot use this.

The local 20 Gbit/s gate remains open: with sixteen workers per daemon the
loopback check reaches 7.11 / 7.03 Gbit/s with no thread above 75%, limited
by receive-socket overflow under the container's 416 KiB receive buffer, and
per-bit cost puts both daemons near the host's core count before the gate.
Keeping the single QinQ reader off its own lanes cost 45% more CPU and was
dropped.

The small-frame rows, rerun at the current build, fell behind the
pre-recovery build: untagged 64-byte frames over sixteen flows deliver about
3.3 M frames/s per direction unlimited with eight workers (5.87 / 5.74 M
before) and 4.2–4.5 M with sixteen. Two costs add up. Each frame takes about
45% more CPU than before recovery and BBR, and tun's queue hash leaves one
to one and a half of eight workers per daemon without transmit work, while
the busiest readers run at 96–98%. Balanced lanes do not change this:
unfragmented UDP keeps a lane owned by the worker that read it, and
`balance_flows` never sees those frames
([bench-log.md](bench-log.md#small-frame-rows-at-the-current-build-november-12)).
Dropping that locality spreads paced traffic (+15–19%) but loses 18–20%
under overload, so it was rejected.

The per-frame cost is on the transmit side. Profiling both builds puts HEAD
at about 3,250 busy cycles per frame against 2,540, with the receive side
level and the transmit side about 620 cycles higher: `sendmmsg`, releasing
ACKed frames, staging ACKs and reserving pieces. Four candidates cut 0–3%
each at overloaded points, where none cleared its bar. The cheapest, an
expiry heap with inline keys and branchless sifting, then landed on the
project's efficiency method: −4.2% CPU per frame at an offer-limited
small-frame point, eight of eight pairs, against an A/A median of +0.2%
([bench-log.md](bench-log.md#the-expiry-heap-at-an-offer-limited-point-landed)).
No single large target remains in the per-frame path.

At light load each lane sends one frame at a time, so a 1514-byte frame's
130-byte tail takes a datagram of its own. `daemon.tx_hold_us`, off by
default, lets an idle lane wait for a second datagram's worth of frames; at
200 µs it cuts CPU per delivered Gbit/s 5.5% at 0.5G on the decision
workload. Its first version hid idle moments from application-limited
marking and caused admission drops; the fixed version appeared to lose
0.19% of one direction in one run, which later turned out to be host stalls
and ProbeRTT (below). It stays off until decision 4
([bench-log.md](bench-log.md#holding-idle-lanes-for-a-second-datagram-november-12)).

`udp_load` now measures one-way delay. It found frames reaching receivers
seconds late under overload: a worker owning a busy lane stopped reading its
own TAP while other readers' frames filled its input queue. Gating reads only
on the worker's own inputs cut 5G p99.9 from 0.1–0.4 s to 30–66 ms
([bench-log.md](bench-log.md#frames-seconds-old-under-overload-november-12)). Most
remaining overload delay is the kernel's TAP ring; README recommends 64
entries.

Light-load loss on the decision workload has two sources outside the hold.
The test host stalls system-wide for 10–50 ms every few seconds, and at the
20 ms frame-lifetime floor each stall expires frames; that is most of the
control's loss. BBR's ProbeRTT window, half of max_bw × min_rtt, can also
fall below what a 0.5 Gbit/s offer keeps in flight, because those bytes stay
out for min_rtt plus up to 1 ms of ACK delay.
`daemon.probe_rtt_ack_delay` adds that delay to the ProbeRTT window. It kept
every ProbeRTT episode off its window but first missed its loss bar because
a host stall fell inside one episode; measured again with stalls counted
out, it halved the remaining light-load loss, cost nothing elsewhere and is
now on by default
([bench-log.md](bench-log.md#probertts-window-over-min_rtt-plus-the-ack-delay-now-on-by-default)).
With both sources counted out, `tx_hold_us = 200` loses no more than the
control ([bench-log.md](bench-log.md#the-holds-loss-without-host-stalls-and-probertt)),
so the hold's only cost is latency. `udp_load` now bins frames by send time
so `sweep_report` can leave stalls out without a trace build; a release
repeat confirms the hold at 6% less CPU with no extra loss
([bench-log.md](bench-log.md#leaving-out-stalls-without-a-trace-build)).

TCP through the tunnel turned out to be limited by the harness and then by
the host. Both iperf3 directions had used the same port pair, so tun's
symmetric hash moved mirrored flows between readers and reordered whole TSO
blocks; with distinct ports SACK reordering falls from 10,000–36,000 events
per side to under 300 at the same total of about 9.2 Gbit/s. About 1% of
segments are still retransmitted under unlimited load. What remains are
receive-socket overflows: with UDP GRO each one drops a coalesced batch,
and the container's 416 KiB buffer holds only a few
([bench-log.md](bench-log.md#tap-queue-length-and-overload-delay)). Turning GRO off
made it worse. A cookie that aligns each lane's receive owner with its
transmit owner lifts TCP 17–19% but costs the decision workload 4–15%, so
placement stays
([bench-log.md](bench-log.md#lane-owner-alignment-for-tcp-and-qinq-november-12-exploratory)).
A candidate for unprivileged hosts is a second receive socket per worker,
doubling the buffering a worker gets without `CAP_NET_ADMIN`.

A fresh decision-workload baseline
([bench-log.md](bench-log.md#decision-workload-baseline-november-12-evening)) shows
the plateau gate failing for few flows: four flows delivered 1.31 Gbit/s L→R
at 2G offered but 0.92 at 5G. A trace ruled out CPU and BBR: the two lane
owners also read TAP queues, and reading until the receive reserve left them
no exchange buffers to accept frames other readers handed them, so they
refused handoffs while idle
([bench-log.md](bench-log.md#why-four-flows-lose-lr-delivery-past-2g)). TAP reads
now stop 16 buffers earlier when other workers transmit for the session.
That restores the plateau: four flows at 5G deliver 1.21–1.23 / 2.02–2.05
Gbit/s instead of 0.92–0.93 / 1.36–1.46 (+40% in total), for 7% of 2G
L→R, with sixteen flows, the loopback check and light-load CPU unchanged
([bench-log.md](bench-log.md#owners-refusing-each-other-a-read-margin-landed)).
Across the whole decision matrix every 5G total now matches or exceeds its
2G total, at 6–19% less CPU per bit; lossy four-flow L→R still loses 10%
from 2G to 5G, held by the one owner hashing gives two flows, which runs at
95–96% of a core. Overloaded p99 delay rose with the extra delivery; a
64-entry TAP ring removes most of it (decision 2).
Balanced lanes rescue the same point differently (decision 5 below).

Decisions only the user can make, each blocking a remaining goal:

1. Closed December 1: not built (checkpoint above). FEC for the 5% loss row only helps if packets it recovers are
   acknowledged as received, which hides their loss from congestion control,
   congestion losses included. Is that acceptable, and if so, under what
   limit?
2. Closed December 1: no, and 64 entries now lose frames (checkpoint
   above). Should the daemon set a short transmit queue (for example 64 entries) on
   the TAPs it creates, or leave it to the operator as now? On the decision
   workload at 5G, 64 entries instead of 500 cut p99 delay from 25–42 ms to
   11–14 ms with delivery unchanged, and on the sixteen-worker loopback check
   at 21G from 55–60 ms to 22 ms
   ([bench-log.md](bench-log.md#why-four-flows-lose-lr-delivery-past-2g)).
3. The 20 Gbit/s gate is limited locally by the container's 416 KiB receive
   buffers, which this host cannot raise and a root deployment does not
   have. Is a measurement on a host with more CPUs and larger buffers
   available, or should the gate be judged on the 9000-byte path?
   November 19: the rate was reached on this host at a 1500-byte outer
   path with sixteen workers per daemon (checkpoint above). The small
   buffers still overflow 1,000–38,000 times in a 60-second run and each
   overflow costs repairs, so the question is now how much margin the gate
   should show, and on what hardware and core budget.
4. Closed December 1: it stays 0 (checkpoint above). Should
   `daemon.tx_hold_us` default to 200? It saves 5–6% of CPU per
   delivered bit at 0.5 Gbit/s and about 3% at 2G, leaves 5G unchanged and
   no longer shows a loss of its own, but it
   adds about 33 µs to the median one-way delay and 0.2 ms at p99 for light
   traffic.
5. Decided November 13: `daemon.balance_flows` and `daemon.control_lane`
   are both on by default. The pair beats hash lanes everywhere it was
   measured ([bench-log.md](bench-log.md#a-control-lane-for-acks-november-13)):
   13.4–13.9 Gbit/s on the loopback check at 21G with the shared flow table
   (13.1–16.9 with the old per-reader tables) against 12.1–12.3, and 3–32%
   more on the decision workload. One flow at 7.5 ms with 1% loss now stays
   on one lane and delivers about what hash lanes do (0.7–0.9 Gbit/s per
   direction); the old per-reader tables lifted it to 1.55–1.82 only by
   moving it between lanes. Balanced lanes alone
   used to cost the loopback check about 12%; that came from ACKs numbered
   from lane 0's packet history, which lane 0's data fills under loss, and
   the control lane removes it. With the shared flow table, a flow keeps
   its lane when the kernel moves it between TAP queues, so the
   decision workload reorders at most 45,000 frames per direction, against
   22,000 with hash lanes and up to 1 million with the old per-reader
   tables. CPU per delivered bit is about the same. The control lane alone
   costs hash lanes up to 10% on four-lane peers, so it should not be on
   without balanced lanes.
6. Carried over: the real-path test needs sudo through the endpoint account,
   which conflicts with this host's no-networking-changes rule; the 256 MiB
   `memory_limit` default remains undecided. It admits up to eight workers
   for a session with as many lanes (reserving 260 MB); sixteen need about
   420 MiB and use about 330 MB at overload
   ([bench-log.md](bench-log.md#memory-reserved-against-memory-used-november-12)).
7. Decided November 13: stripe one flow across transmit workers with a
   receive-side reorder stage, starting with a design amendment. The
   question was how one flow should reach 5 Gbit/s on a 1500-byte path. One flow runs
   on one transmit worker so its frames arrive in order, and that worker
   delivers about 1 Gbit/s on this host with or without loss: a third of
   it is the kernel sending through the emulated path, and removing all
   userspace bookkeeping would reach perhaps 1.4
   ([bench-log.md](bench-log.md#what-holds-one-flow-near-1-gbits-november-13)).
   The options are to stripe a flow across transmit workers and add a
   receive-side reorder stage so inner TCP still sees order (a design
   change the design names as a later experiment), to rely on a larger
   outer MTU where the path allows, or to judge the gate on hardware that
   segments datagrams itself.
   The design amendment followed on November 15 (design section 13.1,
   item 6): striped frames carry an 8-byte stripe tag in their repaired
   bytes under a new optional feature bit, the TAP reader rotates a
   flow's reads over the data lanes once one worker cannot carry it, and
   one receive worker per stripe writes its frames in order through a
   256-frame reorder window with a hold limit of min(2 × SRTT, 5 ms).
   The reorder window landed first, as `reorder::Window`, unused by the
   runtime so far: fixed storage, skips by abandonment, hold limit and
   full window, late frames delivered once out of sequence, and a
   randomized test that every frame leaves at most once and in order
   except late ones. The wire step followed: optional feature bit 2,
   `STRIPED_FLOWS`, DATA flag bit 2 with the 8-byte tag counted in the
   frame's length (an ordinary striped frame may reach the ceiling plus
   the tag), the packer's checks, and receive lanes that refuse striped
   pieces until the reorder writer lands. Nothing advertises the bit yet.
   Receive lanes then gained `accept_striped_flows`, which the runtime does
   not call yet: an accepted striped frame keeps its flag across pieces,
   takes a run of two slots when the tag pushes it past one, and leaves
   through `Lane::front` rather than the ordinary TAP batch, with
   `wire::stripe_tag` to read its stripe and sequence. The writer's logic
   then landed as `stripe::Writer`, also unused so far: lane owners pack
   completed striped frames into a pooled 64 KiB buffer as length-prefixed
   entries, and the writer keeps up to 16 stripes, each with its reorder
   window, and up to 64 buffers, each held until every frame in it has been
   written or dropped. A stripe silent for a second starts afresh, and a
   frame finding no stripe slot or arriving late is written out of
   sequence and counted. The receive side is now wired in behind
   `daemon.stripe_flows`, off by default: lane owners pack leading
   striped frames into a transfer buffer per writer worker, hand full or
   end-of-turn buffers over as one event (or write them locally), the
   writer writes frames to its TAP queue in stripe order, and its hold
   deadline joins the worker's wait. The hold limit is a fixed 5 ms and
   stays so: the planned min(2 × SRTT, 5 ms) was measured on a short
   path on November 16 and dropped, because the limit covers lag between
   lanes, which does not follow the path's RTT
   ([bench-log.md](bench-log.md#the-stripe-writers-hold-on-a-short-path-november-16-exploratory)).
   The sender inserts tags as well: a
   TAP input carrying a stripe number and next sequence turns each frame
   cut from it into a striped frame whose header starts with the tag, on
   lanes that negotiated the feature, and never into an offload frame.
   Flow selection and lane rotation followed in the same commit. Once a
   lane's owner has kept refusing frames for it at admission for 10 ms,
   the next read of an established flow on the lane claims one of the
   session's 16 stripe slots and records the stripe in the flow's table
   entry. Each read of a striped flow then takes one atomic add on the
   slot, which yields both its data lane, in turn, and its frames' first
   sequence. A slot silent for 2 s may be claimed again. The first version
   marked a lane holding more than 1 MiB unsent instead, and never fired
   on the single-flow target: the owner ran out of retained-frame quota
   and refused a million frames without ever queuing that much
   ([bench-log.md](bench-log.md#striping-one-flow-across-transmit-workers-november-15)).
   It also crashed the daemon once a flow striped, because unsent bytes
   left out the tag; the tag is now charged when a frame is cut. Measured
   on the single-flow target, the bar is not met: striping lifts the flow
   by about 8% at 0.5% loss and reorders ten times more frames. Worker 0
   on each side reads the whole TAP and is also stripe 0's writer, so it
   saturates while the other workers idle. Moving the writer elsewhere,
   fixed or chosen at run time away from TAP readers, did not help
   either: one direction collapsed or the writer moved within a run
   (bench-log.md). The design's own limits also rule the bar out on this
   path: repairs take at least one 7.5 ms round trip, longer than the
   5 ms hold cap, and the 256-frame window covers about 2.5 ms at
   1.2 Gbit/s, so every loss is delivered out of order.

   November 16: the writer no longer waits for repairs at all. It skips
   a gap once every lane carrying the stripe has delivered a later
   sequence, as an unstriped flow in effect does. Three writer faults
   that the first measurement had hidden were fixed with it: one TAP
   write per frame with a drop on any failed write (now a batching
   outbox that waits for a blocked TAP), repaired frames older than the
   reorder window dropped as repeats (now written as late), and a window
   too small for the skew between lanes (now 1,024 frames). Striped
   runs then deliver 2.0–2.2 Gbit/s in both directions against 0.8–1.2
   unstriped, with the same share of frames reordered, in three of four
   runs. In the fourth the stripe's writer was also the receiving
   daemon's TAP reader and saturated. The writer cannot be moved away
   from the reader: a multi-queue TAP hands a flow's frames to the queue
   that last wrote that flow, so the reverse direction's reads follow
   the writer. What helps is that the worker reading a striped flow no
   longer transmits it: the lane rotation leaves out that worker's own
   lanes while two others remain, which lifted the overloaded case by
   38–64% to about 2 Gbit/s each way. Shared millisecond stamps also
   tolerate a stamp slightly ahead of the reading worker's clock now.
   With that build every striped run of the UDP flow delivers 1.93–2.23
   Gbit/s in both directions. One TCP flow gained nothing in the local
   container, but that says little: without `CAP_NET_ADMIN` its receive
   sockets hold 416 KiB, TCP's bursts overflow them, and the flow backs
   off near 0.7–1.0 Gbit/s before any worker is busy. On the remote
   host, with full buffers and two workers per daemon, the same
   unstriped TCP flow delivers 1.77 / 2.05 Gbit/s and is held by its
   transmit worker (73% and 92%), so striping's premise holds for TCP
   too. Measuring it needs a host with both the buffers and the CPUs
   for four workers per daemon; neither test host has both.
   `stripe_flows` stays off by default until then (measured there on
   November 27; see that checkpoint: it stays off). The writer no longer
   drops a lane from a stripe after 5 ms of silence, which let the
   first lane to resume after a pause skip ahead of the others (the
   likely cause of 2% of a striped TCP flow's frames leaving out of
   sequence); a lane stays a member for a second. That fix is unit
   tested and leaves the UDP result unchanged, but is unverified on TCP.
8. Decided November 20: `daemon.offload_frames` is on by default (the end
   of this item has the grounds). The record up to then follows. Decided
   November 14: it stays off by default, for
   clean paths only, until receive capacity under loss improves. Next is
   receive without the reassembly copy. The question was whether it should
   be on by default.
   With both daemons on it, the full-size efficiency point used 14.7% less
   CPU per delivered bit in six of six rounds and lost no more frames, with
   no receive pressure
   ([bench-log.md](bench-log.md#sending-offload-frames-november-13-landed)). It
   changes the wire only between peers that both advertise it, and costs
   about 420 KiB per worker. On a routed 4.5 ms path with 1% loss, though,
   it lost 11.6–18.7% of frames against 4.9–12.8% with it off, because a
   lost datagram keeps a whole 12-segment run waiting for repair. The
   recommendation is to keep it off by default and turn it on only for
   clean paths, until receive capacity under loss improves (below).

   Every arm on that lossy path refused 34,000–95,000 datagrams per daemon
   for want of reassembly slots, ordinary frames included. A lane's 64
   slots fill with frames waiting for repairs over a 4.5 ms round trip, so
   receive capacity, counted in frames rather than bytes, is a limit on the
   lossy-path gate of its own. That is worth measuring before more
   per-frame work.

   Measured and addressed November 15: each lane now has 128 slots of
   4,544 bytes in the same storage, so frames of a 1500-byte MTU get twice
   the slots and jumbo frames as many as before. On the lossy point the
   refusals fell from thousands per daemon to none, and the worse
   direction lost less in every round
   ([bench-log.md](bench-log.md#twice-the-receive-slots-in-the-same-storage-november-15-landed)).
   The first twelve rounds on the clean full-size point read about 1%
   more CPU per delivered bit; later sets did not reproduce it (+0.2%,
   with an identical copy at +1.4%), so the cost is within that point's
   noise. Offload frames, which
   take four slots each now, were measured again on the lossy path: they
   still lose a little more than ordinary frames (worst points 1.37–1.55%
   against 1.06–1.69%) and bring back some refusals, so they stay off by
   default, though the gap fell from about six points to a fraction of one.

   November 16: the loss both arms still showed came from the congestion
   controller, not from receive capacity. Its queue check tripped on
   host jitter, pinned pacing to the offered load and expired about 1%
   of frames in the sender; judged by each round's smallest RTT sample,
   ordinary frames lose 0.01–0.05% at the worst point on this path.
   Offload frames then lose 0.05–0.19%, more in three rounds of three
   because an expiry takes a whole run, with no datagram refused. By the
   bar set for it the default stays off. With the loss this small on
   either arm and 14.7% of CPU per bit at stake on clean paths, the
   default is worth the user's second look.

   Later on November 16, on the build with fewer ACKs, offload frames
   met that bar (no more loss than ordinary frames in two rounds of
   three) and saved 15.6% on the clean point in five rounds of six. In
   the sixth, six of one daemon's eight TAP queues refused every
   offload-frame write (a million `tap_errors`) and 13–14 of 16 flows in
   that direction delivered nothing. That TAP had come up with one
   attached queue instead of eight (its qdisc dump shows one), so this
   is a startup fault that ordinary frames would have hit too, not an
   offload-frame fault. The bench script moved the TAP to its namespace
   between the daemon's first queue attach and the rest, and the later
   attaches, made by name, created a second device. The script now
   waits for "TAPs ready". Both daemon fixes landed the same day:
   `Tap::create` compares each queue's device with the first queue's
   (the name from `TUNGETIFF`, the namespace from `TUNGETDEVNETNS`) and
   fails on a mismatch, which closes the queues and so removes the
   stray device; and `tap_error_code` keeps the errno of the latest
   refused TAP read or write. The MTU is still set by name through a
   control socket, since a tun descriptor has no call for it, but the
   check now runs first. With that round explained, offload frames have met both
   bars for the default, which is again the user's call
   ([bench-log.md](bench-log.md#offload-frames-after-the-ack-change-and-a-round-of-refused-tap-writes-november-16)).

   November 19, on the build with the larger frame budget: on the lossy
   point offload frames use 8.5% less CPU per delivered bit in six rounds
   of six, and their worst-point loss (0.22% at the median, 0.65% at
   most) lies inside what two arms of the default differ by (0.03% and
   0.20%). They also made the 20 Gbit/s gate in five runs of five where
   the default made four, and they are what lets eight workers pass
   5 Gbit/s on the lossy path. The recommendation is now to turn them on
   by default; the decision is still the user's
   ([bench-log.md](bench-log.md#the-switches-on-the-lossy-efficiency-point-november-19)).
   November 20: with four workers they add 17–21% past saturation alone
   and 42% together with `rotate_lanes`, and save 15% of the CPU below it
   ([bench-log.md](bench-log.md#four-workers-with-lane-rotation-and-offload-frames-november-20)).

   Decided November 20: on by default. With `rotate_lanes` they cut CPU
   per delivered bit 12.6% on the clean efficiency point and 13.4% on the
   lossy one with no more loss, and carry small frames at a quarter of
   the cost. The user had asked on November 19 that the targets be
   reached without stopping for decisions, so this one was taken on
   those measurements; `offload_frames = false` undoes it
   ([bench-log.md](bench-log.md#offload-frames-and-lane-rotation-on-by-default-november-20-landed)).
9. Decided November 20: `daemon.rotate_lanes` is on by default (the end of
   this item has the grounds). It was open since November 16: should it be
   on by default?
   On, a session whose TAP one worker reads moves its receive lanes once,
   so that this worker receives the peer's control lane and no data lane.
   With four workers past saturation it delivered 3.2–7.0% more at 8
   Gbit/s offered each way (5.1% over sixteen points) and 16.1% more at
   10, where every point lay above every point with it off. It changes
   nothing on the wire, moves no flow and keeps each
   lane's frames in order. On the full-size efficiency point it costs
   nothing (−0.2% at the median against a copy of the build without it).
   Against it: a rotation hands every receive lane of the session to
   another worker while it carries traffic, the old owners forward
   packets for about a second, and it has run only on loopback points
   for some tens of minutes. On the lossy path it loses more: over 21
   rounds the worst point lost 0.021% at the median against 0.009%, and
   it was no worse in only 10 of them, which misses the bar set for it
   (8 rounds of 12). The loss is small on either arm. A likely cause,
   not yet measured, is that the ACKs for the daemon's own transmissions
   now arrive at the worker with the longest turns. The recommendation
   is to keep it off by default and turn it on for boxes that saturate
   with one reading worker, and to look next at whether the control lane
   can go to an idle worker while the reader still receives no data
   ([bench-log.md](bench-log.md#which-worker-receives-which-lane-with-four-workers-november-16)).
   November 19: with sixteen workers it adds about 15% of ceiling at
   26 Gbit/s offered each way and evens the two directions (46.8–47.6
   Gbit/s in total against 37.9–42.8); at 21 Gbit/s offered it changes
   little. A variant that gives the reader the peer's empty lane instead
   of its control lane was 1% ahead on three rounds and was not kept
   ([bench-log.md](bench-log.md#a-reader-that-transmits-nothing-november-19-landed)).
   The lossy-path question was remeasured on the new build the same
   evening: on the lossy point rotation reads +3.4% CPU per bit, where a
   second arm of the default reads +3.2%, and its worst-point loss
   (0.12% at the median) lies between the two default arms' 0.03% and
   0.20%. Nothing there speaks for or against it now
   ([bench-log.md](bench-log.md#the-switches-on-the-lossy-efficiency-point-november-19)).
   November 20, four workers on loopback, six rounds: rotation alone
   delivers 14–19% more past saturation and steadies it (15.19–15.46
   Gbit/s in total at 8 offered each way against 12.95–13.99), and with
   offload frames 42% more: 19.5–19.8 at 10 offered and 10.0–10.6 each
   way at 12–14, using 85–90% of the four cores where the default leaves
   a quarter idle. On the routed lossy path the pair adds about 18%.
   With eight workers the pair delivers the same on 12–15% less CPU, and
   with sixteen it adds 13% at 26 Gbit/s offered each way. Rotation has
   now run for 114 points of 20 s, loopback and routed with loss, without
   an invalid, duplicate or out-of-window frame.
   That is the case rotation was built for.

   Decided November 20: on by default, together with offload frames and
   on the same standing instruction; `rotate_lanes = false` undoes it.
   Both kernel suites ran with it on
   ([bench-log.md](bench-log.md#four-workers-with-lane-rotation-and-offload-frames-november-20)).
10. Closed December 1: the new behaviour stays (checkpoint above). Open
   from November 19: where should frames wait when the lanes are
   held back for a moment? Since a TAP reader with six or more other data
   lanes transmits none itself, it reads on while lane owners queue what
   it hands them, and frames older than their lifetime (20 ms on a 4.5 ms
   path) expire in the sender. Before, the reader stopped reading as soon
   as its own lane backed up, and frames waited in the kernel's TAP ring,
   where no deadline runs. On the routed 4.5 ms path with 1% loss and
   eight workers the first loses 0.03–0.05% of frames at a round's worst
   point where the second lost 0.01%, with the largest delay about 10 ms
   lower and 2–3% less CPU per bit. Four-worker boxes are not affected.
   The recommendation is to keep the new behaviour: it is what lets one
   reader carry 20 Gbit/s, and a bounded delay is what the frame lifetime
   is for. If the old behaviour is wanted, a small buffer credit for a
   reader that only reads would bring it back; it is not built
   ([bench-log.md](bench-log.md#a-reader-that-transmits-nothing-november-19-landed)).
11. Closed December 1: the default stays 20 (checkpoint above). Open
   from November 19: should `loss_threshold_permille` be higher
   than 20 where receive buffers cannot be raised? A lane's receive
   socket that overflows drops half of a few hundred packets at once.
   With many lanes that is 2–6% of one round's inflight for the whole
   path group, so BBR cuts its bounds as for congestion, and on the
   local lossy path at 5.5–6.5 Gbit/s that costs more frames than the
   path's own 1% loss. At 100 the sixteen-worker runs lose 0.2–2.9% of
   their frames at 6 Gbit/s offered where they lose 2.5–6.9% at 20. It
   happens here because an unprivileged container keeps 416 KiB receive
   sockets; with `CAP_NET_ADMIN` the daemon gets 8 MiB and a stall of a
   few milliseconds does not fill them, which is not yet measured.
   Against a higher default: on November 12 it cost one flow 3% in one
   direction at 1% loss, and coexistence was measured at 100 only
   against one TCP flow. The recommendation is to leave the default at
   20 and set 100 on hosts that cannot raise their buffers
   ([bench-log.md](bench-log.md#what-the-lossy-path-loses-at-55-gbits-november-19-traced)).

## November 11 checkpoint

The loopback overload check was window-limited, not CPU-limited. BBR sized
its window from a min_rtt of tens of microseconds while the feedback loop,
with each lane holding ACKs up to 1 ms and loaded workers batching, took
about a millisecond. Hash lanes hid this by leaving workers idle, which kept
the group application-limited and BBR in Startup with an unbounded window.
Windows now use at least the receiver's 1 ms ACK delay as RTT. The weaker
loopback direction rose from 2.55 to 5.49 Gbit/s and the busiest thread to
98% ([bench-log.md](bench-log.md#sizing-windows-from-at-least-one-ack-delay-november-11)).
That thread reads every QinQ flow because tun's flow dissector, by our
reading, misparses locally routed double-tagged frames and hashes them all
alike. That reader starves its own direction's senders and also drops the
other direction's packets at its receive socket. Letting tun spread the
input (one tag) made the check slower, at 23% more CPU per bit, and more
receive buffers only moved capacity between the directions.

A `profile` feature counts worker-loop cycles per phase because perf cannot
run on either test host. On the remote host one flow at 7.5 ms delivers about
1.6 Gbit/s; BBR paces it, and in ProbeBW_UP inflight grows without delivery,
so a limit downstream of the sender caps it there
([bench-log.md](bench-log.md#what-limits-one-flow-at-75-ms-november-11)). Striping one
flow across lanes raised its medians by 24–36% but doubled reordering and
missed its bar. Balanced lanes cleared their decision-workload bar and became
the default, then cut the loopback check by up to 77% (the same window
limit) and went back off; lane-placement changes must clear both workloads.
Two side-effect bars this day used a criterion that fails for any no-op 99.5%
of the time; bench-log.md records a valid replacement.

Stage 4 is done except OVS (absent from the test images) and converting
locally bounded indexing in encoders and the batch planner. Today added
fuzzing of every untrusted-input parser and of the workers' packet paths,
which found an ACK burst that could stop the runtime, and seccomp fault
injection of worker and thread-start failures.

## November 10 checkpoint

Three performance changes are adopted: coalescing waiting ACKs per lane with
32 transfer boxes per worker, draft 07's application-limited bubbles from a
per-group unsent-data mask
([bench-log.md](bench-log.md#application-limited-bubbles-from-unsent-data-november-10)),
and draft 07's three-quantum offload budget, which lifts the loopback check's
window-limited direction by up to 71%. The decision workload is CPU-bound: at
sixteen flows every worker runs at 79–99% of a core, so moving work between
workers no longer helps, and the ACK-lane and whole-plan candidates were
rejected. Fixed flow-hash keys also leave workers idle when only a few flows
run.

Stage 3's remaining work items are done: a netem loss-and-reordering container
check and the loss sweep, which shows draft 07 collapsing at 5% loss. Stage 4
gained double-fork readiness, the systemd unit template, VRF and Ethernet
composition tests, and the removal of every explicit panic call from library
code. TAP persistence, descriptor handover across re-exec (including a failed
exec) and the overload and memory-ceiling stress tests followed. A V03 test
that cuts all feedback found that recovery after an outage waited on
unbounded PTO backoff; backoff is now capped at one second and reset when a
connection commits. Next, in the order below: stage 4's implicit panics; then
stage 5's candidates, led by single-flow striping and lane
placement, which bound both the single-flow target and the local gate.

On the single-flow target, draft 07's short-term bounds were the first limit.
After any loss round outside probing, `bw_shortterm` becomes the larger of the
round's delivery rate and 70% of its old value, so under steady 1% random loss
Cruise ratchets it down to about half of `max_bw`. The `tolerate_random_loss`
switch, recorded in design section 9 and off by default, cuts only after a
round above 2% loss and raises every target direction by 8–81%
([bench-log.md](bench-log.md#tolerating-random-loss-below-bbrs-loss-threshold-november-10)).
Its coexistence with competing flows is not yet measured.

The single flow then stops near 1 Gbit/s per direction because one transmit
worker carries it: each 1522-byte frame takes two 1452-byte datagrams, and
that worker reaches 95–97% of a core. Five gigabits for one flow needs stage
5's single-flow striping across lanes, and a generator that can offer it; one
generator process offers only about 2.5 Gbit/s.

## November 9 checkpoint

Performance decisions now use a fixed decision workload: routed 4.5 ms RTT,
bridged individual QinQ frames, four workers, 4 and 16 flows, 0.5/2/5 Gbit/s
per direction, with no loss and 0.1% loss. The generator can now offer those
rates (four pinned processes and 1 ns timer slack); earlier bridged 5G points
offered only 2.3–2.8 Gbit/s. Five production repeats show light load is
bimodal: most runs miss under 1%, but one invocation in five collapses one
direction to 0.16–0.37 Gbit/s through never-submitted expiry. Matched
comparisons need three to five interleaved repeats per build;
[bench-log.md](bench-log.md#decision-workload-and-its-noise-november-9) has the
numbers.

A diagnostics-only `trace` feature attributes each never-submitted frame to
what its sender was waiting for. Light-load collapses and most 2G expiry come
from one lane that cannot reserve sent-history numbers: an unacknowledged tail
pins the history floor, retirement waits for pressure and idle ACK work, and
refused attempts consume packet numbers. Pacing, window, burst and closed
issuance each explain under 5% of expired lifetimes.
[bench-log.md](bench-log.md#light-load-expiry-traced-to-a-stalled-lane-november-9)
has the evidence.

The fix retires handle-less history entries as each ACK finishes, requests
reported retirement once loss handles pin half the history, checks numbers
before allocating them, and keeps the last history numbers for probes and
control. In matched repeats it raises most 2G and 5G directions by 22–116%
and removes the observed collapses; four-flow L→R at 5G falls 14% because the
left daemon's busiest worker reaches 96% CPU.
[bench-log.md](bench-log.md#sent-history-headroom-removes-the-lane-stall-november-9)
records the comparison.

New `tx_admission_drops` and `handoff_drops` subsets of `queue_drops` show
that high-load input loss is admission, not handoff overflow. A trace pins it
on one worker: the receiver of the peer's lane 1, which carries every ACK
packet, holds most of the transmit buffers as queued sources and unreturned
credits, so the other readers refuse input.

Audit step 3's diagnostic builds settle the larger question. Disabling the
shared sender recovers 6.75 / 15.66 Gbit/s on the loopback check, close to the
pre-integration 7.76 / 16.70, and roughly doubles delayed-path delivery until
four cores saturate. Fixing BBR's rate and window gains only 5–16% on the
delayed path. The shared-owner protocol is the limit; tuning inside it will
not reach the gates.
[bench-log.md](bench-log.md#the-shared-owner-sender-is-the-throughput-limit-november-9)
has the data.

Design section 9 now specifies the replacement: published controller state
read under a sequence check, one atomic inflight counter and one atomic
pacing clock per group, send records kept by each lane's owner, one report per
ACK to the controller, and ACKs sent from the receive owner under a per-worker
control ceiling.

The runtime now uses it. `src/pacing/budget.rs` holds the published state,
the atomic inflight and pacing claims, per-worker send records and the
controller-side sampler. A randomized oracle compares that sampler with the
chronological one across one to four lanes, partial batches, late ACKs after
loss, idle restarts and application-limited marks, and the pinned draft-07
delivery vectors replay identically through it. Grants, the shared sampling
slab and ordered commits are gone. On the decision workload fourteen of
sixteen 2G and 5G directions rise beyond production's range, by 16–129%
([bench-log.md](bench-log.md#replacing-grants-with-a-shared-send-budget-november-9)).
The busiest worker now saturates on ACK handling. The zero-delay loopback
overload check regresses by about a fifth without saturating any core. A
diagnostic traces most of that to partial claims fragmenting sends. Claiming
whole plans recovers the reverse loopback direction with less CPU, but loses
18% in one decision-workload direction and was rejected. A faster window
retry does not help. No performance gate has passed.

### Next, in order

Stages 2 through 5 close only when their gates pass. Work through this list;
each item is one commit with its tests, both kernel suites, and a bench-log.md
entry when it changes performance. Items 1 to 3 finish the
[November 9 throughput audit](#november-9-throughput-audit) below, whose
rules apply to all of them.

1. **Replace the grant protocol in the runtime.** Done (see above). The
   earlier split into "charge atomically" and "move records into lane
   histories" could not land as two commits: without per-batch grants the
   ordered sampler has no epoch to wait for.
2. **Send ACKs from receive owners.** Measured and rejected. Steering each
   ACK to the lane whose peer owner needs it, and sending it on one of the
   receive owner's own lanes, both cut ACK-buffer drops but moved delivery
   between directions. At sixteen flows every worker already runs at 79–99%
   of a core, so moving ACK work around cannot help, and a pool of four
   reports per worker changed nothing on the single-flow target
   ([bench-log.md](bench-log.md#whole-plan-claims-and-acks-routed-to-their-peer-owner-november-10)).
3. **Size capacities** (audit step 5). The ACK-box pool is done: 32 boxes per
   worker, with a newer ACK replacing one still waiting for the same lane,
   remove ACK-buffer drops and raise ten of sixteen decision directions by
   5–37% ([bench-log.md](bench-log.md#more-ack-boxes-and-coalescing)). Remaining:
   per-session retention credit that busy workers can borrow and shared receive
   slots per worker, each sized from the delayed and lossy rows, with memory
   cost reported. Target one flow at 5 Gbit/s at 7.5 ms with 0.5% and 1% loss
   on four workers, within two to four cores per daemon. That target is out of
   reach in the current design: with the `tolerate_random_loss` switch one flow
   reaches about 1 Gbit/s per direction, where its single transmit worker
   saturates, and one generator process offers only about 2.5 Gbit/s. It
   returns with stage 5's single-flow striping.
4. **Finish stage 3.** General application-limited detection is done: a
   per-group unsent-data mask starts draft 07's bubble, which removed the
   warm-up collapse on the lossy target
   ([bench-log.md](bench-log.md#application-limited-bubbles-from-unsent-data-november-10)).
   The container check with `tc netem` loss and reordering is done:
   `benches/netem_check.sh` passes with no duplicate delivery and a flat
   peak of about 137 MiB per daemon. The loss sweep is recorded
   ([bench-log.md](bench-log.md#stage-3-loss-sweep-november-10)): 0.1% costs nothing
   measurable and 1% halves one 2G direction under draft 07, but 5% loss,
   independent or in bursts, collapses delivery below 11% of even a 0.5G offer
   because draft 07 treats sustained loss above 2% as congestion. Stage 3's
   work items are done; its 5 Gbit/s lossy-path gate stays open and returns in
   stage 5, where the 5% rows need forward error correction or a
   loss-agnostic response.
5. **Close the stage 2 gate:** 20 Gbit/s each direction locally at inner MTU
   1500, plus the small-frame burst rows. November 19: the rate is reached
   with sixteen workers per daemon (checkpoint at the top); the margin, the
   frozen profile and the small-frame rows remain. The history of the check
   follows. On November 10 the loopback overload
   check delivers 5.77 / 2.81 Gbit/s at 21 Gbit/s requested, after draft 07's
   three-quantum offload budget lifted the window-limited R→L sender by 71%
   ([bench-log.md](bench-log.md#three-quantum-offload-budget-november-10)). On
   November 11 the window RTT floor (design section 9) lifted the weaker
   direction again, to 5.49 / 5.70 Gbit/s
   ([bench-log.md](bench-log.md#sizing-windows-from-at-least-one-ack-delay-november-11)):
   the busiest threads now run at 98% and 83%. The 98% thread is the one
   worker that reads every QinQ flow, and it also receives the R→L lanes it
   owns. A trace shows L→R senders idling for want of its input, while its
   receive socket overflows and BBR cuts R→L after the losses. Letting tun
   spread reads (one tag, distinct ports per direction) lowers delivery and
   costs 23% more CPU per bit
   ([bench-log.md](bench-log.md#whether-the-single-qinq-reader-limits-the-loopback-check-november-11)).
   Thirty-two receive buffers instead of eight cut its overflows by 81% and
   raise the total 11%, but move capacity from L→R (−14%) to R→L (+37%) and
   were rejected
   ([bench-log.md](bench-log.md#receive-buffers-for-a-busy-reader-november-11)).
   Next: keep receive work off the worker that reads the TAP, or split TAP
   reading inside the daemon, so the two directions stop sharing one core.
   Placement alone cannot close the gate: at about 0.74 of a core per Gbit/s
   (both ends together) sixteen daemon CPUs top out near 10.8 Gbit/s each
   way, so the per-bit cost must fall by almost half. Sending batches takes
   about 25% of busy cycles (`sendmmsg` alone 11%), TAP writes 15%, receive
   processing 11%, and applying ACK reports to frames (`stage_recovery`)
   7.6%. On the decision workload sending takes 30%, TAP reads and writes
   15% each and `stage_recovery` 3%, so the per-frame I/O path is the general
   target and the journal's per-packet bookkeeping a loopback-rate one
   ([bench-log.md](bench-log.md#receive-buffers-for-a-busy-reader-november-11)).
   A 9000-byte outer path does the halving where the path allows it: the
   loopback check reaches 24–29 Gbit/s in total at 46–61% of a core per
   Gbit/s, up to 18.4 Gbit/s in one direction, with no thread saturated
   ([bench-log.md](bench-log.md#a-9000-byte-outer-path-on-the-loopback-check-november-12)).
   Next on that path: find what holds the weaker direction back when CPU
   does not, starting from the reordering and socket overflows.
   Waking only sleeping workers removed most of the 5–6% spent writing
   eventfds and landed: +2.5% on the loopback total, +0.9% median on the
   decision workload
   ([bench-log.md](bench-log.md#waking-only-sleeping-workers-november-11)).
   Arming the worker timer only before blocking cuts `timerfd_settime`
   calls by about half. It first won six of eight paired loopback runs on
   throughput, which an A/A run shows is noise; retested on CPU per
   delivered Gbit/s at the offer-limited 4G point, it used less in seven of
   eight alternating pairs (median −2.0%) and landed on November 12
   ([bench-log.md](bench-log.md#arming-the-timer-only-before-blocking-november-11)).
   Since November 14 the deadline goes to `epoll_pwait2` instead, so no
   timer is set at all where Linux 5.11 or later runs
   ([bench-log.md](bench-log.md#deadlines-through-epoll_pwait2-november-14-landed)). Sixteen workers per daemon raise the loopback total 36–38%
   with no thread saturated; there the limit is receive-socket overflow,
   which the container's 416 KiB receive buffer (no `CAP_NET_ADMIN` in the
   initial namespace) makes worse than a root deployment's 8 MiB
   ([bench-log.md](bench-log.md#sixteen-workers-per-daemon-november-11-exploratory)).
   The small-frame rows were rerun on November 12. They show the same two
   limits in another form: per-frame cost about 45% above the pre-recovery
   build, and transmit work tied to tun's uneven queue hash, which leaves
   some workers idle while the busiest readers saturate
   ([bench-log.md](bench-log.md#small-frame-rows-at-the-current-build-november-12)).
   UDP lane locality keeps transmit work on the reading worker. Dropping
   it in an exploratory patch, with balanced lanes, delivers 15–19% more
   at the paced point but 18–20% less under overload, at 21–26% more CPU
   per frame, so it was rejected
   ([bench-log.md](bench-log.md#without-udp-lane-locality-exploratory-rejected)).
   A first try spread the frames of reads that filled a whole batch, but
   under this load every read returns one UDP super-frame with the read
   limit at one, so it never fired
   ([bench-log.md](bench-log.md#spreading-only-after-a-full-tap-read-exploratory-never-fired)).
   A second try keyed on pending TAP inputs cannot fire either, because
   no read starts while inputs are pending. A real test needs a signal
   from outside the read path, such as how often reads find data at once
   or the reader's busy share, a counter showing how often it fires, and
   no reordering for a flow that changes lanes. Expect little from it:
   both measured points already overload the readers (20–28% missing at
   40M), so such a signal would fire at both, and the no-locality run
   already shows that regime losing 18–20% unlimited. The per-frame cost
   (about 45% above the pre-recovery build) was the better target, and it
   turned out to be spread thin. A cost history shows 8% arriving before
   the sender and the rest with sender and recovery, where intermediate
   builds are paced too low to compare. Phase profiles of both builds put
   the growth in transmit bookkeeping: releasing ACKed frames (about 280
   cycles per frame), staging ACKs (180) and reserving and settling pieces
   (215). Four candidates were tested against written bars: a frame
   layout, releasing ACKed frames without the cleanup queue (which only
   moved the cost), an expiry heap with inline keys and branchless sifting,
   and that heap with a counter-first coverage layout. The heap lowered
   cost per frame in all six of its pairs and raised unlimited delivery
   2–7%, but no candidate's median reached its 3–5% bar at those overloaded
   points ([bench-log.md](bench-log.md#where-the-small-frame-cost-comes-from-november-12)).
   Retested once with the project's efficiency method (offer-limited
   point, eight alternating pairs, an A/A run alongside), the heap cut CPU
   per frame 4.2% and landed
   ([bench-log.md](bench-log.md#the-expiry-heap-at-an-offer-limited-point-landed)).
   Giving one worker several TAP queues would not help the
   idle workers: under a random hash, a worker owning two of sixteen queues
   is as likely to get no flow as one owning one of eight (about 12% each
   with sixteen flows). Only flow-aware steering would even them out, and
   tun's steering programs are eBPF, which deployment excludes; with many
   flows the gap mostly closes on its own.
   One small-frame flow reaches 0.61–0.67 M frames/s, limited by one
   thread. 60-byte frames match 64-byte ones; 128-byte frames are lossless
   at 0.92 M frames/s paced, and unlimited R→L trails L→R by a quarter to a
   third. QinQ 128-byte frames reach the same total with the split
   reversed (2.18–2.31 / 3.32–3.53 M frames/s).
6. **Stage 4** is done as of November 12. OVS joined the composition
   matrix, and the panic audit converted the last locally bounded indexing in
   the encoders and the batch planner: explicit panics are gone, untrusted-input
   parsers and the worker's packet paths are fuzzed and checked, and seccomp
   fault injection covers worker and thread-start failures. TAP persistence
   and descriptor handover, including a failed exec after a passing probe,
   double-fork readiness, the systemd unit, the VRF and composition tests and
   the V03 lifecycle cases are done.
7. **Stage 5:** profile what remains and try its candidates behind switches.
   As of November 13 the ACK-path fix has landed as `daemon.control_lane`,
   off by default, and measured on the decision workload
   ([bench-log.md](bench-log.md#a-control-lane-for-acks-november-13)). The flow
   table every TAP reader shares has replaced the per-reader tables under
   `balance_flows`: with both switches on it cuts the worst decision-workload
   reordering from 1.03 million frames per direction to 45,000 with
   delivery level or higher, and stays within 2% on the loopback check.
   Both switches are on by default (decision 5). The per-frame budget
   ([bench-log.md](bench-log.md#the-per-frame-cost-budget-november-13)) is about
   7,000 busy cycles per frame event per daemon, spread over ten parts, so a
   four-core R86S-class box could carry only about 10 Gbit/s. The top-down
   budget for 20 Gbit/s each way is in design section 13.1: 2,200–3,150
   cycles per frame event for kernel and userspace together, against about
   6,480 now, with a per-operation target that sums to about 2,060, and a
   memory-bandwidth limit that rules out the receive-side reassembly copy.
   Coverage planes (3–6%), a merged piece-reservation pass (about 2%) and
   receive admission without slot scans (about 2–3%) landed. Inline packet
   pieces, the first part of the compact per-packet record, showed no gain
   ([bench-log.md](bench-log.md#inline-packet-pieces-november-13-rejected)): the
   remaining per-packet costs are mostly per frame. Next, each judged on
   the full-size efficiency point (rotating rounds with an A/A copy):
   offload frames carrying TAP GSO super-frames with deferred checksums
   (design section 6), which divide per-frame work by up to 44 for GSO
   traffic. They land in four steps behind the optional handshake bit, and
   nothing changes on the wire unless `daemon.offload_frames` advertises it.
   Step 1, the DATA offload flag, its length bounds and the negotiated bit,
   has landed, and so has step 2, the receiver: offload frames take runs of
   ordinary reassembly slots and reach the TAP with their virtio-net header
   or segmented in software, at no measurable cost to ordinary traffic
   ([bench-log.md](bench-log.md#receiving-offload-frames-november-13-landed)).
   Step 3, the sender, and step 4, the measurement, landed the same day
   ([bench-log.md](bench-log.md#sending-offload-frames-november-13-landed)): the
   sender cuts each super-frame into runs of up to two reassembly slots
   (12 segments of a 1500-byte MTU), and with both daemons on it CPU per
   delivered bit fell 14.7%. Whole 64 KB super-frames saved 23% but left a
   receiving lane room for only eight of them, and one round collapsed
   under receive pressure. Four-slot runs saved another 7.7% on that point
   but collapsed on a lossy path, losing 52–92% of frames, so runs stay at
   two slots; even those lose more frames under loss than ordinary frames.
   Whether to turn it on by default is decision 8, decided off at the time
   and turned on by default on November 20 (see that checkpoint).
   Receive without the reassembly copy was tried in four builds on November
   14 and rejected: each cost 15–20% because TAP writes stopped coalescing,
   for a cause not yet found
   ([bench-log.md](bench-log.md#receive-without-the-reassembly-copy-november-14-rejected)).
   Transmit sockets now force 2 MiB send buffers where `CAP_NET_ADMIN`
   allows, as receive sockets force 8 MiB; neither takes effect in the
   unprivileged test containers. The user asked for all three of: the cause
   of the coalescing failure (parked after a diagnostic build itself failed
   to run), receive capacity under loss, and fewer cross-worker wakes.

   Receive capacity under loss: on the routed 4.5 ms path with 1% loss
   ([results](../../benches/offload-lossy-path.json), arm `run0`) a receiving
   daemon refused 47,000–95,000 datagrams for want of slots and expired
   17,000–29,000 frames incomplete, each holding its slot for the full
   100 ms. Its sender meanwhile expired 2,200–4,500 partly sent frames and
   about 440,000–800,000 sent but not fully acknowledged, yet never sends
   the FRAME_ABANDON (origin 0) that design section 6 requires, so the
   receiver keeps those frames until its own deadline, which starts at the
   first piece's arrival and so runs well past the sender's under backlog.
   Senders now announce such frames with origin-0 FRAME_ABANDON, batched
   on the frame's lane. On that path frames lost fell from 7.7–11.3% to
   2.2–6.1% in six of six rounds, refused datagrams about fourfold, and
   the full-size efficiency point did not regress
   ([bench-log.md](bench-log.md#announcing-abandoned-frames-november-14-landed)).
   Receivers still refuse 6,000–28,000 datagrams per daemon there, so
   capacity under loss stays open. Workers already write a destination's
   eventfd only while it sleeps, so most wakes left are at light load. A
   blocking wait now passes its deadline to `epoll_pwait2` instead of
   setting the timerfd, which cut CPU per delivered bit 1.3% at the
   median against HEAD's copy over 12 rounds
   ([bench-log.md](bench-log.md#deadlines-through-epoll_pwait2-november-14-landed)).
   It also slept up to 50 µs of timer slack past each deadline, which
   raised frames lost on the lossy path from 3–8% to 8–25%; workers now set
   their slack to 1 ns, which brought loss back down (0.5–4.9%) and kept
   the CPU saving
   ([bench-log.md](bench-log.md#timer-slack-under-epoll_pwait2-november-14-landed)).
   Frame coverage now keeps in-order ACKs of a clean frame as a prefix
   length instead of plane bits, which cut CPU per delivered bit 3.8%
   at the median on the full-size point
   ([bench-log.md](bench-log.md#an-in-order-ack-prefix-in-frame-coverage-november-14-landed)).
   Rerun after FRAME_ABANDON, offload frames still lose more on the lossy
   path (median 2.2% against 1.5%), so decision 8 stands, though the gap
   has narrowed from 11–27% against 4–13%
   ([bench-log.md](bench-log.md#offload-frames-on-the-lossy-path-after-frame_abandon-november-14)).
   The same prefix for receive coverage was rejected (−0.3% over 12
   rounds). Partial checksums (decision 9, design section 6) removed both
   per-frame checksum passes for 2.5%
   ([bench-log.md](bench-log.md#partial-checksums-for-ordinary-frames-november-15-landed)).
   Frames read from the TAP singly with a partial checksum are still
   completed at read time and could take the same path. The user then
   chose sender bookkeeping. Per-packet send records measured at about
   20 cycles, so the per-packet record plan was dropped; moving coverage
   planes out of line, the first step of one hot line per frame, measured
   nothing either, since frame slots are reused LIFO and stay cached
   ([bench-log.md](bench-log.md#per-frame-state-out-of-line-november-15-rejected)).
   A fast path that frees retained, fully acknowledged, unmapped frames in
   the ACK pass landed: −2.8% on the small-frame point, level on the
   full-size point
   ([bench-log.md](bench-log.md#freeing-retained-frames-in-the-ack-pass-november-15-landed)).
   Expanding a super-frame's segments in runs, paying lookups, accounting
   and counters once per run, landed next: −1.9% on the small-frame point,
   −1.0% on the full-size point
   ([bench-log.md](bench-log.md#expanding-super-frames-in-runs-november-15-landed)).
   The send-side retained transition the design names next costs about 20
   cycles per frame, below what either point resolves. Then one flow
   striped with a receive-side reorder stage (decision 7).
   The kernel figures can only be confirmed on an R86S-class box with real
   NICs; the remote 7.0 host stands in until then. The kernel test
   `tap::read::tests::real_tap_reads_preserve_every_frame_and_use_one_enter_per_batch`
   failed in 3–5% of runs: the TAP's queueing discipline dropped some of its
   raw sends, and a read finding the queue empty could leave a gap before a
   later read in the same batch. It now replaces the qdisc with `noqueue`
   and accepts in-order reads with gaps, and passed 150 of 150 runs.
   `foreground_readiness_dns_refresh_forwarding_and_signal_shutdown`
   (tests/cli.rs) also timed out once on 6.8 with its 10 s wait and passed
   on rerun; its waits span a DNS refresh and two daemon starts.
   `segmented_sends_follow_available_tap_offloads` (examples/udp_load.rs)
   failed once on 7.0 when a stray 100-byte frame came before the
   super-frame it reads; that read now skips non-IPv4 frames.
   `workers_forward_both_directions_and_reconnect_after_restart`
   (tests/linux_runtime.rs) failed once on 7.0 on November 15: after the
   restart one frame on lane 2 was repaired twice and expired while the
   receiver had registered no lane 2; it passed three reruns.
   `a_flooded_session_neither_allocates_nor_corrupts_its_neighbour` timed
   out once on 6.8 the same day waiting 5 s for the quiet session's first
   frame after carrier, and passed three reruns. A peer
   with one lane keeps ACKs and
   data on lane 0 and can still defer ACKs under loss; a separate number
   space for control (a 65th lane ID with its own receive table) would cover
   it if that case matters.

If evidence shows a gate cannot be reached within the current design, write
that conclusion with its evidence in bench-log.md and here instead of trying more
small changes.

## November 9 throughput audit

The audit starts from these facts. The last build before the shared sender
delivered 7.76 / 16.70 Gbit/s on the loopback QinQ check. Connecting the
sender, ACKs and recovery cut that to about 2 Gbit/s, and the routed 4.5 ms
path delivered 0.5–0.9 Gbit/s per direction against gates of 20 Gbit/s
locally and 5 Gbit/s over a lossy 4.5–7.5 ms path. About two dozen
single-change candidates had each been judged by one sweep, which cannot
separate 10–30% effects from run-to-run variation.

Rules it adds to "Rules for every change":

- Do not start another one-constant candidate until steps 1 and 2 are done.
- The shared sender's contract is provisional and may change with evidence:
  one coordinator on worker 0, epoch batching with ordered commits, the
  aggregate burst cap of min(quantum, 64 datagrams), the 4 MiB/s control
  ceiling, the `8192 / workers` retention split and 32 ACK boxes per worker.
  Any replacement must keep one congestion budget per path group, account for
  every transmitted byte including partial sends, sample delivery rate
  exactly, and keep each packet's send before its ACK.
- For every step, write in bench-log.md the hypothesis, the result that would
  confirm or refute it (written before running), the median and range over
  the repeats, and the decision. Keep rejected patches in `benches/`.
- Update this checkpoint and README's status after each step.
- If evidence shows a gate is unreachable within the current design, stop and
  write that conclusion with its evidence instead of trying small changes.

Its steps, in order:

1. **Make measurements able to decide.** Done. The decision workload is the
   routed 4.5 ms path with bridged individual QinQ frames, four workers, 4 and
   16 flows, 0.5/2/5 Gbit/s and 0%/0.1% loss; 44-segment GSO stays an
   overload check only. Five production repeats measured the noise, and the
   generator's timer slack was found and removed.
   [bench-log.md](bench-log.md#decision-workload-and-its-noise-november-9)
2. **Explain light-load expiry with a trace.** Done. The `trace` feature
   attributes each never-submitted frame's lifetime. Verdicts: one stalled
   lane while others had credit, confirmed; dropped ACK records mattered by
   stranding sent history, not through a congestion response; ProbeRTT,
   Drain, burst refusal and closed issuance were rejected at under 5% each.
   The fix and its regression tests are in.
   [bench-log.md](bench-log.md#light-load-expiry-traced-to-a-stalled-lane-november-9)
3. **Measure the coordination ceiling.** Done. The no-coordinator diagnostic
   recovers most of the pre-integration rate and the controller bypass does
   not, so the shared-owner protocol is the limit.
   [bench-log.md](bench-log.md#the-shared-owner-sender-is-the-throughput-limit-november-9)
4. **Redesign the coordinator and amend the design.** The section 9
   amendment, its equivalence oracle and the runtime replacement are done and
   measured. Sending ACKs from receive owners was measured and rejected.
5. **Size capacities for the path.** In progress; item 3 of "Next, in
   order". The ACK-box pool is sized. Only after steps 2 to 4: per-session retention credit that busy
   workers can borrow, shared receive slots per worker and the ACK-box pool,
   each sized from the delayed and lossy decision rows with memory cost
   reported. Target: one flow at 5 Gbit/s at 7.5 ms with 0.5% and 1% loss on
   four workers, within two to four cores per daemon.

## November 8 checkpoint

The November 9 checkpoint supersedes this section's next steps.
Performance policies remain those of `35ed011`: bounded fresh expansion,
corrected routed benchmark ordering, failed-ACK retry and early ACK-buffer
recycling are retained. Subsequent parser hardening replaces the ancillary
metadata conversion's `unwrap` with a checked four-byte slice operation.
That cleanup passes 360 ordinary release-musl tests, strict Clippy, formatting
and all 98 ignored tests on each of Linux 6.8 and 7.0, including the full
returned/filtered-PTB and upward-retry checks. The latest completed performance
comparison rejects early successor requests and receive-side ACK retention. Both pass their documented correctness suites,
but the first still collapses under GSO overload and the second regresses
bridged input. [bench-log.md](bench-log.md#successor-requests-and-ack-retention-do-not-fix-both-input-paths-november-8)
contains the patches, all 24 measurements, drop attribution and test limits.

No 20G local, 5G routed-loss or universal overload-plateau gate has passed.
Next, measure ACK-box residence and receive-credit occupancy against owner
service, and profile the bridged worker that reaches 95.5% CPU plus kernel
softirq cost. The earlier claim that no thread approaches saturation does not
cover this profile. Preserve physical-send ordering and ACK/loss barriers in
any sender redesign. Stage 4 TAP lifetime/restart and production panic work
remain open; stage 5 must revisit every original performance gate.

## Rules for every change

- `libc` is the only dependency of the library. Feature-gated crates
  (`dns`, `uuid-compat`, `bin`) are the only exceptions, as the README lists.
- Every public item has a doc comment. Every `unsafe` block has a `// SAFETY:`
  comment on the line above. Use `const fn` where a function can be one.
- The transport core never touches ordinary files, environment variables or stdio.
  Kernel interfaces (sockets, ioctls, `/dev/net/tun`, `timerfd`, `eventfd`,
  `epoll`, `getrandom`) are fine. The optional iphost layer uses the selected
  resolver's facilities as documented in config-model.md.
- No async runtime, no wall-clock values on the wire, no host-specific facts in
  the repository.
- Keep strict flow pinning unless measured handoff costs justify relaxing it.
  A frame and its repairs always stay on their originally selected lane.
- Do not use eBPF; production deployment cannot depend on permission to load it.
  Classic socket BPF receive steering keeps its ordinary-hashing fallback.
- No locks or allocations on hot paths. Protocol transitions take supplied
  monotonic time and make no syscalls. Batch socket I/O, queue notifications
  and timer updates; measure before claiming a performance improvement.
- Production code must not panic, including through unchecked indexing,
  arithmetic or `unwrap`/`expect`. Handle failures without losing published TAPs.
  Test assertions are allowed; panic-abort and catch-unwind are not substitutes.
- Published TAPs survive transport failures and descriptor-preserving restarts;
  removal requires an explicit instruction. External renames are authoritative:
  use device identity, never restore the configured creation name.
- Receive admission checks cookies, wire validity and protocol state on the
  bound socket, regardless of sender address or port. Transmit destinations
  come only from configuration or the optional resolution layer.
- Integers on the wire are big-endian and encoded explicitly. Never cast a
  struct to bytes.
- A new branch, parser, state machine or table gets a unit test that fails
  when it breaks. Kernel behaviour gets a case in a `#[ignore]` container
  test. Protocol state machines are tested as pure functions on fixtures
  before they touch a socket.
- Before finishing a step, run:

  ```sh
  cargo test --target x86_64-unknown-linux-musl
  cargo clippy --target x86_64-unknown-linux-musl --all-targets -- -D warnings
  cargo fmt --all -- --check
  ```

  and run every `#[ignore]` test in a disposable container that has
  `/dev/net/tun`, `CAP_SYS_ADMIN`, `CAP_NET_ADMIN` and `CAP_NET_RAW`. The test
  binaries are static, so any minimal image works. Build with
  `cargo test --no-run`, copy the test executable in, run it with
  `--ignored`, and delete the container afterwards, also on failure. With an
  unprivileged Incus or LXC container, add the tun device node before the
  first start; hot-adding it to a running container fails.
- One step per commit. The commit message names the step, for example
  `wire: v1 header and record codec`.

## Module map

The target layout. Create files when their step arrives, not before.

| File | Owns | Step |
| - | - | - |
| `src/uuid.rs`, `src/mac.rs`, `src/sha256.rs` | Identity types | done |
| `src/socket.rs` | Receive and transmit sockets | done, extended in 2 and 3 |
| `src/tap.rs` | TAP ownership and frame I/O | done, extended in 2 |
| `src/sys.rs` | Thin `libc` wrappers | grows as needed |
| `src/wire.rs` | v1 header and record codec | 1a |
| `src/handshake.rs` | Roles, tags, four-message handshake | 1b |
| `src/config.rs` | Parsed configuration types and validation | 1c |
| `src/counters.rs` | Atomic counters | 1d |
| `src/spsc.rs` | Bounded single-producer single-consumer queue | 1e |
| `src/worker.rs` | Pinned worker loop: epoll, eventfd, timerfd | 1e |
| `src/runtime.rs` | `run()`, `Control` handle, thread ownership | 1e |
| `src/bin/unquic.rs` | Daemon commands, signals and the status report (feature `bin`) | 1f, extended in 4 |
| `src/bin/unquic/config.rs` | TOML file and resolver selection | 1f |
| `src/bin/unquic/daemon.rs` | Double fork, readiness, PID and status files, unit template | 4 |
| `src/bin/unquic/restart.rs` | Handover format 1: probe, re-exec, adoption, reload | 4 |
| `src/dns.rs` | Hostname resolution above the transport (feature `dns`) | 1f |
| `src/tap/link.rs` | rtnetlink queries for TAP reattachment and queue length | 4 |
| `src/reassembly.rs` | Receive windows, frame assembly, TAP write queue | 1e, extended in 2 |
| `src/pack.rs` | Flow selection, segmentation and record packing | 1e, extended in 2 |
| `src/ack.rs` | ACK generation and processing | 3 |
| `src/loss.rs` | RTT, loss detection, PTO (RFC 9002 parameters) | 3 |
| `src/pmtu.rs` | DPLPMTUD per lane | 3 |
| `src/bbr.rs` | BBRv3 (draft 07) | 3 |
| `src/pacing.rs` | Grants, pacing deadlines, control ceiling | 3 |
| `src/pacing/budget.rs` | Section 9 replacement: published state, atomic inflight and pacing, per-ACK sampler | 3 |
| `src/stripe.rs`, `src/reorder.rs` | Striped flows: handing frames to a stripe's writer and restoring their order | 5 |
| `src/trace.rs` | Diagnostics-only event rings (feature `trace`) | done |
| `src/profile.rs` | Diagnostics-only cycle accounting of worker phases (feature `profile`) | done |

## Stage 1: socket and device foundation — complete

Goal: two daemons on one host forward Ethernet frames between two TAPs over
UDP, with the real handshake, the real wire format and worker ownership, but
without repair, packing or congestion control. Datagrams stay at the 1232-byte
baseline.

### 1a Wire codec (`src/wire.rs`) — complete

Implemented in `src/wire.rs`, with fixed datagram vectors in
`tests/vectors/wire-v1` and rejection/round-trip tests in `tests/wire.rs`.
Musl tests, Clippy, formatting and the isolated foundation kernel test pass.

Implement section 6 exactly.

- `Header` with the 48-byte layout, `encode(&self, &mut [u8; 48])` and
  `decode(&[u8]) -> Result<Header, WireError>`. Reject wrong magic, version
  other than 1, nonzero flags, and a record-area length that does not equal
  the remaining payload.
- `Record` enum with one variant per type in the section 6 table, each with
  the exact body. `PADDING` carries only a length. `DATA` borrows its piece
  bytes from the input buffer; do not copy.
- A datagram parser that validates the whole record area before returning
  anything: at least one record, at most 64, exact lengths, reserved bytes
  zero, DATA offset plus piece length within total length and total length
  between 14 and 9022, ACK ranges 1 to 32 strictly descending and disjoint
  and nonadjacent with nonzero endpoints, handshake records alone in their
  datagram with zero tag, lane and packet number.
- Encoders for every record that write into a caller-provided slice and
  return the length, with no allocation.
- Tests: round-trip every record type; one hand-written byte vector per
  record type checked byte for byte, kept as the interoperability vectors
  section 16 asks for; a rejection test per rule above, including a valid
  datagram followed by one bad trailing byte.

Done when a buffer can be parsed and re-encoded to identical bytes for every
record type and every rejection rule has a failing input.

### 1b Handshake (`src/handshake.rs`) — complete

Implemented with automatic tag election, nonblocking tag generation, pure
liveness transitions and protocol regression tests in `tests/handshake.rs`.
The handshake and frame-window model cases now exercise real types in
`tests/handshake.rs` and `tests/reassembly.rs`; the old model files are removed.
Musl tests, Clippy, formatting and the isolated foundation kernel test pass.

Implement sections 5.1 and 5.2 as a pure state machine with no I/O.

- `Role` (elected initiator or responder), `Tag` (nonzero 128-bit), `Params`
  (12 bytes from section 5.2), `Connection` (confirmed `(I, R)` pair plus
  negotiated params).
- `Session` state: configured, establishing, active, degraded, inactive, plus
  the one pending attempt. Inputs: a decoded handshake record with its
  monotonic receive time, or a timer tick. Outputs: zero or more records to
  send, carrier up or down, and a commit event carrying the new connection.
- Elect roles automatically when unchallenged HELLOs cross: lower tag stays
  initiator; the other endpoint chooses a fresh responder tag. Equal tags
  restart with fresh randomness. Freeze roles once challenged and keep the
  active role separate from the pending role.
- The responder resends its existing challenge for the same pending `I` and
  identical parameters; a changed body with the same `I` is invalid. Pending
  attempts expire after 10 s. HELLO and CONFIRM retransmit every second. Apply
  the four-per-second per-session cap with a burst of four.
- Negotiated frame ceiling is the smaller advertised size, 1514 to 9022.
  A local MTU that needs more is a reported mismatch, not a panic.
- Tag generation lives in `src/sys.rs`: `getrandom` with `GRND_NONBLOCK`;
  `EAGAIN` means "retry later", everything else is an error. The state
  machine takes tags as input so tests use fixtures.
- Tests: port the handshake cases from `tests/design_model.rs` to run against
  these real types. Port the frame-window cases to real reassembly types when
  that module lands, then delete the model files. Add the message-loss, duplicate,
  reorder, simultaneous start and restart cases listed under "Protocol and
  ownership regression cases" in section 14.1.

Done when every handshake model case passes against real types, the old mixed
model file is gone, and the frame tests remain available for stage 2.

### 1c Configuration types (`src/config.rs`) — complete

Implemented raw IPv6 configuration with immutable numeric references and
one-to-many endpoint/peer/session relationships. The optional `dns` layer uses
iphost 0.4.4 directly. Default and DNS-enabled tests, Clippy, formatting, aarch64
checking and the isolated foundation kernel tests pass. Cookie lookup has a
repeatable benchmark; lookup and handshake transitions have allocation checks.

Plain structs the daemon fills from TOML and a library user fills by hand:
`Daemon` (memory ceiling), named `Endpoint` (listen address, listen port,
optional bind device), `Peer` (name, endpoint name, optional raw IPv6 address,
peer port, numeric scope ID, lane count, path group), `Session` (name, peer, cookie,
TAP name defaulting to session name, inner MTU, optional MAC, queue count).
Roles are elected and have no configuration field. Follow
[config-model.md](../config-model.md). `validate()` returns the first error:
duplicate names or cookies via `CookieIndex`, unknown endpoint or peer names,
MTU out of range, port zero.
The core accepts raw IPv6 addresses only; None leaves a peer waiting for an
address without delaying TAP readiness. The optional `dns` layer uses
`iphost v0.4.4` types and resolution to supply IPv6 candidates. It stays outside
the core validator and packet workers. No file or environment access here.

### 1d Counters (`src/counters.rs`) — complete

Implemented atomic totals and gauges with explicit units, Relaxed updates,
Acquire reads and independent snapshots. Owner sets are cache-line aligned;
concurrent-update and wraparound tests pass. Runtime publication remains part
of 1e. Full musl tests, Clippy, formatting and the isolated kernel test pass.

One struct of `AtomicU64` per session, per peer and per lane, with the names
section 12 lists. Workers increment with `Relaxed`; the control handle reads
with `Acquire`. No locks, no strings in the hot path.

### 1e Worker runtime (`src/spsc.rs`, `src/worker.rs`, `src/runtime.rs`) — complete

The 1024-entry SPSC queue is implemented with cached cursors and fixed storage.
Tests cover full-ring ownership, cursor wraparound, endpoint destruction and
one million ordered transfers. Miri also checks the queue with thread preemption.
The pure two-phase commit barrier is implemented in src/handshake/barrier.rs.
Tests cover all 64 workers, stale acknowledgments, retirement, generation
exhaustion, and full command/reply queues. Worker loops, ownership tables and
barrier integration now forward frames with configured or supplied IPv6 peers. The reassembly/window foundation from stage 2 is
also implemented because step 1e requires permanent duplicate suppression.
Baseline segmentation and inner-flow selection are implemented in src/pack.rs.
Tests cover every supported frame length, identity exhaustion, IP fragments,
IPv6 extension headers and allocation-free operation. Scatter/gather encoding
borrows original frame bytes, and the socket APIs now batch up to 64 datagrams
per syscall. Tests cover partial submissions, independent truncation flags and
allocation-free I/O/error paths. The runtime now uses those APIs, preallocated
buffers and retained partial-send suffixes. Its container test covers two workers,
four TX lanes, both forwarding directions, VLAN materialization at 9022 bytes,
carrier loss and restart recovery, with allocation/deallocation checks during
forwarding. Startup checks reserved storage before TAP creation. Candidate
addresses now pass through a bounded control queue and prepare a second socket
set before new handshakes. Tests cover initial supply, an unreachable candidate,
migration and migration back, unchanged-address updates, and two peers/three
sessions per endpoint. Receive readiness is independent per endpoint.
Workers publish session, peer and lane counters in batches. Lane identities are
generation-qualified; tests cover reuse, expiry, duplicate pieces, receive
reservations and post-shutdown aggregation. The full-ring ownership test verifies
buffer/lane returns and barrier completion. Step 1e's container acceptance now
passes; broader pressure and overload coverage remains in stages 2 and 4.

Implement the ownership rules of section 10 under "Worker ownership and
routing (v1)".

- `spsc.rs`: fixed-capacity ring of 1024 entries, one producer and one
  consumer, `try_push` returning the rejected item when full. Test with two
  threads and a counter.
- `worker.rs`: a pinned thread owning one `ReceiveSocket`, its
  `TransmitSocket` lanes, one `TapQueue`, an `eventfd`, a `timerfd` and an
  `epoll` instance. The loop drains the eventfd and every incoming SPSC
  queue, then TAP reads, then socket receives, then timers, then sends. All
  descriptors are nonblocking. Pinning uses `sched_setaffinity`; failure to
  pin is logged through counters, not fatal.
- Owner table: lane and connection tag to worker index, written only by the
  session control owner (worker 0 in v1) and read by all. A datagram that
  lands on the wrong worker is forwarded whole through the SPSC queue to its
  owner; a full DATA queue drops without ACK.
- `runtime.rs`: `pub fn run(config: Config, control: Control) -> io::Result<()>`
  creates TAPs first (so readiness can be reported before any socket exists),
  then sockets, then spawns workers, then blocks until `Control::shutdown`.
  `Control` exposes counters, per-session state, carrier state, shutdown and
  a method to supply a new candidate peer address.
- Data path in this stage: a TAP frame becomes enough DATA records to fit the baseline
  payload ceiling (up to eight pieces for a 9022-byte frame), in separate datagrams of at most 1232 bytes of UDP payload, sent on the lane
  chosen by the flow key of section 8.3. The receiver assembles by frame ID
  into a per-lane table bounded to 64 incomplete or queued complete frames and
  writes complete frames to its TAP queue. Permanent packet/frame windows and
  TAP-write retention are pulled forward from stage 2 so the first runtime
  cannot redeliver delayed repairs. ACKs and repair remain in stage 3.
- Container test `tests/linux_runtime.rs`: two runtimes in one network
  namespace on loopback with different fixed ports and automatically elected
  roles, each with one TAP. Assert the handshake completes, carrier rises
  on both TAPs, a frame written to one TAP arrives unchanged on the other in
  both directions for 60, 1514, 1518 and 9022 bytes, carrier drops within
  30 s after one runtime shuts down, and the surviving runtime reconnects
  after a restart with fresh tags.

Done when the container test passes and no worker ever blocks on another
worker's queue.

### 1f Daemon (`src/bin/unquic.rs`, feature `bin`) — complete

Implemented feature-gated foreground run and UUID provisioning, TOML validation,
lossless uuid-compat conversions, and per-peer iphost resolver selection. Hostname
helpers start after TAP readiness and refresh candidates outside workers.
Parser tests use the documented examples and check rejection and redacted errors.
The isolated daemon test delays DNS until both TAPs exist, observes DATA sent to
a refreshed IPv6 address, checks forwarding and SIGTERM cleanup. Default,
all-feature and uuid-compat tests, Clippy, Rust 1.89 and aarch64 checks pass.
RA/DHCPv6 operation on real resolver networks remains unverified.


- Extend the existing `dns` feature with `uuid-compat` and `bin` as the
  README lists, with `bin` enabling `dns`, and `[[bin]]` gated on `bin`.
  The core keeps raw IPv6 addresses; daemon TOML hosts use iphost types and
  the optional resolution layer feeds candidates into the core.
- Subcommands: `gen-uuid` prints one UUIDv4 from `UnquicUuid::new_v4` and
  exits; `run <config.toml>` parses TOML with `serde` and `toml` into
  `config::*`, validates, and calls `runtime::run` in the foreground.
- Resolution: use the iphost layer on a helper thread after TAP readiness,
  feeding initial addresses and refreshed candidates through `Control`. The resolver mode is a
  config field; never fall back to the system resolver when a bypassing mode
  was selected.
- Readiness and double-fork from section 12.1 come in stage 4, not here.
  Foreground operation is enough to test.
- Test: a unit test that parses the example configuration from section 12
  and a rejection test for each `validate()` rule.

## Stage 2: batched transport — implemented; acceptance profile frozen on November 27 (stage 6)

Goal: the packet rate and CPU baseline of section 13 can be measured. Final
local acceptance requires at least 20 Gbit/s in each direction simultaneously
at inner MTU 1500, with CPU use reported.

Receive processing now budgets expanded datagrams/records/bytes and interleaves
TAP delivery. The record budget matches the TAP-read batch for small-frame
bidirectional fairness. Lane IDs determine receive ownership independently of
reuseport collisions, so consecutive lanes spread across workers. Existing-frame tails can progress under pressure without ACKing
unretained new pieces. Regression tests cover over-capacity bursts, GRO budgets,
TAP WouldBlock and packed tails/heads; admission, queue, expiry and socket drops
have separate counters. Release rate sweeps and residual overload analysis are
recorded in bench-log.md; neither throughput acceptance gate is closed.

The receive foundation is implemented early for step 1e: fixed frame storage,
whole-packet ACK admission, permanent packet/frame windows, terminal bits,
100 ms expiry and retained TAP-write entries. Worker routing, initial memory
reservation checks and batch integration now exist. Socket sends now accept
caller-supplied lane limits and group scatter/gather datagrams through UDP_SEGMENT,
with a tested ordinary-send fallback. Receive sockets can enable UDP_GRO and
borrow each logical segment after ancillary/truncation checks. Worker GSO/GRO paths
pass the container forwarding/restart test and allocation checks. A mixed-cookie,
mixed-owner aggregate test verifies independent rejection and unchanged payload
storage. Fixed receive pools remain below the directional frame/byte ceilings;
per-origin transmit reservations enforce the same bounds through delayed returns.
The multi-record encoder and socket slice-list API are integrated into workers,
with borrowed payloads, bounded descriptors and round-robin batch service.
Batch metadata uses indices/ranges so original buffers can remain owned across
partial sends. UDP expansion now borrows source payloads and rewrites compact
headers. Ordinary frames share bounded payload slabs; dead ranges stay charged
until their slab can recycle. Fixed frame views replace one 64-KiB buffer per
expanded frame. Static worker quotas still need shared credits for skewed,
ACK-retained traffic; fully submitted views are currently released. Tests cover generated sequences, reverse/duplicate delivery,
small-frame bursts, releasing early slots, individual expiry and quiescence with
full return queues. The ten-second bidirectional TAP storm verifies integrity,
duplicate suppression, observed packing and zero allocations/deallocations while
reporting frame drops. The release baseline in bench-log.md now records single- and
multiple-flow small-frame and MTU-1500 traffic, per-direction delivery/loss, process
CPU and per-core CPU/softirq. The original admission-pressure collapse is fixed;
local TAP USO improves both MTU-1500 and small-frame delivery. The sampled
UDP-input sweeps still show small overload declines with eight workers.
Plateau checks and the measured CPU ceiling remain open.
The post-locality profile in bench-log.md records no empty-buffer TAP reads;
receive/TAP delivery and transmit flushing need finer attribution before
another optimization. Its improving instrumented pair does not explain the
remaining declines in uninstrumented repeats.
Unfragmented UDP with at most one VLAN tag uses the TAP reader's owned lanes
when a session has a queue on every worker; measured handoff savings justify
relaxing pinning there.
Stacked VLANs, TCP, fragments, other protocols and sessions with fewer queues
retain strict hashing. QinQ measurements show that full-lane hashing improves
throughput when TAP input concentrates on one queue. TAP queue migration may
reorder UDP frames; a frame and its repairs
keep one lane. The expanded benchmark history measures this reordering without
changing transport storage or admission. See bench-log.md for UDP/TCP comparisons.
The November 6 cookie controls reduce reordering with aligned placement but do
not establish a throughput gain. A separate full-batch queue rotation bug is
fixed with per-lane pending FIFOs. The earlier deferred-frame marker missed
new arrivals between bounded scans. A regression reproduces that inversion;
tests now cover interleaved arrivals, expiry, other-session progress and
connection replacement. Admission/expiry remains bounded to 64 pending
frames per turn, with round-robin service between ready lanes. Encapsulated IPv4/IPv6/Ethernet flow hashing now includes one
inner header while retaining outer identity and strict pinning. Tagged SRv6
release measurements verify that this spreads work and improves goodput;
remaining losses and the throughput gates are still open. bench-log.md separates
these findings from the remaining performance hypotheses.
The final throughput gate remains open. Partial completion, GSO/GRO boundaries, MTU errors
and allocation checks pass. The five frame-model regression cases
now run against the real implementation in tests/reassembly.rs.

VLAN-tagged frames are the expected deployment workload; untagged IP is a
control case. Prioritize 802.1Q/QinQ throughput and overload sweeps during
stage 2, including tags materialized by Linux TAP. Input segmentation and
lane selection parse tags. Output UDP coalescing now preserves up to two
802.1Q/802.1ad tags, with byte-exact kernel tests for both IP versions.
Keep VID, PCP/DEI, stacked tags, frame limits and per-flow ordering intact.
Do not defer this performance coverage to the stage 4 composition matrix.

- `socket.rs`: `recv_batch` with `recvmmsg`, `send_batch` with `sendmmsg`,
  UDP GSO via `UDP_SEGMENT` and GRO via `UDP_GRO` with runtime detection and
  a fallback path that stays correct. On GRO receive, split by the returned
  segment size and validate every datagram separately. Replace the fixed
  1232-byte cap with a per-lane limit the caller passes.
- `pack.rs`: fill one datagram with several records, including a frame tail
  followed by the next frame's head, flush when the queue empties, keep
  GSO segments equal-sized except the last. Property test: any sequence of
  frames packs and unpacks to the same frames.
- `reassembly.rs`: the 65536-packet and 65536-frame-sequence windows of
  section 8.2 with permanent lower bounds and terminal bits, the bounded
  TAP-write queue of section 8.1 with `EAGAIN` retention, receiver deadline
  of 100 ms, and the resource limits of section 8.2 (8192 frames, 64 MiB
  payload per direction, 256 MiB daemon ceiling). Reservation before
  acceptance; under pressure, validated tails may complete existing frames,
  but no packet is ACK-eligible until all its nonterminal DATA is retained.
- TAP reads retain the 64-frame budget and strip internal `IFF_VNET_HDR`
  metadata. The runtime enables checksum offload and completes partial checksums
  in place. UDP/TCP super-frame input uses bounded userspace segmentation from
  the existing pool after one whole-input handoff to the selected lane owner;
  TCP options and sequence/flag semantics are preserved. Compatible complete
  UDP/TCP frames can share a lossless USO/TSO TAP write, preserving per-flow order,
  backpressure and the existing receive deadline. Other frames use single writes.
  Workers use bounded nonblocking io_uring read batches when available,
  draining completions before releasing buffers and falling back to plain reads
  on unsupported kernels. UDP super-frame sweeps improve delivery but still
  miss the 20 Gbit/s gate and show overload declines. TCP output coalescing
  preserves sequence, checksum and header semantics with independent fallback.
- Preallocated buffer pools and descriptor rings in the worker; no allocation
  on the data path after startup. Verify by a test that counts allocations
  with a global allocator wrapper in the test binary.
- Tests: retain the real window tests in `tests/reassembly.rs`; the old model
  file has been removed. Add GRO split boundaries, partial
  `sendmmsg` completion returns the unsent entries, container test extended
  with a 10 s bidirectional frame storm and a check that no frame is
  duplicated or corrupted.
- The Rust UDP_SEGMENT/GRO load tool uses concurrent sockets, per-flow pacing,
  byte validation and duplicate tracking; it reports generator CPU separately.
  Direct veth probes exceed 20 Gbit/s each way. Four-/eight-worker harness
  smoke tests pass with plain UDP. B3 UDP/TCP super-frame input is implemented;
  unsupported offloads remain segmented by the kernel. Direct harness probes
  do not pass the tunnel gate; see bench-log.md for measured transport limits.
- Measure: record frames per second and CPU per core on the container
  loopback in a `bench-log.md` table with kernel version and CPU model. These
  numbers are a baseline until a complete-transport run demonstrates at least
  20 Gbit/s of delivered inner goodput in each direction simultaneously at
  inner MTU 1500. Also measure sustained small-frame bursts (60, 64 and 128 frame
  bytes excluding FCS): delivered frames/s, drops and CPU per direction, with
  single- and multiple-flow cases. Report each direction separately, with loss, CPU including
  softirq, core budget, flow count and the precise measurement layer. Keep
  this requirement open until a repeatable run passes.

The delayed benchmark now uses one endpoint veth NAPI queue. Captures traced
unintended reordering to the old per-CPU receive backlog; the corrected short
diagnostic runs have zero outer reordering and ordinary loss declarations.
This fixes the lab path, not the transport's outstanding throughput gaps.
bench-log.md retains the original results and the before/after evidence.

## Stage 3: recovery and congestion control — implemented

Goal: a production candidate under loss.

Session liveness already uses matching small probes on local lane 1.
ACK, handshake and PROBE_REPLY sends now share the path group's 4 MiB/s
ceiling and sixteen-datagram burst. A fixed scheduler charges successful outer bytes;
throttled handshakes retain one current flight and use deadline-driven retries.
Per-session clocks and tokens track successful submission after deferral.
Configuration groups default binding scopes independently of endpoint names and
ports, and shares explicit group names across endpoints. Tests cover burst
wraparound, byte sizes, failed sends, deferred phases, cancellation, expiry
and multiple sessions. Four reserved feedback buffers per worker carry ACKs
through the existing handoff rings. A shared control queue rotates blocked
groups and returns, with at most 64 construction visits and 64 service visits
per turn. Tests cover rejected packed tails/heads, full handoff and return
queues, stale identities, control-class fairness and actual-send duplicate
spacing. Failed ACK submission retains the reserved snapshot for a 1 ms retry;
stale connection/owner snapshots return to their pool. The `ack_send_deferred`
counter records these attempts separately from incoming ACK-buffer drops.
Incoming ACK transfer buffers now return once history copies their validated
ranges, while timing, pending-ACK accounting and loss fences survive the final
coordinator report. Tests hold that report while reusing every origin buffer,
then check duplicate completion and invalid/stale rejection. Both kernel matrices
pass; reduced light-load buffer drops do not establish a throughput gain.
Incoming ACKs now reach TX-owned histories; DATA and probes use shared
controller grants. Release forwarding, reconnect, allocation and routed-MTU
regression tests pass.
The pure shared grant ledger now reserves credit before handoff, keeps it through
100-microsecond expiry, and consumes each sent/unused report once. Partial
submissions convert only successful outer bytes to inflight charges. Workers
share the send quantum and sixty-four-maximum-datagram byte cap; PTO rounds share
at most two one-datagram grants, with epoch checks on unused reports.
Exact pacing deadlines, delayed completion, duplicate reports, limit reductions,
late ACK/loss settlement and allocation-free transitions have regression coverage.
BBR output, retained report routing, startup accounting and worker enforcement
are now connected. PMTU candidates must fit the current grant quantum and total
congestion window;
limit the candidate size without treating an unconfirmed probe as the effective
MSS. The socket batch API now supports a timestamp/permission callback immediately
before each syscall, including a retry without GSO. Tests force that fallback,
expire a grant before its retry, and verify no packets were sent. Callback
errors leave GSO capability unchanged; partial prefixes retain the successful
attempt's timestamp. Workers now use this check to reject data plans whose
frames expired during message preparation or before GSO fallback. Expiry keeps
bounded cleanup ownership and does not mark the socket blocked. Handshake
attempts revalidate expiry at submission; successful handshake/liveness timers
and PMTU proofs use pre-send time. ACK delay and duplicate spacing share that
timestamp, and the control service ceiling cannot bank a delayed send's elapsed
time. Receive batches retain post-receive time across expansion and handoff.
Regressions inject delayed clocks for these paths.
Receive-side ACK scheduling and range construction now use the existing
reassembly bitmap, with no second history or hot-path allocations. Tests cover
thresholds, gaps, duplicate rate limits, pressure rejection, word/window wrap,
maximum packet numbers, and reset/retirement. Pure sender-history validation now
distinguishes reservations, successful submissions and canceled holes, validates
whole ACKs before mutation, and preserves unresolved charges under window pressure.
Tests cover late ACKs, feedback-only eviction, ring wrap, maximum identities and
allocation-free transitions. ACK application can now yield after a caller-supplied
budget of bitmap scans, range transitions and callbacks. Whole-record validation
precedes application and trims already-acknowledged range boundaries without
discarding late-loss delivery or changing the original-largest RTT reference.
Pending ACKs pin their history window and protect covered
packets from interleaved loss. TX owners also validate queued ACKs before
enqueue and protect their covered packets during mandatory preceding loss
passes. Scans still finish, stale connections cannot block cleanup, and a fully
protected final pass requests continuation without an external wake.
Tests cover a full-window ACK, duplicate-only
scans, floor pressure, competing ACKs, late loss and RTT sampling across yields.
Outstanding-charge scans now yield on a bitmap-read budget, including empty
words. A 128-byte per-history summary skips empty ranges; summary reads consume
the same budget, while dense scans retain one read per packet. Each pass has a
fixed upper packet number and rechecks state after ACK,
loss and eviction; new sends cannot extend a pass. Empty, sparse, full-window,
maximum-number and allocation-free regressions pass. TX owners now run these bounded
scans and retain reports until the controller consumes them.
Worker integration retains the ACK's arrival time and reserves report space
before advancing it. Sender entries now use 16 bytes each, retaining full
`Duration` range and nanosecond precision; 64 histories save 32 MiB compared with
the previous 24-byte entries. Worker submission accounting and incoming ACK
application now use these histories. Outgoing ACKs are now emitted through the shared
control queue. Per-lane MTU probing and bounded payload recovery are connected
to the workers. Complete congestion-control integration remains pending;
implementation-notes.md documents probe feedback, recovery and send-error handling.

The pure draft-07 delivery sampler now has fixed vectors for ACK compression,
idle restart, application bubbles, late ACKs after loss and duplicate suppression.
It preserves a single sample across bounded ACK chunks and counts each physical
transmission once. Allocation checks and sent-history integration tests pass.
The pure draft-07 controller now implements Startup, Drain, ProbeBW and ProbeRTT,
fixed model filters, pacing/window gains, loss bounds and recovery undo. Fixed
cycle vectors and boundary tests cover application limitation, filter expiry,
MTU changes, loss thresholds, RTT probing and a tenfold capacity reduction.
Sampler/controller/grant tests cover partial submissions and late originals.
Steady-state sampling and model updates allocate nothing. Pseudocode/prose
differences and integer rounding are recorded in tests/vectors/bbr-07/README.md.
Runtime feedback ordering, controller ownership and worker enforcement are
connected. Controller creation uses the runtime clock; a one-day-uptime regression
prevents the first ACK from spuriously entering ProbeRTT.
Successful window-use evidence now survives multiple ACKs of one packet-timed
round, including its boundary ACK. Unused reservations do not set it, and an
application-limited idle restart clears it. Zero inflight alone does not prove idle.
PMTU-only delivery samples cannot establish a bandwidth plateau: probe cadence
does not measure application supply. Per-transmission provenance survives
partial sends, flight reuse and late ACKs; mixed DATA/probe ACKs retain normal
capacity evidence. Delivery, loss and RTT accounting remain unchanged.
Application-limited bubbles now come from each path group's unsent-data mask,
following draft 07's prerequisites; congestion-control integration is not
complete.
Reserve sampling metadata against the startup memory ceiling; a full sampling
record in every lane's 65,536 history slots would exceed that ceiling. Use bounded
shared storage and retire only resolved sender-history prefixes, preserving
complete sampling state above the new floor. Constant-work prefix retirement
now stops at reservations/charges and rejects pending ACKs. Regression tests
cover canceled holes, lost and feedback-only packets, ring wrap, maximum
identities, and sampler reuse before a late ACK. Sampling handles now fit inside
the existing 16-byte history entries: ACK and retirement take ownership, loss
only copies it. A live-handle count prevents silent eviction/reset; the final
packet number can retire without wrapping. The shared sampling slab and ordered grant epochs now live in
`pacing::Sender`. Startup allocates at most 65,535 slots across the daemon and
one movable flight buffer per worker. Every slot checks group, session,
generation, lane and packet number. The first completion closes issuance,
including an unused grant; all reports must return before successful runs
commit in timestamp/grant/ordinal order. Commit work has a packet budget and
preserves each transmission's prefix inflight count. Empty groups can enter
feedback for pressure retirement without first reserving a slot. Tests cover
reversed reports, all 64 workers, partial sends, stale identities, bounded ACK
transactions, full-pool PTO/loss/retirement progress and counter exhaustion before
permission to send. Allocation instrumentation covers sorting and 66,000
history/slot reuse cycles; reserved-memory estimates match actual allocations.
Worker zero owns the controllers and ordered sampler; TX workers own histories.
Send-report storage is separate from feedback buffers. RTT uses original receive
time, while delivery accounting uses fresh owner observation time. The
first paced release sweep delivers only 0.67 to 0.76 Gbit/s per direction;
`bench-log.md` records the regression and ongoing scheduling investigation.
Ready completion/feedback batches now use the remaining coordinator budget,
and end-of-turn handoff avoids an extra worker-loop delay.
Request scans retain priority after their first successful grant; regressions
cover continuously ready workers in one group and across groups.
Coordinator feedback can overtake deferred DATA and probe numbers. Local grants
now refresh unsent headers and accounting identities without copying payloads or
extending permission. Regressions cover steady feedback, pacing-held requests,
queued permits, trimmed grants, probe identity and history-pressure retry. The
first three fail on the previous send path and pass with refresh.
Fully successful trimmed grants now retain the never-attempted DATA suffix,
avoiding packet-number gaps and repeated packet preparation. Partial sends,
expiry, PMTU shrink, retirement and overtaking controls still discard or refresh
the affected plans and cancel their reservations. The contiguous-number
regression fails on the previous path; split-frame, partial-send and reservation
cleanup tests pass. Returned plans now compact consumed metadata and append
waiting frames without copying payloads or changing reserved packet bytes.
Refill defers across packet-number gaps. Two matched release sweeps average
2.55 / 2.45 Gbit/s paced and 2.45 / 2.79 unlimited, still far below the gates;
individual directions remain variable. bench-log.md records the remaining loss,
forward decline in one sweep and thirteen reordered frames in another point.
The coordinator now runs a bounded handoff of newly produced local ACK/loss
reports to the shared owner before the next grant pass. A regression reproduces the previous
extra turn with settled local history but an outstanding shared inflight charge;
the same turn now applies the report and still hands off the next foreign permit.
The wider release sweep remains below 1% missing only through 2G offered per
direction; unlimited forward goodput falls 17.2% from its 4G peak. The original
throughput and overload gates remain open.
Earlier completion publication and sharing one bounded grant pass across ready
workers have now been measured in isolated normal-release builds. Neither
establishes a repeatable bidirectional gain, so both remain outside production.
bench-log.md retains their patches, loss/CPU data and limits. Continue bounded
payload recovery, then return to sender profiling and all original performance
gates in stage 5; no gate is waived and recovery is not the asserted cause of
the current scheduling regression.

The pure RTT estimator, loss-deadline calculation, PTO-period backoff and frame
lifetime now live in `loss.rs`, with exact-value and boundary tests. ACK-driven
RTT updates and indexed group PTO timers are connected. RTT-based frame admission
deadlines are connected to retained sources and frame views below.
The pure shared PTO state now limits each expiry to two aggregate probe
permissions, backs off across lanes and requests one loss-declaration pass on
the third unanswered expiry. It then stops ordinary grants and keeps backed-off
probes running until fresh directional feedback. A first matching probe reply
clears the silence count; only a new ACK of eliciting traffic resets backoff.
Tests cover multiple lanes, deferred probes, fresh probe replies,
late/duplicate/feedback-only ACKs, long pauses,
overflow and allocation-free transitions. Runtime grants now enforce the allowance;
workers run bounded loss passes and gate liveness/PMTU probes. Blocked PMTU requests
release their flight buffer; PTO dispatch preempts an ungranted ordinary request.
Pending probe commands survive generation changes with their round.
Once a group stalls, PTO targets rotate across installed sessions, then their
lanes, so an unanswered lane cannot exclude a working peer. Selection uses the
existing session links in constant time. The two-probe allowance and backoff
remain shared. Since November 10 a committed replacement resets the backoff
and silence, and backoff is capped at one second (see stage 4's V03 item).
Due liveness probes survive a busy DATA flight and rotate among sessions before
fresh DATA. Bounded visits and 1 ms history-pressure retries prevent monopolizing
a turn or spinning; the next one-second interval follows successful submission.
Kernel regressions cover busy DATA, history pressure, barriers and socket loss.
The coordinator now closes grants before each PTO loss check and waits for
physical send commits, bounded worker scans and final report returns. The third
unanswered expiry waits for forced settlement before probes. Stable per-worker
message ordering preserves this barrier under queue pressure; accepted ACKs
finish before scans, and new ACKs wait. Tests cover crossed groups, generation
replacement, elapsed loss deadlines and saturated handoff queues. Ordinary ACK
admission also waits for the accepted batch's resulting loss passes, preventing
continuous ACK input from postponing repair indefinitely. A pre-existing scan
finishes before a fresh pass uses newer ACK evidence. Payload repair
is connected through the bounded coverage and journal path below.

Pure per-frame byte coverage now lives in `loss::FrameRecovery`, with two-repair
limits, outstanding-generation checks, late ACK handling and bounded slot reuse.
Word masks are checked against a byte model and allocation instrumentation.
The packer can select exact missing ranges while retaining original frame lengths
and identities. Tests cover header/payload boundaries, partial submissions and
completion after an original piece and its first repair are both lost.
Frame-view storage now follows each worker's actual session quotas, capped at
8192 shared slots; startup accounting uses the same calculation. Tests cover
unequal queue/lane counts, multiple sessions, empty stores and slot recycling.
The pure packet-to-frame journal now reserves a whole packet's mappings before
I/O and unlinks them directly by packet or frame. Loss retains mappings for late
ACKs; expiry releases mappings without settling packet charges. Tests cover
packed tails/heads, partial sends, late ACKs after repair, prepared-plan cancellation,
history-slot reuse, bounded cleanup and allocation-free operations.
A component integration regression now drops a packed frame tail/next-frame head
and its first repair, then delivers both frames through the second repair. It
uses real packer output, receiver ACK ranges, budgeted history/coverage updates
and time-threshold loss detection at 1280/1500/9000 outer-byte ceilings. Late
originals and repairs produce no duplicate frame or double credit release.
This uses a synthetic clock and does not test worker scheduling or throughput.
Workers now allocate stable coverage state and journal mappings against actual
frame quotas and the startup memory ceiling. Successful sends retain payloads;
ACKs, loss and retirement update coverage before the sampler can recycle handles.
Fresh batches leave half the journal capacity for repairs. Coverage work and
frame cleanup yield under separate fixed budgets. Partial sends settle only the
successful prefix, and late ACKs invalidate obsolete repair selections.
A batch stops admitting new frames while the opposite fresh/repair queue waits,
so continuous refill cannot starve that queue. Existing plans and partial-grant
suffixes drain before the normal class alternation.
Sender deadlines use four smoothed RTTs, clamped to 20–100 ms, without extending
the original read deadline. The transmit owner sets that deadline once before
source admission; all expanded children inherit it. Overdue GSO sources discard
remaining children in bulk before expansion or checksum work.
Fresh logical work is now bounded separately at 2 MiB per TX lane, including
unexpanded GSO headers and unsent materialized ranges. One oversized legal
source requires an empty balance. Excess input is rejected before ownership
exchange; successful original submissions and cleanup release exact bytes.
This leaves physical quotas and deadlines unchanged. Tests cover synchronized
QinQ bursts, oversized sources, foreign credits, partial expansion/submission,
repair, cleanup and generation replacement. The matched single-lane release
sweep preserves about 1.9 Gbit/s through overload, instead of falling below
0.6 Gbit/s; eight-lane throughput remains about 1.6–1.8 Gbit/s. Neither original
performance target is met. See bench-log.md for CPU, loss and pressure attribution.

A second bound now limits materialized unsent bytes to 64 discovered UDP payloads
per lane, plus one frame. Remaining source children wait in order; other lanes
continue, and foreign-reader credits wait until sends or expiry reopen capacity.
RX credits and stale generations bypass that hold. Targeted tests cover source
order, credits, cross-lane progress, expiry and 1232/1452/8952-byte payload limits.
The initial delayed bridged sweep improves unlimited delivery to 0.855 / 0.606
Gbit/s while reducing daemon CPU, but ACK-buffer drops and the GSO ceiling remain.
Worker regressions
cover mapping pressure, bounded report processing, partial sends and late-ACK
cancellation. A bidirectional release runtime test drops the original prefix and first repair, verifies
second-repair delivery, then replays late originals without duplication or
hot-path allocation. Sustained impaired-path throughput remains unverified.
Counters now partition expiry into unmaterialized input, unsent/partial/full
transmit frames, and incomplete/TAP-queued receive frames. Worker counters also
separate mapping-capacity rejection from changed selections and record cleanup
and report-staging continuations. These identify work deferred by bounded
budgets without treating all expiry as lost inner traffic.
The current transmit store now indexes exact deadlines in a fixed-capacity heap
and removes pending frames directly. Cleanup visits at most 64 expired frame
views per turn, including already-prepared batches; pre-send checks defer
remaining expired frames without extending their deadlines. Regressions cover
out-of-order admission, slot reuse, source lifetime, blocked sockets and several
full expired batches sharing the cleanup budget.

- `ack.rs`: ACK scheduling (48 packets or 1 ms, immediate on gap), at most
  32 newest ranges, delay capped at 1000 µs, per-lane once-per-millisecond
  duplicate limit, and processing against retained sent entries only.
- `loss.rs`: RFC 9002 RTT estimator and loss detection with the parameters
  of section 8.3 (initial RTT 333 ms, max ACK delay 1 ms, granularity 1 ms,
  packet threshold 3, time threshold 9/8), PTO with at most two probes and
  backoff, "three PTOs without feedback declares outstanding lost once".
- Repair: selective byte-range repair with the two-repair limit, sender
  deadline `clamp(4 * srtt, 20 ms, 100 ms)`, FRAME_ABANDON origin 0 and 1
  with 100 ms lifetime and two retries, LANE_RETIRE with tombstone bits.
- Do not assume an access-line MTU from the audit or a local benchmark. Active
  probing must confirm usable sizes and detect reductions; configured limits
  are constraints, not discovery. This requirement supersedes audit A5's
  fixed-size recommendation for the final runtime. The production NTT NGN
  profile has a 1500-byte outer IPv6 ceiling; other deployments may differ.
  Cap discovery at 9000 outer bytes, including on loopback.
- `pmtu.rs`: RFC 8899 per lane from the 1232-byte UDP baseline, using larger
  confirmed path MTUs up to 9000 outer bytes. Socket I/O, packing and receive
  validation now support 8952-byte UDP payloads. The padded-probe encoder
  borrows shared zero padding for scatter/gather sends. The pure state machine
  now bounds proof history, checks full probe identity/length, narrows the search
  after loss, handles reductions and baseline failure, and retries upward.
  Since November 27 a lane's own ACKs and losses also restart discovery when
  full datagrams are lost while small ones arrive (`pmtu::BlackHole`), where
  timed confirmation alone took three timeouts.
  Deterministic tests cover every supported MTU, stale/forged replies, loss and
  backpressure. Runtime scheduling now visits at most 64 owned sockets per pass,
  routes feedback to lane owners and shares socket state across sessions.
  Probe-connection replacement now rearms confirmation without reopening a
  failed baseline or resetting an unchanged shared-session probe history.
  Since November 27 the workers share one pace for padded probes
  (`Worker::claim_probe`) in place of static slots, and new frames leave a
  lane whose baseline failed until it is confirmed again.
  Keep the hot path allocation-free. Use padded
  PROBE and matching PROBE_REPLY, with `EMSGSIZE` and validated `IPV6_RECVERR`
  Packet Too Big as "shrink now, re-probe later". Local interface MTU alone
  never confirms a path. Reset discovery for new paths and keep TAP MTU
  independent. Preserve `IPV6_DONTFRAG`; probing must be able to exceed a
  cached PMTU without fragmentation (RFC 8899 section 4.5). Socket discovery
  setup and bounded error-queue reads are implemented; a kernel test verifies
  actual PTB quotes, cached-MTU bypass, local reductions and recovery, and GSO
  retention after EMSGSIZE. Worker tests cover actual PTB errors, forged quotes,
  silent size filters, reduction/recovery, shared sessions and repacking unsent
  byte ranges. A release test now connects two real runtimes through a private
  router: every lane confirms 9000, reduces to 1500 with returned PTB, reduces
  to 1280 with PTB filtered, then recovers to 9000 after the real 600-second
  retry interval. It checks bidirectional QinQ frames and captures without outer
  fragmentation or capture drops. DATA-quoted PTB now matches the current
  socket destination, path, connection/generation and exact retained submitted
  header/length. Unsent reservations and hints predating newer MTU evidence are
  rejected. Kernel checks inject forged and valid DATA quotes; pure checks cover
  replay after reduction/reconfirmation and future send times. Retain independent-lane,
  lost-probe and forged/stale-feedback regression coverage.
- `bbr.rs`: BBRv3 as draft-ietf-ccwg-bbr-07 specifies, one owner per sending
  direction and path group, charging outer IP bytes, initial window ten
  datagrams. Pin deterministic vectors derived from the draft's pseudocode
  before optimising anything. Do not substitute a simpler controller.
- `pacing.rs`: the section 9 replacement sender. Each claim charges inflight
  within the published window and takes pacing credit of at most
  min(send quantum, 64 datagrams) from the group's atomic clock; `timerfd`
  deadlines; the separate 4 MiB/s control-traffic ceiling with a 16-datagram
  burst. The current grants with 100 µs expiry and ordered commits are
  measured as the throughput limit and are being replaced.
- Liveness from section 5.3: PROBE once per second on idle, degraded after
  3 s, inactive after 30 s, replacement handshake with automatic election.
- Tests: the BBR and feedback cases under "Protocol and ownership regression
  cases" in section 14.1; a container test with `tc netem` loss and reorder
  inside the namespace proving no duplicate delivery and bounded memory; a
  loss sweep (0, 0.1, 1, 5 percent) recorded in `bench-log.md`. Include RTTs of
  4.5 and 7.5 ms to exercise the real-access target: at least 5 Gbit/s over
  routed IPv6 10G-EPON with nonzero packet loss. Record independent and burst
  loss separately; simulated results still require validation on real access lines.

## Stage 4: composition and robustness — complete

- Validate Ubuntu 26.04/Linux 7.0 as a deployment target while keeping support
  distribution- and init-system-independent. Check version-sensitive TAP,
  io_uring, offload, steering and namespace behavior on the deployed kernel.
  Record the tested kernel matrix and exercise unavailable-feature fallbacks;
  Linux 6.8 source citations and tests alone do not establish compatibility.
  The matrix is Linux 5.0.0 (emulated, no network card), 6.8 and 7.0
  (containers); implementation-notes.md's kernel table names each fallback and the suite
  runs them on 5.0.
- Implement section 11's TAP lifetime contract. Keep published devices alive
  through worker/socket failures and shutdown unless removal was explicitly
  requested. Define versioned descriptor adoption and re-exec handover with no
  last-close gap; retain descriptors on failed exec. UDP sockets may be recreated.
  Version 1 of the handover format is now defined in design section 11
  (persistent TAPs, an `adopt-version` probe, systemd-style descriptor
  announcement, exec from a private descriptor table). Implement it in this
  order: persistence with an explicit removal command, the library's adoption
  of supplied queues, then the daemon's restart and re-exec. Persistence is
  done: TAPs survive shutdown and failed starts, a start reattaches an idle
  persistent TAP of its name (an rtnetlink query reads the attached-queue
  count) and `unquic remove-tap` deletes one. Library adoption is done:
  `Tap::adopt` validates handed-over queues and `runtime::run_adopting` runs
  sessions on them, with kernel tests on Linux 6.8 and 7.0. The daemon's
  restart is done: `unquic restart` signals SIGUSR2, the daemon probes the
  binary, hands its queues over through a re-exec and the new image adopts
  them; a container test shows the TAP, its MAC and a VLAN upper surviving on
  both kernels, and a refused probe leaves the daemon running. A failed exec
  after a passing probe is tested too: a successor script that deletes itself
  once probed makes the exec fail, the daemon resumes on the kept queues with
  its VLAN upper intact, and a later restart hands them to a real successor
  (Linux 6.8 and 7.0).
  Configuration reload is done as a restart (November 27): SIGHUP acts as
  SIGUSR2, the daemon first has the successor binary check the file
  (`unquic check-config`), and the new image adopts the queues of sessions
  whose name and queue count are unchanged, closes the rest and creates what
  is new. Unrelated sessions keep their TAP devices and reconnect; design
  section 12 states that gap. A container test covers a kept, a removed and a
  new session and a rejected file (Linux 6.8 and 7.0).
- Resolved: the routed PMTU test's 1500-byte phase failed in three of five
  local runs on Linux 6.8. The group controller took its maximum datagram
  from whichever lane sent last, so once the busy lane fell to 1500 the send
  quantum could shrink below the idle lane's 9000-byte confirmation probe,
  which was then abandoned on every attempt and never drew a Packet Too Big.
  The controller now uses the largest datagram any lane of the group sends;
  four local and two remote runs have passed since.
- Support foreign TAP renames during operation and across handover. Test unchanged
  ifindex, MAC, upper devices, bridge membership and forwarding, including reuse
  of the old name by an unrelated device. Never rename back or recreate by name.
- Support foreign moves into another network namespace where the kernel permits
  them. Keep workers and UDP sockets in place and forward through the existing
  TAP descriptors. The release runtime test now verifies changed ifindex,
  old-name reuse, repeated rename, bidirectional forwarding and carrier recovery
  across peer restart. Never move back or alter namespace policy.
  Do not assume existing upper devices or bridge membership can cross namespaces.
- Audit production panic paths, including implicit bounds/overflow failures and
  thread startup/join errors. Add malformed-input and fault-injection tests that
  verify error handling preserves published TAPs; keep assertions in tests only.
  The November 8 library-only check at `bed89aa` reports 96 `unwrap`/`expect`
  sites: 73 in `worker.rs`, nine in `wire.rs`, five in `handshake.rs`,
  three in worker feedback, two each in runtime and reassembly, and one
  each in packing and sockets. This identifies panic-capable operations;
  it does not prove their preconditions can fail. It excludes the daemon,
  implicit indexing, arithmetic overflow, allocation failure and other
  library calls that can panic. A passing ordinary Clippy run does not
  close this requirement. The subsequent ancillary-parser cleanup replaces
  its four-byte conversion with `first_chunk`, reducing the count to 95.
  On November 10 the command below, extended with `clippy::unreachable`,
  `clippy::todo` and `clippy::unimplemented`, reported 97 sites; all are gone.
  Broken invariants now return errors, or skip the item where a local
  fallback is safe. Every parser of untrusted bytes now has a randomized
  robustness test: 200,000 deterministic inputs each for wire decoding, flow
  keys, TAP completions, GSO segmentation, USO/TSO coalescing, reassembly,
  ancillary data and rtnetlink replies, as random bytes or mutated valid
  frames. None panicked. The 82 indexing sites on those paths whose bound
  came from a check in another function now use checked access; the rest have
  a local check or index fixed arrays. Every packet-derived value was then
  traced through the worker, sender, ACK history, pacing, PMTU and handshake
  code: none reaches an unchecked index or overflow, but a burst of ACK
  records while another worker lagged could fill the sender message queue and
  return an error that stopped the runtime. The queue now reserves room for
  every ACK buffer, and a randomized test drives 20,000 mutated datagrams
  through two linked workers' receive paths. A fault-injection runtime test
  uses seccomp to fail a syscall every worker needs (`epoll_pwait2`, and
  `timerfd_settime` for kernels without it) after
  the TAP exists, and then thread creation itself: each time the runtime
  stops with that error and the published TAP keeps its ifindex (Linux 6.8
  and 7.0). On November 12 the last 93 indexing sites Clippy's
  `indexing_slicing` lint reported in the encoders and the batch planner
  (`wire.rs`, `pack.rs`) became checked access, at equal per-frame cost
  ([bench-log.md](bench-log.md#checked-indexing-in-the-encoders-and-batch-planner-november-12)).

  ```sh
  cargo clippy --release --target x86_64-unknown-linux-musl --lib --all-features -- \
    -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic
  ```

- Container tests for Linux bridge, OVS system port where OVS is available,
  VLAN and QinQ uppers, macvlan, multiple MACs, multicast, broadcast and LLC
  frames, as section 14.1 V04 lists. Each test creates and deletes its own
  devices. Done: one runtime test covers a bridge port, 802.1Q and QinQ
  uppers at full size, a macvlan, three source MACs, broadcast, multicast and
  LLC on Linux 6.8 and 7.0. A second makes a TAP an OVS system port beside a
  veth, with its own ovsdb-server and ovs-vswitchd in the test namespace
  (Open vSwitch 3.7.1 unpacked from Ubuntu packages into a private tree, not
  installed), and checks the same frame kinds, 9014-byte frames and a
  full-size 802.1ad/802.1Q stack in both directions on Linux 6.8 and 7.0. It
  skips when `UNQUIC_OVS_ROOT` has no OVS userspace.
- VRF binding test with a VRF device created in the namespace. Done: two
  runtimes bound to a VRF that holds both outer addresses, which the main
  table cannot reach, forward frames both ways on Linux 6.8 and 7.0.
- Resource stress: fill reassembly, TAP-write and handoff queues; sustained
  receiver overload; many sessions and lanes against the memory ceiling.
  Sustained overload is covered: a runtime test floods one session's TAP for
  two seconds while a second session on the same peer carries numbered
  frames, which arrive intact and once, with no transport allocation during
  the flood, and all arrive afterwards (Linux 6.8 and 7.0). Worker tests
  cover full queues. Another test starts sixteen sessions only under a
  sufficient ceiling and, under 64 MiB, refuses before creating any TAP.
- Restart, path change and DNS change cases from V03. Peer restart, address
  change and the 30-second fall to inactive are covered by the forwarding and
  reconnection runtime test. Loss of all feedback is covered by a relay test
  that drops every datagram both ways until both ends degrade (after 3 s),
  then restores the path. It found two faults, both fixed: PTO backoff had no
  ceiling, so after a few seconds of silence the next probe was seconds away
  and data stayed stopped; and a committed replacement kept the stalled
  group's backoff, so the first side to commit lost its first packets to the
  peer's not-yet-installed connection and waited a backed-off PTO before
  sending again (9 of 10 runs failed). Backoff is now capped at one second,
  or the unbacked period if longer, and a committed connection resets it like
  a new ACK. Both directions deliver again within 1.35 s of the path
  returning in ten of ten runs, with no duplicate frame and no charge left in
  flight. Remaining V03 cases already have unit coverage: random-tag
  establishment, delayed old packets and lane replacement in the handshake,
  reassembly and journal tests.
- Daemon: double-fork readiness exactly as section 12.1 describes, PID file,
  parent exit only after every TAP exists; a test that the parent waits while
  a TAP is missing and succeeds with no peer reachable. Done: `unquic start`.
  Its container test checks that the TAP exists when the parent returns with
  no peer reachable, that SIGTERM removes the TAP and PID file, and that a
  failure after the fork exits 1 with neither.
- Optional systemd unit template embedded in the daemon, with the exact
  `[Unit]`, `[Install]` and `[Service]` lines of section 12.1. No systemd
  linkage. Done: `unquic systemd-unit`, checked line by line in a unit test.

## Stage 5: measured optimisation — closed on November 27

Closed with the measurements of the November 27 checkpoint: what a daemon
still spends is kernel work per datagram and per frame, the candidates left
in its own code were measured at under 1% or at a loss on the real path,
and the next gains are a card that segments UDP, fewer workers and lanes
for a light load, or a longer hold where the delay is acceptable. The text
below is the stage as it was planned and worked.

If evidence shows no further improvement is feasible at an earlier step,
record the blocker and proceed with the remaining stages. Return here to the
original targets: at least 20 Gbit/s each direction locally, stable goodput
under overload, and 5 Gbit/s over the specified lossy access path. Moving on
does not close those gates. Bounded queues and buffers may grow when controlled
measurements show a benefit; report memory, latency and overload behavior too.

Only with a profile showing the bottleneck. Candidates in the order the
design names them: reuseport steering, inner GSO representation as a
negotiated optional feature bit, single-flow striping with a bounded reorder
queue, FEC. Each one lands behind a config switch defaulting to off until its
`bench-log.md` row shows a win on the target CPU budget.

November 10 evidence for that list, all in bench-log.md:

- Single-flow striping: one flow stops near 1 Gbit/s per direction because one
  transmit worker carries it and saturates, even with `tolerate_random_loss`.
  On November 11 the same target reaches about 1.5 Gbit/s without striping.
  Sixteen-frame runs striped across lanes raise every median by 24–36% to
  about 1.95 Gbit/s but double reordering and missed their stated bar in one
  direction, so the switch was not kept
  ([bench-log.md](bench-log.md#striping-one-flow-across-lanes-november-11)). A
  profile on the remote host places the next single-flow limit downstream of
  the sender ([bench-log.md](bench-log.md#what-limits-one-flow-at-75-ms-november-11)).
- Lane placement for few flows: `flow_hash` uses fixed keys, so four flows
  land on two lanes in one direction and three in the other, every run, and
  leave workers idle. Load-aware assignment must still pin a flow while its
  frames are in flight, including when the kernel moves it between TAP queues.
  `daemon.balance_flows` does this with round-robin lanes and stays off by
  default. On the decision workload, against a bar stated first, every 2G
  direction rises 12–89% and every 5G row total 5–30% and weaker direction
  16–86%, and it was briefly the default. But the loopback overload check
  fell from 6.54 / 2.30 to 1.49 / 1.45 Gbit/s with no thread busy
  ([bench-log.md](bench-log.md#round-robin-lanes-by-default-november-11)): the window
  limit the RTT floor later removed. Re-evaluated after the floor
  ([bench-log.md](bench-log.md#balanced-lanes-after-the-window-floor-november-11)),
  the single-flow target rises 42–58% and decision medians 19%, but the
  loopback check and the formerly favoured decision directions still lose up
  to 14%, so it stays off. Its single-flow gain is incidental striping: tun
  steers a flow to the queue the daemon last wrote its reverse direction on,
  so with balanced lanes one flow's reads and sends spread over every worker.
  A deliberate version that keeps the strong direction is the next
  lane-placement candidate.
- FEC or a loss-agnostic response: at 5% random loss draft 07 collapses
  delivery below 11% of even a 0.5 Gbit/s offer. On November 12
  `daemon.loss_threshold_permille` (default 20, draft 07's 2%) landed: at 100
  one flow at 5% loss rises from under 10 Mbit/s to about 0.45 Gbit/s with a
  competing TCP flow's share unchanged, but costs 3% at 1% loss, so it stays
  at the draft's default
  ([bench-log.md](bench-log.md#a-configurable-loss-threshold-for-random-loss-november-12)).
  The 5% row still reaches under a tenth of its offer.
- Batching while application-limited: correctly marked light load stays in
  Startup and sends about 1.4 frames per claim, costing CPU at equal delivery.
  On November 12 the decision workload cost about 480% of a core per Gbit/s
  at 0.5G against 190–220% at 2G and 5G: every frame pays its own TAP read,
  grant round trip, send and TAP write, with about one frame per syscall
  ([bench-log.md](bench-log.md#cost-at-light-load-november-12)). Candidates: a short
  per-lane hold time, aggregation across lanes, or spendable credit that
  skips the grant round trip, each with its own latency or pacing bar. The
  hold landed on November 12 as `daemon.tx_hold_us`, off by default: at 200
  µs it cut CPU per Gbit/s at 0.5G by 5.1% (eight of eight pairs) with 5G
  unchanged, but one direction's missing frames rose from about 0.03% to
  0.4% through owner-buffer admission drops. Traces tied those to held
  data hiding idle moments from application-limited marking; counting a
  worker as supplying its group only from two datagrams (as Linux TCP
  ignores under one MSS) keeps the 5.5% gain and returns the drops to the
  control's range, though one run still missed 0.19% of a direction
  ([bench-log.md](bench-log.md#held-data-and-application-limited-marking)).
  `udp_load` now measures one-way delay: at 0.5G the hold adds about 33 µs
  at the median and 0.2 ms at p99, and nothing at 5G
  ([bench-log.md](bench-log.md#what-the-hold-costs-in-latency)). A rerun on the
  current build repeats the 6% saving but also a small loss: R→L missing
  median 0.145% against 0.065%, worst run 0.43%. A default change needs
  that loss removed. The same measurement found frames
  arriving seconds late at 5G overload: a worker owning a busy lane stopped
  reading its own TAP while other readers' handed-over frames filled its
  input queue, so tun's ring aged. Gating reads only on the worker's own
  inputs cut p99.9 from 0.1–0.4 s to 30–66 ms and the maximum from up to
  1.6 s to 161 ms, with throughput within noise
  ([bench-log.md](bench-log.md#frames-seconds-old-under-overload-november-12)).
  Most of the remaining overload delay is the kernel's TAP ring: on the
  loopback check 64 entries instead of 500 cut the median from 34–50 ms to
  4–8 ms with delivery unchanged. README recommends a short ring; whether
  the daemon should set one on the TAPs it creates is the user's call.
  Fixed per-turn work matters here too: sweeping only occupied receive slots
  for ACKs cut light-load CPU per Gbit/s by 4.1%
  ([bench-log.md](bench-log.md#scanning-only-occupied-receive-slots-for-acks-november-12));
  masking the TAP flush and deadline scans too gave a −2.4% median but missed
  its five-of-six bar and was rejected, and skipping the extra turn after
  handing sender messages to other workers changed nothing. Light-load pairs
  show a first-run advantage of about 3%, so light-load bars need alternating
  order and effects clearly larger than that.
- `tolerate_random_loss` by default: measured on November 11 against one TCP
  CUBIC flow at a 1 Gbit/s, 7.5 ms bottleneck
  ([bench-log.md](bench-log.md#coexistence-with-tolerate_random_loss-november-11)).
  With a one-BDP queue draft 07 and CUBIC share about evenly and the switch
  changes nothing; with a quarter-BDP queue it cut TCP's median by 20%. A
  queue check now also cuts on a loss round whose RTT samples rise more than
  max(min_rtt / 8, 250 µs): TCP keeps its share, the lossy target rises 4–26%,
  and the switch is on by default
  ([bench-log.md](bench-log.md#tolerating-random-loss-only-without-queueing-delay-november-11)).
  Checking each round's smallest RTT instead did not help the single-flow
  target then, which lane placement held. On November 16 it did land: on
  the lossy multi-flow point the largest sample tripped the check in 88%
  of lossy rounds from host jitter alone, which pinned the pacing rate to
  the offered load, queued frames in the sender and expired about 1% of
  them. Judged by the round's smallest sample, less the receiver's ACK
  hold, that point loses 0.02–0.04%, the competing TCP share is not
  reduced, and the full-size point is unchanged
  ([bench-log.md](bench-log.md#where-the-lossy-point-loses-its-frames-november-16)).
  The 5% loss rows still need FEC or a loss-agnostic response.

## Stage 6: protocol freeze — done on November 27

Publish the wire vectors from 1a and 3 as fixed test files, resolve every
"open" row of section 16, repeat the full container suite, and record the
acceptance profile of section 14.2.

As of November 27 the wire vectors are fixed test files for every record
type, the three DATA flags and the optional feature bits
(`tests/vectors/wire-v1`), the handshake's state transitions are fixed
transcripts (`tests/vectors/handshake-v1`), and the kernel suites pass on
Linux 5.0, 6.8 and 7.0. The acceptance rows of section 16 were frozen that
day from the profiles that had been measured. Against them:

- Local throughput: met. Sixteen workers per daemon deliver 20.1–20.7
  Gbit/s each way in five of five 60 s runs (November 19).
- Real-access throughput on the controlled link: met. Four workers deliver
  5.11–5.56 Gbit/s each way at 7.5 ms and 5.51–5.91 at 4.5 ms with 1% loss
  in ten runs of ten (November 20).
- Real-access throughput on a real path: met in one direction, 5.49–5.99
  Gbit/s at 6 and 7 offered (November 26). The other direction carries
  2.5–2.9, and plain UDP without the daemon gets 4.3 there with 4% lost,
  so the path is under the target in that direction whatever crosses it.
  That path also has the gateway stalls of the November 27 checkpoint.
- Competitive margin: met. The kernel L2TPv3 pseudowire delivers 1.5–1.6
  Gbit/s one way and next to nothing the other on the same path, where
  the daemon delivers 3.0 and 2.9 at 3 offered (November 26).

## What not to do

- Do not add a dependency to make a step easier. Write it in-tree.
- Do not add a reorder queue, FEC, ECN or kernel pacing before stage 5.
- Do not reconstruct connection state from CONFIRM or READY after a restart.
- Do not let a timer or ring reuse make an old packet number new again.
- Do not report readiness before every configured TAP exists, and do not
  make readiness wait for anything else.
- Do not put measurements from a particular machine in the design or README;
  they belong in `bench-log.md` with their hardware row.
