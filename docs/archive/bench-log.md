# Release transport overload investigation

On November 10 two changes were adopted: coalescing waiting ACKs per lane
with 32 transfer boxes per worker, which removes ACK-buffer drops, and draft
07's application-limited bubbles, which stop sparse traffic before a load from
ending Startup early. Sixteen-flow decision delivery now reaches 1.45–2.18
Gbit/s per direction at 2G and 5G. On the single-flow target with 1% loss,
draft 07's short-term bounds pin delivery near 0.45–0.8 Gbit/s; a switch, off
by default, that cuts them only above 2% loss raises it to 0.79–0.98 Gbit/s,
where one worker's CPU becomes the limit. One generator offers only about
2.5 Gbit/s for one flow. Draft 07's three-quantum offload budget lifts the
loopback check to 5.77 / 2.81 Gbit/s. At 5% loss draft 07 collapses delivery,
and fixed flow hashing leaves workers idle with few flows. No gate has passed.

Later on November 9 the sender's per-batch grants and ordered commits were
replaced by a shared atomic send budget (design section 9). On the decision
workload it lifts fourteen of sixteen 2G and 5G directions beyond production's
range, to 1.28–1.76 Gbit/s per direction at 16 flows. The busiest worker now saturates on
ACK handling, which is the next limit. No gate has passed.

On November 9 a fixed decision workload (routed 4.5 ms RTT, bridged
individual QinQ frames, four workers) replaced one-sweep comparisons. A
diagnostics-only sender trace traced light-load collapses and most 2G expiry
to one lane stalled behind an unacknowledged tail in its full sent history.
The adopted fix raises most 2G and 5G directions by 22–116% in matched repeats;
delivery still reaches only 0.45–1.25 Gbit/s per direction at 2–5 Gbit/s
offered, and the busiest worker approaches a full core. Diagnostic builds then
show the shared-owner sender itself is the limit: without it, loopback
recovers 6.75 / 15.66 Gbit/s against production's 2.02 / 1.84. No gate has
passed.

The November 8 comparison uses production `35ed011` as its control across
24 routed release points. It rejects early successor requests and ACK-record
retention: the first retains GSO collapse; the second improves GSO but regresses
bridged input. Repeated production controls deliver 0.602–1.059 / 0.670–0.696
Gbit/s unlimited with GSO and 0.770–0.876 / 0.729–0.761 through the bridge.
The patches and complete measurements are archived below. No performance gate
has passed; the current experiments are finished, while the broader
performance work remains open. Later ancillary-parser hardening changes no
performance policy; this comparison predates that safety cleanup.

The original receive-admission collapse and TAP readiness busy loop are fixed.
Compact transmit storage now keeps payloads in bounded source buffers and
slabs, with per-lane FIFOs and zero-copy ownership exchange. A rejected
global-queue prototype exposed a separate severe QinQ collapse; the FIFO
regression reproduces its frame-order inversion and verifies the fix.

The last 60-second QinQ sweep before shared sender grants delivered
7.76 / 16.70 Gbit/s at 21 Gbit/s requested each way, then 7.55 / 17.21
unlimited: a 2.7% forward decline and a 3.1% reverse increase.
Matched builds remain strongly asymmetric.
Earlier pre-ACK sweeps reached higher rates with another kernel build and TAP queue placement.
No workload proves a universal plateau or the theoretical CPU ceiling.

Neither the local **20 Gbit/s in each direction** gate nor the real
**5 Gbit/s under loss** gate has passed. Bounded runtime recovery is now connected;
complete congestion-control integration remains unfinished. Workers use the shared draft-07 controller and grant
accounting. Refreshing overtaken packet numbers removes repeated coordinator
DATA cancellations. Skipping empty loss-history ranges reduces CPU cost, but the
larger bounded DATA burst, retained packet-plan refill and earlier local feedback
raise the latest sixty-second QinQ sweep to 2.41–2.91 Gbit/s per direction
using about 2.2–2.4 CPUs per daemon. A subsequent 0.5G-to-unlimited sweep
still falls 17.2% forward from its 4G peak; both directions stay under 1%
missing only through the 2G offered point.
The preceding ACK-pruning sweep delivered 1.12 to 1.22 Gbit/s. These remain
severe integration regressions, far below earlier forwarding rates.
General application-limited detection remains open. The rates above predate
runtime payload retention and repair; they are not recovery-build measurements.
The recovery build regresses further: the matched sixty-second unlimited run
falls from 2.38 / 2.50 to 2.16 / 1.79 Gbit/s and introduces admission pressure.
Its ascending sweep falls 21.9 / 14.4% from peak to unlimited. Moving deadline
checks before source expansion does not restore throughput: the next
sixty-second unlimited point delivers 1.78 / 1.68 Gbit/s. The subsequent
fresh/repair fairness fix reaches 2.07 / 1.70 unlimited. Preventing ordinary
loss starvation under continuous ACK input then measures 1.82 / 1.64 unlimited;
admission pressure and overload declines remain.
The newer fresh-work bound fixes a separate severe single-lane collapse:
sixty-second unlimited delivery reaches 1.87 / 1.87 Gbit/s, versus
0.37–0.51 in matched controls, with zero admission pressure. Eight-lane
throughput remains around 1.6–1.8 Gbit/s and below the original targets.
PMTU discovery is active in the latest rate sweeps and
passes routed reduction/recovery tests, including filtered ICMPv6 PTB.
Missing recovery or congestion control does not explain away the remaining
scheduling and admission problems.

The latest delayed-path comparison bounds fresh frame expansion and corrects
unintended veth reordering in the benchmark. Bridged unlimited delivery improves
to 0.763 / 0.785 Gbit/s, but GSO reverse delivery still collapses to 0.247 Gbit/s.
These results do not establish a throughput plateau.

The preceding focused fixes protect already-queued ACKs from premature loss and
prevent PMTU-only samples from declaring a bandwidth plateau. They pass both
kernel test matrices but do not restore throughput: the latest production
unlimited loopback result is 1.725 / 1.572 Gbit/s. See the November 8 feedback
comparison below.

## Current performance gaps

Updated November 12, the first four rows and the 5 Gbit/s row on
November 19 and 20, and the 5 Gbit/s row again on November 26; those and
the last two are current, the others keep
earlier evidence. L→R / R→L pairs are simultaneous. Run-to-run
noise is large: identical binaries differ by up to 7.5% in loopback total and
up to 18% in one direction (A/A, November 12), so single differences of a few
percent mean nothing. Efficiency changes are judged by CPU per delivered
Gbit/s at an offer-limited load instead.

| Requirement | Current evidence | Remaining gap |
| --- | --- | --- |
| At least 20 Gbit/s each way at inner MTU 1500 | November 19: sixteen workers per daemon deliver 20.1–20.7 Gbit/s each way in five of five 60 s runs with `offload_frames`, and in four of five without it (the fifth reads 19.90 one way), at 800–863% and 942–996% of a core per daemon, thirty-two QinQ flows at 21 Gbit/s offered ([bench-log.md](#one-report-per-ack-november-19-landed)). Before that: loopback overload check (QinQ, eight workers, sixteen 44-segment GSO flows, 21 Gbit/s requested): 5.49 / 5.70 Gbit/s after the window RTT floor, busiest thread 98%. With sixteen workers per daemon and thirty-two flows: 7.11 / 7.03 Gbit/s, no thread above 75%, limited by receive-socket overflow under the container's 416 KiB buffer ([bench-log.md](#sixteen-workers-per-daemon-november-11-exploratory)). Over a 9000-byte outer path: 10.27 / 13.90 Gbit/s with QinQ and 10.78 / 17.82 with one tag at sixteen workers, 13.36 / 11.77 with QinQ at eight, at 34–45% less CPU per bit ([bench-log.md](#a-9000-byte-outer-path-on-the-loopback-check-november-12)) | November 19: the margin over 20 is one or two percent, as large as this host's own variation, and the acceptance profile was frozen at this run's settings on November 27 (design section 16). It takes sixteen workers per daemon, eight to ten cores of them busy. Earlier: at a 1500-byte outer path the per-bit cost must roughly halve; a 9000-byte path halves it but no thread then saturates, and reordering and overflows rise. One left worker does two jobs: it reads every L→R frame from the TAP (QinQ input all lands on one queue) and receives the R→L lanes it owns. L→R senders idle for its input; its socket overflows and R→L loses packets, so BBR cuts. More receive buffers move capacity from L→R to R→L (+11% total, L→R −14%); letting tun spread reads costs 23% more CPU per bit ([bench-log.md](#receive-buffers-for-a-busy-reader-november-11)). Next: keep receive work off the TAP reader, or split TAP reading inside the daemon. |
| Goodput must plateau under excess traffic | November 19, `1f28d42`: on the decision workload every 5G total is 0.8–2.0 Gbit/s above its 2G total; sixteen flows deliver 1.92–1.96 Gbit/s each way at 2G offered and 2.16–2.73 at 5G, four flows 1.70–1.95 and 2.32–2.90 ([bench-log.md](#the-decision-workload-on-the-current-build-november-19)). Earlier: decision workload (four workers, 4.5 ms), `3178088`: sixteen flows deliver 1.62 / 1.64 Gbit/s at 2G offered and 2.03 / 1.58 at 5G; four flows 1.31 / 1.73 and 0.92 / 1.38 ([bench-log.md](#decision-workload-baseline-november-12-evening)). With the read margin (`3b9e86f`) every 5G total matches or exceeds its 2G total: four flows 1.21 / 2.07 at 5G, sixteen 2.03 / 1.77 ([bench-log.md](#owners-refusing-each-other-a-read-margin-landed)). Workers run at 77–99% of a core | Lossy four-flow L→R still falls 10% from 2G to 5G, and overloaded p99 delay rose with the extra delivery. Per-frame CPU cost; the single-flow transmit worker spends about 6 µs per 1522-byte frame on the remote host, a quarter of it in `sendmmsg`. |
| TCP through the tunnel | Loopback, eight workers, eight iperf3 streams each way: 9.2–9.9 Gbit/s in total at about 1 core per Gbit/s, about 1% of segments retransmitted ([bench-log.md](#tap-queue-length-and-overload-delay)). November 26, across the real path: one iperf3 stream each way gets 2.3–2.4 Gbit/s, four 2.8–3.0 and sixteen 2.5–3.1, both directions at once, where direct TCP toward the lossy direction gets 0.40 with one stream and 1.60 with four ([bench-log.md](#tcp-through-the-tunnel-across-the-real-path-november-26)) | Losses come from receive-socket overflows under the container's 416 KiB buffers; the daemon cannot raise them without `CAP_NET_ADMIN`. On the real path sixteen streams each way retransmit ten to twenty times as much as four for no more delivery, unexamined. |
| Small-frame overload must remain efficient | November 20, with offload frames on by default: untagged 64-byte frames, sixteen flows, unlimited: 11.8–12.8 / 13.2 M frames/s with eight workers and 12.6–12.7 / 13.6–14.1 M with sixteen, at 0.44–0.57 cores per M frames/s, and the 40M rows arrive complete ([bench-log.md](#offload-frames-and-lane-rotation-on-by-default-november-20-landed)). November 19, `1f28d42`, without them: 3.24–3.35 / 4.15–4.32 M frames/s with eight workers and 7.50–8.52 / 5.62–6.42 M with sixteen, at 1.6–1.8 cores per M frames/s ([bench-log.md](#small-frame-rows-on-the-current-build-november-19)). November 12: untagged 64-byte frames, sixteen flows: 3.24–3.43 / 3.27–3.48 M frames/s unlimited with eight workers and 4.23–4.53 / 4.16–4.57 M with sixteen, against 5.87 / 5.74 M for the pre-recovery build; QinQ 128-byte frames 2.18–2.31 / 3.32–3.53 M; 1.85–1.95 cores per M frames/s against 1.28–1.33 ([bench-log.md](#small-frame-rows-at-the-current-build-november-12)) | About 45% more CPU per frame since recovery and BBR, spread across transmit bookkeeping with no single large target; four candidates cut 0–3% at overload, and the expiry heap landed at −4.2% CPU per frame offer-limited ([bench-log.md](#where-the-small-frame-cost-comes-from-november-12)). One to one and a half of eight workers per daemon idle because tun's queue hash leaves them no transmit work; balanced lanes do not change this. High ingress loss persists; mixed traffic and non-coalescible frames remain unverified. |
| VLAN-heavy deployment | Single- and double-tag output coalescing works. Earlier pre-recovery sixty-second QinQ points have zero reordering; one earlier refill point has thirteen reordered frames (0.0003125%). Single-tag unlimited traffic reports 32–36%. SRv6 reaches 5.24 / 5.98 Gbit/s unlimited | QinQ remains asymmetric. Single-tag lane migration/reordering remains a concern. SRv6 does not show a general throughput gain from compact storage. TCP input and output offloads improve matched TCP sweeps; single-stream output coalescing reaches 2.01 / 2.26 Gbit/s, still below the deployment target. |
| Establish the CPU-limited forwarding ceiling | Process/thread CPU, source reads, TAP writes, overflow and queue counters are recorded. A sampled profile found retained foreign buffers starving a reader while owners held free buffers | No theoretical or measured zero-loss CPU ceiling is established. Socket placement, scheduling, kernel cost and inner-generator limits remain separate variables. |
| Prevent split-count amplification of outer loss | A release runtime regression loses each direction's original frame prefix and first repair, delivers via the second repair, then replays the original without duplicate TAP delivery or hot allocations | Sustained independent/burst loss and the real-path target remain unverified. A frame can still expire or exhaust its two-repair allowance. |
| Use larger confirmed path MTUs | Discovery runs up to 8952-byte UDP payloads. Linux 6.8 and 7.0 tests cover PTB, silent filters, shared sessions, external TAP moves/renames, and reconnect. The both-kernel routed tests confirm 9000→1500→1280→9000 without outer fragments | Loopback throughput at an 8952-byte limit is measured: the 21G total rises 70–126%; on the routed decision workload at 5G delivery rises 50–56% at 36% less CPU per bit ([bench-log.md](#a-9000-byte-outer-path-on-the-loopback-check-november-12)). Real-path throughput at larger MTUs remains open. DATA-quoted PTB validation now has targeted kernel coverage. |
| At least 5 Gbit/s over routed IPv6 10G-EPON, RTT 4.5–7.5 ms, with nonzero loss | November 19: sixteen workers per daemon and thirty-two GSO flows deliver 5.4–5.8 Gbit/s each way at 6 Gbit/s offered over the local routed path with 1% loss, at 4.5 and at 7.5 ms, and 5.7–5.9 with `loss_threshold_permille = 100`, losing 0.2–2.9% of frames ([bench-log.md](#frame-slots-that-follow-the-memory-limit-november-19-landed)). November 20: with the path emulated by a relay on other cores, four workers and sixteen GSO flows deliver 5.11–5.56 Gbit/s each way at 7.5 ms and 5.51–5.91 at 4.5 ms in ten 60 s runs of ten at 6 offered and 1% loss, and two workers deliver 2.5–2.7 ([bench-log.md](#the-lossy-path-through-a-relay-november-20-landed)). November 25, the first runs across a real path of the target network (MTU 1500, 7.0–8.2 ms, 0.01–0.02% loss) between two shared container hosts: four workers deliver 4.0 Gbit/s one way with nothing missing and 3.6–4.7 at 5 offered, eight deliver 5.46, and the other direction stays at 1.1–1.5 behind one host's 416 KiB receive sockets ([bench-log.md](#across-a-real-access-path-november-25)). November 26, with that host's buffers raised and both hosts on macvlan: four workers deliver 5.49 Gbit/s one way at 6 offered, and the other way stays at 1.4–1.9 because the receiving machine's card puts every lane on one receive queue, which limits plain UDP the same way ([bench-log.md](#the-real-path-after-the-hosts-changes-november-26)). With the card set to hash UDP by ports later that day, that direction carries 2.5–2.9, where its path gives 4.3 of plain UDP at best; and three quarters of both daemons' CPU on these hosts is kernel time per datagram ([bench-log.md](#the-real-path-with-udp-hashed-by-ports-and-where-its-cpu-goes-november-26)). Four workers deliver about 2.5 Gbit/s each way of bridged individual frames at 5 Gbit/s offered, CPU-bound. Earlier: One flow at 7.5 ms with 0.5–1% random loss: about 1.0 Gbit/s per direction locally with hash lanes and the default queue-checked loss tolerance (0.91–1.05 at 1G and 5G offered on `424f4f8`, busiest thread 76–98%, [results](../../benches/lossy-one-flow-424f4f8.json)), 1.5–2.0 with the old per-reader balanced-lane tables only because the flow kept changing lanes, which the shared flow table ends (0.7–0.9 since November 13, [bench-log.md](#a-control-lane-for-acks-november-13)); 1.6 Gbit/s on the remote host, where a limit downstream of the sender caps it. November 16: with `stripe_flows` on, one UDP flow delivers 2.1–2.4 Gbit/s per direction at 0.5–1% loss against 1.1–1.2 without ([bench-log.md](#striping-one-flow-across-transmit-workers-november-15)); sixteen flows at 2 Gbit/s each way on a 4.5 ms path with 1% loss lose 0.01–0.05% of their frames since the queue check uses each round's smallest RTT sample, where they lost about 1% ([bench-log.md](#where-the-lossy-point-loses-its-frames-november-16)). At 5% loss draft 07 delivers under 10 Mbit/s of a 5G offer; `loss_threshold_permille = 100` raises that to about 0.45 Gbit/s ([bench-log.md](#a-configurable-loss-threshold-for-random-loss-november-12)) | One transmit worker caps one flow near 1 Gbit/s here even without loss, a third of it the kernel's software send path and a quarter userspace, so the gate needs striping with a receive reorder stage, a larger outer MTU or segmenting hardware ([bench-log.md](#what-holds-one-flow-near-1-gbits-november-13); ROADMAP decision 7). Striping is built but off by default: the worker that reads the flow and writes its reverse direction then limits it near 2.2 Gbit/s, and it is unmeasured for TCP, which needs a host with full receive buffers and four workers per daemon. Also open: the 5% rows (still under a tenth of the offer; FEC or a different response), and CPU per delivered bit: 46% of a fast core per Gbit/s to send and 31% to receive on the real path, too much for a box with four slow cores unless its card segments and coalesces UDP. |
| Coexist with other traffic | Against one TCP CUBIC flow at a 1 Gbit/s, 7.5 ms token-bucket bottleneck: an even share with a one-BDP queue; with a quarter-BDP queue the queue-checked tolerance keeps TCP's share | Several competitors, other buffer depths and other TCP algorithms are unmeasured. |

Unlimited loss remains high. TAP ingress drops, bounded worker queue drops,
outer socket overflows, expired frames and inner UDP receive-buffer errors
are reported separately. Their units differ: a dropped source SKB can contain
many frames, so these counters cannot be summed into an exact frame-loss total.

Stage 5 must return to the original performance targets after work on later
stages. No performance gate is waived.

## A control lane for ACKs (November 13)

The loopback overload check (QinQ, eight workers, sixteen 44-segment GSO
flows, 21 Gbit/s requested) defers 17,000–37,000 ACK sends per daemon with
balanced lanes ([counts](../../benches/control-refusals.txt)). Every deferral is a
refusal by lane 0's sent history: control records number from it, and it
cannot take another number. The socket never refuses, and the control budget
refuses a handful. A diagnostic that records the history's state at each
refusal ([patch](../../benches/control-floor-diagnostic.patch), profile build)
shows what pins it:

- The span from floor to highest number averages 65,474–65,501 of 65,536.
- The floor entry is never in flight or reserved. It is resolved (67–81%) or
  covered by an ACK being applied (19–33%).
- Sample handles are live at 99% of refusals, and while any are live the
  history will not slide its floor on its own.
- The sender lane is mid-ACK at 98% of refusals, waiting on an owner report
  at 97%, with retirement due at 100%.

Lost packets keep their sample handle for a late ACK, so the cheap retirement
that follows each completed ACK stops at the first lost packet. Only a retire
report moves past it, and that waits until no ACK is being applied, which a
steady ACK stream postpones. Lane 0's data then fills the history, ACKs wait
for numbers, and the resulting loss pins the floor further. Lane 0 does no
more ACK work than any other lane (about 39,000 ACKs and 2.5 million packets
per run, against 39,700 and 2.3 million per other lane), and with hash lanes
it refuses nothing, because far fewer packets are lost.

Four changes to retirement were tried first. Each was required to cut
deferrals tenfold and add 5% at 21G with balanced lanes, without costing hash
lanes more than 3%. All four missed:

| Change | Balanced 21G total, Gbit/s | Deferrals |
| --- | --- | --- |
| None (base, every run below) | 10.45–10.90 | 17,000–36,500 |
| A: retire as many unsampled entries per ACK as it acknowledged ([patch](../../benches/retire-after-ack-rejected.patch)) | 10.02–10.04 | 32,000–54,000 |
| A + B: also service a lane with retirement due while ACKs wait ([patch](../../benches/retire-after-ack-and-due-rejected.patch)) | 9.88–10.18 (hash lanes 9.62–10.17 against 12.05–12.39) | 4,000–84,000 |
| C: leave ACK report entries the owner ignores out of the report ([patch](../../benches/ack-report-skip-noop-rejected.patch)) | 10.63–11.11 | 26,000–40,000 |
| D: one retire report after each ACK while retirement is due ([patch](../../benches/retire-turn-rejected.patch)) | 10.90–10.98 | 29,000–35,000 |

Results: [A, B](../../benches/loopback-retire-after-ack-rejected.json),
[C](../../benches/loopback-ack-report-skip-noop-rejected.json),
[D](../../benches/loopback-retire-turn-rejected.json); two passes each, arms in
order then reversed, one container per change.

Control records need numbers that data cannot pin. The wire requires every
non-handshake packet to carry a lane and a nonzero number, and an ACK
covering a number the history never recorded is rejected as unsent, so ACKs
cannot skip the history. Keeping data off lane 0 needs neither change. An
exploratory build ([patch](../../benches/control-lane-zero-exploratory.patch),
[results](../../benches/loopback-control-lane-zero-exploratory.json)), stated
beforehand as needing deferrals near zero under both policies, hash lanes
within 3% and balanced lanes 5% above hash lanes, met all three. The landed
version, `daemon.control_lane`, does the same and stays off by default. Two
passes in one container, release build
([results](../../benches/loopback-control-lane.json)):

| Arm | 21G total, Gbit/s | Deferrals per daemon |
| --- | --- | --- |
| Hash lanes | 9.00, 12.33 | 0–22 |
| Hash lanes, control lane | 10.38, 12.09 | 0 |
| Balanced lanes, control lane | 13.69, 15.86 | 0 |
| Balanced lanes | 10.79, 10.74 | 30,700–35,100 |

The first arm in each container runs low (hash lanes at 9.00 here and 10.21
in the exploratory run, against 11.3–12.4 elsewhere), so the fair hash-lane
figure is the second pass. Against it, balanced lanes with the control lane
deliver 11–29% more, at 1,004–1,021% of a core against 849%. With hash lanes
the control lane moves capacity from L→R to R→L and changes the total by −2%
to +15%.

On the decision workload (routed 4.5 ms, bridged QinQ frames, four workers
and four lanes, two repeats in alternating order,
[results](../../benches/decision-control-lane.json)) the control lane also removes
every deferred ACK send (balanced lanes defer up to 34,000 per daemon there,
hash lanes up to 7,571), but delivery tells a different story. Totals over
both directions, Gbit/s, one figure per repeat:

| Point | Hash | Hash, control lane | Balanced | Balanced, control lane |
| --- | --- | --- | --- | --- |
| 4 flows, 2G | 3.01, 3.18 | 2.78, 2.99 | 3.75, 3.68 | 3.78, 3.63 |
| 4 flows, 5G | 3.13, 3.24 | 3.13, 3.08 | 3.96, 3.87 | 4.12, 3.81 |
| 4 flows, 1% loss, 2G | 2.81, 2.99 | 2.96, 2.89 | 3.63, 3.72 | 3.68, 3.78 |
| 4 flows, 1% loss, 5G | 3.02, 3.05 | 2.93, 3.00 | 4.00, 4.11 | 3.87, 3.53 |
| 16 flows, 2G | 3.41, 3.34 | 3.07, 3.13 | 3.75, 3.77 | 3.72, 3.53 |
| 16 flows, 5G | 3.64, 3.72 | 3.48, 3.54 | 3.84, 3.76 | 3.94, 3.97 |
| 16 flows, 1% loss, 2G | 3.34, 3.36 | 3.12, 3.14 | 3.72, 3.78 | 3.53, 3.70 |
| 16 flows, 1% loss, 5G | 3.37, 3.52 | 3.23, 3.26 | 3.89, 3.78 | 3.74, 3.64 |

With four lanes, giving lane 0 to control takes a quarter of the transmit
lanes from data. Hash lanes lose up to 10% at seven of eight points for it.
Balanced lanes stay level within noise (−14% to +6% per point), and run by
run they stay above hash lanes: 1–36% without the control lane, 3–32% with
it. Balanced lanes with the control lane are the only arm that beats hash
lanes on both workloads: by 11–29% on the loopback check and by 3–32% here.

One flow at 7.5 ms with 1% random loss (four workers, two passes in reverse
order, [results](../../benches/lossy-one-flow-control-lane.json)) loses nothing
to the control lane. At 5G offered, hash lanes deliver 0.95–0.96 / 0.97–1.01
Gbit/s without it and 0.95–0.98 / 0.98–1.00 with it. Balanced lanes deliver
1.49–1.66 / 1.54–1.68 without it and 1.55–1.75 / 1.69–1.82 with it, striping
the one flow across lanes either way: 1.7–2.0 million reordered frames per
direction, against about 45,000 with hash lanes.

The exploratory flow table shared by all readers
([section](#a-flow-table-shared-by-all-readers-exploratory)), rebased onto
the control lane ([patch](../../benches/shared-flow-table-control-lane-exploratory.patch)),
was required beforehand to keep balanced lanes' loopback total within 5%.
One pair cannot show that: 13.41 and 13.60 Gbit/s against 13.12 and 16.86
with per-reader tables, the 16.86 above every other balanced run today, and
12.18–12.31 with hash lanes
([results](../../benches/loopback-shared-flow-table-control-lane.json)). On the
four-flow decision points (two repeats,
[results](../../benches/decision-shared-flow-table-control-lane.json)) delivery is
level, 3.43–4.09 Gbit/s in total against 3.35–4.22 with per-reader tables,
and the reordering bursts are gone. Per-reader tables reorder 289,000–1.4
million frames per direction in three of eight runs as flows change readers.
The shared table stays at or below 13,054 in every run.

The landed version replaces the per-reader tables under `balance_flows`
with one 16,384-entry table of atomic words (128 KiB, charged to
`memory_limit`). Unlike the exploratory patch it never evicts an active
entry: a colliding flow takes its hash lane, so two active flows cannot
make each other change lanes. It was required beforehand to stay within
5% of per-reader tables on the loopback check over three pairs, to cut the
worst four-flow reordering tenfold, and to keep decision-workload delivery
level, all with balanced lanes and the control lane. It met all three:

- Loopback check, three pairs in alternating order
  ([results](../../benches/loopback-shared-flow-table.json)): 13.35, 13.94 and
  13.67 Gbit/s at 21G against 13.22, 15.53 and 13.46, a median of +1.6%.
- Decision workload, every combination, two repeats
  ([results](../../benches/decision-shared-flow-table.json)): the worst
  reordering falls from 1.03 million frames per direction to 45,000, and
  15 of 16 runs stay under 17,000, while per-reader tables exceed 30,000 in
  15 of 16. Delivery is level or higher at every point (four flows at 5G:
  4.34 and 3.77 Gbit/s against 3.81 and 3.98; sixteen flows at 5G: 3.93 and
  3.91 against 3.89 and 3.70), at the same CPU per delivered Gbit/s.

The bar left out the lossy one-flow row, and the shared table changes it.
One flow at 7.5 ms with 1% loss, both switches on, two passes against hash
lanes in one container
([results](../../benches/lossy-one-flow-shared-flow-table.json)): at 5G it now
delivers 0.78–0.93 / 0.68–0.92 Gbit/s with 34,000–52,000 reordered frames,
against 0.84–0.91 / 0.92–0.96 with hash lanes. Per-reader tables had
delivered 1.55–1.75 / 1.69–1.82, with 1.7–2.0 million reordered frames. That
gain came from the flow changing lanes each time the kernel moved it to
another TAP queue, the same striping the November 11 bar rejected as
`stripe_flows` for its reordering. The shared table ends it, so one flow
again runs on one transmit worker (the busiest thread at 76–90%). Lifting
one flow needs striping with a receive-side reorder queue, or a cheaper
per-frame path, not accidental lane changes.

## The per-frame cost budget (November 13)

Targets include low-power boxes such as the R86S (four cores at about
2.9 GHz) carrying tens of Gbit/s, so the measure that matters is cycles per
frame, not this host's throughput. An offer-limited run in the loopback
shape (QinQ 1522-byte frames, sixteen flows at 250 Mbit/s each way, eight
workers, default settings, profile build with the transmit and permit split,
[counts](../../benches/frame-cost-baseline.txt)) costs each daemon about 7,000
busy cycles per frame event, a frame sent or received. Hash lanes cost 4%
less. Each loop turn handles about six frame events, so fixed per-turn work
is not the problem. Per frame event, left daemon:

| Part | Cycles |
| --- | --- |
| `sendmmsg` | 880 |
| TAP writes (`flush_taps`, mostly the syscall) | 1,030 |
| Socket reads and TAP reads (syscalls) | 780 |
| Wakes, polls, timer arming and eventfd reads | 840 |
| Transmit planning, claiming, finishing and submitting, beyond the syscall | about 970 |
| Receive admission (copying pieces into reassembly slots) and the rest of receive | about 930 |
| Recovery staging for acknowledged packets | 534 |
| TAP input expansion (splitting GSO reads into frames) | 400 |
| Other sender work (ACKs, owner, messages) | about 220 |

At 7,000 cycles per frame event a four-core 2.9 GHz box handles about 1.6
million frame events a second, about 10 Gbit/s in total at 1514-byte frames
counting both directions. Tens of Gbit/s need several times less work per
frame, and no single part holds more than a sixth of it, so trimming parts
cannot get there. Three structural changes can:

- Carry the TAP's GSO super-frames (up to 64 KiB, already read whole) as
  one unit end to end instead of expanding them into up to 44 frames and
  coalescing them again on the receiver, so per-frame work runs once per
  super-frame.
- Keep sender bookkeeping (history, sample records, journal pieces,
  recovery) per batch of packets rather than per packet.
- Hand whole-datagram frames to the TAP from the receive buffer without the
  reassembly copy.

Two quick candidates were measured on the way and rejected. Skipping
zero-timeout polls within 20 µs of an empty one
([patch](../../benches/poll-gap-rejected.patch),
[results](../../benches/small-frames-poll-gap-rejected.json)) was lower in only
3 of 8 pairs at a median of +0.2%, against an A/A run at 4 of 8 and −0.5%.
Waking a sleeping reader only for buffer returns would save about 2% of one
worker: returns alone cause 21% of the wakes on one side and almost none on
the other ([counts](../../benches/one-flow-offer-limited-profile.txt),
[diagnostic](../../benches/notify-kind-diagnostic.patch)).

## Coverage planes that stay idle without loss (November 13, landed)

Each retained transmit frame keeps three bits per byte for selective repair
(original, first or second repair, acknowledged, and outstanding). They were
interleaved as one 24-byte word per 64 frame bytes, so a 1522-byte frame's
state spanned nine cache lines. Submission wrote all of them, each ACK
walked them three times, the repair search after every partial ACK
scanned them again, and slot reuse cleared them. The planes are now
separate arrays. Until a frame's first loss only the acknowledged plane is
kept, three cache lines for a 1522-byte frame: submission writes nothing,
the repair search returns at once, and reuse clears only words that were
written. The first loss rebuilds the other planes exactly, ACKed bytes as
acknowledged and every other sent byte as an outstanding original. Duplicate
ACKs still count zero, and the byte-model test passes unchanged, with a new
test for ACKs before the first loss and for stale bits across slot reuse.

On the full-size efficiency point (QinQ 1522-byte frames, sixteen flows at
250 Mbit/s each way, eight workers, default settings, six rounds rotating
the arm order, CPU per delivered Gbit/s at the second 4G point), stated
beforehand as needing five of six rounds lower with a median of −3% or
better against HEAD and an A/A copy that does not:

| Run | Arm | Rounds lower | Median |
| --- | --- | --- | --- |
| [First](../../benches/full-size-coverage-planes.json) | Planes with compact reassembly sequences, against HEAD | 6 of 6 | −6.3% |
| First | HEAD copy, against HEAD | 3 of 6 | −0.2% |
| [Second](../../benches/full-size-coverage-planes-2.json) | Planes alone, against HEAD | 6 of 6 | −5.2% |
| Second | Planes alone, against the HEAD copy | 6 of 6 | −2.6% |
| Second | HEAD copy, against HEAD | 6 of 6 | −2.2% |

In the second run four HEAD rounds lost 0.6–1.45% of frames, so that run's
HEAD figures are not clean; against the clean copy the planes still come out
lower in every round. Taken together the change saves about 3–6% of CPU per
delivered bit.

The compact reassembly sequences in the first arm
([patch](../../benches/reassembly-compact-sequences-rejected.patch)) move each
receive slot's frame sequence out of its 9 KiB slot into one array, so the
scan that runs whenever the frame window advances reads 512 bytes instead of
64 slot headers. A profile ([diagnostic](../../benches/profile-receive-split-diagnostic.patch))
puts receive admission's first pass at about 640 cycles per datagram before
and 445 after, but alone the change was lower in only 3 of 6 rounds at a
median of −0.7% here, and 5 of 8 pairs at −0.6% on the small-frame point
([results](../../benches/small-frames-compact-sequences-rejected.json)), so it was
rejected alone. It later landed inside a larger receive-admission change
([below](#receive-admission-without-slot-scans-november-13-landed)).

## Progress against the per-frame budget (November 13)

The three cuts landed today (coverage planes, one-pass piece reservation,
receive admission without slot scans) together lower CPU per delivered
Gbit/s on the full-size efficiency point by 8.8% against the morning's
`a665423`, lower in five of six rounds; the sixth `bf04810` round lost 7.9%
of its frames and is not comparable. Against a byte copy of `a665423` the
change is −8.2%, and the copy against `a665423` itself +0.2%
([results](../../benches/full-size-cumulative-bf04810.json)). That is about 600
of the roughly 4,400 cycles per frame event the 20 Gbit/s budget still
needs removed ([design 13.1](../initial-design.md)); the remaining cuts are
structural.

The remote Linux 7.0 test host serves as the second reference for kernel
costs, at the user's choice, until an R86S-class box is available. The same
shape there (Xeon Platinum 8259CL, 8 vCPUs, two workers per daemon,
sixteen flows at 1 Gbit/s each way, offer-limited,
[counts](../../benches/frame-cost-remote.txt)) costs 6,174 and 5,924 busy cycles
per frame event, close to this host. The kernel side is again about half
(sends 1,240, TAP writes about 1,200, socket reads 620, TAP reads 360,
control sends 340), but wakes, polls and timers fall from about 880 to about
190, because two busy workers rarely sleep. That line in the budget is
mostly a light-load effect. The harness there also uses veth pairs in
namespaces, so real NIC offloads remain unmeasured.

## How much of the cost is per frame (November 13)

Profiling the same offered bit rate with 1522-byte and with 128-byte frames
separates costs that scale with frames from those that scale with
datagrams, since small frames pack about eleven to a datagram
([counts](../../benches/frame-vs-datagram-cost.txt)). The left daemon spends
23.1 billion busy cycles on 3.40 million frame events and 3.86 million
datagram events with 1522-byte frames, and 144.3 billion on 60.6 million
frame events and 6.87 million datagram events with 128-byte frames. Solving
both gives about 1,890 cycles per frame event and 4,320 per datagram event.
At 1522-byte frames about 28% of the cost scales with frames and 72% with
datagrams. Offload frames can therefore remove at most about a quarter of
the cost for GSO traffic. The larger share is per datagram, about half of it
the kernel's send and receive path, which real NIC offloads shrink, and the
rest the sender's and receiver's per-packet userspace work. This is a linear
fit over two very different frame sizes, so it is an estimate.

## Inline packet pieces (November 13, rejected)

The first part of the compact per-packet record kept up to two frame pieces
inline per sent packet, which covers nearly every full-size packet, instead
of linking journal nodes into packet and frame lists; packets with more
pieces kept the journal. A slot generation, bumped when cleanup frees a
frame slot, let stale inline pieces be skipped without pinning the slot
([patch](../../benches/inline-packet-pieces-rejected.patch)). Stated beforehand
with the usual bar (five of six rounds lower than HEAD and its copy, median
−1% or better against the copy), it was lower in 3 of 6 rounds against HEAD
at −0.2% and 4 of 6 against the copy at −0.5%
([results](../../benches/full-size-inline-packet-pieces-rejected.json)); clean
rounds sit within 1% of each other. The journal's linking is not where
staging and reservation spend their cycles, and the change would also have
cost about 15 MB of reserved memory at eight workers, pushing the
default configuration past the 256 MiB `memory_limit`. The remaining
per-packet costs are mostly per frame (frame lookups, coverage, queue and
release bookkeeping), so carrying GSO super-frames as one frame (design
section 6) is the next cut rather than further per-packet records.

## Receive admission without slot scans (November 13, landed)

A split of receive admission
([diagnostic](../../benches/profile-receive-split-diagnostic.patch), profile
build, offer-limited full-size point) put its first pass at about 640 cycles
per received datagram for one or two DATA records. Two costs dominated:
whenever the frame window advanced, which is nearly every datagram once
sequences pass 65,536, it read the sequence of all 64 reassembly slots, each
at the head of its own 9 KiB slot; and every datagram zero-filled a 1 KiB
reservation array. With the sequences in one compact array the pass fell to
about 500 (window check 23, record loop 269, window advance 231). The landed
bundle keeps that array, adds an occupancy mask so window advance and expiry
visit only occupied slots, and keeps the reservation array on the lane.

Stated beforehand as needing five of six rounds lower than HEAD and its A/A
copy with a median of −1% or better against the copy, on the full-size
efficiency point ([results](../../benches/full-size-receive-admission.json)):
lower in 6 of 6 rounds against both, −2.2% against HEAD and −3.1% against
the copy (one HEAD round lost 5% of frames); HEAD against its copy 3 of 6 at
±0.1%. A new test checks that a window advance releases exactly the
incomplete frames it passes.

A follow-up left each reassembly frame's byte-coverage bitmap unbuilt until
its first out-of-order piece, since in-order pieces are fully described by
the prefix length ([patch](../../benches/reassembly-lazy-coverage-rejected.patch)).
Stated beforehand with the same bar, it was lower than HEAD in 6 of 6
rounds at −1.0% but lower than HEAD's copy in only 4 of 6 at −1.2%
([results](../../benches/full-size-reassembly-lazy-coverage-rejected.json)), so it
is rejected.

## One pass to validate and reserve DATA pieces (November 13, landed)

Reserving a send plan's piece mappings walked every packet's pieces three
times (count, validate ranges, build and reserve) and zero-filled a 64-entry
piece array for each packet. Validation now happens while building each
packet's pieces, failure rolls back the packets already reserved as before,
and the piece array is kept between packets. Stated beforehand as needing
five of six rounds lower than both HEAD and its A/A copy with a median of
−1% or better against the copy, on the full-size efficiency point
([results](../../benches/full-size-reserve-pass.json)): lower in 6 of 6 rounds
against both, −1.6% against HEAD and −2.5% against the copy, two of whose
runs lost 0.8–2.2% of frames. HEAD against its copy: 3 of 6, −0.9%.

## Receiving offload frames (November 13, landed)

Offload frames step 2 lays each reassembly lane's frame bytes and coverage
out contiguously across its 64 slots, so an offload frame of up to 65,535
bytes takes a run of up to eight slots and needs no memory of its own.
Ordinary frames take the lowest free slot from a mask instead of popping a
free list, and admission's first pass picks every new frame's slots. It
changes no work on the ordinary path by design, so the bar stated beforehand
was a non-regression one: a median no more than 1% above HEAD's A/A copy,
and not above both HEAD and the copy in five of six rounds, on the
full-size efficiency point.

The first build failed it: above the copy in 6 of 6 rounds at +1.6%, with
HEAD against its copy at +0.7%
([results](../../benches/full-size-offload-receive-first.json)). It called the
lane's `front()`, which also checks expiry, before every TAP write batch to
look for an offload frame, and computed every new frame's slot span with a
division. With both skipped when the connection did not negotiate offload
frames, the second build sat at +0.7% against the copy and +0.5% against
HEAD, above both in 2 of 6 rounds, with HEAD against its copy again at
+0.7% ([results](../../benches/full-size-offload-receive.json)). It passes, but
a cost of about half a percent stays within this noise and cannot be ruled
out.

## Sending offload frames (November 13, landed)

Offload frames step 3 makes the sender build them: with both peers
advertising `daemon.offload_frames`, a TAP GSO super-frame leaves as offload
frames instead of one frame per segment. On the full-size efficiency point
nearly every TAP read is a 44-segment USO super-frame (47.2 million frames
from 1.08 million reads per run), so the switch removes most per-frame
work there. Two bars were stated beforehand; the switched-on arm passes
`offload_frames = true` to both daemons through bench.sh's `DAEMON_TOML`.
With the switch off, the new build had to stay within 1% of HEAD's A/A copy and not
sit above both HEAD and the copy in five of six rounds. With it on, it had
to be lower than the same build with it off in five of six rounds, with a
median of −5% or better.

The first build sent each super-frame whole, up to 64,828 bytes in one
frame ([results](../../benches/full-size-offload-whole-frames.json)). It was
lower than the same build switched off in 6 of 6 rounds at −23.1%, but one
round lost 19% of frames and another 0.4%. The receiving daemons logged
187,145 and 16,848 datagrams refused for want of reassembly slots in that
round, and none in any ordinary arm. A whole super-frame takes eight of a
lane's 64 slots, so a lane holds eight. After a loss burst those eight waited
for repairs, every datagram of the next frame was refused without an ACK,
and frames expired 44 segments at a time. The switched-off build also
failed its bar at +1.3%: releasing every frame read the end of its 3.4 KiB
coverage state to look for wide planes, which only offload frames hold.

The landed build cuts each super-frame into runs of whole segments of at
most two slots (18,044 bytes, 12 segments here), so a lane holds 32, and
sends a one-segment run as an ordinary frame. Each run gets rewritten
headers and its own pseudo-header checksum seed. Its first benchmark build
stopped a daemon within seconds: a one-segment run, ten bytes longer than
the segment it replaced, broke the unsent-byte count. A named-error build
found it, and the kernel test now sends 13-segment super-frames to cover
it. Results ([results](../../benches/full-size-offload-runs.json)):

| Arm | Rounds lower | Median |
| --- | --- | --- |
| Switched off, against HEAD's copy | 2 of 6 (above both in 1) | +0.7% |
| HEAD against its copy | 3 of 6 | +0.6% |
| Switched on, against the same build off | 6 of 6 | −14.7% |
| Switched on, against HEAD's copy | 6 of 6 | −14.4% |

Both bars pass. The switched-on arm lost at most 0.011% of frames in any
round, the least of the four arms, and no datagram was refused for want of
slots. Each daemon sent about 1.23 million offload frames in place of 13.6
million ordinary ones. The runs give up about a third of the whole-frame
saving.

Longer runs were tried next, built with only the slot count changed and
judged against the landed two-slot runs, all switched on: a change needed
five of six rounds lower, a median of −2% or better, no refused datagrams
and no more lost frames ([results](../../benches/full-size-offload-run-length.json)).
Three-slot runs (18 segments) were lower in 6 of 6 rounds at −2.3%, but
refused 315 datagrams in two rounds and lost up to 0.125% of frames. Four-slot
runs (24 segments, two per super-frame) were lower in 6 of 6 at −7.7%, with
nothing refused or lost.

That point has almost no loss, and whole super-frames had also looked fine
in five of six rounds, so the same arms then ran on a routed path with 4.5 ms
of round-trip delay and 1% random loss, at 125 Mbit/s per flow each way
([results](../../benches/offload-lossy-path.json)). Every arm refused datagrams
there, ordinary frames included (34,000–95,000 per daemon), which makes
receive capacity a limit on lossy paths in its own right. Offload frames make
it worse: a lost datagram keeps a whole run waiting for repair, not one
frame.

| Arm | Frames lost per round | CPU per delivered Gbit/s against off |
| --- | --- | --- |
| Off | 4.9–12.8% | |
| Two-slot runs | 11.6–18.7% | −7.4% in 6 of 6 |
| Four-slot runs | 52–92% | +48% in 6 of 6 |

Four-slot runs collapse, so the slot count stays at two. Even two-slot runs
lose more frames than ordinary frames under loss, which is why
`daemon.offload_frames` stays off by default.

## Receive without the reassembly copy (November 14, rejected)

Design section 13.1, item 2, leaves a DATA piece in its receive buffer and
writes the frame to the TAP by gathering its pieces
([patch](../../benches/receive-without-copy-rejected.patch), the last of four
builds). The bar stated beforehand was the usual one: five of six rounds lower
than HEAD and its A/A copy, median −1% or better against the copy, on the
full-size efficiency point with offload frames off. Every build lost 15–20%
in all six rounds, and in each, TAP writes rose from about 0.68 million to
3.5–5.2 million per run, with coalesced batches shrinking from about 20
frames to 5:

| Build | Change | Against its baseline |
| --- | --- | --- |
| 1 | Write and copy whenever draining a buffer pauses or ends | +20.0% |
| 2 | Once per drain step, references naming any buffer of the step | +19.4% |
| 3 | Also never keep a first piece too short for the headers | +15.6% |
| 4 | Settle in the TAP flush instead of the drain step | +15.6% |

Build 3 fixed one real cause. With 1522-byte frames packed tail to head, a
frame's first piece can be any size, and the coalescing writer needs the
headers in its first range; about 18% of frames were written alone and split
their batches ([results](../../benches/full-size-receive-without-copy-rejected.json)).
A diagnostic build that copied every kept piece where build 3 wrote it
restored normal batches and cost only +3.5%
([results](../../benches/full-size-receive-without-copy-diagnostic.json)). So written
references, not their timing, break batching: build 4 moved the writes to
the normal TAP flush and still cost +15.6%
([results](../../benches/full-size-receive-without-copy-deferred-rejected.json)),
although a unit test shows split frames of one flow coalescing at every split
tried. The cause is not found; receive keeps its copy. The +3.5% of the
diagnostic build is the bookkeeping a working version would have to beat.

## Announcing abandoned frames (November 14, landed)

On the routed 4.5 ms path with 1% loss the receivers refused 18,000–88,000
datagrams per daemon for want of reassembly slots and expired 11,000–25,000
frames incomplete. The senders dropped frames at their deadline without
the FRAME_ABANDON (origin 0) the design requires, so each receiver kept
such a frame's slot until its own deadline, which starts at the first
piece's arrival and so runs well past the sender's under backlog. Now a
sender queues every frame it expires with sent but unacknowledged bytes and
announces up to 64 per datagram on the frame's lane, using only an idle job
slot so DATA never waits for it. Like a PTO probe the datagram is charged
and paced but not held to the congestion window, which the data it concerns
fills. A connection replacement drops queued abandons, since frame IDs are
meaningful only within their connection.

Stated beforehand: fewer frames lost in five of six rounds on the lossy
path, and no regression on the full-size efficiency point (median no more
than 1% above HEAD's copy). Lossy path
([results](../../benches/lossy-path-frame-abandon.json)):

| | Frames lost | Gbit/s delivered | Refused datagrams | Incomplete expiries |
| --- | --- | --- | --- | --- |
| HEAD | 7.7–11.3% | 3.59–3.74 | 17,910–87,693 | 10,946–24,821 |
| Abandons | 2.2–6.1% | 3.76–3.88 | 5,784–28,471 | 3,958–12,156 |

Loss fell in 6 of 6 rounds, and CPU per delivered bit fell 2.9% at the
median; each daemon announced 130,000–260,000 frames a run. On the
full-size efficiency point ([results](../../benches/full-size-frame-abandon.json))
it was lower than HEAD's copy in 4 of 6 rounds at −1.1%, with HEAD against
its copy at +0.4%, and lost the fewest frames of the three arms.

The first builds sent nothing: the datagram's own length was passed as the
send's payload limit, which must be at least the 1,232-byte baseline, so
every send failed and abandon jobs churned through the job slot, which
stalled PMTU discovery and data in the kernel suites.

## Transmit socket buffers (November 14, landed)

At the user's request the daemon now raises transmit socket buffers the way
it already raised receive ones: 2 MiB per lane with `SO_SNDBUFFORCE`,
falling back to `SO_SNDBUF` without `CAP_NET_ADMIN`. On the full-size
efficiency point it was level with HEAD (−0.1% against HEAD's copy, 3 of 6
rounds lower, with the copy at +0.1% against HEAD), but every socket fell
back there: the forcing options check `CAP_NET_ADMIN` in the initial user
namespace, which root in an unprivileged container lacks. The 416 KiB
receive buffers behind the 20 Gbit/s gate's local limit come from the same
check, so this measurement cannot show what either forced buffer is worth.

## Deadlines through epoll_pwait2 (November 14, landed)

Before each blocking wait a worker set its timerfd to the next deadline,
and the profile put `timerfd_settime` at about 3,480 cycles a call. Since
Linux 5.11 `epoll_pwait2` takes the deadline as a nanosecond timeout, so
the worker now passes it there and never sets the timer. On `ENOSYS` it
clears a flag and goes back to the timer for good.

Stated beforehand: the usual efficiency bar on the full-size point. Six
rounds were borderline, so twelve were pooled
([first six](../../benches/full-size-epoll-pwait2-1.json),
[second six](../../benches/full-size-epoll-pwait2-2.json)). CPU per delivered
bit was lower than both HEAD and its copy in 10 of 12 rounds, at −1.3%
against the copy and −2.7% against HEAD at the median; HEAD itself ran
+0.9% against its copy.

The kernel suite's fault test used to fail workers by denying
`timerfd_settime`; it now denies `epoll_pwait2` as well.

This change also raised frames lost on the lossy path, which the
full-size point, with neither delay nor loss, could not show; the next
section has the cause and the fix.

## Timer slack under epoll_pwait2 (November 14, landed)

A recheck of offload frames on the routed 4.5 ms path with 1% loss found
the ordinary arm losing 10–20% of frames, against 1–6% when FRAME_ABANDON
landed. A rotating comparison of c552ed4 with d0a4c5e on that path
([results](../../benches/lossy-path-epoll-pwait2.json)) put the regression on
the epoll_pwait2 commit:

| | Frames lost, worse direction | Gbit/s delivered |
| --- | --- | --- |
| c552ed4 (timerfd) | 3.0–7.6% | 3.40–3.86 |
| d0a4c5e (epoll_pwait2) | 8.4–24.6% | 2.85–3.65 |

`epoll_pwait2` lets the kernel end the sleep up to the thread's timer
slack past its timeout: at least 50 µs by default, or 0.1% of the
timeout if that is longer. A timerfd fires with no slack, so before
d0a4c5e paced sends left on time. Each worker thread now sets its slack
to 1 ns with `prctl(PR_SET_TIMERSLACK)`, the least the kernel accepts.

Stated beforehand: frames lost on the lossy path back at c552ed4's level
(median worse-direction loss no more than a point above it), and the
full-size efficiency bar still met against c552ed4. Lossy path
([results](../../benches/lossy-path-timer-slack.json)):

| | Frames lost, worse direction | Median | Gbit/s delivered |
| --- | --- | --- | --- |
| c552ed4 | 2.7–5.9% | 4.5% | 3.77–3.87 |
| Timer slack 1 ns | 0.5–4.9% | 2.4% | 3.75–3.93 |

On the full-size point ([results](../../benches/full-size-timer-slack.json)),
CPU per delivered bit was lower than c552ed4 and its copy in 5 of 6
rounds, at −1.5% against the copy at the median (−2.1% against c552ed4,
whose copy ran +0.1% against it), so the tighter wakeups kept the saving.
Changes to waits, timers and pacing now also get the lossy-path check.

## An in-order ACK prefix in frame coverage (November 14, landed)

A split profile of recovery staging at d0a4c5e put about 180 of its 400
cycles per frame event in `FrameRecovery::acknowledge`, about 175 cycles
per acknowledged piece. Each piece of a clean full-size frame reads and
writes three cache lines of the `high` plane besides the frame's own
fields, and reusing the slot clears those lines again. Without loss,
ACKs nearly always arrive in order from byte 0. A clean frame with no
plane bit set now keeps such ACKs as a prefix length and touches no
plane; any other ACK, or a loss, first writes the prefix into `high`.

Stated beforehand: the usual efficiency bar on the full-size point
([results](../../benches/full-size-ack-prefix.json)). CPU per delivered bit
was lower than HEAD's copy in 6 of 6 rounds at −3.8% at the median, and
lower than both HEAD and the copy in 5 of 6; HEAD ran −0.7% against its
copy. On the lossy path ([results](../../benches/lossy-path-ack-prefix.json)),
frames lost in the worse direction were 1.2–3.9% (median 2.4%) against
HEAD's 1.0–5.3% (median 3.6%), at the same delivered rate.

## The same prefix for receive coverage (November 14, rejected)

Receive slots already copy in-order pieces in bulk, but still wrote each
piece's coverage bits and cleared the frame's coverage words when a slot
started a frame. The candidate skipped both while a frame had only an
in-order prefix and rebuilt the words from the prefix at the first
out-of-order piece ([patch](../../benches/rx-coverage-prefix-rejected.patch)).
Six rounds were borderline (4 of 6 lower than both HEAD and its copy,
−1.4% at the median), and twelve pooled
([first six](../../benches/full-size-rx-coverage-prefix-1.json),
[second six](../../benches/full-size-rx-coverage-prefix-2.json)) were lower
than both in only 6, at −0.3% against the copy. Unlike the sender's
read-modify-write of cold plane lines, these were stores into lines the
slot's own copy keeps warm, so skipping them saved little.

## Partial checksums for ordinary frames (November 15, landed)

A split profile at ac2a7d2 put two checksum passes on every frame: the
sender completing each GSO segment's transport checksum, about 205
cycles per frame event and mostly a cache miss on the payload, and the
receiver verifying every frame before coalescing, about 110. A
diagnostic build that skipped both
([patch](../../benches/checksum-skip-diagnostic.patch), never to land, since a
frame written alone would carry a bad checksum) was lower than HEAD's
copy in 6 of 6 rounds at −3.1% at the median
([results](../../benches/full-size-checksum-diagnostic.json)). Doing it
properly needs a wire change, which the user approved as decision 9: a
new optional handshake feature, on by default, and a DATA flag marking a
frame whose checksum holds only the pseudo-header sum (design section 6).
The receiver writes such frames with NEEDS_CSUM, coalesced or alone.

Stated beforehand: the usual efficiency bar on the full-size point, and
no rise in frames lost on the lossy path. Full-size point
([results](../../benches/full-size-partial-checksums.json)): lower than both
HEAD and its copy in 6 of 6 rounds, −2.5% against the copy at the
median, with HEAD at +0.5% against its copy. Each daemon sent about
850,000–1,700,000 partial frames per worker log and completed no
checksum. Lossy path ([results](../../benches/lossy-path-partial-checksums.json)):
frames lost in the worse direction were 0.6–2.8% (median 1.1%) against
HEAD's 0.5–3.7% (median 1.3%), at the same delivered rate.

## Striped-frame acceptance in receive admission (November 15, no regression)

The second and third steps of single-flow striping (design section 13.1,
item 6) add a DATA flag and a third per-frame flag that receive admission
checks, and every new frame's slot span. Nothing is striped yet, so the
only question is cost. Stated beforehand: on the small-frame point, where
admission is the largest userspace share, the candidate no more than
0.5% above the previous HEAD's copy at the median. Six rounds came out at
+0.8% with HEAD at +0.4%; twelve pooled
([first six](../../benches/small-frames-striped-acceptance-1.json),
[second six](../../benches/small-frames-striped-acceptance-2.json)) put it at
+0.05%, within the bar.

The receive side of striping then joined the workers behind
`daemon.stripe_flows`, off by default, which leaves each TAP flush one
check per lane. Same bar, against the previous step
([results](../../benches/small-frames-striped-receive.json)): +0.2% against
its copy at the median, with that step itself at −1.3% against its copy.

## Expanding super-frames in runs (November 15, landed)

At the small-frame point, expanding a TAP super-frame into frames cost
about 320 cycles per frame event, about 500 per 64-byte segment, and each
segment repeated the source and lane lookups, the offload check, the
unsent-byte accounting (zero for ordinary frames), the ready-lane check and
the counter updates. Expansion now runs through consecutive segments of
one super-frame in one call, keeping per frame only the capacity check,
the frame start, the header write, the insert, the recovery binding and
the queueing; offload lanes, oversized headers and other inputs keep the
per-frame path.

Stated beforehand: the usual bar on the small-frame point, no more than
0.5% above HEAD's copy on the full-size point, and no rise in frames lost
on the lossy path. Small-frame point
([results](../../benches/small-frames-segment-runs.json)): lower than both
HEAD and its copy in 5 of 6 rounds, −1.9% against the copy at the
median; HEAD itself was −1.0% against its copy, so the margin over noise
is thin. Full-size point ([results](../../benches/full-size-segment-runs.json)):
−1.0% against the copy, −0.7% against HEAD. Lossy path
([results](../../benches/lossy-path-segment-runs.json)): worse-direction loss
at a median of 1.4% against HEAD's 1.2%, within its spread.

## Freeing retained frames in the ACK pass (November 15, landed)

The frame fast path of design section 13.1 (November 15 amendment): a
frame that is retained (in no queue or batch), fully acknowledged and
mapped by no other packet is freed in the ACK pass, skipping detach, the
unsent-byte accounting (it has none), the cleanup place and queue, and
the cleanup pass's second lookups. Every other frame keeps today's path.

Stated beforehand, judged on the small-frame point, where cleanup alone
takes about 6% of the busy cycles: the usual efficiency bar, with the
full-size point no more than 0.5% above HEAD's copy at the median and no
rise in frames lost on the lossy path. Small-frame point, untagged
64-byte frames at 20 Mbit/s per flow
([results](../../benches/small-frames-frame-fast-path.json)): lower than both
HEAD and its copy in 6 of 6 rounds, −2.8% against the copy at the median,
with HEAD at −0.9%. Full-size point
([results](../../benches/full-size-frame-fast-path.json)): 0.0% against the
copy, HEAD +0.3%. Lossy path
([results](../../benches/lossy-path-frame-fast-path.json)): frames lost in the
worse direction at a median of 1.4% against HEAD's 1.3%, within this
path's run-to-run spread; the change cannot alter delivery, since it only
frees frames that the cleanup pass would free a turn later.

An earlier change that skipped only the cleanup queue measured nothing on
the full-size point (below); skipping the stages around it as well is
what shows on small frames.

## Per-frame state out of line (November 15, rejected)

The per-packet record of design section 13.1 rested on per-packet costs.
A split profile at fef95b5 put building and storing a packet's send record
at about 20 cycles and its history update at about 30, so one delivery
sample per `sendmmsg` call would save about 15 cycles per frame event.
The user chose instead to pursue one hot cache line per frame (design
section 13.1, November 15 amendment), whose first step moves each frame's
3.4 KB of coverage planes out of `FrameRecovery`, so the scalars every
ACK reads pack 40 bytes apart instead of one per page
([patch](../../benches/dense-coverage-scalars-rejected.patch)).

Stated beforehand: the usual efficiency bar. Full-size point
([results](../../benches/full-size-dense-coverage-scalars.json)): lower than
HEAD's copy in 3 of 6 rounds at 0.0%, with HEAD at −0.9% against its
copy. Small-frame point, untagged 64-byte frames at 20 Mbit/s per flow
([results](../../benches/small-frames-dense-coverage-scalars.json)): 4 of 6
rounds lower than the copy at −0.8%, with HEAD at −0.6%. Free frame
slots are reused last in, first out, so the frames in flight stay cached
however their state is laid out; the plan is on hold.

## Freeing unmapped frames without a cleanup pass (November 15, rejected)

Every released frame waits in the cleanup queue until a later pass checks
its journal mappings and frees it, about 100 cycles per frame event at
fef95b5. The candidate freed a frame at release when no packet mapping
named it any more ([patch](../../benches/free-unmapped-frames-rejected.patch)).
On the full-size point ([results](../../benches/full-size-free-unmapped-frames.json))
it was lower than HEAD's copy in 3 of 6 rounds at +0.2%; HEAD itself ran
−1.4% against its copy, so the queue's second visit costs less than this
point can resolve.

## Striping one flow across transmit workers (November 15)

Decision 7's sender half is in: a flow whose lane stays backlogged for
10 ms takes a stripe, its TAP reads rotate over the data lanes, and the
peer's writer restores the order. The workload is the stage 3 single-flow
target: one QinQ flow at 7.5 ms RTT with 0.5% and 1% random loss, four
workers per daemon, 5 Gbit/s offered, balanced lanes with the control lane
on both arms, `stripe_flows` off (balc) or on (strc), two passes in
reverse order.

Hypothesis: one transmit worker caps the flow near 0.8–0.9 Gbit/s, so
spreading it over three data lanes and their workers should lift it well
past the 1.55–1.82 Gbit/s that accidental lane changes reached on
November 11. Bar, stated before the run: at both loss rates, strc delivers
more than 1.82 Gbit/s in both directions in every run, and reorders no
more frames at the generator than twice the balc arm. Repairs take at
least one 7.5 ms round trip, longer than the fixed 5 ms hold limit, so
each lost frame still arrives behind its successors; reordering on the
scale of the loss rate is expected on both arms. The full-size and lossy
efficiency points carry no striped flow with the feature off, the default.

The bar is not met, and `stripe_flows` stays off.

The first build (116a2ab) never striped. It marked a lane once its owner
held 1 MiB unsent, but the flow's transmit worker filled its
retained-frame quota first: in each run it refused about a million frames
at admission with no backlog drop, and no stripe was claimed. Detection
now uses those refusals: a flow is striped once its lane's owner has kept
refusing frames for 10 ms. That build also crashed the daemon with
"invalid data" as soon as a flow striped. Unsent bytes were charged
without the 8-byte tag, but a sent or abandoned frame removes its whole
length; the tag is now charged when the frame is cut.

With both fixes ([results](../../benches/lossy-one-flow-striping.json)), the
flow stripes within its first second, but the lift is small:

| Loss | balc, L→R / R→L | strc, L→R / R→L | Reordered frames per direction |
| --- | --- | --- | --- |
| 0.5% | 1.12 / 1.18, 1.15 / 1.09 Gbit/s | 1.25 / 1.19, 1.24 / 1.27 | 20,000–21,000 → 190,000–260,000 |
| 1% | 1.06 / 1.13, 1.09 / 1.13 | 1.62 / 0.23, 1.26 / 1.13 | 42,000–56,000 → 72,000–422,000 |

The three data lanes' workers now share the transmit work, but worker 0
on each side runs at 87–92%. It reads every frame from the TAP (QinQ input
lands on one queue), and as the writer of stripe 0 (`0 mod 4`) it writes
every striped frame back to the TAP. On the receiving side it dropped
about 83,000 striped frames per direction and wrote another 190,000–
260,000 out of sequence. Its receive socket overflowed 1,500–3,900 times.
The other workers stay at 34–46%. One run at 1% loss collapsed R→L to
0.23 Gbit/s.

Two follow-ups tried to keep the writer off the worker that reads the
TAP. Neither helped.

- Moving every stripe's writer three workers on, so that stripe 0
  landed on worker 3, the one worker that received no data lane in the
  first runs ([results](../../benches/lossy-one-flow-stripe-writer-fixed-exploratory.json)).
  The kernel picks the queue that QinQ input lands on per run, and in
  this container it was worker 3's: in three of four striped runs one
  direction reached 1.36–1.55 Gbit/s while the other fell to 0.10–0.61.
- Letting receive owners choose the writer at run time, among workers
  that had not read a TAP in the last 100 ms, and keep that choice
  while the stripe stays active
  ([patch](../../benches/stripe-writer-off-tap-readers-rejected.patch),
  [results](../../benches/lossy-one-flow-stripe-writer-off-readers-rejected.json)).
  Striped runs delivered 0.44–1.45 Gbit/s against 0.75–1.20 without
  striping, with every worker reporting writer drops and out-of-order
  writes, so the writer moved within a run.

The order cannot hold on this path in any case. A repair takes at least
one 7.5 ms round trip, but the hold limit is capped at 5 ms, and at
1.2 Gbit/s the 256-frame window fills in about 2.5 ms. Every lost frame
therefore forces a skip and arrives out of sequence, which matches the
hundreds of thousands of out-of-order writes. Keeping order through
repairs here would need a hold of more than one round trip and a window
of over 1,000 frames per stripe, about 1.5 MB at 1500-byte frames.

### Skipping gaps every lane has passed (November 16)

Waiting for repairs is the wrong goal: an unstriped flow does not get
its repaired frames in order either. Each lane delivers its share of a
stripe in rising sequence, apart from repairs, so a missing sequence is
known to be late as soon as every lane carrying the stripe has delivered
something past it. Transfer entries now name the lane a frame completed
on, the writer keeps each lane's highest sequence per stripe, and it
skips the gaps below the lowest of them at once; a lane silent for the
hold limit stops counting. The 5 ms hold and the full window remain as
fallbacks. In the writer's randomized test, three lanes with lost,
repeated and late-repaired frames leave 32 frames out of sequence for 31
repairs.

Hypothesis: reordering on the single-flow target falls to about the
unstriped level, since only repaired frames leave late, and the writer
stops dropping frames because it no longer holds buffers for 5 ms.
Delivery may still be limited where the writer shares a worker with the
TAP reader. Bar, unchanged and stated before the run: at both loss
rates strc delivers more than 1.82 Gbit/s in both directions in every
run and reorders no more than twice the balc arm.

The gap rule alone changed little
([results](../../benches/lossy-one-flow-striping-passed-gaps-only.json)): 0.68–
1.41 Gbit/s striped, 37,000–398,000 frames reordered, and the writer
still dropped 163,000–190,000 frames per direction. The counters pointed
at two more faults in the writer, fixed in turn:

- It wrote each frame with its own TAP write and dropped the frame when
  that write failed, as it does whenever the TAP queue is briefly full.
  Released frames now wait in an outbox of up to 1,024 and go out in
  batches of up to 64, as ordinary frames do, and a blocked TAP leaves
  them queued until it is writable. That gave 1.34–1.84 Gbit/s in both
  directions with no collapse
  ([results](../../benches/lossy-one-flow-striping-outbox.json)), about five
  frames per write.
- The reorder window remembers deliveries for one window below its
  position, and treated any older frame as a repeat. A repaired frame
  arrives a round trip late, about 800 sequences at this rate against a
  256-frame window, so the writer dropped nearly every repair: 100,000–
  130,000 per direction. Lanes hand each frame over once, so an older
  frame is now written as late. The window also grew to 1,024 frames,
  since lanes drift further apart than 256.

With all three ([results](../../benches/lossy-one-flow-striping-late-repairs.json)):

| Loss | balc, L→R / R→L | strc, L→R / R→L | Reordered frames per direction |
| --- | --- | --- | --- |
| 0.5% | 1.14 / 1.17, 1.12 / 0.83 Gbit/s | 2.19 / 2.19, 1.71 / 1.39 | 14,000–32,000 → 32,000–105,000 |
| 1% | 0.79 / 1.07, 1.11 / 1.03 | 2.19 / 2.05, 2.01 / 2.06 | 28,000–48,000 → 76,000–84,000 |

Three of the four striped runs meet the bar: about twice the unstriped
delivery in both directions, with the share of frames reordered
unchanged at about 2.3% at 1% loss, so only repaired frames arrive late.
The fourth run delivered 1.71 / 1.39 Gbit/s. There the flow took stripe
1, whose writer, worker 1, was also the receiving daemon's TAP reader:
it ran at 92% and dropped 106,000 frames. In the other runs the writer
is the busiest thread at 92–97%, so it now limits the flow.

### Where the writer and the reader meet (November 16)

Choosing the writer away from workers that recently read a TAP was
tried again on the repaired writer, with the November 15 patch
([results](../../benches/lossy-one-flow-stripe-writer-off-readers-2-rejected.json)).
It is rejected again: 1.38–1.62 Gbit/s and 440,000–546,000 frames
reordered. Two things were wrong with the idea.

- The choice did not hold. Workers stamp shared words with the time
  their own turn began; a stamp from a worker whose turn began a
  millisecond later looked 4.6 hours old after the 24-bit wrap, so a
  stripe seemed silent and got a new writer, again and again. The same
  comparison sat in the stripe claim and the shared flow table, where a
  second reader with an older clock could move a flow or take a live
  stripe slot. A stamp up to a second ahead now counts as fresh.
- Placement cannot separate the two jobs on this harness. A multi-queue
  TAP sends a flow's frames to the queue that last wrote that flow, and
  both directions of the test flow share one hash, so the worker that
  writes a striped flow to the TAP is also handed the reverse direction
  to read. In every run inspected the reader and the writer were the
  same worker; moving the writer moved the reader with it.

What can be chosen is whether that worker also transmits. A striped flow
is read by one worker, which already handles every frame once. Hypothesis:
when it also owns a data lane, its share of the transmit work is what
overloads it, as in the slow run above. The rotation now leaves out the
lanes the reading worker transmits itself while at least two others
remain. Bar, stated first: more delivery than the base in both directions
in at least three of four pairs, 10% or more at the median, with no more
reordering. The comparison ran without the control lane, so that the
worker reading and writing the flow always owns a data lane
([results](../../benches/lossy-one-flow-striping-skip-own-lanes.json)):

| Loss | Base, L→R / R→L | Skipping own lanes | Reordered frames per direction |
| --- | --- | --- | --- |
| 0.5% | 1.49 / 1.36, 1.43 / 1.44 Gbit/s | 2.14 / 2.12, 1.96 / 1.99 | 27,000–33,000 → 47,000–71,000 |
| 1% | 1.36 / 1.37, 1.36 / 1.31 | 1.95 / 2.13, 2.05 / 2.15 | 52,000–57,000 → 74,000–83,000 |

Met in four of four pairs: 38–64% more delivery, and the share of frames
reordered stays at about 2.3–2.4% at 1% loss. With it, a striped flow
reaches about 2 Gbit/s in each direction whichever worker the stripe's
writer falls on. The worker that reads and writes the flow is then the
busiest at about 92%; the three that transmit run at 62–76%.

The original comparison again with this build (0d128df) and the default
control lane ([results](../../benches/lossy-one-flow-striping-final.json)):

| Loss | balc, L→R / R→L | strc, L→R / R→L | Reordered frames per direction |
| --- | --- | --- | --- |
| 0.5% | 1.16 / 1.08, 1.06 / 1.19 Gbit/s | 2.03 / 2.23, 2.01 / 2.22 | 21,000–23,000 → 44,000–59,000 |
| 1% | 0.79 / 1.09, 1.06 / 1.09 | 1.93 / 2.16, 2.02 / 2.12 | 27,000–49,000 → 76,000–90,000 |

Every striped run delivers more than 1.82 Gbit/s in both directions, so
the delivery half of the bar is met in four of four. The reordered count
is 1.9–2.8 times the unstriped arm's, a little over the stated limit of
twice at 0.5% loss, because delivery itself nearly doubled; as a share
of delivered frames it is unchanged, about 1.5% at 0.5% loss and 2.3% at
1%. Those are the repaired frames, which arrive late on any flow.

### One TCP flow (November 16)

`udp_load` does not react to reordering or loss; TCP does. One iperf3
TCP flow each way, unlimited, at 7.5 ms RTT with four workers, with no
outer loss and with 0.5%, balc against strc as above. Hypothesis: a
single TCP flow is also held by one transmit worker, so striping lifts
it, though by less than the UDP flow where TCP's own window or the
generator limits it first. Expectation, stated before the run: strc
delivers at least 20% more in both directions without outer loss in
both passes, and no less at 0.5% loss.

Not met ([results](../../benches/tcp-one-flow-striping.json)); striping does
nothing for this TCP flow:

| Outer loss | balc, L→R / R→L | strc, L→R / R→L | TCP retransmits per direction |
| --- | --- | --- | --- |
| none | 1.02 / 0.95, 0.75 / 0.67 Gbit/s | 0.68 / 0.74, 0.80 / 0.68 | 517–894 → 1,067–7,939 |
| 0.5% | 0.38 / 0.38, 0.48 / 0.58 | 0.51 / 0.60, 0.54 / 0.56 | 358–1,346 → 330–1,218 |

The hypothesis was wrong about what holds the flow. Unstriped, its one
transmit worker runs at 73%, not at its limit. The flow is held by loss
inside the tunnel: in the run inspected, 848 and 2,025 frames per
direction were sent and expired unacknowledged, though the path has no
configured loss, and the
receiving daemon's receive socket reports overflows (its buffer is
capped at 416 KiB in this container). TCP sends in bursts, a burst
overflows that socket, the repairs fall into the same overflow, the
frames expire, and TCP backs off before a lane's owner refuses frames
for long. So striping rarely engages: never at 0.5% loss, and for part
of the lossless runs (one direction of the run inspected). Where it did
engage it made things worse: 8,800 frames expired, 1,566 of them before
they were admitted,
and the writer wrote 2% of frames out of sequence with nothing lost on
the path, which means the lanes drifted more than the 5 ms hold apart.

That loss belongs to this container, not to TCP. The kernel dropped 67
and 94 coalesced receive batches for want of buffer (`Udp6RcvbufErrors`),
the known cost of running without `CAP_NET_ADMIN`; nothing was lost on
the path itself (2,173,558 packets sent, 2,173,556 received). On the
remote host, where each receive socket gets its buffer (16 MiB reported),
the same unstriped TCP flow with two workers per daemon delivered 1.77 /
2.05 Gbit/s with no frame expired, no repair and no overflow
([results](../../benches/tcp-one-flow-remote.json)). There the flow is held by
its transmit worker, at 73% and 92%, with the reading worker at 59–65%,
and by the 96 and 160 frames that worker refused.

So with adequate buffers one TCP flow is worker-bound, as the UDP flow
is, and striping's premise holds for it. Whether striping lifts it is
still unmeasured: this host cannot give the daemon its buffers, and the
remote host has eight CPUs, too few for two four-worker daemons and
their generators (with two workers there is no second transmit worker
to stripe onto).

The 2% of frames the writer wrote out of sequence in the container's
striped TCP run, far more than its 1,358 repairs, most likely came from
the gap rule itself. It dropped a lane from a stripe after 5 ms of
silence. TCP pauses between bursts, and when a burst resumed, the first
lane to deliver counted as the only one, so the writer skipped ahead of
frames still coming on the others. A lane now stays a member for as long
as a stripe may idle, one second, and the hold limit covers a lane that
has stopped. The UDP comparison is unchanged by it
([results](../../benches/lossy-one-flow-striping-lane-members.json)): 1.80–
2.17 Gbit/s striped against 0.76–1.06, with 43,000–78,000 frames
reordered. Its effect on TCP is not verified: in eight more striped TCP
runs here, striping did not engage once.

## Twice the receive slots in the same storage (November 15, landed)

On the routed 4.5 ms path with 1% loss (the lossy efficiency point,
sixteen QinQ flows at 2 Gbit/s each way), every daemon refused thousands
of datagrams for want of reassembly slots: each lane held at most 64
incomplete or queued frames, and frames waiting a round trip for repair
filled them. Each slot held a whole 9022-byte frame. Hypothesis: with
more slots per lane, these refusals and the frame loss they cause go
away. Bar, stated first: refusals near zero and the worse direction's
lost share lower in at least two of three rounds, with CPU per
delivered bit on the full-size point within A/A noise.

An exploratory build with 128 whole-frame slots, which doubles receive
storage, removed every refusal and roughly halved the worse point's loss
in each round
([results](../../benches/lossy-receive-slots-doubled-exploratory.json)). The landed version
halves the slot instead: 128 slots of 4,544 bytes per lane, in the
storage the 64 slots used. A frame of a 1500-byte MTU takes one slot, a
jumbo frame two, and an offload frame up to fifteen; slot and reservation
masks are `u128`, and the slot index has 256 entries.

Lossy point, three rounds against HEAD in one container
([results](../../benches/lossy-receive-slots.json)):

| Round | HEAD refused, L / R | HEAD lost, worse direction, per point | 128 slots refused | 128 slots lost |
| --- | --- | --- | --- | --- |
| 1 | 9,440 / 3,525 | 1.00%, 1.70% | 0 / 0 | 0.48%, 1.06% |
| 2 | 13,169 / 170 | 9.48%, 1.31% | 0 / 0 | 1.00%, 2.53% |
| 3 | 4,672 / 8,056 | 1.39%, 1.00% | 0 / 0 | 0.53%, 1.03% |

Each round has a warm-up point and a measured point. Delivery stays at
3.75–3.93 Gbit/s on both arms. Frames expired incomplete fall from
1,009–4,982 to 841–2,282 per daemon.

The full-size point misses the efficiency part of the bar by about 1%.
Six rounds of HEAD, HEAD's copy and the candidate were borderline, so six
more were pooled with them
([first](../../benches/full-size-receive-slots-1.json),
[second](../../benches/full-size-receive-slots-2.json)). Over the twelve rounds
the candidate used 1.1% more CPU per delivered Gbit/s than HEAD at the
median and was lower in only 4 rounds; HEAD's copy came out +0.3%. Delivery
and loss on that clean point did not change. The change lands anyway:
the lossy gate is a requirement, and the change is small to revert if a
cheaper layout turns up. Where the 1% goes is not known yet; the
larger slot table and the `u128` masks are the suspects.

November 16: the cost does not reproduce. Building one-slot masks with a
64-bit shift instead of 128-bit ones
([patch](../../benches/one-slot-mask-shortcut-rejected.patch),
[results](../../benches/full-size-one-slot-mask-shortcut.json)) was lower than
HEAD in 3 of 6 rounds at a median of +0.7%, and is rejected; a build
running beside the benchmark disturbed two of those rounds. The pre-slot
build (8b16ec4) ran in the same set and was not cheaper than HEAD either,
also +0.7%. A clean set of six
([results](../../benches/full-size-receive-slots-3.json)) put HEAD at +0.2%
against the pre-slot build, while a byte-identical copy of HEAD read
+1.4% in the same rounds. The slot change costs somewhere between
nothing and 1% here, which this point cannot resolve.

The first landed version (aed037d) had a bug these runs could not show.
A TAP batch's completion mask covers the first 64 ready frames, but
`finish_ready` walked the whole ready queue, which can now hold up to 128,
and shifted a `u64` by the position. In a release build a frame past
position 63 could be released unwritten whenever the bit at its position
modulo 64 was set. The fix stops at 64, and the batch test now fills all
128 slots.

Offload frames on the same lossy point, with the fix (3a2ce34), three
rounds of both daemons off against both on
([results](../../benches/lossy-offload-receive-slots.json)). Bar, stated
first: with offload frames on, the worse direction loses no more than
with them off in at least two of three rounds, with refusals near zero.
Not met: the worst points per round were 1.49%, 1.37% and 1.55% on against
1.06%, 1.10% and 1.69% off, and offload frames, four slots each, brought
back 0–2,721 refusals per daemon while ordinary frames had none. The gap
is much smaller than on November 14 (11.6–18.7% against 4.9–12.8%), and
delivery stays level at 3.77–3.92 Gbit/s on both arms. Decision 8 stands.

## Where the lossy point loses its frames (November 16)

On the routed 4.5 ms path with 1% loss, about 1% of frames are still
lost at 2 Gbit/s each way, though a repair should fit a frame's 20 ms
lifetime with room to spare. Counters, a trace and three temporary
histograms (packet age at loss declaration, and a frame's remaining
lifetime at its first send and at each repair) show where they go.

- Loss detection and repair are prompt. Packets are declared lost at
  5–6 ms, and most repairs leave with 12–14 ms of lifetime left.
- The frames wait before their first send. In 40 s one daemon first
  sent 15% of its 6.75 million frames with 15 ms or less left, 7% with
  12 ms or less, and never sent 0.5–0.7% within 20 ms. Those unsent
  frames are most of the loss; frames sent late that then lose a piece
  add 0.1–0.2%.
- The pacing rate averages 3.7 Gbit/s but is within 15% of the offered
  load for 35% of the run and below it for 4.6%. BBR's short-term
  bandwidth bound, its response to loss, is in force 31% of the time,
  and it holds the rate at what the last round delivered, which for an
  offer of 2 Gbit/s is 2 Gbit/s.
- Among frames never sent, ProbeRTT covered 47% of their last 20 ms,
  though it is 2% of the run: every 10 s the window is halved for
  200 ms, 44 round trips here.

Two causes follow. The random-loss tolerance (`tolerate_random_loss`,
on by default) is meant to keep loss under 2% from cutting the
short-term bounds unless an RTT sample in the round shows a queue, more
than an eighth of min_rtt (0.57 ms here) above it. But the sample it
used runs from send to the ACK's receipt and includes the receiver's
hold of the ACK, up to 1 ms on purpose, so nearly every lossy round
looked queued and was cut. And ProbeRTT's 200 ms is long against a
20 ms frame lifetime.

An exploratory build with a 20 ms ProbeRTT lost 0.59%, 0.79% and 0.86%
at each round's worst point against 1.30%, 1.12% and 1.12%
([results](../../benches/lossy-probe-rtt-20ms-exploratory.json)). It is not a
candidate as it stands: the draft's 200 ms is what lets flows sharing a
bottleneck see its queue drain together.

The first candidate took the receiver's reported hold off each RTT
sample before the queue check; nothing else changed. Hypothesis: the
short-term bound then stays out of the way under random loss, the
sender stops queuing, and unsent expiries fall sharply. Bar, stated
before the run: on the lossy point, each round's worst point loses less
than HEAD's in three of three rounds and frames never sent fall by half
or more; on the full-size point, which has no loss, CPU per delivered
bit stays within A/A noise.

It missed the bar ([results](../../benches/lossy-queue-check-ack-hold.json)):
0.48%, 0.57% and 0.96% lost against 0.83%, 1.01% and 0.88%, lower in two
rounds of three, and frames never sent did not halve. Counting what cut
each lossy round showed why. With the hold taken off, 3,888 of one
daemon's 4,432 lossy rounds outside probing were still cut by the queue
check, 9 by the loss rate, and 535 were left alone. The largest sample
of a round sat 0.5–1.25 ms above min_rtt in most rounds. A round has
hundreds of samples, and their maximum only shows the hosts' own jitter.

The second candidate judges a round by its smallest sample, with the
hold still taken off: a standing queue delays every packet of the round.
This is the November 11 idea
([below](#the-queue-check-from-each-rounds-smallest-rtt-november-11)),
rejected then because the single-flow target it was judged on was held
by lane placement and showed nothing. Same bar as above
([results](../../benches/lossy-queue-check-smallest-rtt.json)):

| Round | HEAD: worst point lost | Never sent | Abandoned | Smallest sample: lost | Never sent | Abandoned |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 1.18% | 91,581 | 153,047 | 0.04% | 2,650 | 10,185 |
| 2 | 0.64% | 46,605 | 114,521 | 0.015% | 256 | 4,384 |
| 3 | 0.67% | 54,138 | 123,688 | 0.016% | 436 | 5,685 |

Counts are per run over both daemons, of 13.6 million frames. Loss on
the lossy point falls by a factor of 30–40 in every round, to about what
1% random loss leaves when one repair fits the lifetime, and delivery
rises from 3.91–3.93 to 3.94–3.95 Gbit/s.

A sender that ignores more loss might take a shared bottleneck from
other traffic, so the November 11 coexistence check ran again with its
bar: a 1 Gbit/s token-bucket bottleneck at 7.5 ms, one QinQ flow each
way offered 1 Gbit/s through the tunnel, one outer TCP CUBIC flow left
to right, three interleaved repeats; the TCP flow's median with the
candidate must not fall below HEAD's range by more than its width
([quarter BDP](../../benches/coexist-queue-check-smallest-rtt-160.json),
[one BDP](../../benches/coexist-queue-check-smallest-rtt-640.json)), Mbit/s
over 20 s:

| Queue | Build | Tunnel L→R | Tunnel R→L | Competing TCP L→R |
| --- | --- | --- | --- | --- |
| 160 (¼ BDP) | HEAD | 701 (554–702) | 778 (721–791) | 136 (135–218) |
| 160 (¼ BDP) | Smallest sample | 629 (561–712) | 707 (620–800) | 196 (138–209) |
| 640 (1 BDP) | HEAD | 532 (350–545) | 781 (762–829) | 350 (334–533) |
| 640 (1 BDP) | Smallest sample | 530 (516–536) | 751 (402–782) | 350 (344–373) |

The TCP flow's median is higher with the candidate at the shallow queue
and the same at the deep one, so the bar holds: where a queue stands,
every sample of the round shows it and the bounds are still cut.

On the full-size point, which has no loss, the candidate was lower than
HEAD in 3 of 6 rounds at a median of +0.1%, with HEAD's copy at +0.4%
([results](../../benches/full-size-queue-check-smallest-rtt.json)). Every part
of the bar is met and the check lands. ProbeRTT's share of the remaining
loss is left for a later look; after this change it is a share of a
much smaller number.

Two earlier comparisons were repeated on the build with the check
(38e68ce).

Offload frames on the lossy point, same bar as on November 15 (with them
on, each round's worst point loses no more than with them off in two
rounds of three; [results](../../benches/lossy-offload-smallest-rtt.json)):
0.19%, 0.055% and 0.052% lost with them on against 0.048%, 0.023% and
0.008% off. Not met, in none of three rounds: an offload frame that
expires takes its whole run of up to twelve segments with it. Neither
arm refused a datagram, and both deliver 3.91–3.95 Gbit/s. Decision 8
stands, with the loss in question now under 0.2% where it was 11.6–
18.7% on November 14.

The striped single flow at 7.5 ms
([results](../../benches/lossy-one-flow-striping-smallest-rtt.json)): 2.14 /
2.25 and 2.32 / 2.39 Gbit/s at 0.5% loss and 2.23 / 2.26 and 2.26 / 2.45
at 1%, against 1.10–1.17 unstriped, with 46,000–98,000 frames reordered
against 21,000–42,000. Of the 5 Gbit/s offered, the striped flow now
leaves 2–8% undelivered at the generator, where it left 8–18% before the
check.

The decision workload (routed 4.5 ms, four workers, four and sixteen
bridged QinQ flows, without loss and with 0.1%, from 0.5 Gbit/s each way
to a 5 Gbit/s overload) was run on the build before the check and the
build with it, two repeats each in alternating order
([results](../../benches/decision-queue-check-smallest-rtt.json)). It is
level: 0.98–0.99 Gbit/s delivered at the light points on both, 3.50–3.89
before against 3.61–3.92 after at the 2 Gbit/s points, and 4.18–4.60
against 4.12–4.47 at the overload, inside the spread between repeats.
The light lossy rows lose less after (0.02% at most against 0.04–0.45%
at the warm-up point).

What is left on the lossy point looked like second repairs: a frame
lives four smoothed RTTs, 20 ms at least, a repair cycle takes about
2.4, and an offload frame of thirteen datagrams needs a second one far
more often than an ordinary frame. An exploratory build with six RTTs
and 30 ms at least was compared on that point, with offload frames off
and on ([results](../../benches/lossy-frame-lifetime-6rtt-exploratory.json)).
The hypothesis, a several-fold drop for both, did not hold for ordinary
frames: 0.13%, 0.19% and 0.06% lost at each round's worst point against
0.007%, 0.04% and 0.07%. Offload frames lost less in three rounds of
three, 0.002–0.046% against 0.009–0.047%. At this level a run's loss is
a few bursts of frames that were never sent (170–5,700 of 13.6 million),
which fits the host's periodic stalls and the few ProbeRTT episodes
rather than repair time, and the two arms of HEAD no longer differ
either: offload frames were worse than ordinary ones in two rounds here
and better in the third. The lifetime stays as it is.

## Fewer, larger ACKs (November 16, landed)

The per-frame budget of design section 13.1 has a line for ACK and
control sends whose remedy reads "fewer, larger ACKs". Until now a lane
sent an ACK after sixteen ACK-eliciting packets or 1 ms, and every ACK
left as its own datagram. Two changes were measured as one. A lane now
sends after 64 packets or 1 ms, and ACKs that are due together for
several lanes of one session share a datagram while they fit: two ACKs
of 32 ranges fill the base payload, and short ones ride eight to a
datagram. The 1 ms delay, the immediate ACK on a new gap and the
duplicate limit are unchanged, so a lane below 16,000 packets a second
acknowledges as it did.

Stated beforehand: CPU per delivered bit falls 2% or more on the
full-size point. The bar was the usual efficiency one there, plus no
more frames lost on the lossy point.

Full-size point
([results](../../benches/full-size-fewer-larger-acks.json)): lower than both
HEAD and its copy in 5 of 6 rounds, −2.4% against HEAD and −1.9% against
the copy at the median, with the copy at −0.4% against HEAD. The bar is
met. Each daemon's control lane carried 30–31 MB over a run where it
carried 69–73 MB. Much of what went was never used: over a set, senders
on HEAD merged 520,000–540,000 arriving ACKs into one that still waited
for its transmit owner (`ack_coalesced`), and 15,000–18,000 with the
change. No arm deferred an ACK send, and the candidate dropped no ACK
for want of a buffer where HEAD and its copy dropped 0–32.

Two of the candidate's six rounds lost 0.15% and 0.08% of their frames
where HEAD's worst round lost 0.04%. Both show the host's stall, not the
change: latency maxima of 67–79 ms in both directions at once, and six
or seven stalled bins in the worse one. HEAD lost 1.9% the same way in
one round earlier in the day. A
[second set](../../benches/full-size-fewer-larger-acks-second.json) was run to
check. The candidate's worst round lost 0.046% there, against 0.019% for
HEAD and 0.080% for its copy, and it was lower than both in 6 of 6
rounds at −0.9% and −0.7%. Over the twelve rounds it is lower than both
in 11, by −1.8% against HEAD and −1.6% against the copy at the median, a
little short of the 2% guessed.

Lossy point ([results](../../benches/lossy-path-fewer-larger-acks.json)):
0.010%, 0.158% and 0.021% of frames lost at each round's worst point,
against 0.100%, 0.216% and 0.113% for HEAD and 0.113%, 0.101% and 0.096%
for its copy. Three rounds show that it loses no more; they are too few
to say it loses less.

The count alone had been measured first
([first set](../../benches/full-size-ack-count-64.json),
[second](../../benches/full-size-ack-count-64-second.json)): over twelve
rounds −1.4% against HEAD and −1.2% against the copy, but lower than
both in only 8, which misses the bar's round clause. Sharing datagrams
is what carried it over.

A split profile of the landed build (one round on the same point) puts
control sends at 100–110 cycles per frame event, where the build before
spent about 200. That is the target the budget set for the line. Each
daemon's busy total is 5,230 and 5,540 cycles per frame event against
5,400–5,650.

## Where the wakes come from (November 16)

Three profiled rounds of `6fcf89d` asked what the next round of
per-frame work should aim at
([phase lists](../../benches/full-size-profile-saturated-and-offload.txt)).

The cost of a frame event hardly depends on load. Four workers per
daemon offered 6.4 Gbit/s each way, with the busiest thread at 95–98% of
a core and 4–10% of frames undelivered, spend 5,160 and 5,360 busy
cycles per frame event; eight workers at 4 Gbit/s each way spend 5,230
and 5,540. Notifying other workers falls from 290 cycles per frame
event to 115–120 near saturation and reading the wake counter from 165
to 65, while transmit staging and TAP reads rise by about half of that.
The four per-frame syscalls (UDP send and receive, TAP read and write)
take 2,250–2,400 of the total at either load. No stage repeats work as
the backlog grows: a finer split of `flush_frames` put 705–830 of its
765–950 cycles in building and sending batches at both loads.

With offload frames on, the light point costs 4,360 and 4,670 cycles
per frame event. Receive admission falls from 470–510 to 280–310 and
transmit work by about 400, while the TAP write phase stays at 900–970,
because in this test bed the write carries the frame through the bridge
and the veth pair in the writer's own syscall. Waking other workers,
draining the wake counter, polling and arming the wait then take about
700 cycles per frame event, the largest item the daemon itself
controls.

So wakes were counted by cause: each push that was the first of its
turn to a worker whose sleeping flag was set
([patch](../../benches/profile-wake-causes-diagnostic.patch),
[worker lines](../../benches/full-size-wake-causes.txt)). A daemon makes 1.81–
1.86 million of them in a run of 27.2 million frame events, one for
every fifteen. At about 4,400 cycles for the notifying write and 2,500
for the woken worker's drain, that is some 460 cycles per frame event
before the woken turn does anything.

| Push that found its target asleep | Thousands, left / right | Share |
| --- | --- | --- |
| Report box returned to its lane worker | 345 / 365 | 19–20% |
| Sent notice to the controller owner | 335 / 353 | 18–19% |
| ACK report to the controller owner | 310 / 306 | 16–17% |
| Frame from its reader to the lane's worker | 212 / 218 | 12% |
| Arriving ACK to the lane's worker | 184 / 186 | 10% |
| ACK box returned to the receiving worker | 149 / 149 | 8% |
| Feedback box returned to its receive owner | 140 / 152 | 8% |
| Feedback to worker 0 for sending | 112 / 110 | 6% |
| Buffer returned | 20 / 23 | 1% |

Seven wakes in ten serve the sender's feedback loop, about seven for
each ACK datagram that arrives, and a third of all wakes return a box
to its pool.

An exploratory build let the three box returns wake nobody
([patch](../../benches/quiet-box-returns-exploratory.patch),
[results](../../benches/full-size-quiet-box-returns-exploratory.json)). The
hypothesis was a saving of 2% or more; it cost 4.8% against HEAD at the
median, lower in none of six rounds, and lost 0.07–1.1% of frames. A
lane worker has one report box and cannot report its next ACK until the
controller owner hands that box back, so a silent return leaves the
worker asleep on a finished exchange: senders merged 422,000 arriving
ACKs into ones still waiting, against 17,000, and about a million
frames expired. The report return has to wake while that is so. The
two other returns are 16% of wakes between them and would need the
sleeper to say when it is waiting for a box. (Both were done later the
same day, once the work behind the report box was found to be a loss
pass that a clean path does not need; see "Box returns that wake only a
waiting owner".)

The Sent notice, 18–19% of wakes, looked the better target. The
controller owner needs it at once only when it arms a lane's first probe
timeout, restarts from idle or learns a new datagram size; otherwise it
moves a timeout base later. In a candidate
([patch](../../benches/quiet-sent-notices.patch)) the owner publishes a bit
for each lane whose transmissions it has outstanding. A transmit worker
queues its notice, then reads the bit, and skips the wake while it is
set; the owner clears the bit before the queue check that precedes its
sleep, so one of the two always sees the other. A refused push wakes the
owner whatever the bit says.

Stated beforehand: 1% or more off CPU per delivered bit on the full-size
point by the usual bar, and no more frames lost on the lossy point.
[First set](../../benches/full-size-quiet-sent-notices.json): lower than both
HEAD and its copy in 4 of 6 rounds, −1.0% against HEAD and −0.6% against
the copy at the median. With a
[second](../../benches/full-size-quiet-sent-notices-second.json): lower than
both in 6 of 12, −1.3% and −1.0%. The round clause is missed. The lossy
point ([results](../../benches/lossy-path-quiet-sent-notices.json)) lost
0.149%, 0.059% and 0.013% at each round's worst point, against 0.018%,
0.059% and 0.016% for HEAD and 0.008%, 0.103% and 0.028% for its copy,
which shows no gain and does not rule out a cost. Rejected then; it
landed later the same day together with quiet feedback returns, where
the two measured far more than either alone (see "Feedback returns and
Sent notices that wake nobody"). An earlier
exploratory build that mirrored the owner's count on the transmit worker
([results](../../benches/full-size-quiet-sent-exploratory.json)) had measured
−1.4% and −2.0% in 6 of 6 rounds, in a set where two rounds lost 8–15%
of their frames on every arm.

The saving is about half of what the wake count promised. The owner
that is spared a wake for the notice is woken by the same lane's ACK
report soon after, so much of the cost moves instead of going. The
conclusion drawn here at first, that cutting wakes one message at a
time is not worth more rules in the sender, was wrong in one respect:
the cost only goes once every needless wake of a worker is gone, so the
changes have to be judged together.

## The stripe writer's hold on a short path (November 16, exploratory)

The stripe writer skips a gap after 5 ms if nothing else resolves it.
The design asked for min(2 × smoothed RTT, 5 ms), which on the 7.5 ms
target is 5 ms as well, so the formula only matters on short paths. Two
exploratory builds with other fixed limits ran the striped single flow
(four workers, 5 Gbit/s offered, 0.5% and 1% loss, two alternating
repeats) on a 0.5 ms path, where the formula gives 1 ms.

| Hold | Gbit/s, 0.5% loss | Reordered, thousands | Gbit/s, 1% loss | Reordered, thousands | Median latency, ms |
| --- | --- | --- | --- | --- | --- |
| 5 ms (HEAD) | 2.30–2.48 | 41–53 | 2.01–2.12 | 69–72 | 0.7–3.5 |
| 1 ms | 1.42–1.72 | 463–711 | 1.47–1.64 | 615–699 | 3.9–6.3 |
| 5 ms (HEAD, second run) | 2.29–2.33 | 44–46 | 1.80–2.28 | 75–80 | 0.9–3.5 |
| 10 ms | 2.22–2.38 | 40–45 | 1.64–2.18 | 51–74 | 0.7–4.8 |

([1 ms](../../benches/short-path-stripe-hold-1ms-exploratory.json),
[10 ms](../../benches/short-path-stripe-hold-10ms-exploratory.json).) The
hypothesis was that the limit rarely binds since the writer stopped
waiting for repairs, so that 1 ms would change little. It binds often:
1 ms delivers a quarter to a third less, reorders ten times as many
frames and adds 2–4 ms to the median. What the limit covers is lanes lagging each other,
each with its own pacing and backlog, and that lag is several
milliseconds whatever the path's RTT. Doubling the limit to 10 ms
changes nothing beyond the spread between runs, so 5 ms sits on the
plateau. The limit stays a fixed 5 ms and the design drops the formula.

## Offload frames after the ACK change, and a round of refused TAP writes (November 16)

Decision 8 was measured again on `6fcf89d`, one binary with
`daemon.offload_frames` off and on. Stated beforehand: on still saves
about 15% of CPU per delivered bit on the full-size point, and on the
lossy point loses no more than off in two rounds of three, the bar of
November 15.

Lossy point ([results](../../benches/lossy-offload-frames-6fcf89d.json)):
0.105%, 0.015% and 0.035% of frames lost at each round's worst point
with offload frames on, against 0.036%, 0.134% and 0.053% off. On loses
no more in two rounds of three, so that bar is met for the first time.

Full-size point
([results](../../benches/full-size-offload-frames-6fcf89d.json)): 43.5–43.8
CPU% per Gbit/s on against 51.3–52.3 off in five rounds, −15.6% at the
median. The sixth round failed outright. One direction delivered 0.49
and 0.74 of 4 Gbit/s at its two points, 14 and then 13 of its 16 flows
missing entirely, while the other direction and both daemons' loss
counters looked normal. The receiving daemon counted 1,041,644
`tap_errors` in 1.23 million TAP writes: six of its eight workers had
154,000–193,000 writes refused each, and the other two none. Of the 166
daemon runs with offload frames on that this session's logs still hold,
two others counted TAP errors, three each; none came near this.

The cause is not known, but the logs give a lead. In the 17 healthy
daemon runs of these two sets the TAP's input all arrived on worker 3's
queue. In the failing one it all arrived on worker 0's queue, and
worker 0's was the only queue whose writes succeeded; the device
counted exactly those 192,878 writes as received and no errors or
drops. That is what a TAP with one attached queue looks like: the
kernel steers every flow to queue 0 and refuses writes on a detached
queue's descriptor before they reach the device. The run's saved qdisc
dumps confirm it: that TAP shows one child qdisc under `mq`, before the
point and after it, where the peer's TAP and every healthy run show
eight. So the device came up with a single queue, the other workers
held descriptors that were not attached to it, and ordinary frames
would have been lost the same way; offload frames only happened to be
on.

The cause is a race between this script and the daemon's TAP creation.
`Tap::create` attaches its queues one at a time by name, and only the
first attach insists that the device be new. The script polls for the
link and moves it into its namespace as soon as the name exists, which
is after the first attach. When the move lands before the other
attaches, they find no such name in the daemon's namespace and the
kernel creates a second device there for them. The daemon ends with one
queue on the moved device and seven on a device that is never brought
up, and a write to a down TAP fails. The kernel's part was checked by
hand in a container: create a multi-queue TAP, move it to another
namespace, attach by the same name again, and the attach succeeds and
leaves a second device of that name, down, in the old namespace. The
race itself was not forced. Of the 384 TAPs that the day's sets brought
up, this was the only one short of its queues, so no other result
recorded on November 16 was affected. The script now waits for the
daemon's "TAPs ready" line before it moves the link. The daemon has the
same exposure to anything that renames or moves a fresh TAP between two
attaches, udev included. Later the same day both daemon changes landed:
`Tap::create` now compares every queue's device with the first queue's,
by name and by network namespace, and fails if they differ, and
`tap_error_code` keeps the errno of the latest refused TAP read or
write beside the `tap_errors` count. With the failed round explained and
not theirs,
offload frames have met both bars set for the default.

## Occupied receive slots in the TAP flush and the deadline scan (November 16, landed)

A finer split of the TAP write phase at `6fcf89d` put 118 of its 940–990
cycles per frame event outside the write path: every turn the worker
visited all 64 receive slots of each session, summed two counters over
all 64, and visited them again to find its next deadline, while one or
two slots hold a lane. The same change was tried on November 12 after
the ACK sweep got its occupied mask, and rejected at four pairs of six
with a median of −2.4%; the note then said six alternating pairs could
not tell a gain of that size from the order effect. Rotating rounds with
a copy of HEAD can.

The candidate walks the session's occupied mask in the TAP flush, in
the reassembly totals and in the deadline scan. Stated beforehand: CPU
per delivered bit about 2% lower on the full-size point, by the usual
bar. [Results](../../benches/full-size-occupied-flush-deadline.json): lower
than both HEAD and its copy in 5 of 6 rounds, −2.3% against HEAD and
−2.4% against the copy at the median, with the copy at −0.1% against
HEAD. The round that missed lost 1.2% of its frames to a host stall (290
ms latency maxima in both directions, twelve stalled bins); HEAD had
one like it in the same set. The change alters no deadline and no
order of work, so the lossy path was not rerun.

## Box returns that wake only a waiting owner (November 16, landed)

A third of all wakes return a box to its pool, and the exploratory
build that silenced them earlier in the day cost 4.8% and lost frames,
because a lane worker's report box always had work behind it. That work
was a loss pass. Every ACK owed one, to revisit older packets with the
new ACK state, and the pass waited for the report to come back; it also
fenced the worker's next ACK. Yet a pass after an ACK can only act on
packets numbered below the largest acknowledged one, and on a clean
path there are none.

The candidate has three parts. When an ACK ends and no charged packet
below its largest number is outstanding, with no older pass or forced
sweep owed, the pass counts as made: the fence drops and no deadline is
set. A worker about to sleep says whether a returned box must wake it:
when its ACK pool is empty, or when its report box is out and anything
is held behind it (a queued ACK, more of the ACK in progress, an owed
pass, a loss deadline, a loss check, a retirement, a lane being
drained). And a returned report or ACK box is pushed without the
ordinary notification; the pusher wakes the owner only if it sleeps
with that flag set, by the same store, fence and load on both sides
that the ordinary notification uses. A refused push still wakes.
Feedback boxes keep waking for now.

Stated beforehand: 2% or more off CPU per delivered bit on the
full-size point by the usual bar, and no more frames lost on the lossy
point. Full-size point
([results](../../benches/full-size-quiet-box-returns.json)): lower than both
HEAD and its copy in 5 of 6 rounds, −3.1% against HEAD and −3.0%
against the copy at the median, with the copy at +0.4% against HEAD.
Latency tails and stalled bins match the baselines (stalled bins in 6
of 12 points against 6 and 5), so nothing points to a missed wake.
Lossy point ([results](../../benches/lossy-path-quiet-box-returns.json)):
0.009%, 0.011% and 0.094% of frames lost at each round's worst point,
against 0.066% and 0.149% for HEAD and 0.009%, 0.031% and 0.005% for
its copy. HEAD's first lossy round is missing: both receivers died
before the run, a fault of the benchmark script that has not been
traced. The bar is met.

## Feedback returns and Sent notices that wake nobody (November 16, landed together)

Two wake causes were left that a worker can often do without. A
feedback box coming home from worker 0 (8% of wakes before the change
above) woke its receive owner although the lane's next ACK is not due
for up to a millisecond. And a Sent notice (18–19%) woke the controller
owner although it only moves a lane's timeout base; that candidate was
rejected in the morning at about 1%.

For feedback boxes the receive owner now keeps a timer on a lane's ACK
deadline while the lane's box is away, where it used to set none and
rely on the return, and asks for a wake on return only once the ACK is
due. The box itself comes back without the ordinary notification.
Stated beforehand: about 1% by the usual bar, and no more loss on the
lossy point. [First set](../../benches/full-size-quiet-feedback-returns.json):
lower than both HEAD and its copy in 4 of 6 rounds, −1.3% against each
at the median. With a
[second](../../benches/full-size-quiet-feedback-returns-second.json): 7 of
12, −1.1% against HEAD and −0.9% against the copy. Lossy point, six
rounds ([first](../../benches/lossy-path-quiet-feedback-returns.json),
[second](../../benches/lossy-path-quiet-feedback-returns-second.json)):
0.010–0.206% lost at each round's worst point against 0.005–0.297% for
HEAD and 0.005–0.878% for its copy. Alone it misses the round clause,
exactly as the Sent notices did: each is worth about 1%, which twelve
rounds on this host cannot confirm.

The two are independent, so they were measured as one candidate, with
the morning's Sent patch applied on top. Stated beforehand: 1.5% or
more by the usual bar, and no more loss on the lossy point.
[Results](../../benches/full-size-quiet-sent-and-feedback-returns.json):
lower than both HEAD and its copy in 6 of 6 rounds, −4.1% against HEAD
and −3.7% against the copy at the median, with the copy at −0.5%
against HEAD. That is more than the two parts add up to. A worker
spared one of its wakes was still woken by the other a moment later, so
each part alone mostly moved its cost; with both gone the worker stays
asleep. Median latency and its 99th percentile on that point are
unchanged (307–327 µs and 1.0–2.3 ms against 307–327 µs and 1.1–1.9
ms). Lossy point
([results](../../benches/lossy-path-quiet-sent-and-feedback-returns.json)):
0.021%, 0.011% and 0.077% lost at each round's worst point, against
0.171%, 0.101% and 0.006% for HEAD and 0.030%, 0.006% and 0.180% for
its copy. The bar is met and both land.

## An ACK that fits one report (November 16, landed)

A split profile of `fc30954` put each daemon's busy cycles at 4,920 and
5,100 per frame event, where `6fcf89d` spent 5,230 and 5,540, and its
wakes at 1.2 million in a run where there had been 1.8 million. It also
counted 1.8 controller reports for every ACK handed to a lane worker,
and half of the report returns still woke their owner.

A sender applies an ACK in passes of at most 64 packets, one report to
the controller owner each, and waits for a report to come back before
the next. The morning's change made a lane acknowledge after 64
packets. An ACK built a moment later covers those and the few that
arrived meanwhile, so it overflows one pass: of 267,000 ACKs a daemon
completed in a run, 176,000 needed a second report, at 58.6 packets an
ACK on average. The second pass carries the overflow or nothing but the
end mark, and costs a report, a return that must wake, and their two
wakes.

The candidate acknowledges after 48 packets, which leaves room for the
late arrivals. Stated beforehand: 2% or more off CPU per delivered bit
on the full-size point by the usual bar, and no more loss on the lossy
point. [Results](../../benches/full-size-ack-count-48.json): lower than both
HEAD and its copy in 6 of 6 rounds, −5.8% against HEAD and −5.7%
against the copy at the median, with the copy level with HEAD. The
control lane carried 31.3 MB in a run against 30.9: on this point most
ACKs leave on the 1 ms timer, so the smaller count adds few. Lossy
point, two sets ([first](../../benches/lossy-path-ack-count-48.json),
[second](../../benches/lossy-path-ack-count-48-second.json)): 0.004–0.077%
lost at each round's worst point, median 0.010%, against 0.006–0.571%
for HEAD and 0.004–0.099% for its copy. The first set alone had the
candidate above both baselines in two rounds of three, which is why
there is a second; over six rounds it loses no more.

The gain is larger than the 1.6–1.8% the count of 64 bought in the
morning, part of which this overhead had been eating. A report that
held more than one pass's worth would allow a larger count again; that
has not been tried.

## Skipping the poll after a blocking wait (November 16, rejected)

The same profile counted how a daemon's 4.2 million worker turns in a
run end: 2.06 million in a blocking wait and 2.14 million in a
non-blocking poll, of which 1.72 million found nothing. The usual
pattern is a wake, a turn that does the work and polls, and a turn that
finds nothing and blocks. The poll phase held 183 cycles per frame
event, 3.5% of the busy total, so skipping the poll of the first turn
after a blocking wait looked worth about 2%: whatever became ready
meanwhile is still ready at the next wait, one turn later.

Stated beforehand: 2% or more by the usual bar, and no more loss on the
lossy point. [Results](../../benches/full-size-skip-poll-after-blocking-wait.json):
lower than both HEAD and its copy in 1 of 6 rounds, +0.4% against HEAD
and −0.2% against the copy at the median.
[Rejected](../../benches/skip-poll-after-blocking-wait-rejected.patch); the
lossy set was stopped. A poll that returns nothing costs less process
time than its cycle count suggested, and the one poll in five that did
find something now waits for the next turn, which adds a turn. The
second, empty turn is the cost worth removing, and it comes from phases
that report progress after handing work to another worker.

## Three changes of about one percent (November 16, landed together)

After the larger changes, three smaller ones each showed about 1%,
which six rounds on this host cannot confirm: HEAD and its own copy
differ by up to 3% in a single round. They were built on top of each
other and judged together.

A Sent notice skips the wake when any lane of its session is timed, not
only its own. The profile had 130,000 notices a run still waking the
controller owner because their lane had nothing outstanding; but while
any lane of the session is outstanding the owner holds a timeout that
fires before one for the new send would, or a loss check whose
completion wakes it. Alone
([first set](../../benches/full-size-sent-per-session.json),
[second](../../benches/full-size-sent-per-session-second.json),
[lossy](../../benches/lossy-path-sent-per-session.json)): lower than both
HEAD and its copy in 9 of 12 rounds, −1.0% against each at the median,
and the lowest loss of the three arms in every lossy round. One round
short of the bar.

No further turn after handing work over. Half of a worker's turns ended
in a non-blocking poll because the sender service reported progress
whenever it pushed a message to another worker, produced a report that
the same call then staged, or had an ACK waiting whose report box was
already on its way to the owner. None of these leaves the worker
anything to do. With the first change
([results](../../benches/full-size-sent-per-session-and-turns.json)): lower
than both in 4 of 6 rounds, −1.4% against HEAD and −1.1% against the
copy; in the set below, 4 of 6 again at −1.8% and −1.75%.

A run check on header bytes for coalescing TAP writes. Each frame that
joined a run paid for a SipHash of its flow key, a full parse with an
IPv4 header sum, and a field-by-field comparison with the run's first
frame. For a UDP frame with a partial checksum and the first frame's
length, the same answer follows from the header bytes being equal apart
from the IPv4 identification and header checksum; what that check
refuses goes the old way, and a test flips every header bit to show it
accepts nothing the old way would not.

All three, stated beforehand as 1.5% or more by the usual bar and no
more loss on the lossy point
([results](../../benches/full-size-sent-turns-and-run-headers.json)): lower
than both HEAD and its copy in 6 of 6 rounds, −2.4% against HEAD and
−2.0% against the copy at the median. Lossy point
([results](../../benches/lossy-path-sent-turns-and-run-headers.json)):
0.010%, 0.009% and 0.005% lost at each round's worst point against
0.008%, 0.021% and 0.007% for HEAD. HEAD's copy lost 18% in one
direction of its first round, with a 600 ms latency maximum there and
none in the other direction. A stall of 200 ms or more in one direction
alone turns up in about one run in eighty across today's 500 runs, the
morning's builds included, usually with under 1% lost and twice with
far more; it is not explained. The bar is met and the three land
together.

## Three trims of receive admission (November 16, landed)

A profile of `0decf64` put each daemon at 4,450 and 4,530 busy cycles
per frame event, and receive admission with its decoding at about 610 of
them, the largest block the daemon controls. Three fixed costs per
datagram went as one candidate.

A lane keeps a window of 65,536 frame sequences. Once a lane has
carried that many frames, which takes under two seconds at this point's
rates, every new frame moves the window's lower edge, and admission then
looked at every held frame to see whether the edge had passed it. Held
frames are a few sequences old, so none ever had. The lane now keeps a
sequence at or below every held frame and rescans only when the edge
passes it, once per window of frames.

A datagram's records were walked a fourth time to dispatch PROBE,
PROBE_REPLY, ACK and LANE_RETIRE, which a data datagram does not carry.
Decoding now notes whether any is present, and the walk is skipped
otherwise.

The lane's counters were refreshed after every datagram and again in the
TAP flush of the same turn. The first is gone.

Stated beforehand: 2% or more by the usual bar. The trims change no
timing; the lossy point was run all the same.
[Results](../../benches/full-size-receive-trims.json): lower than both HEAD
and its copy in 6 of 6 rounds, −1.3% against HEAD and −1.5% against the
copy at the median, with the copy at +0.4% against HEAD. Less than
guessed, and the bar is met. Lossy point
([results](../../benches/lossy-path-receive-trims.json)): 0.005%, 0.049% and
0.011% lost at each round's worst point against 0.017%, 0.030% and
0.064% for HEAD and 0.005–0.011% for its copy.

## ACKs due on a shared tick (November 16, exploratory, rejected)

A lane holds an ACK for 1 ms after its first unacknowledged packet, so
the lanes of a session fall due at different moments and worker 0 sends
them one by one. An exploratory build made held ACKs fall due at the
next multiple of 1 ms on the shared clock
([patch](../../benches/ack-shared-tick-exploratory.patch)), expecting them to
reach worker 0 together, share datagrams, and reach the sender's
controller together. Stated beforehand: 3% or more by the usual bar.
[Results](../../benches/full-size-ack-shared-tick-exploratory.json): lower
than both HEAD and its copy in 2 of 6 rounds, −1.1% against HEAD and
+0.3% against the copy, and the control lane carried 32.3 MB against
32.5, so the ACKs did not merge. Worker 0 wakes for the first box and
sends it before the others arrive, and a lane above 48,000 packets a
second still fires on its packet count between ticks and then again at
the tick. Rejected; merging would need worker 0 to wait for the rest,
which is a delay the tick was meant to avoid.

## Four workers up to and past saturation (November 16)

The day's changes were measured on the full-size point, where eight
workers are a quarter busy. Four workers per daemon, the count of the
boxes this is meant for, were run at three loads on the build of the
morning and on `7526db0`, sixteen QinQ flows each way, three rounds
([results](../../benches/four-workers-load-steps-7526db0.json)):

| Offered each way | `6fcf89d`, CPU per daemon | `7526db0` | Delivered each way |
| --- | --- | --- | --- |
| 4.8 Gbit/s | 190–201% | 174–179% | 4.74–4.75 Gbit/s on both |
| 6.4 Gbit/s | 266–271% | 250–257% | 6.23–6.32 against 6.25–6.30 |

That is 10% less CPU below saturation and 6% less near it. At 8 Gbit/s
offered each way neither build keeps up, and three rounds suggested the
newer one delivered less in one direction. Eight points each, with the
build between them
([results](../../benches/four-workers-overload-7526db0.json)), show no
difference: 13.54, 13.64 and 13.50 Gbit/s in total on average, while a
single direction swings between 5.5 and 7.6 Gbit/s on every build as
flows land on lanes.

A profile of that overload
([worker lines](../../benches/four-workers-overload-profile.txt)) shows what
caps it. QinQ frames give tun's flow steering nothing to hash, so one
worker reads every frame from the TAP. That worker waits 12% of the
time; reading the TAP takes 18.5% of its core, and it carries a third
of the transmit lanes (15% in sends alone) and a receive lane (13% in
TAP writes, 11% in admission) as well. The other three wait 33–55%. So
past saturation the daemon is short of balance, not of cycles: about a
core and a half of four is idle while one worker drops frames at its
TAP queue. New flows are placed on the data lanes in turn, the reading
worker's own lane included, and stay for as long as they are active.
Leaving the reader's lane out would only move the limit to the worker
that both transmits and receives. Raising it properly means weighing
each worker's whole load and moving flows that are already running.
The next section measures both halves of that guess.

## Which worker receives which lane, with four workers (November 16)

The overload above is short of balance, so the balance was changed in
three ways on `0a15d20` at the same point, and the third was then built
to work at run time. The point: sixteen QinQ flows each way, four
workers, 8 Gbit/s offered each way, two points a round.
Figures are Gbit/s delivered in both directions together, the mean of
the points with their range. In the result files `rxtrim` is `0a15d20`.

**Fixed shares of the transmit lanes.** Each arm is `0a15d20` with one
line changed: a new flow takes its data lane from a sixteen-entry table
instead of in turn. Stated beforehand: if any fixed split delivers 10%
more than lanes in turn, placement by load is worth building. Four points
each ([results](../../benches/four-workers-static-lane-shares.json), arms
`w457`, `w619`, `w088` and `w808`):

| Flows on data lanes 1, 2, 3 | Delivered | Frames missing, worse direction |
| --- | --- | --- |
| In turn, 5 or 6 each (`0a15d20`) | 14.28 (13.86–14.47) | 10.0–23.0% |
| 4, 5, 7 | 14.31 (14.00–14.77) | 7.0–11.8% |
| 6, 1, 9 | 15.40 (15.31–15.56) | 1.9–3.7% |
| 0, 8, 8: the reader's own lane empty | 12.26 (12.09–12.68) | 21.4–25.2% |
| 8, 0, 8: the middle lane empty | 15.66 (15.54–15.72) | 0.7–2.9% |

The best split gains 9.7% here, just under the bar, and 8–10% in two
later sets of eight points. The offer limits it: 15.66 of 16.0 Gbit/s
arrive. That was taken as reason enough to go on. Taking the reader's own
lane away costs 14%.

The lane formulas explain the table. A lane's transmit owner is
`(lane − 1) mod n`; its receive owner is `(cookie_low32 + lane − 1) mod
n`, fixed at the lane's first packet and mirrored by the socket steering
program. With this session's cookie the peer's data lanes 1, 2 and 3
arrive at workers 0, 1 and 2 and its control lane at worker 3, and the
kernel hands every QinQ frame to worker 1's TAP queue. So worker 1 reads
the TAP, transmits lane 1 and receives the peer's lane 2; worker 2
transmits and receives; worker 3 only transmits; worker 0 receives and
sends the ACKs. With lane 2 empty on both sides each worker has one heavy
job: workers 1 and 3 sent 21.8–21.9 GB each over two points and workers 0
and 2 received 21.9–22.0 GB each. With lane 1 empty, worker 2 transmits
half the flows and receives the other daemon's half.

**Moving flows by what a daemon sees of itself (rejected).** Two forms of
a `daemon.balance_load` switch tried to find that split at run time.
Stated beforehand: on, it delivers 5% more than off, eight points each.

- In the first, each worker published the share of every 100 ms it had
  not spent blocked, and a TAP reader moved an active flow, once, from a
  lane whose worker was 75% busy to the lane of the least busy worker if
  that one was 25 points lower, one flow per session every 200 ms. On:
  14.33 (13.90–14.73); off: 14.06 (13.44–14.38); `0a15d20`: 14.02. That
  is 1.9%, for 296% of a core per daemon against 276%. Past saturation
  every data lane's worker is 75% busy at some moment, so all sixteen
  flows moved at every point, and worker 3 ended refusing 44,024 frames
  where it had refused hundreds
  ([results](../../benches/four-workers-balance-load-busy.json), arms `bl` and
  `bl-load`).
- In the second, a flow moved only off a lane whose owner had refused
  frames for 10 ms, to a lane that was not refusing and whose worker was
  at most 70% busy
  ([patch](../../benches/balance-load-rejected.patch)). On: 14.53
  (13.86–14.91); `0a15d20`: 14.23 (13.67–14.67), which is 2.1%. It moved
  3–7 flows in two points. The frames are lost at the reader's TAP queue,
  and no lane's refusals show that
  ([results](../../benches/four-workers-balance-load-refusals.json), arm
  `bl2-load`).

Neither can see the cause. The lane to empty is the one the peer's
reading worker receives, and only the peer knows which that is. Both
forms also reorder each flow they move, once.

**Rotating the receive owners.** A receiver can change its own side
without the sender. Each arm adds a constant to the receive-owner formula
and to the steering program. Stated beforehand: the rotation that gives
the TAP reader the peer's control lane delivers 5% more than `0a15d20`,
and the other two, which leave a data lane on the reader, gain nothing.
Eight points each at 8 Gbit/s offered each way and six at 10
([results](../../benches/four-workers-receive-owner-rotation.json),
[at 10 Gbit/s](../../benches/four-workers-receive-owner-rotation-10g.json),
arms `rot1` to `rot3`):

| Receive owners rotated by | The reader also receives | 8 Gbit/s offered | 10 Gbit/s offered |
| --- | --- | --- | --- |
| 0 (`0a15d20`) | a data lane | 14.19 (13.72–14.87) | 14.39 (13.75–15.19) |
| 1 | a data lane | 14.18 (13.30–14.80) | |
| 2 | the control lane only | 15.28 (14.99–15.53) | 16.21 (15.71–16.67) |
| 3 | a data lane | 14.29 (13.73–15.11) | |
| 0, with flows split 8, 0, 8 | nothing | 15.42 (15.20–15.70) | 15.78 (15.32–16.29) |

The last row's first figure is the fixed split's run beside the second
switch above. The one rotation gains 7.7% at 8 Gbit/s offered and 12.6%
at 10, with every point above every point of `0a15d20`, and it moves no
flow. It uses
the idle cores: 299% of a core per daemon against 278%, and 340% against
282% at the higher offer. The limit then is a worker that transmits and
receives, which refused 71,582 frames in two points at 10 Gbit/s offered.

A constant rotation is not a candidate, though. Which worker reads the
TAP is known only once traffic flows, and a lane's receive owner is fixed
at its first packet, which may come first. What can land is rotating the
receive lanes while they run. Packets that reach the wrong worker are
already forwarded to the owner, so a rotation needs each lane's
reassembly and ACK state handed over and the steering constant changed to
match.

**Rotation at run time (landed behind `daemon.rotate_lanes`).** Once a
second worker 0 compares the workers' TAP reads for each session. When
one worker made nine tenths of them, and at least 1,000, the session's
receive lanes rotate so that this worker owns the peer's control lane:
every worker sends each lane that changed owner to the new one and then
publishes the owner, so packets still arriving at the old owner follow the
lane through the same queue, and worker 0 attaches the steering program
with the new constant a second later. Stated beforehand: on, it delivers
5% more than `0a15d20` at the same overload point, each point including
whatever the detection and the handover cost. Eight points each, then
eight more on the committed code, and six at 10 Gbit/s offered each way
([first set](../../benches/four-workers-rotate-lanes.json), arms `rl-rot` and
`rot2`; [repeat](../../benches/four-workers-rotate-lanes-repeat-1.json),
[its second half](../../benches/four-workers-rotate-lanes-repeat-2.json) and
[10 Gbit/s](../../benches/four-workers-rotate-lanes-10g.json), arm `rl2-rot`):

| | 8 Gbit/s offered, first set | Repeat | 10 Gbit/s offered |
| --- | --- | --- | --- |
| `0a15d20` | 14.08 (13.78–14.34) | 14.30 (13.71–14.86) | 14.12 (13.66–14.66) |
| `rotate_lanes` on | 15.06 (14.76–15.26) | 14.76 (13.94–15.16) | 16.40 (16.06–17.01) |
| Rotated by the constant 2 | 15.18 (14.81–15.39) | | 16.21 (15.71–16.67), the earlier set |

The first set gained 7.0%, every point above every point of `0a15d20`
and within 1% of the constant rotation it finds. That build predates
three fixes from review (a moved lane's counters carried over once,
steering kept per endpoint, the rotation applied to a socket group bound
late), none of which touches the steady state. The repeat on the
committed code gained 3.2%, which alone is short of the bar; the sixteen
points together gain 5.1%. Four more points on the committed code read
15.09 (15.01–15.21) against 14.44 (13.85–14.83), which puts its twelve
at 3.6%
([results](../../benches/four-workers-rotate-lanes-repeat-3.json)). At this offer the rotated daemon is already
limited by its two workers that transmit and receive, the busier of
which refused 14,000–30,000 frames a round. At 10 Gbit/s offered each way
it gains
16.1% with every point above every point of `0a15d20`, and no direction
delivers less than 7.75 Gbit/s where `0a15d20` falls to 5.63. The cores
it uses were idle: 334% of a core per daemon against 276%. At 12 Gbit/s
offered each way it delivers no more than at 10, 16.20 (15.91–16.59)
against 14.84 (14.59–15.22) in four points, so about 16.3 Gbit/s in
total is this bed's ceiling with the rotation
([results](../../benches/four-workers-rotate-lanes-12g.json)).

In every run the reading worker received 0.36–0.65 GB in the two points
of a round, the two seconds before the rotation, against about 14 GB on
each of the other three. It acts only on a
session with a TAP queue for each worker whose endpoint serves no other
session, since one steering program serves the whole endpoint.

Below saturation it changes nothing with four workers either: at 4.8 and
6.4 Gbit/s offered each way both arms deliver the same (9.46–9.50 and
12.59–12.65 Gbit/s in total) for the same CPU (164–174% and 230–245% of
a core per daemon), three rounds each
([results](../../benches/four-workers-rotate-lanes-below-saturation.json)).

Two checks bear on its default, both with eight workers, where the one
reading worker gets the same rotation. On the full-size efficiency point
it costs nothing: 40.6–42.2 CPU% per delivered Gbit/s on, 40.7–41.9 for
`0a15d20` and 41.1–41.7 for its copy; the median against the copy is
−0.2% where `0a15d20` itself reads −0.7%, and the point that contains
the rotation lost no frame in six rounds
([results](../../benches/rotate-lanes-full-size.json)). With the switch off
the committed build reads as `0a15d20` does, 40.8–41.6 against 41.0–41.8
in four rounds
([results](../../benches/rotate-lanes-off-full-size.json)). On the routed 4.5 ms
path with 1% loss it loses more. Nine rounds did not settle that, so
twelve more were run with the bar stated first: on loses no more than
`0a15d20` at the round's worst point in at least 8 rounds of 12, with a
median no higher
([first three](../../benches/rotate-lanes-lossy-path.json),
[six more](../../benches/rotate-lanes-lossy-path-2.json),
[the twelve](../../benches/rotate-lanes-lossy-path-3.json)):

| Frames lost at each round's worst point | First nine rounds | Median | The twelve | Median | All 21, median |
| --- | --- | --- | --- | --- | --- |
| `0a15d20` | 0.005–0.083% | 0.027% | 0.004–0.100% | 0.009% | 0.009% |
| `rotate_lanes` on | 0.005–0.144% | 0.015% | 0.006–0.038% | 0.023% | 0.021% |

On, it lost no more in 5 rounds of the 12 and in 10 of all 21, and its
median is about twice that of `0a15d20`. It misses the bar. The loss is
small either way, and the largest single rounds are spread over both
arms (0.10% and 0.14% on; 0.08%, 0.09% and 0.10% off), but a typical
round with the switch on loses 0.02% where one without loses 0.01%. A
likely cause, not yet measured: the peer's control lane carries the ACKs
for this daemon's own transmissions, and the rotation puts it on the
worker with the longest turns, so ACKs wait longer and the congestion
controller's queue check, which is what loses frames on this path, sees
more jitter. The switch stays off by default; its use is a box that
saturates, and its default is left to the user.

## Sixteen workers at the gate point (November 19)

The local gate asks for 20 Gbit/s each way at inner MTU 1500. The point
measured here is the loopback overload check with sixteen workers per
daemon: thirty-two QinQ flows of 1522-byte frames each way, sent as
44-segment GSO, a 4 Gbit/s warm-up point and then 21 Gbit/s offered each
way for 20 s, a 1452-byte outer payload limit, a 500-frame TAP ring and a
1 GiB `memory_limit`. Each daemon and its load processes have one 20-core
socket. Figures are inner UDP payload delivered L→R + R→L in Gbit/s; a
1522-byte frame carries 1472 bytes of it.

`d30cf96`, two rounds
([results](../../benches/sixteen-workers-gate-d30cf96.json)):

| `daemon` switches | Delivered | CPU per daemon | Busiest thread, left / right |
| --- | --- | --- | --- |
| none | 15.5 + 10.0, 15.7 + 10.6 | 644–675% | 90–93% / 76–84% |
| `offload_frames` | 16.6 + 11.0, 16.6 + 11.8 | 567–674% | 87–93% / 74–81% |
| `rotate_lanes` | 14.3 + 12.2 (one round; the other lost its snapshot) | 667–681% | 86% / 75% |
| both | 16.0 + 11.3, 14.6 + 12.4 | 631–671% | 86–91% / 73–79% |

Every QinQ frame reaches one TAP queue, so one worker reads the whole
session. It runs at 87–93% of a core, 65–73% of it in the kernel, while
most of the other fifteen run at 30–40%, and the frames that go missing are
dropped at the TAP ring: 150,040 of 803,171 super-frames L→R in one
round and 339,193 of 805,091 R→L. A profile puts a TAP read of a 64 KiB
super-frame at about 26,700 cycles, 12.7 µs, on this host. That is half
of the reader's busy time; its own transmit lane and the data lane it
receives take most of the rest. At 20 Gbit/s the reads alone need about
half a core, so a worker that only reads has room.

The reader was then relieved in a diagnostic build
([patch](../../benches/sixteen-workers-gate-diagnostics.patch), switched by an
environment variable): new flows skip the lane it transmits. Delivery
fell, with `offload_frames` on in every arm
([results](../../benches/sixteen-workers-gate-reader-freed.json); `x0` is the
control, `x1` skips the lane, `x2` stops lane owners from holding a
reader's buffer credit, `x3` does both, and an `r` adds `rotate_lanes`):

| Arm | Delivered | CPU per daemon | Sources dropped at admission, left / right |
| --- | --- | --- | --- |
| control | 16.5 + 11.9, 16.9 + 14.7 | 617–681% | 180–646 / 252–512 |
| reader's lane skipped | 14.2 + 12.6, 13.9 + 12.8 | 790–826% | 72,674–78,847 / 40,505–42,388 |
| credit never held | 16.5 + 11.8, 16.4 + 11.6 | 607–670% | 361–570 / 326–1,556 |
| both | 14.3 + 12.0, 13.6 + 11.8 | 790–833% | 213,663–234,960 / 271,599–272,552 |

The reader then reads as much as before at 71% of a core, and the lanes
drop what it hands them: every lane sends about 1.0 Gbit/s whatever it
is offered, with workers half idle. Four guesses at the cause were
tested in the same build and none moved delivery: the control ceiling
raised sixteenfold
([results](../../benches/sixteen-workers-gate-control-rate.json), `x4`, `x5`
with the lane skipped), 32 receive buffers per worker instead of 8
([results](../../benches/sixteen-workers-gate-receive-buffers.json), arms
`x8`, `x12`, `x13`), a receive-socket read between the long phases of a
turn, and both together
([results](../../benches/sixteen-workers-gate-socket-drain.json), arms `x24`,
`x29`). The raised ceiling did show that ACKs were pinned at it:
worker 0 sent 3.91–3.93 MiB/s of the 4 MiB/s allowed, and 8.4 MiB/s
once it could.

A trace of that run shows a sender bounded by its window, not its pacing
rate: BBR's `max_bw` reads 25–53 Gbit/s while 12–17 Gbit/s are
delivered, 5–9 MB are in flight against a window of 6–13 MB set by
`inflight_longterm`, and smoothed RTT stays under 0.2 ms. Workers that
never sleep changed the picture. A build that polls instead of blocking
delivered 18.1–19.3 + 15.5–15.7 with the lane skipped, and one that
polls for 100 µs after its last work before blocking 20.2–20.3 +
13.4–15.6 at about 1,150% of a core per daemon
([results](../../benches/sixteen-workers-gate-spin.json), arms `s0` to `s200`
by the microseconds polled, `busy` for no blocking at all). So something
in the feedback loop waited on sleeping workers.

A histogram of the time from a packet's send to the release of its
inflight charge found it
([counts](../../benches/sixteen-workers-gate-time-in-flight.txt), bytes per
worker in nine classes, acknowledged then lost;
[runs](../../benches/sixteen-workers-gate-time-in-flight.json)). Share of
acknowledged bytes by that time, both points of one round at 21 Gbit/s
offered:

| Build | Sender | Under 0.5 ms | 0.5–2 ms | 2–5 ms | 5–10 ms | Over 10 ms |
| --- | --- | --- | --- | --- | --- | --- |
| `d30cf96` behaviour (`h`) | left, 18.5 Gbit/s | 94.4% | 5.0% | 0.6% | 0.0% | 0.0% |
| | right, 11.6 Gbit/s | 35.5% | 12.2% | 12.1% | 26.4% | 13.8% |
| Reader's lane skipped (`n`) | left, 12.2 Gbit/s | 10.3% | 14.7% | 32.8% | 33.1% | 9.0% |
| | right, 11.7 Gbit/s | 13.8% | 18.0% | 29.2% | 29.3% | 9.6% |

Two thirds of the bytes wait 2–10 ms for their release while RTT
samples, taken when an ACK arrives, read 60–140 µs. The wait is inside
the sender. A lane applies an ACK in passes of at most 64 packets, each
pass fills the worker's one report, and the lane goes on only when the
controller owner has applied that report and sent it back. A lane can
thus settle 64 packets per round trip with worker 0. A lane at 1 Gbit/s
sends about 100,000 packets a second, so it needs more than 1,500 round
trips a second; when both ends of the round trip sleep between events
it gets fewer, ACKs wait and merge, each merged ACK needs several round
trips, and the lane is held to what the round trips settle, about
1 Gbit/s. The receive sockets, the control ceiling and BBR were only
where it showed.

## One report per ACK (November 19, landed)

A lane now settles an ACK of any size itself and tells the controller
owner once. Each pass of at most 64 packets releases its inflight charge
and frame coverage as before and adds to a summary on the lane: settled
packets, newly delivered bytes, the newest send record and whether
anything but a path-MTU probe was delivered. A pass that does not end
the ACK returns the report box to its worker at once; the pass that ends
it sends the summary. The controller draws the same rate sample from it
as from the entries it used to add up. Loss reports keep one entry per
packet.

At the gate point of the section above, three rounds each with
`offload_frames` on
([results](../../benches/sixteen-workers-gate-ack-summary.json); `onlyE` is
this change alone, `noB` adds the control ceiling below, `noA` adds the
reader's lane below instead, `full` has all three):

| Build | Delivered L→R + R→L | Total | CPU per daemon |
| --- | --- | --- | --- |
| `d30cf96` | 15.9–17.8 + 12.0–12.1 | 27.9–29.8 | 610–745% |
| One report per ACK | 16.4–16.9 + 16.7–16.8 | 33.1–33.6 | 659–677% |
| and the control ceiling | 15.4–16.9 + 17.1–18.1 | 33.4–34.2 | 657–697% |
| and the reader's lane | 20.3–20.4 + 20.3 | 40.6–40.7 | 797–837% |
| all three | 20.3–20.5 + 20.0–20.4 | 40.3–40.9 | 811–827% |

Alone it lifts the weaker direction from 12 to 16.7 Gbit/s and leaves
both at what the reading worker can read, 93–96% of a core. With the
reader's lane spared as well the daemons deliver what is offered less
0.4–2.5%. With the default configuration, `offload_frames` off, the
same build delivers 20.19–20.26 + 20.21–20.31 Gbit/s in three rounds of
three at 941–953% of a core per daemon, where `d30cf96` delivers
12.8–14.9 + 10.3–11.5
([results](../../benches/sixteen-workers-gate-default-config.json)). Median
one-way delay at that point is 0.35–0.41 ms against 16–24 ms, because
the TAP ring no longer stands full; the 99th percentile is 15–21 ms
against 29–57. Each daemon's resident memory peaks at 298 MB under the
1 GiB limit.

These are the first runs to meet the local gate's rate, at least
20 Gbit/s of inner payload each way at inner MTU 1500 (20.2 Gbit/s of
UDP payload is 20.9 of Ethernet frames).

**Sixty-second runs.** Design section 14.2 asks for five runs of 60 s.
Final tree, the same point with 60 s a point, five runs per arm with the
arms in rotating order
([results](../../benches/sixteen-workers-gate-60s.json)):

| `daemon` switches | Delivered L→R + R→L, run by run | Runs with 20 or more each way | CPU per daemon | Median delay | 99th percentile |
| --- | --- | --- | --- | --- | --- |
| none | 20.51 + 20.38, 19.90 + 20.06, 20.50 + 20.53, 20.49 + 20.50, 20.30 + 20.27 | 4 of 5 | 942–996% | 0.36–0.41 ms | 14–26 ms |
| `rotate_lanes` | 20.52 + 20.50, 19.85 + 20.13, 20.43 + 20.45, 20.40 + 20.54, 20.51 + 20.58 | 4 of 5 | 940–991% | 0.29–0.36 ms | 11–27 ms |
| `offload_frames` | 20.25 + 20.11, 20.56 + 20.54, 20.53 + 20.46, 20.33 + 20.36, 20.65 + 20.67 | 5 of 5 | 800–863% | 0.31–0.36 ms | 12–24 ms |
| both | 20.47 + 20.59, 20.54 + 20.39, 20.31 + 20.57, 20.54 + 20.64, 19.44 + 19.75 | 4 of 5 | 799–847% | 0.26–0.35 ms | 9–31 ms |

No frame arrived twice or damaged. The daemons deliver all but 0.3–5% of the
21 Gbit/s offered, so the margin over 20 is one or two percent, and the
runs that fall short do so by less than one: 19.85–19.90 in one
direction, and in the last row's fifth run the generator itself offered
only 20.58 L→R. The host's own variation is as large as that margin. An
earlier set on a build of the same three changes read 19.87–20.34 +
17.96–19.91 with no switch and 19.72–20.61 + 19.73–20.52 with
`offload_frames`
([no switch](../../benches/sixteen-workers-gate-60s-default.json),
[`offload_frames`](../../benches/sixteen-workers-gate-60s-offload.json)); part
of the host carries other load, and the receive sockets, held to 416 KiB
in this container, overflow 1,000–38,000 times a run. With
`offload_frames` the profile is met in every run of the later set and in
four of five of the earlier; without it the rate is reached but not
held in every run. The frozen acceptance profile (hardware, core budget,
flow count) is still the user's to set.

Checks on the points the project judges changes by, HEAD against the
build with all three changes:

| Point | `d30cf96` | Candidate | |
| --- | --- | --- | --- |
| Full-size efficiency, eight workers, CPU% per delivered Gbit/s, six rounds ([results](../../benches/ack-summary-full-size.json)) | 41.40 (40.82–41.66); its copy 41.16 | 40.74 (40.48–41.36) | −1.45% against HEAD in 6 of 6 rounds, −1.14% against the copy in 5 of 6 |
| The same with `offload_frames`, four rounds ([results](../../benches/ack-summary-full-size-offload.json)) | 35.32 (35.01–35.88) | 34.93 (34.57–35.67) | −0.93%, 4 of 4 |
| Small frames, six rounds ([results](../../benches/ack-summary-small-frames.json)) | 938.1; its copy 950.1 | 946.9 | +0.36% against HEAD, +0.20% against the copy: noise |
| Four workers, 8 Gbit/s offered each way, Gbit/s in total over eight points ([results](../../benches/ack-summary-four-workers.json)) | 13.80 (13.01–14.43) | 14.57 (13.64–15.44) | +5.6% |
| Decision workload, sixteen flows at 5 Gbit/s offered each way, total over three points ([results](../../benches/ack-summary-decision-5g.json)) | 4.62–4.77 | 4.80–5.26 | +7.9% at the mean |
| The same with 0.1% loss ([results](../../benches/ack-summary-decision-5g-loss-1.json)) | 4.43–4.88 | 4.76–5.15 | +4% |
| One flow at 7.5 ms with 0.5% and 1% loss, four workers, per direction ([0.5%](../../benches/ack-summary-one-flow-loss-5.json), [1%](../../benches/ack-summary-one-flow-loss-10.json)) | 0.90–1.40 | 0.90–1.40 | unchanged: one worker's CPU holds it |

On the routed 4.5 ms path with 1% loss the change alone loses what
`d30cf96` loses; the table in the section on the reader's lane has the
six rounds.

## A control ceiling that follows received traffic (November 19, landed)

Design section 9 specified a ceiling for ACK and PROBE_REPLY traffic of
4 MiB/s plus a thirty-second of the outer bytes received; the code kept
only the fixed part. Each ACK now reaches worker 0 with the outer
bytes its lane received since the lane's previous ACK. Thirty-two
received bytes pay for one byte of control beyond the fixed rate, and
an idle path group keeps at most sixteen maximum-size datagrams of that
allowance, the size of the fixed burst.

At the gate point ACKs need about what the fixed ceiling allowed. With
the report change and the reader's lane spared, worker 0 sends 3.44–3.70
MiB/s under the fixed ceiling and 3.63–4.25 MiB/s with this change
(arms `noA` and `full` of the table above), and delivery is the same,
40.6–40.7 against 40.3–40.9 Gbit/s in total. Before the report change
the diagnostic build held ACKs at 3.91–3.93 MiB/s and sent 8.4 MiB/s
once the ceiling was raised. So this change buys no rate at 20 Gbit/s
each way; it removes a limit that sits exactly there. On the lossy path
it changes nothing (arm `noB` below).

## A reader that transmits nothing (November 19, landed)

A TAP reader places no new flow on a lane it transmits itself while at
least six other data lanes remain. A worker that reads a whole session
spends half its time in TAP reads at 16 Gbit/s and has no room for a
lane of its own beyond that. The threshold comes from
the costs: reading takes about a third of what transmitting the same
bytes does, so with six lanes to share the transmit work the reader is
the busiest worker even with none of its own, and with fewer the others
would be. Four workers have three data lanes and keep taking them in
turn, which is why the four-worker rows above only show the report
change.

At the gate point it is the step from 33.4–34.2 to 40.3–40.9 Gbit/s in
total (rows three and five of the table above). Alone, before the report
change, it lost 13%, because the lanes could not send what a freed
reader handed them (the diagnostic table of the first section).

It has a cost on the lossy path. Routed 4.5 ms path, 1% loss, eight
workers, sixteen flows, 2 Gbit/s each way, six rounds of two points per
arm; a round's worst point is the larger of its four per-direction
losses ([results](../../benches/ack-summary-lossy-path-split.json)):

| Build | Frames lost at the worst point, median (range) | Largest one-way delay, rounds without a host stall | CPU% per delivered Gbit/s |
| --- | --- | --- | --- |
| `d30cf96` | 0.009% (0.004–0.038%) | 34–40 ms | 93.4 |
| One report per ACK | 0.008% (0.006–0.063%) | 35–38 ms | 93.6 |
| and the control ceiling | 0.009% (0.006–0.085%) | 36–41 ms | 92.3 |
| One report per ACK and the reader's lane | 0.047% (0.022–0.144%) | 25–29 ms | 90.3 |
| all three | 0.026% (0.020–0.204%) | 25–30 ms | 91.6 |

Six earlier rounds of HEAD against all three read 0.018% (0.005–0.399%)
and 0.106% (0.029–0.612%)
([results](../../benches/ack-summary-lossy-path.json)); the twelve together,
0.010% and 0.053%. So with the reader's lane spared a round's worst
point loses about 0.03–0.05% of its frames where it lost 0.01%, the
largest delay falls by about 10 ms, and CPU per delivered bit falls
2–3%. The frames are lost in the sender, before any send or after one
that was not acknowledged in time.

The likely cause is where frames wait while BBR holds the lanes back
for a moment. A reader that transmits a lane stops reading the TAP as
soon as that lane cannot take one of its own reads, so frames wait in
the kernel's TAP ring, where no deadline runs, and arrive up to 40 ms
old. A reader with no lane keeps reading until the lane owners hold
about 8 MiB of its buffer credit; those frames carry their 20 ms
deadline from the read and expire. Which is better depends on the
traffic, and it is the user's call (ROADMAP decision 10): the short TAP
ring the README recommends makes the first behaviour drop frames too.
A tighter credit for a reader that only reads would bring the old
behaviour back and has not been built.

**`rotate_lanes` with sixteen workers.** At 26 Gbit/s offered each way
the reader's remaining job, receiving one of the peer's data lanes,
becomes the limit, and the two directions settle unevenly. Three rounds
each, default configuration otherwise
([results](../../benches/sixteen-workers-rotate-lanes-26g.json); `oldrot` behaves as
the committed rule does, `rot` is a variant that gives the reader the lanes of
the worker that received least, which is the lane the peer's reader
leaves empty):

| | Delivered L→R + R→L | Total |
| --- | --- | --- |
| `rotate_lanes` off | 21.7–24.1 + 16.3–18.6 | 37.9–42.8 |
| on | 24.2–24.3 + 22.5–23.4 | 46.8–47.6 |
| on, the variant | 23.6–24.0 + 23.6–23.8 | 47.2–47.8 |

Rotation raises the ceiling by about 15% and evens the directions, as
it did with four workers. The variant is 1% ahead on three rounds,
which settles nothing, so the committed rule stays. This bears on
ROADMAP decision 9.

## The lossy path at 5.5 Gbit/s offered (November 19, first look)

The second gate asks for 5 Gbit/s over a routed path of 4.5–7.5 ms with
nonzero loss. It had been measured with four workers, which deliver
2.4–2.7 Gbit/s per direction on the decision workload at 5 Gbit/s
offered with every core at 95–98%, and with one flow, which one worker's
CPU holds at 1.0–1.4. With the three changes above and sixteen workers
per daemon the routed path with 1% loss was offered 5.5 Gbit/s each way:
thirty-two QinQ flows of 1522-byte frames as 44-segment GSO, a 1 Gbit/s
warm-up point and then 20 s at 5.5, three rounds per arm
([4.5 ms](../../benches/sixteen-workers-lossy-5g-4.5ms.json),
[7.5 ms](../../benches/sixteen-workers-lossy-5g-7.5ms.json),
[eight workers and sixteen flows at 4.5 ms](../../benches/eight-workers-lossy-5g-4.5ms.json)):

| Path, workers | `daemon` switches | Delivered L→R + R→L, round by round | CPU per daemon | Frames missing |
| --- | --- | --- | --- | --- |
| 4.5 ms, sixteen | none | 5.27 + 5.31, 4.72 + 5.03, 5.29 + 5.22 | 630–673% | 1.7–12.4% |
| | `offload_frames` | 4.98 + 4.69, 5.33 + 5.19, 5.16 + 5.06 | 572–600% | 1.3–13.0% |
| 7.5 ms, sixteen | none | 5.17 + 5.17, 5.12 + 5.07, 5.27 + 5.03 | 652–702% | 2.3–6.8% |
| | `offload_frames` | 5.04 + 5.18, 5.18 + 5.11, 5.29 + 5.01 | 599–624% | 2.1–7.3% |
| 4.5 ms, eight | none | 4.55 + 4.29, 4.53 + 3.96, 4.23 + 4.44 | 477–513% | 16–27% |
| | `offload_frames` | 5.16 + 4.89, 4.97 + 4.96, 5.03 + 5.16 | 497–532% | 5.0–9.9% |

Sixteen workers deliver 5.0 Gbit/s or more each way in all six runs at
7.5 ms and in four of six at 4.5 ms, with no worker above 57% of a
core. Eight workers reach it only with `offload_frames`, at 84–89% on
their busiest worker. What is missing with sixteen is lost in the
sender: at 7.5 ms without offload frames each daemon expires 82,000 to
320,000 frames before any send and 184,000 to 773,000 after a send that
was not acknowledged in time, in 20 s. CPU is not what holds the sender
back at those moments; a trace has to say what does.

This is a first look, not the gate: 20 s points, one loss rate, GSO
traffic and no bridge. The profile the gate should use (flow count,
direction, loss model, cores) is the user's to freeze, and a local path
does not establish real-access performance.

## What the lossy path loses at 5.5 Gbit/s (November 19, traced)

A `trace` build of the same tree ran the 7.5 ms point of the first look
once and delivered 5.02 + 4.98 Gbit/s of 5.37 + 5.39 offered, with 4.9%
and 5.6% of frames missing
([controller series, cuts and counts](../../benches/sixteen-workers-lossy-5g-trace.txt)).
The path did what it was told: netem dropped 1.01% of what it carried and
its queue never overflowed. The table sorts each 250 ms interval of the
left sender's 20 s by what bound its controller in that interval:

| What bound the sender | Intervals | Frames expired before any send | Expired after a send |
| --- | --- | --- | --- |
| The first second after the 1 Gbit/s warm-up | 4 | 139,440 | 84,200 |
| ProbeRTT | 1 | 22,611 | 31,450 |
| `bw_shortterm` set | 39 | 15,479 | 183,019 |
| The window at 0.85 × `inflight_longterm` | 14 | 9,310 | 89,750 |
| Nothing | 24 | 648 | 8,848 |

The right sender reads much the same. Four causes share the loss.

**Losses that come in bursts on one lane.** About thirty times in the
20 s the left sender declared 90–390 packets lost within 8 ms, where 1%
random loss gives about 40. In the two bursts looked at, 222 and 220 of
those packets were on one or two lanes, about half of 200–450
consecutive packet numbers. While the first of them arrived, one worker
of the receiving daemon wrote no trace record for 7.6 ms. This container
caps a receive socket at 416 KiB, about 180 datagrams, and a lane here
receives that many in 5–6 ms, so a worker that stalls for a few
milliseconds loses half of what arrives until it has drained the socket.
`Udp6RcvbufErrors` counts these drops in GRO skbs of about six datagrams
each (120 and 748 for the two daemons), so it understates them.

BBR takes such a round for congestion, as draft 07 says it should: the
round lost more than 2% of its inflight. Outside a probe that sets
`bw_shortterm` to the round's delivery rate, which here is the offered
load. Inside a probe it cuts `inflight_longterm`, six times in this run.
Either bound leaves no rate to drain what queued in the meantime until
the next probe lifts it, up to 63 rounds later. Frames then leave near
the end of their lifetime. Their ACK arrives after it, which is the
table's last column, and a frame that loses one of its two packets is
not repaired in time.

**The frame quota.** A session kept 8192 frame slots per direction,
divided evenly among its transmit owners: 512 each with sixteen workers.
At 5.5 Gbit/s a lane with three of the thirty-two flows sends 44,000
frames a second and has about 370 of them unacknowledged on this path,
so three TAP reads of 44 frames fit behind them. A read that does not
fit is refused whole: 4,697 and 4,575 reads at the two daemons in this
run, up to 200,000 frames each, and three times as many at 6.5 Gbit/s
offered. The lane had the rate for those frames a few milliseconds later.
[The next section](#frame-slots-that-follow-the-memory-limit-november-19-landed)
removes this one.

**The step from the warm-up point.** BBR held 2.1 Gbit/s as its bandwidth
when 5.5 arrived. ProbeBW_CRUISE probes after 63 rounds at most on this
path, so it paced at 2.1 for 400 ms, and ProbeBW_UP then took 150 ms to
reach 9.5. That is draft 07 meeting a step sharper than forwarded
traffic makes, and it costs 0.7–2.5% of the point's frames.

**ProbeRTT.** Every 10 s the window falls to half a BDP of `max_bw` for
200 ms. At this load that is a third less than the flow keeps in flight.
An episode expires 22,000–36,000 frames unsent and sends as many again
too late for their ACK.

`loss_threshold_permille = 100` keeps a burst on one lane from counting
as congestion for the whole group. A traced run with it had
`bw_shortterm` set in 3 and 7 of its intervals where the default had 39
and 37, and the window bound in 6 and 0 where it had 14 and 18. Outside
the first second and ProbeRTT its senders expired 3,994 and 725 frames
before a send, against 25,437 and 53,522.

A ladder of offered rates, 20 s each after the warm-up point, three
rounds per arm
([7.5 ms](../../benches/sixteen-workers-lossy-ladder-7.5ms.json),
[4.5 ms](../../benches/sixteen-workers-lossy-ladder-4.5ms.json); the first
default round at 7.5 ms failed in the harness and is left out):

| Path | Offered each way | Default: delivered each way | Missing | Threshold 100: delivered | Missing |
| --- | --- | --- | --- | --- | --- |
| 7.5 ms | 5.5 Gbit/s | 5.09–5.17 | 4.5–5.9% | 5.24–5.33 | 1.2–3.2% |
| | 6.0 | 5.43–5.70 | 3.3–7.9% | 5.70–5.75 | 2.6–3.3% |
| | 6.5 | 5.77–6.03 | 5.7–9.7% | 5.99–6.12 | 4.3–6.3% |
| 4.5 ms | 5.5 | 5.06–5.24 | 3.1–4.8% | 5.26–5.34 | 0.5–2.3% |
| | 6.0 | 5.32–5.74 | 2.8–9.3% | 5.70–5.84 | 1.0–3.1% |
| | 6.5 | 5.44–5.98 | 6.0–13.4% | 5.95–6.27 | 1.8–6.8% |

From 6 Gbit/s offered every run, here and in the next section's sets,
delivers more than 5.1 Gbit/s each way on both paths, with no worker
above 68% of a core. The threshold stays
at 20 by default: the bursts it absorbs come from this container's
receive buffers, and a daemon with `CAP_NET_ADMIN` gets 8 MiB sockets
that a 7 ms stall does not fill. Whether to raise it where the buffers
cannot be raised is a deployment choice (ROADMAP decision 11).

## Frame slots that follow the memory limit (November 19, landed)

The frame quota above was a fixed 8192 retained transmit frames per
session, 12.5 MB of full-size frames, which design section 13 sizes as
20 ms of payload at 5 Gbit/s. On a 7.5 ms path a frame lives 31 ms, and
the frames in flight alone are 8.5 ms of the stream. The same section
says such bounds should follow the configured memory ceiling, and now
this one does. Startup takes the largest of four, two or one times 8192
that `memory_limit` pays for, about 46 MiB a step for one session, and
that still leaves every session its own share of each owner's store. An
owner's share stays at 8192 or below, the size of one store. With one
session the default 256 MiB pays for 16,384 frames on four workers; the
1 GiB these sixteen-worker runs set pays for 32,768, which is 2,048 for
each owner where it was 512. Nothing changes on the wire or per frame.

The ladder again with the larger budget (`fs`), alone and with the loss
threshold at 100, three rounds per arm
([7.5 ms](../../benches/frame-scale-lossy-7.5ms.json),
[4.5 ms](../../benches/frame-scale-lossy-4.5ms.json); the first default round
at 7.5 ms again failed in the harness). Delivered Gbit/s each way, and
frames missing:

| Path, offered | `4b9b3b5` | Larger budget | Threshold 100 | Both |
| --- | --- | --- | --- | --- |
| 7.5 ms, 5.5 | 4.95–5.14, 4.9–7.7% | 4.93–5.32, 1.8–8.8% | 5.22–5.34, 1.1–3.3% | 5.22–5.38, 0.5–2.6% |
| 7.5 ms, 6.0 | 5.41–5.71, 3.2–8.1% | 5.44–5.75, 2.5–6.9% | 5.61–5.79, 1.9–4.9% | 5.73–5.88, 0.3–2.9% |
| 7.5 ms, 6.5 | 5.56–5.79, 9.3–13.1% | 5.77–6.09, 4.6–9.5% | 5.68–6.14, 4.0–9.3% | 6.26–6.35, 0.5–1.8% |
| 4.5 ms, 5.5 | 4.95–5.34, 1.4–8.2% | 4.98–5.34, 1.3–8.0% | 5.26–5.37, 0.4–2.2% | 5.05–5.41, 0.0–1.4% |
| 4.5 ms, 6.0 | 5.16–5.76, 2.2–11.7% | 5.53–5.74, 2.6–6.1% | 5.82–5.86, 0.5–1.3% | 5.84–5.89, 0.2–1.1% |
| 4.5 ms, 6.5 | 5.83–6.01, 5.9–8.7% | 5.87–6.04, 5.5–8.2% | 6.17–6.29, 1.6–3.4% | 6.08–6.25, 2.2–4.6% |

At 7.5 ms the larger budget alone cuts the missing frames by about a
third and adds 0.2–0.3 Gbit/s at 6.5 offered. With the threshold as well
the path loses 0.3–2.9% where it lost 3–13%, and delivers 6.3 Gbit/s
each way at 6.5 offered. At 4.5 ms the frames in flight took a smaller
share of the old quota and the budget changes nothing; the threshold
does the work there.

Elsewhere the budget changes nothing that these runs can measure. Each
row compares `4b9b3b5`, a byte copy of it run as a separate arm, and the
larger budget:

| Check | `4b9b3b5` | Its copy | Larger budget |
| --- | --- | --- | --- |
| Gate point, sixteen workers, 21 Gbit/s offered each way, total delivered ([first](../../benches/frame-scale-gate-1.json), [second](../../benches/frame-scale-gate-variants.json), [third, the committed binary](../../benches/frame-scale-gate-final.json)) | 40.28–40.71 Gbit/s in 14 runs | 39.71–40.72 in 11 | 39.89–40.70 in 12 |
| Full-size efficiency point, CPU per delivered Gbit/s against `4b9b3b5`, six rounds ([results](../../benches/frame-scale-efficiency.json)) | | +0.2% and +0.4%, two copies | +0.9%, lower in 2 of 6 |
| Four workers, 4.8 Gbit/s offered each way, ten rounds, total and CPU of both daemons ([results](../../benches/frame-scale-four-workers.json)) | 9.49 Gbit/s at 350% of a core | 9.50 at 347% | 9.50 at 346% and 347% |
| Four workers, 8 Gbit/s offered, mean total of ten rounds | 14.08 | 13.88 | 13.96 with 16,384 frames, 14.03 with 32,768 |
| Decision workload, 2 Gbit/s offered each way, total, three rounds ([results](../../benches/frame-scale-decision.json)) | 3.87–3.93 | 3.87–3.91 | 3.86–3.93 |
| Decision workload, 5 Gbit/s offered | 5.11–5.34 | 4.73–5.18 | 4.94–5.07 |

The gate rows leave out runs that foreign load on the host disturbed. It
shows as a worker of one daemon above 88% of a core where 81–84% is
normal, and as 3–4 Gbit/s missing in one direction on every arm,
`4b9b3b5` included: four runs of the second set, and
[a fourth set](../../benches/frame-scale-gate-disturbed.json) for its first
ten minutes, which is not used at all.

Two ways to keep a lane's backlog short under the larger budget were
measured in the second gate set and rejected
([patch](../../benches/unsent-wait-bound-rejected.patch)). A lane that refuses
new reads once its oldest waiting frame has waited a quarter of the
frame lifetime delivered 40.27 Gbit/s in total on average, and with
half the lifetime 40.08, against 40.52 for `4b9b3b5` and 40.47 for the
budget alone. The unsent-byte bound at 768 KiB in place of 2 MiB
delivered 39.25.

The third gate set and the four-worker set ran the committed binary. The
others ran the build before the rule that keeps each session's share of
a store, which changes nothing with one session.

## ACK counts above 48 at the gate point (November 19, exploratory)

A lane acknowledges after 48 packets because 64 once overflowed the
sender's report. One report per ACK removed that limit, so counts of 64,
96 and 128 were built on `4b9b3b5` and run at the gate point, five
rounds in rotation ([results](../../benches/ack-count-gate.json)). Six of the
twenty-five runs delivered under 39 Gbit/s in total, two of `4b9b3b5`,
one of its copy and three of the count of 64, on a host that was
disturbed all evening; they are left out.

| ACK count | Total delivered, Gbit/s | CPU of both daemons |
| --- | --- | --- |
| 48, `4b9b3b5` | 40.42–40.65 | 1,861–1,913% |
| 48, its copy | 40.03–40.25 | 1,864–1,901% |
| 64 | 40.47–40.52 | 1,881% |
| 96 | 39.65–40.60 | 1,837–1,880% |
| 128 | 40.03–40.68 | 1,848–1,872% |

A lane at this rate reaches 48 packets in 0.4 ms, so 96 halves its ACKs
and 128 leaves them to the 1 ms timer. That saves the daemons about 1.5%
of their CPU and delivers nothing more: ACK volume no longer limits the
gate. The count stays at 48, which keeps feedback finer on lossy paths,
where the larger counts were not measured.

## Four workers on the lossy path, and what the routed test bed costs (November 19)

Four workers per daemon on the routed 7.5 ms path with 1% loss, sixteen
QinQ flows of 1522-byte frames as 44-segment GSO, 20 s a point after a
1 Gbit/s warm-up, two rounds on `a00f251`
([results](../../benches/four-workers-lossy-gso.json)). Delivered Gbit/s each
way:

| `daemon` switches | 4 Gbit/s offered each way | 5.5 offered |
| --- | --- | --- |
| none | 2.35–3.13 | 2.93–3.16 |
| none, a second arm | 2.71–2.85 | 2.72–2.93 |
| `loss_threshold_permille = 100` | 2.45–3.01 | 2.32–3.32 |
| `offload_frames` | 2.90–3.24 | 2.89–3.53 |
| both | 2.89–3.20 | 2.83–3.32 |

Each daemon uses 240–315% of its four cores, with its busiest worker at
88–96%. On loopback the same four workers deliver about 7 Gbit/s each
way at 8 offered, 13.9–14.1 in total. Most of the difference is the path
emulation, which
runs on the daemons' own cores. A profile build
([counts](../../benches/routed-send-cost-profile.txt)) puts `sendmmsg` at 1,377
cycles per outer datagram on loopback and at 9,415 on the routed path,
29% of a daemon's busy cycles on the decision workload: each datagram is
segmented at the veth, forwarded through the router namespace and queued
in netem inside the sender's system call. The receive half, from netem's
timer to the receiving socket, runs as soft interrupts on whichever
daemon core armed the timer, which is one way a worker comes to stall
for milliseconds. Moving that work to other cores would take RPS or
threaded NAPI, and the unprivileged container refuses both writes.

So with four workers a routed run here measures the emulated router as
much as the daemon. It gives a floor for a four-core box, and whether
such a box carries 5 Gbit/s over its access line is a question for the
box and its NICs.

The same profile on the decision workload: with sixteen flows of
individual frames interleaved on four lanes, a TAP write carries 2.3
frames on average (3.6 in the half of the writes that coalesce), and
four workers are saturated from 2 Gbit/s offered each way, where they
deliver 1.96–1.97.

## Small-frame rows on the current build (November 19)

The small-frame rows of November 12 again on `1f28d42`, with the same
settings: sixteen flows, 64 segments per send, 20 s at 40 Mbit/s of
payload per flow and then unlimited, distinct ports per direction, a
1 GiB memory limit, four runs per row
([64 bytes, eight workers](../../benches/small-frames-nov19-64-w8.json),
[sixteen](../../benches/small-frames-nov19-64-w16.json),
[60 bytes](../../benches/small-frames-nov19-60.json),
[128](../../benches/small-frames-nov19-128.json),
[128 with QinQ](../../benches/small-frames-nov19-128-qinq.json)). M frames/s
L→R / R→L:

| Frame, workers | Request | Offered | Delivered | Missing % | Daemon CPU | Cores per M frames/s | Delivered on November 12 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 64, 8 | 40M | 3.64 / 3.64 | 2.67–2.73 / 2.95–3.12 | 23–25 / 13–17 | 478–490% / 500–517% | 1.70–1.75 | 2.82–2.83 / 2.52–2.62 |
| 64, 8 | unlimited | 17.6–18.2 / 16.3–17.8 | 3.24–3.35 / 4.15–4.32 | 81–82 / 74–77 | 639–645% / 679–696% | 1.75–1.79 | 3.24–3.39 / 3.27–3.34 |
| 64, 16 | 40M | 3.64 / 3.52–3.64 | 3.35 / 3.47–3.58 | 5.9–6.7 / 0.0–0.4 | 621–631% / 612–632% | 1.79–1.83 | 3.31 / 3.50–3.55 |
| 64, 16 | unlimited | 16.5–17.2 / 15.9–17.3 | 7.50–8.52 / 5.62–6.42 | 48–54 / 60–67 | 1,132–1,233% / 1,045–1,145% | 1.59–1.75 | 4.23–4.53 / 4.16–4.57 |
| 60, 8 | 40M | 4.38–4.44 / 4.38–4.44 | 2.92–3.06 / 2.78–2.92 | 30–33 / 33–37 | 490–505% / 510–531% | 1.73–1.77 | 3.19–3.24 / 2.58–2.60 |
| 60, 8 | unlimited | 16.7–19.0 / 17.9–18.3 | 3.12–3.33 / 3.75–4.03 | 81–83 / 77–79 | 628–636% / 663–677% | 1.82–1.86 | 3.41–3.42 / 3.46–3.47 |
| 128, 8 | 40M | 0.93 / 0.93 | 0.92 / 0.92 | 0.0 / 0.0 | 158–165% / 151–157% | 1.71–1.75 | 0.92 / 0.92 |
| 128, 8 | unlimited | 14.9–15.5 / 13.8–14.5 | 3.17–3.39 / 3.87–4.14 | 78–79 / 71–72 | 623–632% / 658–670% | 1.76–1.79 | 2.88–3.38 / 2.08–2.23 |
| 128 QinQ, 8 | 40M | 1.03 / 1.03 | 1.01 / 1.01 | 0.0 / 0.0 | 174–180% / 171–176% | 1.71–1.76 | 1.01–1.02 / 1.01–1.02 |
| 128 QinQ, 8 | unlimited | 13.9–14.5 / 13.9–14.3 | 3.51–3.86 / 3.04–3.40 | 73–76 / 75–78 | 698–707% / 683–693% | 1.99–2.04 | 2.18–2.31 / 3.32–3.53 |

A frame costs 1.6–1.9 cores per million frames/s where it cost 1.85–2.24
a week ago; the unlimited QinQ row, at 2.0, is unchanged. The
offer-limited 128-byte rows deliver the same frames on a quarter less
CPU. Sixteen workers unlimited deliver 7.5–8.5 / 5.6–6.4 M frames/s where
they delivered 4.2–4.5 / 4.2–4.6, which matches or passes the
pre-recovery build's 5.87 / 5.74 with eight workers. Eight workers
unlimited deliver what they did L→R and a quarter more R→L, their busiest
worker at 95–99% of a core. At 40M the eight-worker 64-byte row still
loses 13–25% of its frames. The two directions have changed places there
since November 12.

A profile of that row ([worker lines](../../benches/small-frames-nov19-profile.txt))
shows where its load sits. Untagged UDP stays on the lane of the worker
that reads it, and tun's hash gives the sixteen flows to the eight queues
unevenly: two workers of each daemon are full, one of them with nearly
two thirds of its time in transmit work, while three transmit nothing.
Placing these flows through the balanced flow table instead, as QinQ
flows are placed, was measured and rejected
([eight workers](../../benches/small-frames-balanced-rejected-w8.json),
[sixteen](../../benches/small-frames-balanced-rejected-w16.json), two rounds
against `1f28d42` and its copy):

| Workers, request | Reader's lane, M frames/s L→R / R→L | Balanced |
| --- | --- | --- |
| 8, 40M | 2.61–2.73 / 2.73–2.95 | 2.56–2.67 / 2.39–2.67 |
| 8, unlimited | 3.24–3.52 / 3.98–4.15 | 2.61–4.09 / 2.27–3.35 |
| 16, 40M | 3.35 / 3.58, missing 5.9–6.9% / 0.0–0.1% | 3.52–3.58 / 3.58, missing 0.2–0.8% / 0.2–0.5% |
| 16, unlimited | 8.47–8.75 / 6.25–6.48 | 5.51–6.19 / 6.31–7.61 |

Balanced lanes carry the offer only where there is CPU to spare, at
sixteen workers and 40M, and they cost about 10% more CPU there. Everywhere
else the handoff to another worker costs more than the balance returns.
The eight-worker 40M row is near its capacity as it is: 7.3 M frames/s
at 1.7 cores per million is 12.4 of the two daemons' sixteen cores.

## The decision workload on the current build (November 19)

The decision matrix of November 12 on `1f28d42` with default settings:
routed 4.5 ms path, bridged individual 1522-byte QinQ frames, four
workers, 20 s points, four runs per row
([sixteen flows](../../benches/decision-nov19-f16-l0.json),
[with 0.1% loss](../../benches/decision-nov19-f16-l1.json),
[four flows](../../benches/decision-nov19-f4-l0.json),
[with 0.1% loss](../../benches/decision-nov19-f4-l1.json)):

| Flows, outer loss, offered | Delivered L→R / R→L Gbit/s | Total, November 12 → now | Missing L→R / R→L | CPU per Gbit/s | p99 delay L→R / R→L |
| --- | --- | --- | --- | --- | --- |
| 16, 0, 0.5G | 0.48–0.49 / 0.48–0.49 | 0.98 → 0.97–0.99 | 0.000 / 0.000% | 402–415% | 2.5–4.4 / 2.5–4.4 ms |
| 16, 0, 2G | 1.92–1.96 / 1.92–1.96 | 3.32 → 3.85–3.91 | 0.5–2.4 / 0.5–1.3% | 174–176% | 9–14 / 12–14 ms |
| 16, 0, 5G | 2.35–2.57 / 2.40–2.73 | 3.80 → 4.96–5.09 | 48–52 / 44–51% | 131–139% | 17–25 / 21–33 ms |
| 16, 0.1%, 0.5G | 0.49 / 0.49 | 0.98 → 0.98–0.99 | 0.000–0.024 / 0.000–0.037% | 417–437% | 2.5–4.1 / 2.5–4.1 ms |
| 16, 0.1%, 2G | 1.93–1.96 / 1.94–1.95 | 3.36 → 3.89–3.91 | 0.3–1.6 / 0.8–1.7% | 176–180% | 11–15 / 9–15 ms |
| 16, 0.1%, 5G | 2.27–2.58 / 2.16–2.68 | 3.60 → 4.67–5.06 | 48–54 / 46–56% | 132–141% | 21–32 / 17–27 ms |
| 4, 0, 0.5G | 0.49 / 0.49 | 0.98 → 0.98–0.99 | 0.000 / 0.000–0.001% | 453–472% | 2.4–2.5 / 2.5 ms |
| 4, 0, 2G | 1.86–1.94 / 1.70–1.95 | 3.06 → 3.64–3.81 | 1.2–5.4 / 1.1–13.5% | 167–178% | 5–16 / 11–15 ms |
| 4, 0, 5G | 2.32–2.58 / 2.41–2.85 | 3.28 → 4.80–5.43 | 47–53 / 42–50% | 122–133% | 14–32 / 12–34 ms |
| 4, 0.1%, 0.5G | 0.49 / 0.49 | 0.98 → 0.98–0.99 | 0.000–0.017 / 0.000–0.002% | 450–468% | 2.4–3.0 / 2.5–3.1 ms |
| 4, 0.1%, 2G | 1.73–1.95 / 1.72–1.92 | 3.01 → 3.62–3.84 | 0.7–12.2 / 2.5–12.8% | 160–180% | 10–14 / 6–14 ms |
| 4, 0.1%, 5G | 2.68–2.90 / 2.34–2.90 | 3.04 → 5.15–5.60 | 41–45 / 41–53% | 126–132% | 14–23 / 15–37 ms |

Goodput holds under excess traffic: every 5G total is above its 2G
total, by 0.8–2.0 Gbit/s. Since November 12 the 2G rows deliver 16–28%
more on up to 15% less CPU per bit, and the 5G rows 30–84% more on
18–28% less. The lossy 0.5G rows lose 0.00–0.04% of their frames where
they lost about 0.5%. Four workers are full from 2 Gbit/s offered each way, where the
sixteen-flow rows now carry 96–98% of the offer. The p99 delay at
overload stays under 37 ms, bounded by the frame lifetime.

## Against a kernel VXLAN tunnel on the same test bed (November 19)

Design section 14.2 asks for comparisons with kernel tunnels, and none
had been run. `KERNEL_TUNNEL=vxlan` now makes the harness put one kernel
VXLAN tunnel over IPv6 where the daemons were, named and bridged like
their TAP, on the same routed path with the same load tool. L2TPv3 and
WireGuard were not available in the test container, so VXLAN stands in
for a kernel L2 tunnel. It gets a 1600-byte underlay and
so never fragments, which a 1500-byte access line would not allow it.
The daemon keeps its 1500-byte underlay. `sweep_report` reads daemon
counters, so both sides are read by `benches/tunnel_summary.sh`, which
counts frames in the load tool's output and the busy CPU of the whole
system, load generators and soft interrupts included. Its rates run a
little above the report tool's, which measures a steady window. Two
rounds of two arms each, 20 s a point
([every point](../../benches/kernel-tunnel-comparison.txt)).

Clean routed path, thirty-two QinQ flows of 1522-byte frames as
44-segment GSO, sixteen daemon workers:

| Requested each way | VXLAN delivered each way | Missing | Cores busy | UnQuic delivered | Missing | Cores busy |
| --- | --- | --- | --- | --- | --- | --- |
| 4 Gbit/s | 3.47–3.97 | 0.6–13% | 5.2–6.0 | 3.99–4.00 | 0.0–0.1% | 8.6–9.1 |
| 8 | 4.80–5.44 of 7.1–7.9 offered | 23–39% | 7.3–8.6 | 7.95–7.99 | 0.1–0.5% | 15.5–16.0 |
| 12 | 4.81–5.52 of 10.5 | 48–54% | 9.5–9.8 | 9.89–10.35 | 13–17% | 21.8–22.3 |
| 21 | 4.17–4.38 of 18.3 | 76–77% | 16.0–16.5 | 9.96–10.26 | 51–52% | 22.4–23.3 |

The same flows over 7.5 ms with 1% loss:

| Requested each way | VXLAN delivered | Missing | Cores busy | UnQuic, defaults | Missing | Cores busy | UnQuic, loss threshold 100 | Missing |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 Gbit/s | 0.98–0.99 | 1.0–1.6% | 2.7–2.9 | 1.00 | 0.06–0.25% | 4.3–4.4 | 1.00 | 0.05–0.17% |
| 5.5 | 4.82–5.09 | 7.2–12.2% | 7.4–8.4 | 5.02–5.40 | 1.8–8.8% | 15.6–16.4 | 5.35–5.47 | 0.5–2.6% |
| 6.0 | 4.67–5.14 | 12.8–21.8% | 7.9–8.4 | 5.57–5.85 | 2.5–6.9% | 17.5–18.7 | 5.82–5.98 | 0.3–2.9% |
| 6.5 | 5.46–5.70 of 6.0–6.2 offered | 8.0–9.5% | 8.0–8.4 | 5.88–6.19 | 4.6–9.5% | 18.9–19.3 | 6.38–6.46 | 0.5–1.8% |

Sixteen flows of bridged individual frames over 4.5 ms with 0.1% loss,
the decision workload:

| Requested each way | VXLAN delivered | Missing | Cores busy | UnQuic, four workers | Missing | Cores busy | UnQuic, eight workers | Missing | Cores busy |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 0.5 Gbit/s | 0.50 | 0.09–0.11% | 3.5–4.6 | 0.50 | 0.00–0.04% | 6.9–8.2 | 0.50 | 0.00–0.02% | 7.8–8.7 |
| 2 | 1.98 | 0.10% | 8.7–8.9 | 1.95–1.98 | 0.3–1.7% | 11.8–11.9 | 1.96–1.98 | 0.1–1.1% | 16.3–18.1 |
| 5 | 2.96–3.14 of 3.5–3.6 offered | 13–18% | 10.7–11.0 | 2.18–2.70 | 46–56% | 14.2–14.6 | 3.93–4.62 | 6.5–21% | 22.1–22.5 |

On this test bed the kernel tunnel stops near 5 Gbit/s each way with GSO
traffic, and the daemon with sixteen workers carries 10. Below that
ceiling the kernel tunnel is the cheaper one: 0.7–0.8 cores per Gbit/s at
4 Gbit/s each way against 1.1, and about half the daemon's CPU on the
lossy path. What the daemon buys with it shows where the path loses or
the load is high. At 1 Gbit/s over 1% loss it delivers all but
0.05–0.25% of the frames, where the tunnel loses the path's 1% and more.
At 5.5–6 Gbit/s the tunnel is at its ceiling and loses 7–22%, and the
daemon loses 2–9% with defaults and 0.3–2.9% with the loss threshold
raised.

With individual frames the two are close for the same cores. The kernel
tunnel carries 3.0 Gbit/s each way on about 11 busy cores, four daemon
workers 2.2–2.7 on 14, and eight workers 3.9–4.6 on 22. So the 2–2.7
Gbit/s that four workers reach on the decision workload is within a
quarter of what a bare kernel tunnel does on this bed, which is one more
sign that the bed, and not only the daemon, sets that number.

This is one competitor on one host, with an underlay it would not get on
the target line. The design's list (L2TPv3 with fragmentation,
WireGuard carrying L2, SoftEther) and its sixty-second, five-run
procedure remain to be done where those modules can load.

## Four workers with lane rotation and offload frames (November 20)

Four workers are what the target boxes have, and past saturation they
run short of balance before cycles: one worker reads the whole TAP and
carries transmit and receive lanes too, while the others idle. Two
switches act on that, each off by default (decisions 8 and 9), and they
had not been measured together. `rotate_lanes` gives the reading worker
the peer's control lane to receive in place of a data lane, and
`offload_frames` cuts what each frame costs every worker. Loopback,
sixteen QinQ flows of 1522-byte frames as 44-segment GSO on `02d0367`,
six rounds in rotation
([results](../../benches/four-workers-switches-nov20.json)). Total Gbit/s
delivered, mean and range, and CPU per daemon:

| Offered each way | Default, two arms | `rotate_lanes` | `offload_frames` | Both |
| --- | --- | --- | --- | --- |
| 4.8 Gbit/s | 9.35 and 9.50, 177–189% | 9.50, 167–183% | 9.50, 150–159% | 9.50, 147–156% |
| 8 | 13.51 and 13.50 (12.95–13.99), 260–290% | 15.34 (15.19–15.46), 304–315% | 15.74 (15.50–15.84), 256–267% | 15.82 (15.80–15.83), 252–266% |
| 10 | 13.84 and 13.91 (13.17–14.50), 264–302% | 16.44 (16.28–16.61), 338–357% | 16.78 (16.33–17.28), 272–290% | 19.64 (19.49–19.75), 309–327% |

Each switch alone adds 14–21% past saturation. Together they add 42% at
10 Gbit/s offered, and the busiest worker of a daemon is then at 82–96%
of a core where it was at 98–99%. Below saturation the pair saves 18% of
the CPU. A ladder above that, three rounds
([results](../../benches/four-workers-switches-ladder-nov20.json)):

| Offered each way | Default: delivered each way | Both switches | CPU per daemon with both |
| --- | --- | --- | --- |
| 10 Gbit/s | 6.26–7.39 | 9.36–9.88 | 311–320% |
| 12 | 5.18–7.90 | 10.24–10.61 | 341–356% |
| 14 | 5.15–7.89 | 10.04–10.43 | 339–360% |

So four workers carry 10 Gbit/s each way on loopback with both switches,
at 85–90% of their four cores, where the default carries 6.5–7 with a
quarter of its cores idle. On the routed 7.5 ms path with 1% loss, three rounds
([results](../../benches/four-workers-switches-lossy-nov20.json)), the pair
helps less, because the emulated router's cost there falls on every
worker alike:

| Offered each way | Default: delivered each way | Both switches | Both, and loss threshold 100 |
| --- | --- | --- | --- |
| 4 Gbit/s | 2.60–2.96 | 3.23–3.40 | 3.12–3.35 |
| 5.5 | 2.44–2.91 | 3.06–3.43 | 3.09–3.37 |
| 7 | 2.35–3.05 | 2.85–3.44 | 3.12–3.38 |

On the decision workload neither switch changes anything, three rounds
([results](../../benches/four-workers-switches-decision-nov20.json)): its
frames arrive one by one, so there is nothing for an offload frame to
carry, and all four workers are full already. At 5 Gbit/s offered each
way the default delivers 4.63–5.06 Gbit/s in total, rotation 4.53–4.81
and both 4.79–5.10.

With more workers the pair still pays, on loopback, three rounds each
([eight workers](../../benches/eight-workers-switches-nov20.json),
[sixteen](../../benches/sixteen-workers-switches-nov20.json)):

| Workers, offered each way | Default: delivered each way | CPU per daemon | Both switches | CPU per daemon |
| --- | --- | --- | --- | --- |
| 8, 8 Gbit/s | 7.89–7.91 | 323–349% | 7.90–7.91 | 289–305% |
| 8, 12 | 11.74–11.85 | 481–521% | 11.80–11.81 | 426–435% |
| 8, 16 | 15.11–15.49, busiest worker 92–97% | 604–639% | 15.47–15.69, busiest 80–83% | 527–548% |
| 16, 21 | 18.53–19.98 | 920–993% | 19.73–20.29 | 814–869% |
| 16, 26 | 19.94–21.86 | 982–1,093% | 23.36–24.66 | 959–1,026% |

Eight workers deliver the same with 12–15% less CPU and keep a sixth of
it in hand at 16 Gbit/s offered, where the default's busiest worker is
full. Sixteen workers gain 13% at 26 Gbit/s offered each way, 47.4–48.7
Gbit/s in total against 41.8–42.9.

In all of these sets and the lossy efficiency set below, 114 points of
20 s ran with rotation on, loopback and routed, and the load tool, which
checks every payload byte, counted no invalid, duplicate or out-of-window
frame on any arm.

## Offload frames and lane rotation on by default (November 20, landed)

`daemon.offload_frames` and `daemon.rotate_lanes` are on by default from
this commit. The four-worker result above was the reason to look; what
follows is every other point the two had not been measured on together,
each against the old defaults on the same binary, `02d0367`.

| Point | Old defaults | Both on |
| --- | --- | --- |
| Full-size efficiency point, CPU per delivered Gbit/s, six rounds ([results](../../benches/defaults-nov20-efficiency.json)) | 41.6%; a second arm −0.4% | 36.1%, −12.6%, lower in 6 of 6 |
| Lossy efficiency point, the same ([results](../../benches/defaults-nov20-lossy-efficiency.json)) | 95.1%; a second arm −2.4% | 82.6%, −13.4%, lower in 6 of 6 |
| Its worst-point frames missing, median | 0.07% and 0.03% | 0.04%, and never above 0.05% |
| Sixteen workers, 1% loss, 6 Gbit/s offered each way for 60 s, three runs, 7.5 ms ([counts](../../benches/defaults-nov20-lossy-and-tcp.txt)) | 5.50–5.74 Gbit/s each way, 4.3–8.2% missing, 17.5 cores busy | 5.65–5.77, 3.8–5.8%, 16.1 cores |
| The same at 4.5 ms | 5.45–5.75, 4.2–9.2%, 17.2–18.3 cores | 5.65–5.80, 3.3–5.8%, 15.4–15.7 cores |
| One bridged flow, 7.5 ms and 1% loss, 5 Gbit/s offered ([results](../../benches/defaults-nov20-one-flow.json)) | 0.95–1.17 Gbit/s each way | 0.98–1.15 |
| Eight TCP streams each way, eight workers, loopback, three runs | 20.4, 20.5 and 24.8 Gbit/s in total | 22.6, 28.1 and 34.3 |

Small frames gain most, because sixty-four of them now travel as one
offload frame. Sixteen flows, 64 segments per send, two rounds
([64 bytes, eight workers](../../benches/defaults-nov20-small-64-w8.json),
[sixteen](../../benches/defaults-nov20-small-64-w16.json),
[128 bytes with QinQ](../../benches/defaults-nov20-small-128-qinq.json)).
M frames/s L→R / R→L, and CPU of the two daemons:

| Frame, workers, request | Old defaults | CPU | Both on | CPU |
| --- | --- | --- | --- | --- |
| 64, 8, 40M | 2.67 / 2.84, a fifth to a quarter missing | 481–489% / 502–509% | 3.58 / 3.58, none missing | 206–209% / 213–222% |
| 64, 8, unlimited | 3.18 / 3.69–3.92 | 631–636% / 663–675% | 11.8–12.8 / 13.2 | 545–570% / 565–567% |
| 64, 16, 40M | 3.30–3.35 / 3.58 | 652–658% / 627–637% | 3.58 / 3.58 | 278–279% / 290–291% |
| 64, 16, unlimited | 8.07–8.24 / 6.08–6.14 | 1,244–1,252% / 1,150% | 12.6–12.7 / 13.6–14.1 | 748–780% / 767–792% |
| 128 QinQ, 8, 40M | 1.01 / 1.01 | 180–181% / 179% | 1.01 / 1.01 | 100–104% / 101–102% |
| 128 QinQ, 8, unlimited | 3.54–3.85 / 3.00–3.29 | 719–720% / 714–715% | 11.4–12.2 / 11.0–11.2 | 647–668% / 650–652% |

With sixteen workers, and with QinQ, the unlimited rows deliver 90–99%
of what the load tools manage to offer, so those are the generators'
ceiling as much as the daemon's. A small frame costs 0.44–0.57 cores per
million frames/s with both on, where it cost 1.6–2.0.

Nothing measured speaks against the change. The one flow of individual
frames and the decision workload do not move, because neither has
super-frames to carry or an idle worker to use. Offload frames are
negotiated, so a peer that does not advertise them still gets one frame
per segment, and rotation acts only on a session alone on its endpoint
with a TAP queue for each worker.

## Sixty-second runs on the lossy path (November 20)

Design section 14.2 proposes five runs of at least 60 s for each
profile. Sixteen workers on `02d0367`, thirty-two QinQ flows of 1522-byte
frames as 44-segment GSO, 6 Gbit/s offered each way for 60 s from a cold
start, 1% loss, five runs per arm in rotation
([7.5 ms](../../benches/sixteen-workers-lossy-60s-7.5ms.json),
[4.5 ms](../../benches/sixteen-workers-lossy-60s-4.5ms.json)):

| Path | `daemon` switches | Delivered Gbit/s each way | Frames missing | CPU per daemon | Busiest worker |
| --- | --- | --- | --- | --- | --- |
| 7.5 ms | none | 5.49–5.76 | 3.5–7.1% | 760–800% | 59–68% |
| | none, a second arm | 5.01–5.75 | 3.6–16.1% | 710–790% | 57–66% |
| | `loss_threshold_permille = 100` | 5.76–5.94 | 0.4–3.5% | 746–774% | 59–68% |
| | `offload_frames` | 5.46–5.81 | 2.7–8.4% | 689–703% | 54–62% |
| | both | 5.84–5.96 | 0.1–2.0% | 635–693% | 52–57% |
| 4.5 ms | none | 5.52–5.81 | 2.6–7.2% | 761–797% | 58–64% |
| | none, a second arm | 5.57–5.80 | 2.8–6.4% | 766–785% | 59–65% |
| | `loss_threshold_permille = 100` | 5.71–5.94 | 0.5–3.4% | 748–790% | 59–67% |
| | `offload_frames` | 5.30–5.87 | 1.6–10.8% | 675–709% | 53–56% |
| | both | 5.75–5.96 | 0.2–3.5% | 648–690% | 49–55% |

All twenty runs with default settings deliver more than 5 Gbit/s each
way: 5.01 and 5.12 in two of them and 5.36 or more in the other
eighteen. With both switches every run delivers 5.75 or more and loses
0.1–3.5% of its frames, on a seventh less CPU. That is the rate of the
second gate on this host with sixteen workers. The gate itself names a
box of two to four cores and a real access line, and the profile it
freezes (flows, loss model, frame mix) is still the user's to set.

## Sixty-second runs at the gate point (November 20)

The same procedure at the first gate's point on `02d0367`: sixteen
workers, thirty-two QinQ flows, a 60 s point at 4 Gbit/s each way and
then 60 s at 21 offered, fifteen runs in a row, ten with default
settings and five with `offload_frames`
([results](../../benches/sixteen-workers-gate-60s-nov20.json); arms `def` and
`def2` are the same). In the order they ran:

| Start, UTC | Settings | Delivered L→R + R→L, Gbit/s | Frames missing | CPU of both daemons, % | Receive-socket overflows |
| --- | --- | --- | --- | --- | --- |
| 00:51 | default | 20.41 + 20.41 | 2.0% / 1.4% | 1,972 | 40,041 |
| 00:53 | default | 20.32 + 20.46 | 2.5% / 1.4% | 1,958 | 35,473 |
| 00:55 | `offload_frames` | 20.71 + 20.71 | 0.7% / 0.4% | 1,680 | 15,679 |
| 00:57 | default | 20.35 + 20.39 | 2.5% / 1.4% | 1,955 | 41,602 |
| 00:59 | `offload_frames` | 19.66 + 19.54 | 3.1% / 5.6% | 1,671 | 41,715 |
| 01:01 | default | 20.48 + 20.60 | 1.8% / 0.8% | 1,967 | 36,905 |
| 01:03 | `offload_frames` | 20.21 + 20.37 | 2.3% / 1.9% | 1,680 | 25,075 |
| 01:05 | default | 18.96 + 19.27 | 7.8% / 6.1% | 1,862 | 74,774 |
| 01:07 | default | 20.03 + 20.15 | 3.8% / 2.6% | 1,934 | 47,224 |
| 01:10 | default | 19.34 + 19.92 | 7.2% / 3.4% | 1,938 | 75,276 |
| 01:12 | default | 19.94 + 20.15 | 3.8% / 2.6% | 1,948 | 54,172 |
| 01:14 | `offload_frames` | 17.20 + 17.63 | 16.9% / 13.9% | 1,515 | 42,987 |
| 01:16 | default | 18.78 + 19.26 | 9.6% / 6.0% | 1,900 | 79,666 |
| 01:18 | `offload_frames` | 19.08 + 19.61 | 7.6% / 4.2% | 1,651 | 37,768 |
| 01:20 | default | 16.03 + 15.55 | 22.8% / 24.4% | 1,687 | 124,066 |

For the first twelve minutes the default delivers 20.3–20.6 Gbit/s each
way in four runs of four, and offload frames 20.2–20.7 in two of three.
From 01:05 the same binaries deliver less run by run while the load
tools still offer 20.6–21.0: the daemons get less CPU, their receive
sockets overflow two to three times as often, and BBR backs off. That
is the host and not the build, as an earlier set that evening showed in
the other order, bad for its first ten minutes and normal after. A set
that this host leaves alone for its whole half hour is still owed, and
the margin over 20 Gbit/s stays at one to three percent when it does.

The set again on `b2c88ec`, where offload frames and lane rotation are
the default, with five runs that turn both off
([results](../../benches/sixteen-workers-gate-60s-defaults-nov20.json)):

| Start, UTC | Settings | Delivered L→R + R→L, Gbit/s | Frames missing | CPU of both daemons, % | Receive-socket overflows |
| --- | --- | --- | --- | --- | --- |
| 04:25 | default | 20.11 + 20.21 | 3.2% / 2.9% | 1,683 | 30,331 |
| 04:27 | default | 19.88 + 19.86 | 4.3% / 4.4% | 1,676 | 35,572 |
| 04:29 | both off | 20.42 + 20.51 | 1.8% / 1.4% | 1,988 | 48,266 |
| 04:32 | default | 20.56 + 20.51 | 1.1% / 0.9% | 1,700 | 22,299 |
| 04:34 | both off | 20.44 + 20.43 | 1.7% / 1.7% | 1,989 | 43,300 |
| 04:36 | default | 20.64 + 20.62 | 0.7% / 0.8% | 1,696 | 22,453 |
| 04:38 | both off | 20.30 + 20.30 | 2.4% / 2.0% | 1,982 | 46,828 |
| 04:40 | default | 17.84 + 18.26 | 13.0% / 10.7% | 1,646 | 65,410 |
| 04:42 | default | 19.96 + 20.07 | 3.8% / 3.0% | 1,666 | 32,936 |
| 04:44 | default | 20.51 + 20.61 | 1.4% / 0.9% | 1,701 | 23,073 |
| 04:46 | default | 20.53 + 20.67 | 1.3% / 0.8% | 1,696 | 20,548 |
| 04:48 | both off | 20.23 + 20.08 | 2.6% / 3.3% | 1,978 | 53,052 |
| 04:50 | default | 19.43 + 19.64 | 5.9% / 4.6% | 1,650 | 41,948 |
| 04:53 | both off | 19.23 + 19.46 | 6.2% / 5.3% | 1,916 | 62,311 |
| 04:55 | default | 20.46 + 20.64 | 1.7% / 0.8% | 1,691 | 21,524 |

With the new defaults the daemons use 15% less CPU. Six of the ten
default runs deliver 20.1–20.7 Gbit/s each way, and the five that the
host leaves alone (those with about 22,000 overflows) deliver 20.5–20.7,
a margin of 2.3–3.3% where the old defaults have 0.4–2.5%. Two more miss
20 by under 1% and two fall well short, each with half again to three
times the overflows; one of the five runs with both switches off does
the same. The host still decides which runs pass.

## The lossy path through a relay (November 20, landed)

The November 19 entry on four workers ended with a routed run that
measured the emulated router as much as the daemon. For a daemon of four
workers that bed has two faults, and the second was not known.

**Its cost.** Segmentation, forwarding and the netem enqueue run in the
sending worker's system call, and delivery into the peer's sockets runs
in softirq on a daemon core. Together they take about 40% of every
daemon core.

**Loss that nothing counted.** A datagram that leaves netem enters the
endpoint veth's receive ring, 256 packets on Linux 6.8. Every core that
enqueues or dequeues fills that ring and one core empties it. A full
ring drops the datagram, and the drop shows only as a transmit drop on
the router's veth, which no snapshot kept. With four workers at
5.5 Gbit/s offered each way the ring dropped 25,000–30,000 datagrams per
direction in a 20 s point, 0.6% on top of the configured 1%, and in
runs: a lane lost 1.6–2.6% of its packets, a third to a half of them in
runs of six or more ([runs](../../benches/routed-bed-loss-runs-nov20.txt)).
The controller reads such a run as a round above its loss threshold, as
it reads a receive-socket overflow. With sixteen workers, whose lanes
are a quarter as busy, the ring dropped 3,400–8,200 of ten million
datagrams, so the sixteen-worker rows of November 19 and 20 stand, with
the ring as a second and smaller source of the clumps they describe.
Routed snapshots now keep the router links' counters.

Three ways to take the path off the daemons' cores were tried.

- **One veth and no router**, with a token bucket or a VLAN device in
  front of netem to segment each send first. Loss stays per datagram
  (netem dropped 0.99–1.01%) and softirq falls to 17% of a daemon core.
  The default settings then deliver 0.7–1.7 Gbit/s each way and
  `loss_threshold_permille = 100` delivers 2.2–3.6, because the sender's
  system call now runs the delay line for every lane. Not landed.
- **Receive steering.** The November 19 entry said the container refuses
  it. It refuses the per-queue `rps_cpus` file, but a namespace's
  `net.core.rps_default_mask` is writable and applies to devices created
  afterwards. With the router's veths steered to eight other CPUs, eight
  queues on every veth and one netem per queue, a daemon core spends 1%
  in softirq, the ring drops 1,200–1,500 datagrams and a lane loses
  1.01–1.07%. The kernel picks a lane's path CPU by flow hash, though.
  Two lanes of three shared one CPU, and it was 97% busy at
  2.3–3.3 Gbit/s each way. Pinning a lane to a CPU needs the per-queue
  files. Not landed.
- **A relay in user space**, `examples/path_relay.rs`, landed as
  `OUTER_RELAY` ([benches/udp_load.md](udp-load-notes.md)). Each daemon
  sends to the relay. For each direction one spinning thread reads the
  sockets and decides every datagram's loss, and a second forwards the
  survivors after the delay. A segmented send crosses each veth as one
  buffer, so a worker pays for its own system calls and nothing else.

A relay result leaves two things out. The last hop's receive softirq
runs on the relay's forwarding CPU, and on a small box it would run on
the daemon's cores. And the relay's own receive sockets are capped at
416 KiB by this container, like the daemon's. The relay counts what the
kernel drops there, in socket buffers of about fifteen datagrams
([counts](../../benches/relay-counters-nov20.txt)): under 0.01% of the
datagrams in most points and 0.9% in the worst.

Four workers on `b2c88ec`, sixteen QinQ flows of 1522-byte frames as
44-segment GSO, 1% loss, 20 s points after a 1 Gbit/s warm-up, two
rounds ([7.5 ms](../../benches/four-workers-relay-lossy-7.5ms-nov20.json),
[4.5 ms](../../benches/four-workers-relay-lossy-4.5ms-nov20.json)). Delivered
Gbit/s each way over both directions of both rounds, and the same build
on the netem bed for comparison
([results](../../benches/four-workers-switches-lossy-nov20.json)):

| Path | Offered each way | Default | `loss_threshold_permille = 100` | Default on the netem bed |
| --- | --- | --- | --- | --- |
| 7.5 ms | 4 | 3.50–3.95 | 3.84–3.94 | 3.23–3.40 |
| | 5.5 | 4.95–5.42 | 4.80–5.41 | 3.06–3.43 |
| | 7 | 4.99–5.96 | 5.14–5.49 | 2.85–3.44 |
| 4.5 ms | 4 | 3.56–3.85 | 3.87–3.94 | |
| | 5.5 | 5.11–5.43 | 4.73–5.43 | |
| | 7 | 5.66–6.13 | 5.79–6.39 | |

At 7 offered a daemon uses 313–336% of its four cores, and its busiest
worker 87–97%. The rows under 5 at 5.5 offered are right-to-left, in
rounds where the relay's right-to-left reader lost 2,300–5,600 buffers.
That reader's CPU was the noisier one that evening, and the sets below
use four other CPUs.

Five 60 s runs from a cold start at 6 Gbit/s offered each way, default
settings ([7.5 ms](../../benches/four-workers-relay-60s-7.5ms-nov20.json),
[4.5 ms](../../benches/four-workers-relay-60s-4.5ms-nov20.json)):

| Path | Delivered L→R, Gbit/s | Delivered R→L | Frames missing | CPU per daemon | Busiest worker | Relay overflow, of 2.0–2.2 M buffers |
| --- | --- | --- | --- | --- | --- | --- |
| 7.5 ms | 5.11–5.47 | 5.28–5.56 | 6.9–14.4% | 321–329% | 94–96% | 119–2,373 |
| 4.5 ms | 5.74–5.91 | 5.51–5.81 | 1.1–7.8% | 306–321% | 90–94% | 0–437 |

All ten runs deliver more than 5 Gbit/s each way with four workers, and
most of the frames missing are the offer above what four saturated
workers carry. That is the second gate's rate on the gate's delay, loss
and number of cores. It is short of the gate by the receive softirq of
the cores themselves and by a real line.

Eight workers on the 7.5 ms path
([results](../../benches/eight-workers-relay-lossy-nov20.json)) deliver
5.88–6.49 Gbit/s each way at 7 offered on 392–411% CPU, 7.54–8.27 at 9
offered on 510–519%, and 6.5–7.8 at 11 offered.

## Two workers: the peer's data lane goes to worker 0 (November 20, landed)

Two workers have one data lane. Worker 1 transmits it and worker 0
transmits the control lane. `rotate_lanes` gave the peer's control lane
to the worker that reads the TAP, which suits a reader that also
transmits a data lane. With two workers and the reader on worker 0 it
left worker 1 to transmit every frame, receive every frame and write the
TAP, while worker 0 only read it: 97% of a core against 20%. Where no
single worker reads the TAP, the cookie alone decided whether worker 1
received as well.

Worker 0 now takes the peer's data lane in every two-worker session that
can rotate, whoever reads the TAP. `b2c88ec` against the change, sixteen
flows of 1522-byte frames as 44-segment GSO, two rounds of 20 s points.
Delivered Gbit/s each way, then the busiest worker:

| Workload | Offered each way | Before | After |
| --- | --- | --- | --- |
| 7.5 ms and 1% loss through the relay, QinQ ([results](../../benches/two-workers-rotation-lossy-nov20.json)) | 3 | 1.75–2.09, 91–93% | 2.59–2.74, 80–91% |
| | 4 | 1.94–2.03, 96–97% | 2.54–2.73, 90–92% |
| Loopback, QinQ ([results](../../benches/two-workers-rotation-loopback-nov20.json)) | 4 | 3.75–3.95, 84–91% | 3.95–3.96, 56–64% |
| | 5 | 3.61–3.80, 95–97% | 4.94–4.95, 75–80% |
| Loopback, untagged, odd cookie ([results](../../benches/two-workers-rotation-untagged-nov20.json)) | 5 | 4.94–4.95, 69–73% | 4.94–4.95, 68–73% |
| Loopback, untagged, even cookie ([results](../../benches/two-workers-rotation-untagged-even-cookie-nov20.json)) | 5 | 3.47–4.04, 96–97% | 4.93–4.95, 70–72% |

Two workers now deliver 2.5–2.7 Gbit/s each way on the lossy path where
they delivered 1.8–2.1, and on loopback they carry 5 Gbit/s each way
with a fifth of a core to spare. The odd cookie had balanced its row
already.

The lossy rows show where two workers stop. On loopback at 5 Gbit/s the
transmitting worker is 53–59% busy, 27–31% of a core in user space. On
the lossy path at half that rate it is 90–92% busy and 61–63% in user
space, while the receiving worker is at 65–70%. A frame costs the
transmit side about four times as much user-space work on that path, and
that is the next thing to profile.

A unit test covers the rule, and both kernel suites pass with it: 127
tests each on Linux 6.8 and 7.0.

## What a path's delay costs the sender, and offload planes for it (November 20 to 25, landed)

The relay bed applies delay and loss separately, which netem's own cost
never allowed. The same offer through it on `54eb67f`, sixteen QinQ
flows as 44-segment GSO, the second of two 20 s points
([rows](../../benches/delay-cost-factorial-nov20.txt)):

| Path | Four workers, 4 Gbit/s each way | Two workers, 2 Gbit/s each way |
| --- | --- | --- |
| No delay, no loss | 148–149% CPU per daemon | 65–67% |
| 7.5 ms | 188–192% | 95% |
| 7.5 ms and 1% loss | 228–232% | 102–103% |
| 1% loss, no delay | delivers 2.85–2.99 of the 4 | delivers 0.73–0.91 of the 2 |

Delay alone costs four workers 28% more CPU and two workers 45% more,
and loss adds less. The last row is a separate finding and is open: at a
round trip of a tenth of a millisecond one lost datagram is more than 2%
of what is in flight, so every loss ends a loss round that cuts, and the
daemon delivers three quarters of its offer or less with its workers
half idle.

Where the delay goes was read from a profile build with `service_sender`
split ([patch](../../benches/profile-sender-spots-diagnostic.patch)), two
workers at 2 Gbit/s each way. The transmitting worker's busy cycles go
from 21.7 to 37.8 ×10⁹ over the run. Applying ACKs to the sent history
goes from 130 to 585 cycles per acknowledged packet, and applying
acknowledged pieces to their frames from 220 to 520. Both revisit state
one round trip after it was written, when it has left the cache, which
no loopback efficiency point ever showed. The worker loop also turns 2.5
times as often.

The counters showed something simpler as well. With the delay half the
segments left as ordinary frames: 1.67 million of them beside 153,000
offload frames in 20 s, where the path without delay sent 300 beside
308,000. A worker could retain 64 offload frames at once, and at
2 Gbit/s a 7.5 ms round trip holds about 120.

**A pool that follows the frame slots.** A worker now reserves coverage
planes for an eighth of its frame slots where `memory_limit` still has
room once the frame slots are paid for: 512 planes and 3.3 MiB per worker
with four workers under the default limit. Eight workers under the
default limit have no room and keep 64, so no configuration that
started before fails to start or loses slots.

The larger pool alone was not safe under loss (arm `pool` in
[four workers](../../benches/offload-pool-four-workers-1pct-nov20.json),
[two workers](../../benches/offload-pool-two-workers-1pct-nov20.json)). At 1%
loss four workers used 212–220% CPU at 4 offered where they used
222–230%, but two workers delivered 2.15–2.33 Gbit/s each way at 3
offered where they delivered 2.53–2.68, and receivers refused
4,000–87,000 datagrams a point at 5.5 and 7 offered where they refused under 9,000. A
receive lane has 128 slots. An offload frame with one piece lost holds
four of them until its repair arrives, and at 1% loss one run of twelve
segments in nine has such a piece.

**An allowance of planes.** The sender can see a hole: a frame whose
ACKs leave prefix order, or that has a loss. Each offload frame that
becomes holed halves the number of planes the worker may have in use,
down to 64, and each offload frame released whole raises it by one. At
1% loss the allowance stays at 64, the old bound, and at 0.1% near two
hundred. A cap on the count of holed frames was tried first (arm `new`
in the two files above, and
[eight against sixteen](../../benches/offload-hole-caps-two-workers-nov20.json)).
It cost two workers 3–4% at 1% loss, because the sender learns of a hole
a round trip late and a count of known holes does not bound the frames
in flight.

The landed build against `54eb67f`, four workers at 7.5 ms through the
relay, two rounds on November 25
([no loss](../../benches/offload-allowance-clean-nov25.json),
[0.1%](../../benches/offload-allowance-0.1pct-nov25.json)):

| Loss | Offered each way | CPU per daemon before | After | Delivered each way before | After |
| --- | --- | --- | --- | --- | --- |
| None | 4 | 186–198% | 177–186% | 3.88–3.93 | 3.81–3.92 |
| | 5.5 | 272–281% | 251–268% | 5.05–5.36 | 5.06–5.39 |
| 0.1% | 4 | 201–208% | 199–203% | 3.85–3.92 | 3.85–3.94 |
| | 5.5 | 287–298% | 278–282% | 5.35–5.42 | 5.22–5.38 |
| | 7 | 321–332% | 318–323% | 5.42–5.62 | 5.66–6.39 |

It saves 5–6% CPU on the clean path and 2–5% at 0.1% loss, and at 7
offered and 0.1% loss it delivers 5.66–6.39 Gbit/s each way where the
old build delivered 5.42–5.62. On November 20, when this machine was
quieter, the pool with the cap of eight had saved 11–12% on the clean
path and 6–7% at 0.1%
([no loss](../../benches/offload-pool-cap-clean-nov20.json),
[0.1%](../../benches/offload-pool-cap-0.1pct-nov20.json)). The allowance gives
part of that back on this bed, whose capped receive sockets hole frames
without any path loss.

At 1% loss the build behaves as before. Two workers at 3 Gbit/s offered
deliver 2.54–2.72 each way against 2.55–2.67
([results](../../benches/offload-allowance-two-workers-1pct-nov25.json), right
to left; another tenant starved the relay's other reader that day, and
the left-to-right rows of both arms are void).

What remains of the delay's cost is the cold state behind every ACK and
the extra loop turns. Unit tests cover the pool, its place after the
frame slots in the memory limit, and the allowance, and both kernel
suites pass with it: 127 tests each on Linux 6.8 and 7.0.

## Across a real access path (November 25)

The first runs between two hosts on different access lines of the target
network, one daemon on each, started by `benches/pair_side.sh`
([benches/udp_load.md](udp-load-notes.md)). The path has an MTU of
1500 and an idle round trip of 7.0–8.2 ms. A trace build at 3 Gbit/s
read a minimum RTT of 7.7 ms and lost 0.01–0.02% of its datagrams, in
ones and twos and a few runs of three to five
([runs](../../benches/real-path-loss-runs-nov25.txt)). That is the path's own
loss, a hundredth of the 1% the lossy rows above use.

Neither host is the box the gate names. Both are containers with eight
CPUs on shared machines:

- **Left** runs Linux 6.8. Its receive sockets are capped at 416 KiB, and
  from inside it cannot raise them. It sends through a veth and its
  host's bridge, and that forwarding runs as softirq on the daemon's own
  cores: at 3.5 Gbit/s its sending workers spend 47–71% of their time in
  the kernel, 30–47% of it softirq, and about 20% in user space.
- **Right** runs Linux 7.0 with 16 MiB receive sockets and 2% softirq.

Neither interface coalesces UDP for the daemon, so every datagram
arrives singly. The left host can turn that on for a veth
(`OUTER_UDP_GRO=1`) and it changed nothing measurable; the right host's
interface refuses it.

Sixteen QinQ flows of 1522-byte frames as 44-segment GSO, 20 s points
after a 1 Gbit/s point, the build of the entry above with default
settings, two rounds for four workers
([two workers](../../benches/real-path-two-workers-nov25.json),
[four](../../benches/real-path-four-workers-nov25.json),
[eight](../../benches/real-path-eight-workers-nov25.json)). With eight workers
the load processes share the workers' CPUs. Delivered is the offer less
the frames missing:

| Workers | Offered each way, Gbit/s | Left to right: missing | Delivered | Sender CPU, busiest worker | Right to left: delivered |
| --- | --- | --- | --- | --- | --- |
| 2 | 1.5 | 2.7% | 1.46 | 105%, 59% | 1.11 |
| | 2.5 | 24.9% | 1.88 | 148%, 95% | 1.25 |
| 4 | 3 | 0.0% | 3.00 | 184–188%, 57–58% | 1.20–1.37 |
| | 4 | 0.0–0.2% | 3.99–4.00 | 246–248%, 79–86% | 1.18–1.50 |
| | 5 | 6.1–27.2% | 3.64–4.70 | 223–270%, 88–90% | 1.14–1.28 |
| 8 | 4 | 1.0% | 3.95 | 284%, 49% | 1.15 |
| | 5 | 9.3% | 4.53 | 328%, 58% | 0.89 |
| | 6 | 8.5% | 5.46 | 407%, 70% | 0.68 |

What the rows say:

- **The path carries the gate's rate.** Eight workers deliver
  5.46 Gbit/s toward the host with real buffers, and the sender is still
  what limits them.
- **Four workers deliver 4.0 Gbit/s with nothing missing** and 3.6–4.7
  at 5 offered, with the busiest sending worker at 88–90%. Most of that
  worker's time is the left host's kernel path to its bridge. The gate
  needs 5.
- **Toward the left host the daemon stays at 1.1–1.5 Gbit/s** whatever
  is offered. Its 416 KiB sockets overflow 600–4,500 times in a 20 s
  point, the sender reads each overflow as a loss round, and a lane
  loses 0.3–0.4% of its datagrams in runs of six to a hundred where the
  path loses a hundredth of a percent in ones. With
  `loss_threshold_permille = 100` on both sides that direction delivers
  1.26–1.66 over the three offers, and the other 3.76–3.99 at 4 offered.
- **The plane allowance of the entry above changes nothing here.** In two
  rounds of 10 s points both builds deliver 3.4–3.6 Gbit/s left to right
  by the report's window at 4 offered
  ([results](../../benches/real-path-allowance-ab-nov25.json)): the kernel
  path decides, and user space is a fifth of the sending workers' time.

So the first real-path numbers are set by the two hosts more than by the
path or the daemon. For the gate's 5 Gbit/s each way the left host needs
receive buffers it can raise, which is a setting of the machine it runs
on, and both hosts need a path to the line that does not charge its
forwarding to the daemon's cores. Until then the rows above are the
real-path baseline that later changes are compared with.

## The real path after the hosts' changes (November 26)

Both things the entry above asked of the hosts have changed. The left
host's receive sockets now reach 16 MiB, and both hosts attach to their
machines' network cards by macvlan, without a veth and a bridge. No
receive socket overflowed in any run below. Neither interface coalesces
UDP for the daemon yet.

Four workers, sixteen QinQ flows of 1522-byte frames as 44-segment GSO,
10 s points, `eb0f845` with default settings.

Both directions loaded, two rounds
([results](../../benches/real-path-loss-scan-ab-nov26.json), the `old` rows):

| Offered each way, Gbit/s | Left to right: delivered | Right to left: delivered | Left daemon CPU | Right daemon CPU |
| --- | --- | --- | --- | --- |
| 2 | 1.84–1.86 | 1.38–1.54 | 139–142% | 135–144% |
| 3 | 2.85–2.86 | 1.52–1.57 | 179–186% | 163–168% |
| 4 | 3.78–3.79 | 1.54–1.60 | 223–228% | 192–207% |
| 5 | 3.64–4.15 | 1.50–1.68 | 229–251% | 193–216% |

One direction loaded and 16 Mbit/s the other way, a trace build of the
same source
([left to right](../../benches/real-path-left-to-right-nov26.json),
[right to left](../../benches/real-path-right-to-left-nov26.json)):

| Direction | Offered, Gbit/s | Delivered | Missing | Sender CPU, busiest worker | Receiver CPU |
| --- | --- | --- | --- | --- | --- |
| Left to right | 5 | 4.54 | 5.1% | 220%, 73% | 121% |
| | 6 | 5.49 | 4.3% | 257%, 89% | 146% |
| Right to left | 3 | 1.93 | 33.0% | 107%, 31% | 65% |
| | 5 | 1.93 | 59.3% | 117%, 34% | 64% |

Each direction's first row is its run's first point and includes the
ramp from a new session.

**Left to right, four workers carry 5.49 Gbit/s across the real path.**
The trace shows a sender that waits for its pacing time and almost never
for its window: the controller's bandwidth estimate stays at 7.6–10.2
Gbit/s on the wire, the minimum RTT is 7.2 ms, and the lanes lose at
most 0.03% of their datagrams in a second. The busiest sending worker is
at 89%. On this path, in this direction, the daemon's own cores are the
limit.

**Right to left the receiving machine's network card is the limit, and
it limits plain UDP the same way.** With the daemon out of the picture,
`udp_load` sent sixteen UDP flows on distinct ports from one host's outer
address to the other's
([all runs](../../benches/real-path-plain-udp-nov26.txt)):

| Plain UDP, payload Gbit/s | Offered | Delivered | Lost |
| --- | --- | --- | --- |
| Left to right | 4 | 3.99 | 0.08% |
| | 6 | 5.88 | 0.1% |
| Right to left | 2 | 1.97 | 1.4% |
| | 3 | 2.33 | 22% |
| | 4 | 2.67 | 33% |
| | 5 | 2.75 | 45% |
| Right to left, half to each of two destination addresses | 4 | 3.96 | 1% |

Right to left, the delivered rate does not depend on the length of the
sender's trains (2.5–2.7 Gbit/s at 3 offered with 44, 12 or 4 segments)
or on the number of sending processes. It depends on the destination
address. The receiving machine's own counters show one core handling
every datagram sent to one address, two cores when the same load is
split over two addresses that its card serves, and several cores for
eight TCP streams, which deliver 3.73 Gbit/s in the same direction. The
card hashes UDP by the two addresses alone, so the distinct source ports
the daemon gives its lanes (design R05) all land on one receive queue.
That queue takes 2 Gbit/s of full datagrams cleanly and loses a fifth or
more above that.

The daemon's 1.93 Gbit/s is that queue's clean rate. Its controller
reads a bandwidth of 2.4–2.9 Gbit/s on the wire, sees 0.1–1.2% of its
datagrams lost whenever it probes above that, and leaves most of both
daemons idle: the sender uses 107–117% of its four cores and the
receiver 64–65%. With both directions loaded the same queue also takes
the ACKs for the other direction, and the row falls to 1.4–1.7.

What follows for the gate:

- The path carries the gate's rate in both directions: 5.9 Gbit/s of
  plain UDP one way and 3.96 of 4.00 offered the other.
- The daemon meets 5 Gbit/s with four workers in the direction where
  nothing but its own cores limits it.
- The other direction needs the receiving machine's card to hash UDP by
  ports as well as addresses, which is a setting of that machine and
  outside the daemon. Until then that direction measures the card.

Twelve transmit lanes on four workers did not get around the queue and
exposed a fault of their own: on November 25 two of three such runs
collapsed to under 0.02 Gbit/s with the controller's pacing rate at
14–70 Mbit/s. The same configuration delivers 2.94 Gbit/s each way at 3
offered on loopback. The entry below finds the cause and removes it.

## Three sender changes from the delay and real-path work (November 25 and 26, landed)

Three faults, each found by a measurement above and each a few lines to
remove. They land together because the first exposed the second.

### A loss pass stops below the largest acknowledged packet

On a path with delay a sender's worker loop turns 2.5–3.5 times as often
as on loopback (the delay entry above). Counting why a lane asked for
another turn found one cause. After every ACK the lane started a loss
pass over everything it had in flight, 64 packets a turn. A loss
threshold can only apply to a packet numbered below the largest
acknowledged one, and on a 7.5 ms path a thousand packets or more sit
above it. The pass visited them all, found nothing, and kept the worker
turning until the next ACK started the next pass.

A pass that no forced cutoff asks for now stops below the largest
acknowledged number (`History::outstanding_scan_below`). A forced pass,
which a PTO starts, still visits everything.

### A late pacing claim keeps its schedule

The first change let workers sleep between ACKs, and sleeping showed a
second fault. The pacer started each interval at the moment of the
claim, so a worker that woke a few tens of microseconds after its turn
lost that time for good. At 2–3 Gbit/s a 65 kB claim lasts 170–260 µs,
so every late wake costs a visible share of one, and it showed as sender
queue drops near a worker's limit. The spinning loss pass had hidden it:
a worker that never sleeps is never late.

A claim made after its time now keeps the lateness, up to half its own
interval (`Budget::pace`). Linux's fq and TCP's internal pacing give the
same credit for timer drift. An idle group saves up no more than half a
claim.

### An idle session's probes are application-limited

Traces of the real-path runs showed every session leaving Startup before
its first frame. A connected session sends one small liveness probe a
second. Their ACKs were ordinary rate samples, three of them without
growth ended Startup, and three seconds after the handshake the
controller cruised on a bandwidth of 0.5 MB/s. When load arrived twelve
seconds later it met a pacing rate of 2–3 Mbit/s and a window of 6 kB,
and climbed from there in the steps of bandwidth probing.

- A loaded direction lost 5–9% of its first 10 s point.
- A 16 Mbit/s flow of 44-segment trains in the other direction lost
  42–95% of its first point in five runs, and half or more of the
  second in two of them: each train lasts under 100 ms, too short for a
  probing phase to raise the estimate.
- Twelve lanes on four workers never climbed. Their requests expired
  waiting for pacing time, so nothing was sent in the phases that could
  have raised the rate. This was the collapse the entry above ends on.

The controller already refused to end Startup on MTU probes. A probe or
other control datagram claimed while no worker holds unsent data now
marks the application-limited bubble, as new data does, so its sample
cannot end Startup or lower the bandwidth estimate.

### What they change

Relay bed, 7.5 ms round trip, sixteen QinQ flows, 20 s points; "scan" is
the first change alone, "all" the three together:

| Workers, loss | Offered each way, Gbit/s | Old: delivered, missing | New: delivered, missing | Old CPU per daemon | New CPU per daemon |
| --- | --- | --- | --- | --- | --- |
| 2, none ([results](../../benches/loss-scan-pacing-two-workers-nov26.json)) | 3 | 2.96, 0.0–0.2% | scan 2.95–2.96, 0.2–0.4%; with pacing 2.96, 0.0–0.2% | 116–125% | 92–103% |
| 4, 0.1% ([results](../../benches/loss-scan-four-workers-0.1pct-nov25.json)) | 5.5 | 5.32–5.37, 1.1–2.0% | scan 5.35–5.37, 1.1–1.4% | 269–283% | 247–252% |
| | 7 | 5.59–6.12, 11–19% | scan 6.39–6.73, 2.5–7.6% | 321–330% | 301–307% |
| 2, 1% ([results](../../benches/loss-scan-two-workers-1pct-nov26.json)) | 2 | 1.83–1.97, 0.4–7.6% | scan 1.94–1.97, 0.3–1.6% | 97–106% | 86–95% |
| 4, 1% ([results](../../benches/sender-changes-relay-1pct-nov26.json)) | 3 | 2.94–2.96, 0.1–0.9% | all 2.92–2.96, 0.1–1.6% | 169–192% | 145–165% |
| | 4 | 3.92–3.95, 0.0–0.7% | all 3.90–3.95, 0.1–1.2% | 228–247% | 204–216% |

Delivery is the same within the bed's noise and the daemons use 6–20%
less CPU; at 7 offered and 0.1% loss the freed turns deliver 0.6 Gbit/s
more each way. With two workers at 3 offered the scan alone drops
273–432 frames at the senders' queues in a point where the old build
drops 35–268, and the pacing credit brings that to 52–233. In five
earlier four-worker rounds at 1% loss and 3 offered the scan alone read
0.3–1.6% missing left to right against the old build's 0.1–0.3%, and
0.0–4.6% against 0.0–3.2% the other way
([first](../../benches/loss-scan-four-workers-1pct-ramp-nov26.json),
[second](../../benches/loss-scan-four-workers-1pct-nov26.json)); three rounds
of the scan against the scan with pacing read 0.0–1.3% and 0.2–1.2%
([results](../../benches/loss-scan-pacing-four-workers-1pct-nov26.json)), and
the row above, with all three, shows no such gap. On loopback, where no
pass was ever long, old and new are the same: four workers deliver
2.97 Gbit/s each way at 3 offered with nothing missing at 110–113% per
daemon ([results](../../benches/sender-changes-loopback-nov26.json)).

Real path, four workers, 10 s points:

| Run | Old | New |
| --- | --- | --- |
| Both ways at 3 and 4 offered, two rounds ([scan](../../benches/real-path-loss-scan-ab-nov26.json)): left to right | 2.85–2.86, 3.78–3.79 | scan 2.74–2.86, 3.62–3.78 |
| Same, daemon CPU left and right at 4 offered | 223–228%, 192–207% | scan 209–213%, 175–177% |
| Right to left alone at 3 offered, three rounds ([scan](../../benches/real-path-loss-scan-lossy-direction-nov26.json)) | 1.56–1.69, sender 98–105% | scan 1.57–1.72, sender 80–96% |
| Left to right alone at 6 offered, two rounds ([pacing](../../benches/real-path-pacing-credit-one-way-nov26.json)) | scan 4.71–5.04, 11–18% missing | with pacing 5.36–5.41, 6% missing |
| Left to right alone, first point of a session at 5 offered ([startup](../../benches/real-path-startup-fix-nov26.json)) | 4.38–4.57, 4.6–8.6% missing | all 4.78, 0.1% missing |
| The 16 Mbit/s flow the other way in that point | 42–95% missing | all 0.0% missing |
| Twelve lanes, right to left alone at 3 and 4 offered ([first](../../benches/real-path-twelve-lanes-nov26.json), [second](../../benches/real-path-twelve-lanes-both-nov26.json)) | 0.00–0.01 in two runs of three | all 1.69–1.75, 1.76–1.79 |
| Twelve lanes, left to right alone at 3 and 4 offered (the second file) | not run | all 2.87, 3.83 |
| Both ways, all three against old, two rounds ([results](../../benches/real-path-sender-changes-nov26.json)): left to right at 3, a session's first point | 2.63–2.70, 4.8–7.9% missing | all 2.86, 0.0% missing |
| Same, at 4 offered | 3.74–3.77, 0.0–0.2% missing | all 3.50–3.71, 0.6–7.7% missing |
| Same, at 5 offered | 3.52–4.32, 8.5–25.5% missing | all 4.51–4.66, 0.8–4.0% missing |
| Same, right to left at 3, 4 and 5 offered | 1.36–1.45, 1.40–1.54, 0.89–1.16 | all 1.53, 1.37–1.51, 1.29–1.33 |

With the pacing credit and both directions loaded, two rounds read the
same as the scan alone within that day's noise
([results](../../benches/real-path-pacing-credit-both-ways-nov26.json)). After
the third change a trace shows both controllers still in Startup when
the first point begins, twelve seconds after the handshake.

One thing these runs show and do not fix: on the relay bed's 1% path a
new session's first point sometimes loses several percent while Startup
ends on random loss below the offered rate (5.2% in one of two rounds
here, and 39% in one earlier run of the old build). That ramp is listed
in roadmap-log.md.

## The real path with UDP hashed by ports, and where its CPU goes (November 26)

Later the same day the receiving machine's card was set to hash UDP by
ports as well as addresses. `836057a`, four workers, 10 s points.

| Right to left | Before | After |
| --- | --- | --- |
| Plain UDP at 3, 4, 5 offered ([runs](../../benches/real-path-plain-udp-nov26.txt)) | 2.33, 2.67, 2.75 | 2.97, 3.85, 4.32 with 1.0%, 3.8%, 13.6% lost |
| Daemon alone at 3, 4, 5 offered ([four and twelve lanes](../../benches/real-path-port-hash-right-to-left-nov26.json), [again](../../benches/real-path-port-hash-loss-threshold-nov26.json)) | 1.93 | 2.53–2.73, 2.83–2.93, 2.67–2.74 |
| Daemon with both directions loaded, at 3 offered ([results](../../benches/real-path-port-hash-both-ways-nov26.json)) | 1.36–1.58 | 2.20–2.42 |

The three data lanes now arrive on three cores of the receiving machine.
Plain UDP's sixteen flows lose alike, 0.7–1.3% each at 3 offered and
2.6–5.7% at 4, so what remains in this direction is the path: it carries
about 4.3 Gbit/s of plain UDP at best, and the daemon's controller stops
where a round's loss passes 2%. Twelve lanes deliver the same as four
(2.49, 2.98, 2.55), and so does `loss_threshold_permille = 100` (2.75,
2.72, 3.10). With both directions loaded the other direction delivers
4.11–4.58 at 5 offered, and this one falls to 1.3 there while the left
daemon, at 220–246% with receive sockets overflowing, sends and receives
at once.

**Where the CPU goes.** A profile build with one direction at 4 offered
(3.83 delivered) and thread CPU times from the same run:

| | Sender | Receiver |
| --- | --- | --- |
| Daemon CPU | 175% | 120% |
| Per delivered Gbit/s | 46% of a core | 31% of a core |
| Kernel share of the workers' CPU time | 81% | 71% |
| Busy cycles per datagram | 9,470 | 6,140 |
| of them in `sendmmsg` | 6,950 | |
| sending ACKs | | 280 |
| in the socket read | | 2,450 |
| in the TAP write | | 2,140 |
| in the TAP read | 590 | |
| admission and the reassembly copy | | 800 |
| everything else | 1,930 | 470 |

Three quarters of what the two daemons spend is kernel time in four
system calls, a datagram at a time: neither host's card segments UDP for
the sender or coalesces it for the receiver. The daemon does not inflate
that. The load tool alone, sending plain 44-segment UDP trains from the
same hosts, spends 3.6 µs of CPU a datagram on the left host and 2.4 on
the right, and the daemon's `sendmmsg` costs 3.5 µs and 2.1 µs a
datagram there. Receiving plain UDP costs the load tool 2.1–2.6 µs a
datagram.

So on these hosts 5 Gbit/s each way is 430,000 datagrams a second each
way through that kernel path, about two and a half cores before the
daemon's own work, and a box with four slow cores cannot do it this way.
What decides it on a target box is its card: one that segments UDP on
transmit and coalesces it on receive turns each of those per-datagram
costs into a per-train cost, as loopback and the relay bed already do
here (1,490 cycles a datagram in `sendmmsg` on loopback against 6,950).
The daemon's own share, about 1,900 cycles a datagram to send and 1,300
to receive on this path, is what the entries below this one keep
cutting.

The same build on the relay bed shows what a path with segmentation and
coalescing costs. Two workers at 2 Gbit/s each way over 7.5 ms use
69–70% of a core per daemon, 17.6% of a core for each Gbit/s carried in
or out, where the real-path hosts need 46% to send one and 31% to
receive it. One datagram out and one in cost 7,020 busy cycles
([breakdown](../../benches/cycle-breakdown-nov26.txt),
[results](../../benches/sender-spots-relay-nov26.json)):

| Where | Cycles | |
| --- | --- | --- |
| `sendmmsg` | 1,554 | a datagram of a 35-datagram call |
| TAP writes | 1,756 | this bed's inner stack up to the load tool's socket |
| Socket read | 761 | coalesced |
| TAP reads | 749 | |
| ACK and control sends | 184 | |
| Planning and packing frames | 470 | the daemon's own code from here down |
| Receive admission and the reassembly copy | 577 | |
| Recovery staging | 271 | applying an ACK's pieces to frames sent 7.5 ms ago |
| The rest of the sender's ACK and controller work | 220 | |
| Waits, wakes, queues, timers and TAP input expansion | 480 | |

The four kinds of system call hold 5,000 of the 7,020 here as well. That
is 3,510 cycles a frame event against the 2,200–3,150 of design section
13.1, and the daemon's own code is about 1,000 of them. Recovery staging
is its largest piece that a path's delay inflates. At these costs 5 Gbit/s each
way is 1.8 fast cores a box on a path like the relay bed's and 3.9 on
one like the real hosts', so on a box of four slow cores the card's UDP
offloads decide whether the gate is in reach, more than anything left in
the daemon.

## Daemons behind sub-interfaces and a routing container (November 26)

A target box may put the daemon behind a VLAN or macvlan sub-interface of
its card, or in a container that a second, routing container reaches
through a macvlan pair in bridge mode. Its card may also be one whose
driver cannot segment UDP on transmit: `mlx4` in Linux 6.8 offers
checksums and TCP segmentation only, hashes UDP by ports by default, and
leaves receive coalescing to the kernel's GRO. On such a box the send
side segments in software at the card, and the receive side depends on
where the kernel can see the daemon's socket.

`benches/tap_transport.sh` gained `OUTER_SUBIF` for these shapes,
`OUTER_GRO_FWD` for the card's `rx-udp-gro-forwarding` switch, and
`OUTER_WIRE`, which makes datagrams cross the bed's links one by one. The
relay bed had been handing trains over whole, which no card does, and
that hid everything below. Profile build of `836057a`, two workers,
7.5 ms, 2 Gbit/s each way, all delivered
([numbers](../../benches/subif-receive-cost-nov26.txt)):

| The daemon's sockets are | Daemon CPU, left and right | Busiest worker | Cycles a datagram in the socket read | in `sendmmsg` |
| --- | --- | --- | --- | --- |
| on the link itself | 72%, 67% | 44% | 1,105 | 1,542 |
| on a VLAN device in the link's namespace | 73%, 68% | 44% | 1,103 | 1,570 |
| on a macvlan child in a namespace of its own | 97%, 93% | 67–68% | 2,867 | 1,542 |
| the same with `rx-udp-gro-forwarding` on the link | 70%, 68% | 43–44% | 1,103 | 1,557 |
| behind a routing namespace and a macvlan pair in bridge mode | 102%, 99% | 72–73% | 3,030 | 1,627 |
| the same with `rx-udp-gro-forwarding` on the link | 72%, 66% | 43–44% | 1,102 | 1,647 |

- **A daemon in another namespace receives every datagram singly unless
  the card forwards coalesced UDP.** The kernel coalesces for a socket it
  finds in the card's namespace; what it forwards stays single unless
  `rx-udp-gro-forwarding` is on. Without the switch the socket read costs
  2.6–2.8 times as much and the daemon 35–50% more CPU; with it both
  shapes cost what the link itself costs.
- **A VLAN device in the card's namespace costs nothing.**
- **Sending through the extra hops costs 1–7%**, because a train crosses
  the sub-interface, the route and the macvlan pair as one packet and is
  segmented once, at the link.

These are the daemon's cycles only. The kernel's work to receive, route
and deliver runs on the relay's cores on this bed. On a box it runs on
the box's own cores, once a datagram without the switch and once a train
with it, so the switch matters more there than these rows show. What a
card without UDP segmentation costs to send is not measured here either:
it needs the box.

## The real path with coalesced UDP forwarded by the cards (November 26)

Both real-path hosts are containers on macvlan, the second shape above,
and their machines' cards were then set to `rx-udp-gro-forwarding`.
Same builds as the entries above, four workers, 10 s points
([both ways](../../benches/real-path-gro-forwarding-both-ways-nov26.json),
[one way](../../benches/real-path-gro-forwarding-left-to-right-nov26.json),
[cycles](../../benches/cycle-breakdown-nov26.txt)).

| | Before | After |
| --- | --- | --- |
| Plain UDP, datagrams in a received message, left host and right host | 1, 1 | 13.8, 3.8 |
| Daemon socket read, cycles a datagram, left and right, 2 each way | 2,548, 3,077 | 1,466, 2,396 |
| Daemon CPU left and right, 2 each way | 155%, 139% | 135%, 124% |
| Receiving daemon's CPU for each Gbit/s, left host | 30% | 22.5% |
| Receiving daemon's CPU for each Gbit/s, right host | 31% | 28–29% |
| Both ways at 4 offered: delivered left to right, right to left | 3.49–3.78, 1.92–2.37 | 3.67–3.72, 2.26–2.59 |
| Both ways at 5 offered | 4.11–4.58, 1.29–1.35 | 3.97–4.09, 1.84–1.98 |
| Left daemon's receive-socket overflows at 5 offered | 88–886 | 0 |
| Left to right alone at 6 and 7 offered | 5.36–5.49, not run | 5.26, 5.99 |

Coalescing now reaches both daemons, and the left host gains most:
its socket read costs 1,466 cycles a datagram where it cost 2,548 (959
when it only receives), and its sockets no longer overflow while it
sends 4 Gbit/s and receives 2. Four workers carry 5.99 Gbit/s one way at
7 offered.

The trains are short, though. Senders emit 44 datagrams at a time and a
received message holds 13.8 on one host and 3.8 on the other, where the
relay bed's rows above assume whole trains. The kernel coalesces what one
poll of the card's queue finds, and a fast core empties the queue after a
few packets. The cards' `gro_flush_timeout` and `napi_defer_hard_irqs`
settings let a poll wait for more; they are not measured here.

Sending is now the larger part by far: 46% of a core for each Gbit/s on
the left host, 3.5 µs a datagram in `sendmmsg`, against 22.5% to receive
one.

Those two settings were then made on both cards
([both ways](../../benches/real-path-napi-defer-both-ways-nov26.json),
[one way](../../benches/real-path-napi-defer-left-to-right-nov26.json)):

| | Forwarding alone | With the poll settings |
| --- | --- | --- |
| Plain UDP, datagrams in a received message, left host and right host | 13.8, 3.8 | 32.4, 33.7 |
| Receiving daemon, right host, 3.83 Gbit/s: CPU | 110% | 59% |
| its socket read, cycles a datagram | 2,408 | 799 |
| Receiving daemon's CPU for each Gbit/s, right host and left host | 28–29%, 22.5% | 15%, 19% |
| Left to right alone at 5, 6, 7 offered | 4.78, 5.26, 5.99 | 4.79, 5.59, 5.61 |
| its receiver's CPU | 137%, 150%, 166% | 74%, 84%, 85% |
| Both ways at 4 offered: delivered left to right, right to left | 3.67–3.72, 2.26–2.59 | 3.39–3.62, 2.10–2.55 |
| Daemon CPU left and right at 4 offered | 223–228%, 196–203% | 214–218%, 166–174% |
| Idle round trip | 7.6–9.2 ms | 8.5–9.5 ms |

Received trains are now three quarters of what was sent, and receiving
costs half of what it did: 15–19% of a core for each Gbit/s, close to
the relay bed's figure. The price is 0.6–0.9 ms on a quiet path's round
trip, the two waits of a lone datagram and its reply.

Delivery with both directions loaded does not rise, because the sender
decides it. With receiving at 15%, sending at 46% of a core for each
Gbit/s is three quarters of what a Gbit/s costs end to end on these
hosts, and all but a fifth of that is the kernel segmenting and
transmitting each datagram at a card that cannot segment UDP itself.

**The target's card family.** The right host's card uses the `mlx4`
driver, as one target box does, so its rows are that card's on fast
cores. One direction at 2 Gbit/s offered, 1.91 delivered, the rest of the
path idle (profile build; [cycles](../../benches/cycle-breakdown-nov26.txt)):

| | Sending from the `mlx4` host | Sending from the other host |
| --- | --- | --- |
| Sending daemon's CPU for each Gbit/s | 39% | 49% |
| its busy cycles a datagram | 9,200 | 9,970 |
| of them in `sendmmsg` | 5,560, or 2.2 µs | 7,230, or 3.6 µs |
| Receiving daemon's CPU for each Gbit/s (the opposite host) | 20% | 18% |

Plain UDP from the `mlx4` host costs the load tool 2.19, 2.12 and 2.55 µs
a datagram in trains of 44, 12 and 4. So the stack above the card costs
about 2.6 µs a train, which trains of twelve or more already spread
thin, and the kernel's work at the card costs about 2 µs a datagram
whatever the train. The daemon's `sendmmsg` is at that floor.

A box with this card therefore spends about 55% of a fast core on each
Gbit/s it carries each way, 39% to send it and 15–18% to receive it with
coalescing set up as above: 5 Gbit/s each way is 2.8 fast cores, 1.1 of
them inside `sendmmsg`. How that scales to four slow cores is not
measured.

One new session's first point lost 31% of its frames at 3 offered in
these runs and another 6–8% at 2, where four others lost 0–2%. First
points lost up to 6% before the settings too, so this is the open ramp
item of the entry above, but its worst case is now worse.

## A kernel L2TPv3 pseudowire with IPv6 fragmentation on the same path (November 26)

The plain alternative to the daemon is a static L2TPv3 Ethernet
pseudowire in the kernel: each frame gets a tunnel header, and a
1570-byte result leaves as two IPv6 fragments for the far kernel to
reassemble. `benches/pair_side.sh` gained `KERNEL_TUNNEL=l2tp` for it
(`L2TP_ENCAP=ip` or `udp`). Same hosts and settings as the entry above,
sixteen QinQ flows, both directions loaded alike, 10 s points, one round
([all rows](../../benches/real-path-l2tp-comparison-nov26.txt),
[daemon, single frames](../../benches/real-path-l2tp-comparison-unquic-frames-nov26.json),
[daemon, trains](../../benches/real-path-l2tp-comparison-unquic-gso-nov26.json)).

The tunnel device takes no segmentation offload, so the load tool has to
send it frames one by one, where the daemon's TAP takes 44-segment
trains. The daemon is measured both ways. Delivered Gbit/s, left to
right and right to left:

| Offered each way | Pseudowire over IPv6 | Pseudowire over UDP | Daemon, single frames | Daemon, trains |
| --- | --- | --- | --- | --- |
| 0.5 | 0.50, 0.50 | 0.50, 0.50 | 0.50, 0.50 | 0.50, 0.50 |
| 1 | 0.98, 0.37 | 0.98, 0.78 | 1.00, 1.00 | 1.00, 1.00 |
| 2 | 1.51, 0.00 | 1.51, 0.00 | 1.86, 1.99 | 2.00, 1.96 |
| 3 | 1.60, 0.00 | 1.60, 0.00 | 1.79, 2.37 | 3.00, 2.91 |

CPU that these hosts let a container see, left host and right host, as
a share of one core: the load processes, and the daemon's workers where
there is a daemon.

| Offered each way | Pseudowire over IPv6 | Daemon, single frames | Daemon, trains |
| --- | --- | --- | --- |
| 0.5 | 108%, 73% | 191%, 126% | 52%, 44% |
| 1 | 167%, 118% | 321%, 227% | 89%, 75% |
| 2 | | 413%, 318% | 154%, 135% |
| 3 | | | 219%, 194% |

**The pseudowire stops at a fraction of the daemon's rate, and one
direction collapses.** Left to right its four sending processes cannot
offer more than 1.5–1.6 Gbit/s: the tunnel's transmit work runs in their
system calls and costs 14 µs of CPU a frame on the left host and 8–9 µs
on the right, for two packets a frame through the same per-packet path
the entries above measure. Right to left it delivers everything at 0.5
offered, 37% over IPv6 and 78% over UDP at 1, and nothing at 2 or 3.

**The collapse is reassembly.** Both fragments of a frame have no ports,
so the receiving card puts all of them on one queue and one core. At 1
offered, 170,000 packets a second, 2.9% of the fragments are lost before
the left host's IPv6 layer, and nearly two thirds of the frames: a
fragment whose partner is lost waits 60 s in a 4 MiB reassembly store,
and a thousand or two of those fill it. At 2 offered the
left host receives 2.5 million fragments in the point and reassembles
one packet. Those are the kernel's default limits. The other direction
loses nothing below its senders' limit, so it never shows this, and the
daemon on the same path at 3 offered delivers 2.91 in the direction that
collapses.

**CPU.** For single frames the daemon costs more CPU that a container
can see than the pseudowire does, 1.7–1.9 times at 0.5 and 1 offered,
and is CPU-bound near 1.8–2.4 Gbit/s each way: it reads and writes each
frame through the TAP and fragments it itself. That comparison leaves
out the pseudowire's receive half, which is softirq on the hosts'
machines and in no number here. With the trains a TAP accepts and the
pseudowire's device does not, the daemon carries the same traffic for
half to two thirds of the pseudowire's visible CPU and goes on to
3 Gbit/s each way.

## TCP through the tunnel across the real path (November 26)

`benches/pair_side.sh` gained `IPERF_PROTOCOL=tcp`: iperf3 through the
tunnel, the same number of streams each way at once, no rate limit. Same
hosts, settings and build as the entries above, 10 s runs, one round; the
daemon's rows are the second run on a session, after its start
([all rows](../../benches/real-path-tcp-nov26.txt)). Received Gbit/s, left to
right and right to left:

| Streams each way | Through the daemon | Daemon CPU, left and right | Direct, no tunnel | Through the L2TPv3 pseudowire |
| --- | --- | --- | --- | --- |
| 1 | 2.28, 2.38 | 152%, 134% | 2.96, 0.40 | 1.65, 0.12 |
| 4 | 2.75, 3.02 | 219%, 179% | 3.37, 1.60 | 1.86, 0.01 |
| 16 | 2.52, 3.06 | 240%, 204% | 2.48, 2.42 | 1.38, 0.04 |

- **One TCP stream gets 2.3–2.4 Gbit/s each way through the daemon.**
  TCP's segmentation offload feeds the TAP whole trains and the far TAP
  hands the receiver whole trains back, so one flow is no longer held
  near 1 Gbit/s as a flow of single frames is.
- **Right to left the tunnel carries more TCP than the path does
  directly.** That direction loses datagrams, and a direct stream backs
  off to 0.40 Gbit/s and four to 1.60. Through the daemon the same
  streams see a path whose losses are repaired, and get 2.38 and 3.02.
  Left to right, where the path loses little, one direct stream is ahead
  at 2.96 against 2.28.
- **Both directions together, the daemon carries 4.7 Gbit/s of TCP in two
  streams and 5.6–5.8 in eight or thirty-two**, for 1.3 to 2.4 cores a
  daemon; the direct rows total 3.4, 5.0 and 4.9.
- **The pseudowire carries 1.4–1.9 Gbit/s one way and next to nothing
  the other**, for the reasons of the entry above: TCP backs off but
  cannot get its fragments past the full reassembly store.
- Sixteen streams each way retransmit ten to twenty times as much through
  the daemon as four do (13,858–26,557 against 756–997 left to right)
  for no more delivery. That is unexamined.

The direct rows were taken a few minutes after the tunnel's and their
iperf3 processes were not pinned.

## Larger worker turns for single frames (November 27, landed)

Frames that reach the TAP one at a time cost the daemon several times what
the same bytes cost in a train. On the relay bed (two workers, 7.5 ms round
trip, 0.5 Gbit/s each way) a `profile` build spends 32,800 cycles per frame
carried each way, against 8,900 for 44-segment trains. The cycles are
kernel calls made for very few frames each: a TAP write costs 9,416 cycles
a call, and 98% of the time to flush frames to the TAP is that call; a TAP
read pass costs 26,299 cycles for about four frames and four empty reads;
a `sendmmsg` costs about 21,000 cycles for five datagrams. A worker turns
for about every four frames whatever the rate, because each arrival wakes
it. `daemon.tx_hold_us` does not change that: it holds a lane's tail, and
the worker still wakes for every arrival.

`daemon.turn_hold_us`, 200 by default, makes the turns fewer and larger. A
turn that drained its sockets and its TAP queue, took in less than sixteen
full frames' worth of input and ends with nothing pending sleeps until that
long after its start, or until its next deadline if that is sooner, and
only then polls. A turn that took in nothing, a turn with work pending and
a turn whose read came back full behave as before.

Relay bed, two workers, single frames, no loss, one round
([rows](../../benches/turn-hold-single-frames-nov27.json)); daemon CPU on the left
and right side as a share of one core, and the median one-way delay:

| Hold | 0.5 Gbit/s each way | 1 Gbit/s each way | Median delay at 0.5, 1 |
| --- | --- | --- | --- |
| off | 82%, 76% | 144%, 139% | 3.87 ms, 3.87 ms |
| 100 µs | 80%, 74% | 125%, 115% | 3.97–4.00 ms |
| 200 µs | 67%, 61% | 109%, 102% | 4.06–4.13 ms |
| 300 µs | 62%, 58% | 107%, 99% | 4.16–4.26 ms |

Delivery and loss do not change. With 1% loss on the same bed, 0.5 Gbit/s
each way, four rounds of two points
([rows](../../benches/turn-hold-lossy-single-frames-nov27.json)), 200 µs takes the
daemons from 76–80% and 73–76% of a core to 66–69% and 63–65%, and loses
0.21% of frames at the mean against 0.59% without it; single points range
from 0.0% to 0.8% with the hold and from 0.1% to 1.7% without, so the hold
loses no more. With 44-segment trains at 1 and 2 Gbit/s each way, two
rounds, CPU is the same to within three points of a core, with and without
1% loss. Without loss the hold's arm misses 0.2–0.3% of frames at 2 Gbit/s
against 0.1–0.2%; at 1% loss both arms range from 0.1% to 1.9%.

**A first form of the hold was wrong.** It judged a turn by the bytes it
read alone. A socket read takes at most eight datagram units a turn, so a
worker whose read came back full, with more queued behind it, still slept,
and under the hold it could receive only eight units every 200 µs. On the
relay bed, where the rows above were taken with that form, a unit is a
whole train and nothing showed. Across the real path
(four workers, the settings of the entries above;
[rows](../../benches/turn-hold-real-path-nov27.txt)) at 1.5 and 2 Gbit/s of
single frames each way, 5 of 16 points with that form lost 6–22% of their
frames, against none above 2.1% in 10 points without the hold. A read that
comes back full now counts the turn as large, on the sockets and on the TAP.

The hold as landed, across the real path, single frames, off and on in the
same batches, daemon CPU on the left and right host:

| Offered each way | off | 200 µs | Points with more than 2.1% of frames missing, off and 200 µs |
| --- | --- | --- | --- |
| 0.5 | 130–140%, 97–99% | 108–114%, 84–91% | 1 of 2, 0 of 2 |
| 1 | 206–210%, 145–164% | 156–164%, 123–127% | 1 of 2, 0 of 2 |
| 1.5 | 237–279%, 206–225% | 185–201%, 149–157% | 2 of 8, 0 of 8 |
| 2 | 227–280%, 204–256% | 208–236%, 180–199% | 2 of 8, 4 of 8 |

The hold costs 15–30% less CPU at every rate, and 44-segment trains at
1 Gbit/s each way cost the same with it and without (66–71% and 48–59%
against 66% and 54–55%). On the relay bed with every datagram separate on
the wire ([rows](../../benches/turn-hold-fixed-local-nov27.json)) it takes 1 Gbit/s
each way from 145–148% and 137–138% of a core to 109–111% and 103–105%.

Trains at 3 Gbit/s offered each way, above what the right-to-left
direction carries, deliver 4.91–5.71 Gbit/s in total with the hold and
5.14–5.75 without in six rounds: 4% less at the mean, inside the spread
between rounds. TCP through the tunnel, four iperf3 streams each way, six
runs ([rows](../../benches/turn-hold-tcp-nov27.txt)), gets 2.5–3.3 Gbit/s left to
right and 2.6–3.5 right to left with the hold, and 1.9–4.1 and 1.8–3.8
without; the totals average 6.0 and 5.8.

**What is left is the kernel's.** A `profile` build on the relay bed with
the hold on ([rows](../../benches/turn-hold-profile-nov27.txt)) spends 41–43% of
its busy cycles writing frames to the TAP, 25–26% reading them from it,
14–18% packing and sending datagrams, 6% reading its sockets and 1–2%
polling. That is over nine tenths in phases that are one kernel call after
another. Reassembly, the sender's accounting and control take under a tenth
together. (Sampled later the same day, the kernel has 77% of that daemon's
CPU time and the daemon's own code 23%: the phases above include the
daemon's work around each call.
[Entry](#where-a-daemons-cpu-time-goes-sampled-november-27).) A `sendmmsg` call now carries 7.9 datagrams where it carried 4.9,
at 2,800 cycles a datagram where each cost 3,700. Going further means fewer
kernel entries per frame at the TAP, and for frames that arrive and leave
one at a time on sixteen flows the daemon has no more of them to merge.

**The missing frames in the last column are not the hold's.** They come in
both arms, at 0.5 Gbit/s as at 2, and with trains at 1 Gbit/s where the
busiest worker is 20% busy: 6 of 20 points without the hold, 4 of 20 with
it. Most are one stall of about a second in both directions at once, and
that stall is an outage of the path, as the end of this entry shows. A
trace of one shows both senders' bytes in flight rising from about 2 MB to
their windows (5.5 and 4.8 MB) within 40 ms, because acknowledgements thin
out on both sides at the same instant; then each side applies almost no
acknowledgement for hundreds of milliseconds, with round-trip samples of
150–390 ms when one arrives, while its workers stay awake and blocked on the
window. Thousands of frames expire after they were sent and no loss is
declared. The daemons' counters show where the frames went: every byte
either side sent in that point reached the other side's sockets, bar
0.1–0.4% right to left, and each daemon read 7% fewer frames from its TAP
than in a clean point. The frames were dropped at the TAP's queue while the
senders could not send.

**The stall is the path's.** The `trace` feature now records each ACK
datagram sent, each ACK record read and each sleep of a millisecond or
more, and a traced stall shows the right side sending ACK datagrams that
the left side never reads (82 in one 100 ms stretch, none read), while
ACKs the other way arrive. In clean points neither direction loses a byte;
in the stalled point the right-to-left direction lost 2.0 MB. Then plain
UDP, no daemon, 1 Gbit/s right to left in sixteen flows for 300 s
([rows](../../benches/real-path-plain-udp-outage-nov27.txt)): 0.367% lost, and
every flow lost the same 5,841–6,000 of its 1.61 million datagrams, 1.1 s
of traffic, with nothing reordered and no socket overflow. A 60 s run
twelve minutes earlier lost nothing. So that direction of the path, or the
receiving host below the socket, drops everything for about a second now
and then. Both senders' windows fill because one direction's data and the
other direction's acknowledgements are gone, and the daemon resumes within
tens of milliseconds of the path's return. The relay bed has no such
outage, which is why it never showed one.

A second run showed two receivers losing the same instants. The same sender
sent 0.5 Gbit/s to each of two addresses on the receiving machine for 600 s:
the endpoint, and a second container behind the same card. Every side
sampled its interface's packet counters ten times a second. The endpoint
lost 0.498% and the second container 0.500%. Both stopped receiving at the
same instants, for about 0.4 s each time (three such stretches coincide to
the tenth of a second), while the sender's rate never dipped, and neither
container's interface counted a dropped or missed packet. This entry first
concluded that the receiving machine lost them. That run could not tell the
receiving machine from anything before it, and the conclusion was wrong.

**It is the sending side's gateway, on a half-hour schedule.** Two more
runs sent 0.5 Gbit/s right to left, for 600 s and 900 s, while each
endpoint sent ICMPv6 echoes ten times a second: to its own default gateway
in both runs, and in the longer one also to the second hop on its side, to
the other side's gateway (its ninth hop of ten) and from the right endpoint
to the left one. The left endpoint also sampled its interface's byte
counter in the longer run, which met eleven events while it was read. In
each of the eleven:

- the left interface's byte rate fell from 500 Mbit/s to between 3 and 17;
- the right endpoint's echoes to its own gateway, which answers in 0.05 ms,
  came back 150–190 ms late, several together, twice about 0.4 s apart;
- the left endpoint's echoes to that same gateway, across the carrier's
  network, were late by 150–190 ms at the same instants;
- the left gateway answered every echo in its usual 2.1–2.6 ms, and so did
  the hop behind it, bar eight single echoes of 50–69 ms at other times;
- no echo was lost: 62,898 were answered in the longer run and 11,896 in
  the shorter.

So the right side's gateway stops answering and forwarding for about
0.17 s, twice, and then releases what it held. Ten echoes a second it holds
whole. Half a gigabit a second it cannot hold: each event cost every flow
about 0.04 s of its datagrams, 0.056% and 0.059% of the two runs, which had
eight and twelve events under load.

It needs no load, and it keeps a schedule. With both endpoints idle for
600 s the same echoes were late in eight events, and each of the eight fell
1800 s after one of the eight of the shorter loaded run, seven to within
0.2 s and one to 0.6 s. Counted from each half hour of the clock, the two
loaded runs and that idle one put 21 events at fixed seconds in the 1,530 s
of the half hour they covered. A fourth pass, echoes only, tested that: it
covered seven of those seconds one cycle after the longer loaded run, and
all seven events came, each within 0.5 s of its second, from both endpoints
at once ([rows](../../benches/real-path-plain-udp-outage-nov27.txt)). The left
side, its gateway and the receiving machine take no part in it. The left
gateway's own echoes were late once in three of the four passes, by up to
317 ms, at times that match none of the events. What the right gateway does
at those seconds only its own logs can say.

What the daemon loses in such a second is the traffic of that second: its
senders cannot send, and frames the TAP offers meanwhile are dropped at the
TAP's queue. No setting of the daemon changes that.

## What is left of a daemon's CPU (November 27)

Measurements taken to find anything more to cut: on the relay bed, whose
limits are as in the entries above, and across the real path where a
paragraph says so. One change came out of them, the default hold of 300 µs
in place of 200.

**A path's delay no longer costs the sender.** On November 20 a 7.5 ms
round trip took two workers at 2 Gbit/s each way from 65–67% of a core to
95%. The same offer on the current build
([rows](../../benches/delay-cost-nov27.txt)): 64–65% and 63% without delay,
65–67% and 62–64% with it. In the split of `service_sender`, applying ACKs
to the sent history costs 69 cycles per packet sent without delay and 74
with it, where it cost 130 and 585, and applying acknowledged pieces to
their frames 223 and 261, where it cost 220 and 520. The changes of
November 26 removed it, first among them the loss pass that stopped
visiting the whole flight after every ACK; the split was not retaken
between them. What a round trip still adds is 43 cycles a packet.

**Trains: four fifths of the busy cycles are kernel calls.** The same
profile, with or without delay: packing and sending datagrams 29%, writing
frames to the TAP 25%, reading sockets 11%, reading the TAP 10%, polling
3%. The daemon's own work is the rest: reassembly 8%, the sender's
accounting 7%, and control, notifications and queue handling 7%. No phase
of its own is as large as the smallest of the four kernel phases. Those
four phases also hold the daemon's work around each call, so the heading
overstates the kernel: sampled, it has 71% of a daemon's CPU time on
trains ([below](#where-a-daemons-cpu-time-goes-sampled-november-27)).

**Idle, a daemon costs nothing that can be measured.** A pair joined over
loopback, four workers each, one session, no traffic: 0.03% of a core, with
the main thread waking twenty times a second and the workers ten times or
fewer ([rows](../../benches/tap-cost-ring-writes-nov27.txt)).

**The one kernel entry per frame that is left is the TAP write. Batching
it through the ring saves 4–6% on the relay bed and costs 3–5% on the real
path, so it was not kept.** TAP reads go through a ring in batches and
datagrams leave in `sendmmsg` batches, but a frame that cannot be coalesced
with others of its flow is written with one `writev` call. On the profile
run of the entry above, 838,347 write calls delivered 848,411 frames.
`benches/tap_cost.rs` now times the same writes submitted through the
io_uring ring that already carries the reads
([rows](../../benches/tap-cost-ring-writes-nov27.txt)):

| Frames per submission | Plain `writev`, one call each | Through the ring |
| --- | --- | --- |
| 2 | 2.64–2.84 µs a frame | 2.52–2.56 |
| 4 | | 2.30–2.61 |
| 8 | | 2.11–2.15 |
| 64 | | 2.07–2.33 |

At eight frames a submission the ring saves about 0.6 µs a frame, a fifth
of the call, and at two nothing. Linking the requests, so that a failed
write stops those behind it, gives part of that back (2.32–2.74 µs at
eight).

A build that did this
([patch](../../benches/ring-writes-single-frames-rejected.patch)) wrote three or
more leading frames that each go out alone with one submission, unlinked,
and kept the plain call for one or two. Relay bed, two workers, 7.5 ms,
single frames, six rounds with the arms rotating, against the build before
it and against that build a second time as the noise reference
([rows](../../benches/ring-writes-single-frames-nov27.json)); CPU of the left and
right daemon as a share of one core:

| Offered each way | Before | Before, again | Ring writes |
| --- | --- | --- | --- |
| 0.5 Gbit/s | 63–64%, 59–61% | 63–65%, 57–60% | 59–61%, 56–58% |
| 1 Gbit/s | 104–107%, 98–102% | 103–107%, 95–100% | 99–102%, 94–96% |

That is 6% and 5% less on the left daemon and 4% on the right, with
delivery, loss and delay unchanged and trains costing the same
([rows](../../benches/ring-writes-trains-nov27.json)). At 1 Gbit/s the left
daemon made 390,109 write calls in a point where the build before made
1,405,047. With four workers on the same bed
([rows](../../benches/ring-writes-four-workers-nov27.json)) it saved 3% at
0.5 Gbit/s and nothing at 1 Gbit/s, and thresholds of four, six and eight
frames saved less
([two workers](../../benches/ring-writes-two-workers-thresholds-nov27.json)).

Across the real path, four workers, it cost CPU
([rows](../../benches/ring-writes-hold-300-real-path-nov27.txt)). CPU of the left
and right daemon in the points no stall touched; the first set has the
threshold of three, the second a threshold of four and a path that skips
itself when fewer frames are ready, with the build before measured twice:

| Offered each way | Before | Before, again | Ring writes |
| --- | --- | --- | --- |
| 1.5 Gbit/s, first set | 185–197%, 151–156% | | 196–203%, 149–157% |
| 2 Gbit/s, first set | 221–231%, 185–187% | | 224–242%, 186–195% |
| 1 Gbit/s, second set | 146–156%, 123–125% | 151–154%, 125–126% | 154–157%, 119–129% |
| 2 Gbit/s, second set | 214–235%, 184–189% | 228–239%, 187–193% | 233–251%, 183–191% |

The left daemon used 3–5% more in every row, and the right one between 1%
less and 3% more. The counters say why nothing is gained there. The cards on that
path coalesce received UDP, frames of one flow complete together, and the
daemon already writes them coalesced: in one 2 Gbit/s point 461,662 such
writes carried 1,513,209 of the 1,676,660 frames delivered. A tenth of the
frames go out alone, mostly one or two at a time between coalesced writes,
where a submission cannot beat a call and the look ahead for a run of
singles is paid for nothing. The real path is the deployment, so the plain
call stays.

**Half of all TAP read requests come back empty, which is 2% of a daemon on
single frames.** The ring reader sizes each batch at twice the frames the
last one found, so that a batch that comes back full is rare and the turn
knows the queue is drained. On the same run 1,696,516 requests returned
848,411 frames. The probe prices an empty request at 0.33–0.36 µs, half of
a read that returns a frame (0.68–0.69 µs), so the empties are 1.5% of a
core where the daemon uses 63%. Sizing closer does not recover it: the
frames per turn vary by about their square root, a batch sized at one and
a half times the last one comes back full in every eighth turn, and a full
batch costs an unheld turn. The estimate for that rule is 0.6% of the
daemon's CPU, and it was not built.

**More workers and lanes than the load needs cost a daemon up to two thirds
more CPU on single frames.** The same offers as above, the build before
ring writes, hold 200 µs
([two lanes](../../benches/lane-count-two-lanes-four-workers-nov27.json),
[three](../../benches/lane-count-three-lanes-four-workers-nov27.json),
[four](../../benches/ring-writes-four-workers-nov27.json), arm `base`); CPU of the
left and right daemon:

| Workers (`queue_count`) and `tx_lanes` | 0.5 Gbit/s each way | 1 Gbit/s each way |
| --- | --- | --- |
| 2 and 2 | 63–64%, 59–61% | 104–107%, 98–102% |
| 4 and 2 | 83–84%, 70–73% | 122%, 120–121% |
| 4 and 3 | 95–97%, 93–95% | 127–133%, 139–140% |
| 4 and 4 | 101–103%, 102–107% | 137–141%, 145–155% |

With `daemon.control_lane` one lane carries ACKs and control, so the rows
have one, one, two and three data lanes. 44-segment trains are less
sensitive and not indifferent: four and four cost 45–50% and 42–44% of a
core at 1 Gbit/s each way and 86–89% and 82–86% at 2
([rows](../../benches/lane-count-trains-four-workers-nov27.json)), where two and
two cost 35–36% and 33–34%, and 64–73% and 62–67%. For single frames the
frames are the same and so are
the TAP reads, which come in larger batches with four workers than with two
(9.9 frames a batch against 6.6). What grows is the sending: three data
lanes on three workers claimed credit 237,519 times in a point where one
lane claimed 127,515 times for the same 844,000 frames, so each claim
sends half as many datagrams. The daemon's defaults are one
queue and one lane; the counts are the operator's, and config-model.md now
says how to choose them. A daemon that used few lanes while its load is
light and more as it grows would get this by itself. That is not built:
flows are pinned to lanes while they are active, so it means moving active
flows between lanes under load, and a wrong move reorders them.

Across the real path that evening, four workers a daemon, one data lane
(`tx_lanes = 2`) against three (`tx_lanes = 4`) in the same batch, four
rounds ([rows](../../benches/ring-writes-hold-300-real-path-nov27.txt), arms `l2`
and `new`); CPU of the left and right daemon:

| Offered each way | One data lane | Three data lanes |
| --- | --- | --- |
| 0.5 Gbit/s | 83–85%, 62–64% | 100–104%, 73–83% |
| 1 Gbit/s | 125–130%, 100–105% | 143–146%, 114–128% |
| 2 Gbit/s | 207–216%, 175–188% in three rounds | 206–225%, 178–182% |
| Trains, 1 Gbit/s | 49–52%, 43–45% | 64–70%, 50–56% |
| Trains, 2 Gbit/s | 96–97%, 76–87% | 127–132%, 98–104% |

For single frames one lane takes 18% off at 0.5 Gbit/s and 12% at 1, and
it does not carry 2: there the daemons refused 9,000–67,000 frames a point
at admission in three rounds, and in the fourth they delivered 1.4 and
1.2 Gbit/s of the 2 offered. For trains (three rounds) it takes a quarter
off the left daemon and a sixth to a fifth off the right at both rates.
At 2 Gbit/s its one sending worker runs at 63–74% of a core and 0.4–2.6%
of the frames go missing right to left, where three lanes lose 0.0–1.2%.

So on this path a session should have no more lanes than its peak needs:
`tx_lanes = 2` carries 2 Gbit/s each way of trains for a quarter less CPU
than 4. A daemon that folded a light load onto one lane by itself would
gain the same, and would have to unfold, moving every active flow, before
the one lane fills. The final tree and the commit before it cost the same
on trains in this batch: 64–70% and 50–56% against 68–71% and 52–58% at
1 Gbit/s, 127–132% and 98–104% against 125–137% and 102–106% at 2.

**A longer hold keeps saving CPU, and past 300 µs it starts to cost
frames.** `daemon.turn_hold_us` from 200 to 1000 on single frames, relay
bed, two workers, 7.5 ms, no loss; 200 to 400 in four rounds and the rest
in two ([rows](../../benches/turn-hold-sweep-single-frames-nov27.json),
[more](../../benches/turn-hold-sweep-single-frames-more-nov27.json)). CPU of the
left and right daemon as a share of one core:

| Hold | 0.5 Gbit/s each way | 1 Gbit/s each way | Median delay | Missing at 1 Gbit/s |
| --- | --- | --- | --- | --- |
| 200 µs | 61–64%, 59–61% | 103–108%, 96–102% | 4.06 ms | 0.15–0.47% |
| 300 µs | 58–61%, 55–58% | 97–100%, 90–95% | 4.16 ms | 0.05–0.54% |
| 400 µs | 56–58%, 51–53% | 95–98%, 88–90% | 4.26 ms | 0.15–0.77% |
| 500 µs | 53–54%, 49–51% | 91–92%, 86% | 4.33–4.39 ms | 0.21–0.64% |
| 700 µs | 47–49%, 45–46% | 84–85%, 79–81% | 4.39–4.59 ms | 0.34–0.44% |
| 1000 µs | 45–47%, 44% | 81–82%, 77–78% | 4.65–4.92 ms | 0.44–0.91% |

Every 100 µs of hold adds about 0.1 ms to the median one-way delay. At
0.5 Gbit/s nothing more is lost at any setting (0.07–0.15%). At 1 Gbit/s
the frames that go missing are dropped at the sending side's TAP queue,
before the daemon reads them: 2,556–5,968 of 1.69 million at 200 µs,
3,496–10,884 at 500 and 7,542–15,187 at 1000.

With 1% loss on the same bed
([four rounds](../../benches/turn-hold-sweep-lossy-single-frames-nov27.json),
[six more at 1 Gbit/s](../../benches/turn-hold-sweep-lossy-1g-nov27.json)), 300 µs
uses 5% less CPU than 200 at 0.5 Gbit/s (62–64% and 58–61% against 64–68%
and 60–64%) and 3.5–7% less at 1 Gbit/s. In the six-round set, twelve
points an arm, it loses 0.34% and 0.70% of frames at the mean where 200
loses 0.48% and 0.74%. In the four-round set, at 1 Gbit/s, one point of
four at 300 lost 8.0% and 6.4%, where none at 200 lost more than 3.6%.
Without that point 300 loses 1.3% and 2.0% there against 1.9% and 2.0% at
200. 400 loses more with or without its own worst point (4.9% and 2.6%
with it, 2.8% and 3.0% without).

Across the real path, four workers, 200 against 300 µs on one build in the
same batches ([rows](../../benches/ring-writes-hold-300-real-path-nov27.txt), arms
`ring` and `ring300`); CPU of the left and right daemon and the share of
frames missing, without the two points the rows' header sets aside (one met
a gateway stall, and in one a new session's controller climbed slowly):

| Offered each way | 200 µs | 300 µs | Missing, 200 and 300 |
| --- | --- | --- | --- |
| 0.5 Gbit/s | 115%, 92–93% | 103–108%, 84–87% | 0.0–0.1%, 0.1% |
| 1 Gbit/s | 154–162%, 127–128% | 148–151%, 119% | 0.0%, 0.0% |
| 1.5 Gbit/s | 196–203%, 149–157% | 179–187%, 143–148% | 0.2–0.7%, 0.3–0.6% |
| 2 Gbit/s | 224–242%, 186–195% | 210–235%, 178–186% | 0.0–1.4%, 0.0–1.6% |

300 µs uses 4–8% less CPU at every rate and loses no more. **The default is
now 300.** It had been set to 200 that morning from one round, which showed
300 saving little more.

The build as landed against the build before it, six rounds, each started
only in seconds the gateway's schedule leaves clear (the last set of the
same rows): 144–148% and 116–124% of a core against 150–159% and 120–128%
at 1 Gbit/s each way, and 212–229% and 178–184% against 223–239% and
184–193% at 2. Every frame that went missing in those rounds was dropped at
a sending side's TAP queue before its daemon read it: the dropped share of
each queue equals the missing share of its direction in all 24 points. The
path lost nothing and the daemons expired nothing, except in two points of
the old build where both senders also expired 300 to 1,100 sent frames and
as many unsent ones, which is an outage of the path. At 1 Gbit/s both
builds drop 0.3% that way. At 2 Gbit/s, where the busiest worker of the
left daemon runs at 79–88% of its core, both drop more and unevenly:
0.4–6.9% and 0.0–8.7% with 300 µs against 0.1–2.0% and 0.0–4.3% with 200,
means of 2.3% and 3.5% against 1.0% and 1.6%. A daemon leaves frames in
its TAP queue while its sender's backlog is full or its reader is behind,
so these drops measure that time.

A second batch that evening, four rounds at three rates on the day's final
tree, with the hold at 300 and at 200 (the set after it in the rows; arms
`new` and `h2`):

| Offered each way | 300 µs | 200 µs | Missing, 300 and 200 |
| --- | --- | --- | --- |
| 0.5 Gbit/s | 100–104%, 73–83% | 111–118%, 83–86% | 0.0–0.1%, 0.0% |
| 1 Gbit/s | 143–146%, 114–128% | 159–172%, 120–134% | 0.0%, 0.0% |
| 2 Gbit/s | 206–225%, 178–182% | 225–233%, 189–195% | 0.5–2.9% and 0.0–1.2%, 0.5–2.8% and 0.1–1.2% |

CPU is from all four rounds. The missing column leaves out the points in
which a sender expired frames it had not sent, the mark of a path outage
or a slow session start: three of twelve at each setting, five of the six
a session's first point (the rows list them). 300 uses 5–12% less CPU at
every rate, and
at 2 Gbit/s the two lose alike here, so the first batch's difference was
the rounds'. The final tree against the commit before it, in the same
batch: 100–104% and 73–83% against 98–107% and 70–80% at 0.5 Gbit/s,
143–146% and 114–128% against 139–153% and 109–118% at 1, and 206–225% and
178–182% against 209–237% and 183–191% at 2.

**On four queues a longer hold saves a third at light load.** Relay bed,
four workers and four lanes a daemon, sixteen untagged flows of single
frames, three rounds with the arms rotating
([rows](../../benches/turn-hold-light-load-four-workers-nov27.txt)); CPU of the
left and right daemon:

| Offered each way | 300 µs | 1000 µs | Median one-way delay | Missing |
| --- | --- | --- | --- | --- |
| 0.25 Gbit/s | 67–68%, 64–65% | 44–45%, 39–40% | 4.2 ms, 4.9–5.0 ms | 0.00%, 0.00–0.05% |
| 0.5 Gbit/s | 90–92%, 90–92% | 62%, 58–59% | 4.2–4.3 ms, 5.0 ms | 0.00–0.24%, 0.01–0.29% |

A light load spread over four workers gives each of them one or two frames
a turn, so most of what a turn costs is the turn. `turn_hold_us` stays at
300 because every quiet tunnel would pay the 0.8 ms. A busy worker now
takes the longer hold by itself
([below](#a-longer-hold-while-a-worker-is-busy-november-27-landed)).

Trains at 1
and 2 Gbit/s each way cost and lose the same at 200, 300 and 400, with and
without loss ([rows](../../benches/turn-hold-sweep-trains-nov27.json),
[1% loss](../../benches/turn-hold-sweep-lossy-trains-nov27.json)).

## Where a daemon's CPU time goes, sampled (November 27)

The phase counts of the entry above time whole phases, and a phase that
makes a system call also holds the daemon's own work around it. To split
the two, `examples/stack_sample.rs` samples a running daemon without
`perf`, which the test host does not allow: a thousand times a second it
looks at each thread, leaves a sleeping one alone, stops a running one with
ptrace for an instant and records its program counter, or the system call
it is in. Each thread's samples are weighed by the CPU time the kernel
reports for it. `addr2line -i` names the user-code samples from a build
with line tables.

The left daemon on the relay bed, 7.5 ms round trip, no loss, sixteen QinQ
flows, ten seconds in the middle of a 20 s point
([samples](../../benches/stack-samples-nov27.txt)); shares of the daemon's CPU
time:

| | Single frames, two workers, 0.5 Gbit/s each way | Single frames, four workers, 1 Gbit/s | 44-segment trains, four workers, 2 Gbit/s |
| --- | --- | --- | --- |
| CPU time, share of one core | 60% | 124% | 84% |
| The daemon's own code | 22.9% | 29.5% | 28.9% |
| TAP writes (`writev`) | 41.2% | 29.5% | 28.3% |
| UDP sends (`sendmsg`, `sendto`) | 18.2% | 13.7% | 21.6% |
| TAP reads (`io_uring_enter`) | 10.2% | 17.4% | 8.6% |
| Socket reads (`recvmmsg`) | 1.7% | 1.9% | 6.9% |
| Sleeps and polls (`clock_nanosleep`, `epoll_pwait2`, `epoll_pwait`) | 5.7% | 6.8% | 4.2% |
| Waking other workers (`write` to an eventfd) | 0.2% | 1.1% | 1.5% |

Seven tenths to three quarters of a daemon's CPU time is inside the
kernel, under trains as under single frames. The earlier entry's "four
fifths" and "over nine tenths" counted the daemon's work inside the four
phases as the kernel's and were too high. The TAP write is the largest
item everywhere. On this bed it carries each frame through the inner
network stack to the receiving program's socket, and that is charged to
the daemon's thread: with two workers 805,393 calls wrote 845,000 frames
at about 6 µs a call.

The daemon's own quarter is spread thin. Its largest items in the three
runs: the worker loop itself 3.8–4.4%, copies 1.4–2.2% (frames into the
frame store, pieces into reassembly), record decoding and receive
admission 1.9% each under trains, checksums 0.5–1.7% and clearing arrays
before a call 0.8–1.2%. Nothing else passes 1.3%, and about forty
functions of the sender's accounting take 0.2–0.9% each. Two things the
first samples pointed at were changed:

- The TAP writer looks through the ready frames for more of the first
  frame's flow and hashed every frame it looked at with SipHash, which was
  2.6% of the CPU time with two workers. It now compares the flow keys
  themselves (`pack::FlowKey`), which takes 1.3%. The one hash a frame
  that chooses a lane on the sending side stays (0.4%).
- The checksum loop sums 16-bit pairs. Summing eight bytes a step took
  76 ns for a 1,480-byte frame, the same as the pairs, which the compiler
  already vectorizes. It was not kept.

A build with both against the build before, arms rotating
([rows](../../benches/flow-key-checksum-relay-nov27.txt)): 57–59% and 54–58% of a
core against 57–59% and 54–56% at 0.5 Gbit/s each way of single frames with
two workers, 95–99% and 91–95% against 97–102% and 93–95% at 1 Gbit/s,
124–126% and 129–134% against 123–126% and 131–135% with four workers at
1 Gbit/s, and 186–195% and 204–211% against 185–191% and 199–211% at 2.
Trains at 2 Gbit/s each way with four workers cost both daemons together
165–167% of a core against 161–166%; their path does not hash or compare
at all. The change is smaller than the rounds' spread. The comparison
stays because it is less work for the same result.

## Folding a light session onto one data lane (November 27, landed)

The entry on what is left found that lanes beyond what a load needs cost
CPU, and across the real path one data lane in place of three took 18% off
a daemon at 0.5 Gbit/s each way of single frames and a quarter off on
trains. `daemon.fold_lanes`, on by default, makes a session do that by
itself (design section 8): it starts with every data lane, closes those its
load does not need after five quiet seconds, and opens the next when the
worker of an open lane is busy seven tenths of its time, when a lane holds
a backlog, or when a frame expires on one. A lane that opens or closes
moves its own flows and no others.

Three things the first builds got wrong, each found on the relay bed:

- A lane counted as behind whenever a turn left 128 KiB unsent. Two trains
  read in one turn and paced out over the next looked like that, and a
  session carrying 1 Gbit/s of trains at a tenth of a core opened every
  lane. A lane now counts as behind when it has held 1 MiB, half its limit,
  for 5 ms on end.
- A session began on one lane. A cold start at 2 Gbit/s of single frames
  then lost 1.7% of its frames in one round of two where the unfolded
  daemon lost 0.4–0.9%. A new connection now has every lane until it has
  been quiet.
- CPU and backlog alone say nothing of loss. With 1% loss at 1 Gbit/s of
  single frames one lane lost 1.9% of the frames where three lost 0.5%,
  because one lane's repairs did the work of three. A frame that expires
  on an open lane now opens the next, and keeps every lane open while all
  are.

Relay bed, four workers and four lanes a daemon (three data lanes), sixteen
QinQ flows, 7.5 ms round trip, 20 s points, folding on against off on one
build with the arms rotating; CPU of the left and right daemon as a share
of one core. Each rate runs twice in a session and the table has the second
point, by which the fold has settled
([single frames](../../benches/fold-lanes-single-frames-nov27.txt),
[trains](../../benches/fold-lanes-trains-nov27.txt)):

| Offered each way | Off | On | Missing, off and on |
| --- | --- | --- | --- |
| Single frames, 0.25 Gbit/s | 63–64%, 57–61% | 48%, 34–35% | 0.00%, 0.00% |
| Single frames, 0.5 Gbit/s | 88–91%, 84–86% | 72–78%, 63–69% | 0.00%, 0.00–0.32% |
| Single frames, 1 Gbit/s (once) | 123–129%, 125–126% | 113–128%, 119–128% | 0.14–0.30%, 0.12–0.48% |
| Trains, 1 Gbit/s | 45–48%, 41–42% | 35–48%, 32–41% | 0.00%, 0.00–0.04% |
| Trains, 2 Gbit/s | 87–93%, 76–83% | 69–74%, 69–76% | 0.00–0.02%, 0.00% |
| Trains, 5 Gbit/s (once) | 205–211%, 184–190% | 202–209%, 179–191% | 0.00–2.24%, 0.06–2.99% |

Once settled, a folded session takes 25–41% off a daemon's CPU at
0.25 Gbit/s each way of single frames and 17–23% at 0.5. By 1 Gbit/s it has
opened its lanes again and costs the same. Trains fold further up: one lane
carries 2 Gbit/s each way for 9–17% less CPU, and at 1 Gbit/s the two
rounds of three that had folded used 13–25% less. At 5 Gbit/s every lane is
open, and CPU, delivery and loss are the unfolded daemon's. Folded trains
wait a little longer for their one lane: a median one-way delay of
4.7–4.9 ms left to right against 4.4–4.5 ms. Single frames show no such
difference.

A cold start at 2 Gbit/s each way of single frames loses as much with
folding on (0.4–0.9% in four rounds) as off (0.5–6.0%). With 1% loss on
the path, expiring frames keep the lanes open: every lane carries a third
of a single-frame session at 0.5 and at 1 Gbit/s, and the session costs and
loses what the unfolded daemon does (0.2–0.8% missing in the second point
at 1 Gbit/s against 0.2–1.9%). Trains on that path keep their lanes too and
lose no more (0.0–1.4% at 3 Gbit/s against 0.1–6.6%).

**The real path.** Four workers and four lanes a daemon, sixteen untagged
flows, 10 s points started in windows that the gateway's stall schedule
leaves clear, four rounds with the arms rotating; CPU of the left and right
daemon ([rows](../../benches/fold-lanes-busy-hold-real-path-nov27.txt)). Each
session runs its first rate twice and the table has the second point:

| Offered each way | Folding off | Folding on | Missing, off and on |
| --- | --- | --- | --- |
| Single frames, 0.5 Gbit/s | 76–85%, 60–67% | 71–75%, 54–62% | 0.0–0.6%, 0.0–0.6% |
| Single frames, 1 Gbit/s | 113–130%, 91–105% | 114–125%, 94–103% | 0.0–0.4%, 0.0–3.3% |
| Single frames, 2 Gbit/s | 177–199%, 159–177% | 194–202%, 162–179% | 0.3–17.0%, 0.5–16.5% |
| Trains, 1 Gbit/s | 66–70%, 52–55% | 53–68%, 48–51% | 0.0–0.7%, 0.0–0.6% |
| Trains, 2 Gbit/s | 117–123%, 103–106% | 106–120%, 95–100% | 0.0–8.8%, 0.0–11.4% |
| Trains, 5 Gbit/s | 192–215%, 138–145% | 183–206%, 121–140% | 11–72%, 17–86% |

Folding saves less here than on the bed, because a session folds only as
far as its workers' shares allow and these daemons often kept two or three
lanes. At 0.5 Gbit/s each way of single frames, three of the eight daemons
were on one lane by the second point, three on two and two still on all
three; on average folding took 8% off the left daemon and 10% off the
right. Trains at 1 Gbit/s were on one lane on the left in three rounds of
four, at 53–59% of a core against 66–70%, 18% less; the right daemon kept
two or three lanes and saved 7%. At 2 Gbit/s the saving is 5–6%. At
2 Gbit/s of single frames and 5 of trains the path is past what these
hosts carry, with folding and without.

**Steps up.** A folded session has to open its lanes when the load rises,
and what that costs was measured twice. In the sessions above the load
doubles from 0.5 to 1 Gbit/s of single frames between the second and third
point. Of the five right-hand daemons that were folded then (four on one
lane, one nearly), three dropped 1.0–3.3% of the third point's frames at
their TAP queues, 0.1–0.3 s of traffic, where the unfolded ones dropped at
most 0.5%. The left-hand daemons dropped at most 0.2% folded or not. A
second run alternated 0.5 and 1 Gbit/s, three steps up a session, three
sessions a setting. Five of its eighteen 1 Gbit/s points fell on one of the
gateway's stall seconds, because a session ran 150 s and the start gate
looked 90 s ahead, and lost 7–10% both ways: two with folding off, three
with it on. At the other steps the senders' TAP queues dropped 0.00–0.04%
with folding on and 0.00–0.03% with it off. Those folded daemons were on
two lanes before nearly every step, and once on one. So a step from two
lanes costs nothing that shows, and a doubling from one lane cost the
slower host up to a third of a second of single frames in three cases of
five. Trains showed no such cost: stepping from 1 to 2 Gbit/s, the folded
daemons lost no more than the unfolded ones.

**The final build.** The figures above are from the build before two
later fixes of the day (a failed lane's flight is written off at once; a
log line for failed lookups). The final build was run against that one
afterwards, three rounds: single frames cost 71–72% and 54–55% of a core
at 0.5 Gbit/s each way against 70–79% and 55–57%, and 116–118% and 93–95%
at 1 against 118–130% and 93–96%, with no frame missing in either; trains
cost 52–54% and 42–44% at 1 Gbit/s against 53–55% and 44–49%, and 109–115%
and 91–100% at 2 against 108–113% and 94–102%.

## A longer hold while a worker is busy (November 27, landed)

The turn hold stayed at 300 µs because every quiet tunnel would pay a
longer one in delay, though 1000 µs cost a third less CPU on light loads.
A quiet tunnel has no CPU to save, and a busy one does. A worker that is
awake a twentieth of its time or more now holds its small turns for
`daemon.busy_hold_us`, 1000 by default, and goes back to `turn_hold_us`
when it is awake less than a fiftieth. The share is the one lane folding
already measures every 10 ms.

Relay bed, four workers and four lanes a daemon, sixteen untagged flows of
single frames, 7.5 ms round trip, 20 s points, two rounds with the arms
rotating on one build with folding on; CPU of the left and right daemon as
a share of one core
([rows](../../benches/turn-hold-light-load-four-workers-nov27.txt)):

| Offered each way | 300 at every load | Busy hold | 1000 at every load | Median one-way delay, 300 and busy hold | Missing, 300 and busy hold |
| --- | --- | --- | --- | --- | --- |
| 0.03 Gbit/s | 12–13%, 9–10% | 13–17%, 10–15% | 12–14%, 9–11% | 3.9–4.2 ms, 4.0–4.9 ms | 0.00%, 0.00% |
| 0.25 Gbit/s | 57–59%, 45–47% | 41–42%, 36% | 38–39%, 30–31% | 4.2–4.3 ms, 4.9–5.1 ms | 0.00%, 0.00–0.03% |
| 0.5 Gbit/s | 84%, 78–81% | 57–60%, 55–62% | 58%, 54–55% | 4.3 ms, 5.1–5.2 ms | 0.22–0.29%, 0.17–0.63% |
| 1 Gbit/s | 117–121%, 117–127% | 89–93%, 92–97% | 89–90%, 93–94% | 4.3 ms, 5.0–5.1 ms | 0.01–0.17%, 0.10–0.33% |

The busy hold takes 22–28% off a daemon at 0.25 Gbit/s each way, 26–30% at
0.5 and 23–24% at 1, for 0.7–0.9 ms more one-way delay. It saves nearly
what 1000 µs at every load saves. At 0.03 Gbit/s frames arrive further
apart than either hold, there is nothing to batch, and the three arms cost
the same; the busiest worker still takes the busy hold there in some
rounds, which shows as up to 0.7 ms on one direction's delay. Below that a
worker stays under a twentieth and keeps the 300 µs.

With 1% loss on the path, five rounds, the busy hold saves as much: 60–66%
of a core against 87–95% at 0.5 Gbit/s each way, where both lose the same
(0.00–0.58% of the frames against 0.00–0.84%), and 107–119% against
135–154% at 1 Gbit/s. There it may lose a little more: 0.36–1.89% of the
frames in ten directions of five rounds, 0.94% on average, against
0.31–1.87% and 0.74%. Three earlier rounds with 1000 µs at every load gave
0.89% against 0.65%. The ranges overlap and the difference is about one
standard error, but it has the sign the sweep of longer holds found before
folding (2.8% at 400 µs against 1.9% at 300). A path that loses 1% of its
packets and carries 1 Gbit/s of single frames trades about two tenths of a
percent of its frames for a quarter of the CPU; `busy_hold_us = 0` takes
the trade back.

**Both changes against the commit before.** Sessions on the same bed that
step between 0.5 and 1 Gbit/s each way three times, 10 s points, two
rounds: the build before folding and the busy hold cost 84–91% and 81–89%
of a core at 0.5 Gbit/s and 107–126% and 105–134% at 1; the final build
costs 57–61% and 53–55%, and 87–91% and 89–94%, a third less and a quarter
less. The steps up lost the same: 0.00–0.73% of the frames in the final
build's six and 0.00–2.47% in the old build's.

**The real path.** The sessions of the folding entry above had a third
arm, the busy hold off (`busy_hold_us = 0`) with folding on, four rounds;
CPU of the left and right daemon
([rows](../../benches/fold-lanes-busy-hold-real-path-nov27.txt)):

| Single frames each way | 300 at every load | Busy hold | Missing, 300 and busy hold |
| --- | --- | --- | --- |
| 0.5 Gbit/s | 87–100%, 64–79% | 71–75%, 54–62% | 0.0–0.4%, 0.0–0.6% |
| 1 Gbit/s | 136–160%, 116–119% | 114–125%, 94–103% | 0.0–1.0%, 0.0–3.3% |
| 2 Gbit/s | 199–222%, 164–189% | 194–202%, 162–179% | 0.1–21.9%, 0.5–16.5% |

The busy hold takes 22% off the left daemon and 21% off the right at
0.5 Gbit/s each way, 17% and 18% at 1, and 7% and 5% at 2, where most
turns are too large to hold.

Four TCP streams each way with no rate limit, three rounds, second points:
with the busy hold the two daemons together cost 62–67% of a core per
delivered Gbit/s, and 69–75% with 300 µs at every load, about a tenth
less. The streams delivered 3.8–4.1 Gbit/s in sum with it and 3.9–4.6
without, inside what one arm's rounds differ by; the arm with folding off
and the busy hold on delivered 3.9–5.4.

## One flow striped across the real path (November 27)

`daemon.stripe_flows` had waited for hosts with both the buffers and the
CPUs for four workers a side. Both real hosts have them now. One flow each
way, four workers and four lanes a daemon, 10 s points, three rounds and
four for TCP, striping off and on; delivered Gbit/s left to right and right
to left ([rows](../../benches/stripe-flows-real-path-nov27.txt)):

| One flow each way | Off | On |
| --- | --- | --- |
| UDP trains, 2 Gbit/s offered | 1.90–1.92, 1.76–1.92 | 1.91–1.92, 1.92 |
| UDP trains, 3 Gbit/s offered | 1.20–2.66, 1.99–2.29 | 2.46–2.76, 2.22–2.62 |
| UDP single frames, 1.5 Gbit/s offered | 1.13–1.35, 1.42 | 1.15–1.36, 1.42–1.43 |
| One TCP stream, second point | 0.92–1.72, 1.38–1.65 | 0.84–1.68, 1.12–1.42 |

Striping helps the one case it was built for. A flow of trains that one
lane cannot carry delivers 2.2–2.8 Gbit/s in place of 1.2–2.7, and at
2 Gbit/s it loses 0.0–0.2% of its frames where the unstriped flow lost up
to 8.4%. It pays in order and in CPU. At 3 Gbit/s offered, 0.4 to
1.0 million of its frames arrive out of sequence in ten seconds, a fifth to
a half of them, against a few thousand, and the daemons use 189–191% and
169–173% of a core against 98–132% and 85–119%. With striping on, a flow of
trains that fits its lane costs more too: 66–68% and 57–59% of a core at
1 Gbit/s against 55–56% and 40–51%. A flow of single frames is held by the
worker that reads it from the TAP, at 1.1–1.4 Gbit/s, and one TCP stream by
its own reaction to loss and reordering; striping lifts neither. A flow far
below a lane's capacity, 0.06 to 0.37 Gbit/s, costs the same either way.

The design set the bar at frames reordered near zero. Striping misses it,
so `stripe_flows` stays off by default. It is for a tunnel whose one UDP
flow of trains must exceed a lane and whose receiver takes the frames out
of order.

## Four slow cores, a stand-in (November 27)

The targets include boxes with four slow cores, and none was at hand. As a
stand-in every thread of both daemons ran in a cgroup of its own that
allows 1 ms of CPU time in every 2.5 ms (`DAEMON_THREAD_CPU=1000/2500` of
`benches/tap_transport.sh`), so each of a daemon's four workers has 0.4 of
a fast core and the daemon 160% of one. A real slow core takes longer over
every packet. This one works at full speed and then stops for up to
1.5 ms, so its capacity is about right and its delay is worse. The load
tools and the relay were not limited.

Relay bed, 7.5 ms round trip, no loss, four workers and four lanes a
daemon, sixteen untagged flows, two rounds
([rows](../../benches/slow-core-stand-in-nov27.txt)); CPU of the left and right
daemon as a share of one fast core:

| Offered each way | CPU, limited | CPU, unlimited | Missing, limited | Missing, unlimited | Median one-way delay, limited |
| --- | --- | --- | --- | --- | --- |
| Trains, 0.5 Gbit/s | 27%, 24% | 27%, 23–24% | 0.02–0.04% | 0.02–0.03% | 4.3 ms |
| Trains, 1 Gbit/s | 45–51%, 45–48% | 47–48%, 43–46% | 0.00–0.04% | 0.00% | 4.3–5.8 ms |
| Trains, 2 Gbit/s | 83–87%, 82–88% | 79–82%, 74–82% | 0.00–0.02% | 0.00–0.07% | 4.2–4.6 ms |
| Trains, 3 Gbit/s (2.9 delivered) | 116%, 122–123% | 109–113%, 108–114% | 0.00–0.01% | 0.00–0.06% | 4.2–4.3 ms |
| Single frames, 0.25 Gbit/s | 68–70%, 66% | 66–67%, 64–66% | 0.00–0.01% | 0.00% | 4.1–4.2 ms |
| Single frames, 0.5 Gbit/s | 92%, 94–95% | 92%, 91–92% | 0.15–0.34% | 0.00–0.25% | 4.2–4.3 ms |
| Single frames, 1 Gbit/s | 119%, 131–133% | 120–123%, 129–133% | 0.13–0.30% | 0.00–0.30% | 4.3 ms |
| Single frames, 1.5 Gbit/s | 138–139%, 145–150% | 150–151%, 168–170% | 0.39–0.77% | 0.01–0.20% | 5.2–5.3 ms |

Trains pass 2.9 Gbit/s each way inside the limit and lose nothing; the
busiest worker is then at 39% of its 40%. Single frames pass 1 Gbit/s each
way as they do without the limit. At 1.5 Gbit/s five of the eight workers
run at 38% of a core against their 40%: 0.4–0.8% of the frames are dropped
at the TAP queues,
the median delay rises by 1 ms and the 99th percentile to 16–32 ms. The
limited daemons use less CPU there than the unlimited ones, because a
worker that was stopped finds a larger batch when it runs again.

What this leaves out. A card's receive work outside the daemon's threads
was not limited. A real card costs more per datagram than the bed's
virtual links: across the real path a daemon takes 54–65% of a fast core
per Gbit/s each way of trains, and 40% here, which puts the same limit at
about 2.7 Gbit/s each way there. And the light end is the expensive one
for single frames: 0.25 Gbit/s each way already takes 66–70% of a fast
core with four queues and lanes, two fifths of what such a box has.

**The final build on the stand-in.** The same limit, 15 s points, two
rounds, the build before lane folding and the busy hold against the final
one, each rate reached after a lower or equal one in the same session; CPU
of the left and right daemon as a share of one fast core
([rows](../../benches/slow-core-stand-in-nov27.txt)):

| Offered each way | Before | Final | Final, folding off | Missing, before and final |
| --- | --- | --- | --- | --- |
| Single frames, 0.25 Gbit/s | 65–68%, 59–62% | 36–45%, 34–36% | 41–45%, 36–39% | 0.00%, 0.00–0.04% |
| Single frames, 0.5 Gbit/s | 90–92%, 86–88% | 57–59%, 52–58% | 58–61%, 55–65% | 0.00–0.29%, 0.00–0.54% |
| Single frames, 1 Gbit/s | 119–123%, 123–125% | 89%, 87–101% | 86–91%, 87–101% | 0.16–0.31%, 0.01–0.33% |
| Trains, 1 Gbit/s | 47–50%, 44–45% | 37–38%, 32% | 44–45%, 41% | 0.00–0.02%, 0.00% |
| Trains, 2 Gbit/s | 86–93%, 82–83% | 71–80%, 65–70% | 84–91%, 77–78% | 0.00–0.21%, 0.00–0.02% |
| Trains, 3 Gbit/s (2.9 delivered) | 124%, 115–121% | 118–121%, 110% | 117–122%, 111–113% | 0.00–0.17%, 0.00–0.02% |

The light end now costs about two fifths less. 0.25 Gbit/s each way of
single frames takes 36–45% of a fast core in place of 65–68%, a quarter of
what such a box has where it took two fifths. Single frames cost 36% less
at 0.5 Gbit/s and a quarter less at 1, nearly all of it the busy hold, for
0.8 ms more median delay. Trains cost 23–28% less at 1 Gbit/s and 16–18%
less at 2, nearly all of it folding, and the same at the limit. A real
four-core box is still unmeasured: none was at hand.

## Two one-hour soaks across the real path (December 3)

The final build, four workers a daemon, sixteen flows. One daemon pair
carried an hour of 44-segment trains and a second pair an hour of single
frames, each as twelve 300 s points alternating 0.5 and 1 Gbit/s offered
each way, with no stall gate
([rows](../../benches/soak-real-path-dec3.txt)).

- Trains: 0.49–0.50 and 0.96–0.99 Gbit/s delivered each way; 0.1–0.7%
  missing left to right and 0.7–1.2% right to left, with one point at 3.4%
  and 12,267 queue drops where its neighbours have about 3,500. Daemon CPU
  37–40% and 27–30% of a core at 0.5 Gbit/s, 62–67% and 50–53% at 1.
- Single frames: 0.49–0.50 and 0.98–0.99 Gbit/s delivered; 0.2–2.1% and
  0.4–1.9% missing. Daemon CPU 82–86% and 59–62% at 0.5 Gbit/s, 118–125%
  and 99–103% at 1.
- No point drifts from the first of its rate. No receive socket
  overflowed. Every status report of all four daemons shows the session
  active on connection generation 1.
- Resident memory of a daemon: 246.4 MB after the first point of trains and
  248.4 after the twelfth, 246.5 and 246.9 MB for single frames. The steps
  come at the 1 Gbit/s points.

The 3.4% point was not matched against the gateway's stall schedule.

## Five open decisions on the real path (December 1, closed)

roadmap-log.md carried five questions from before the worker holds and lane
folding existed: forward error correction, a short TAP transmit queue set
by the daemon, `tx_hold_us = 200` by default, where frames wait behind a
reader that transmits nothing, and a `loss_threshold_permille` above 20.
Three have a switch and ran across the real path on the final build: five
arms rotating over four rounds, four workers and four lanes a daemon, two
10 s points a session, the defaults twice as the noise reference
([rows](../../benches/open-decisions-real-path-dec1.txt)). Delivered Gbit/s left
to right and right to left at each session's second point, the range over
the four rounds:

| Arm | TCP, four streams each way | UDP trains, 4 Gbit/s offered each way | Single frames, 2 Gbit/s offered each way |
| --- | --- | --- | --- |
| Defaults | 2.48–3.81, 2.42–3.39 | 3.17–3.68, 2.01–2.38 | 1.89–1.91, 1.88–1.91 |
| Defaults again | 1.89–2.75, 2.85–3.74 | 3.18–3.74, 1.93–2.52 | 1.87–1.90, 1.86–1.90 |
| TAP transmit queue of 64 | 1.04–1.89, 2.97–3.44 | 2.62–3.41, 2.20–2.77 | 0.87–1.38, 0.90–1.01 |
| `tx_hold_us = 200` | 1.88–3.68, 2.57–3.62 | 3.06–3.56, 1.91–2.41 | 1.90–1.91, 1.90–1.92 |
| `loss_threshold_permille = 100` | 2.27–3.22, 2.88–3.21 | 3.07–3.67, 2.11–2.54 | 1.90–1.91, 1.90–1.92 |

A 64-entry queue is harmful now. A busy worker holds its small turns up
to 1 ms (`busy_hold_us`), and 64 entries overflow in that time: the TAP
dropped 20–27% of single frames at 1 Gbit/s each way and 28–54% at 2,
where the 500-entry queue of the other arms dropped 0.2–3.3%. TCP left to
right fell to 1.0–1.9 Gbit/s where the other four arms got 1.9–3.8. The
lower overload delay that 64 entries bought on
[November 12](#tap-queue-length-and-overload-delay) was measured before
the holds. The daemon keeps raising a TAP's queue to at least 1000 at
startup and sets nothing shorter.

`tx_hold_us = 200` changes nothing here: delivery matches the defaults in
all three loads and the daemons' CPU on single frames is 184–187% and
171–183% of a core against 180–183% and 168–183%. The turn hold and the
busy hold already gather a lane's frames before it sends. The default
stays 0.

`loss_threshold_permille = 100` changes nothing either. It answered
receive sockets held at 416 KiB that overflow in clumps; with the
privileges of the shipped unit the daemon gets its full buffers, and no
receive socket overflowed in any of these sessions. The default stays 20,
and 100 remains the setting for a host that cannot raise its buffers.

Forward error correction has nothing to recover on this path. Plain UDP
with no daemon, sixteen flows at 1 and 3 Gbit/s for 30 s each, lost
0.011–0.075% of its datagrams in six points of eight and 0.56% and 2.46%
in the other two, with nothing reordered. Those two are taken for bursts,
as the earlier outages on this path were, and were not resolved in time;
repair packets of a few percent do not cover a burst. On a shared access
line loss is also the congestion signal, which recovered packets
acknowledged as received would hide. It is not built, and the 5% loss row
stays unmet.

The reader that transmits nothing needs six or more other data lanes,
which is eight workers, and was not run here: with four workers a daemon
it cannot occur, and folding closes lanes a light session does not need.
The behaviour of November 19 stays.

## The per-frame cost on November 19

A profile build of `34aced8` on the full-size efficiency point (eight
workers, sixteen QinQ flows as 44-segment GSO at 4 Gbit/s each way on
loopback, [counts](../../benches/frame-cost-nov19.txt)) costs the two daemons
4,270 and 4,180 busy cycles per frame event. The same point cost 5,230–
5,540 at `6fcf89d` on the morning of November 16 and about 7,000 on
November 13. The budget of design section 13.1 is 2,200–3,150. By
profile phase, left daemon, cycles per frame event:

| Phase | Cycles | Mostly |
| --- | --- | --- |
| `service_sender` and `flush_frames` | 1,660 | 850 in `sendmmsg` (1,490 a datagram); planning, claiming, ACK application and recovery staging share the rest |
| `flush_taps` | 705 | TAP writes, 20 frames to a write |
| `drain_packets` | 515 | receive admission and the reassembly copy |
| `read_socket` | 400 | `recvmmsg` |
| `read_tap` and `drain_tap_inputs` | 465 | TAP reads of 44 frames each, and their expansion |
| `poll`, `flush_notifications`, `reactor_drain`, `arm` | 335 | waits, eventfd wakes and timers; 710 on November 16 |
| `flush_control` | 85 | ACK and control sends |
| `drain_queues`, `collect_acks` and the rest | 110 | |

Sends, TAP writes, socket reads and TAP reads hold about 2,200 of the
4,270, and waits and wakes another 335. This test bed still inflates
them: loopback segments in software, and a TAP write runs the inner
stack all the way to the load tool's socket. The rest, about 1,700, is
the daemon's own code.

## The switches on the lossy efficiency point (November 19)

Decisions 8 and 9 rest on a lossy point that was last measured before
the queue check judged rounds by their smallest RTT. The point again on
`34aced8`: eight workers, sixteen QinQ flows of 1522-byte frames as
44-segment GSO at 2 Gbit/s each way, routed 4.5 ms path with 1% loss,
six rounds in rotation ([results](../../benches/lossy-efficiency-switches-nov19.json);
arm `copy` there is `4b9b3b5`, before the larger frame budget):

| Arm | CPU per delivered Gbit/s, median | Against the default | Worst-point frames missing, median and largest |
| --- | --- | --- | --- |
| Default | 90.9% | | 0.03%, 0.06% |
| Default, a second arm | 95.0% | +3.2%, lower in 1 of 6 | 0.20%, 2.77% |
| `4b9b3b5` | 93.3% | +2.8%, lower in 1 of 6 | 0.07%, 0.24% |
| `offload_frames` | 83.4% | −8.5%, lower in 6 of 6 | 0.22%, 0.65% |
| `rotate_lanes` | 94.8% | +3.4%, lower in 1 of 6 | 0.12%, 0.44% |

Every arm delivers 1.94–1.98 Gbit/s each way. Two arms of the same
binary differ by 3% in CPU and by 0.03% against 0.20% in median loss, so
only the offload frames' CPU saving stands out of the noise. Their loss
no longer does, and neither does anything about lane rotation or the
frame budget on this point.

## Offload frames on the lossy path after FRAME_ABANDON (November 14)

Decision 8 kept offload frames off because two-slot runs lost more frames
on the lossy path than ordinary frames. FRAME_ABANDON since frees
receive slots earlier, so the comparison was rerun at 6ca0b66. Stated
beforehand: offload frames become a candidate for default-on if they lose
no more frames than ordinary ones in at least 4 of 6 rounds and deliver
no less at the median ([results](../../benches/offload-lossy-path-after-abandon.json)):

| | Frames lost, worse direction | Median | Gbit/s delivered | Refused datagrams per daemon | Incomplete expiries per daemon |
| --- | --- | --- | --- | --- | --- |
| Off | 1.1–3.5% | 1.5% | 3.83–3.91 | 3,154–14,692 | 2,603–5,550 |
| On | 1.5–3.9% | 2.2% | 3.83–3.90 | 0–4,017 | 111–441 |

Offload frames lost no more than ordinary ones at only 3 of 12 points, so
they stay off. The gap has narrowed, though: before FRAME_ABANDON the
same comparison ([results](../../benches/offload-lossy-path.json)) lost
11.0–26.8% with two-slot runs against 3.8–12.8% without, and with offload
on the receivers now refuse and expire about a tenth as much. A first run of
this comparison landed on d0a4c5e before its timer-slack fix and is not
used.

## What holds one flow near 1 Gbit/s (November 13)

One flow at 7.5 ms delivers 1.00–1.07 Gbit/s per direction at 5G offered
even without loss (two runs, hash lanes,
[results](../../benches/one-flow-lossless.json)), with the busiest thread at
92–96% and 1.2–1.7% of frames lost already at 1G. With 1% loss it delivers
about 10% less. So loss and BBR's response to it are not what holds the
row; one transmit worker is. A profile with the transmit split
([counts](../../benches/one-flow-profile-split.txt)) puts that worker's loop at:

| Part | Share |
| --- | --- |
| Sends (`sendmmsg` itself 33.6%) | 35.7% |
| Waiting | 16.9% |
| Sender permit and planning, beyond its sends | about 7% |
| Recovery staging for acknowledged packets | 8.3% |
| Queue draining and TAP input expansion | 11.1% |
| ACK application, finishing, piece reservation and the rest | 1–3% each |

The kernel's share is the routed namespaces and netem segmenting every
datagram in software on the sending thread, which GSO-capable hardware would
take off it. Userspace bookkeeping is about a quarter of the thread, so even
removing all of it would lift one flow on this host to perhaps 1.4 Gbit/s,
not 5. The November 11 controls reached 1.5 Gbit/s only because the flow
changed lanes as the kernel moved it between TAP queues, and the per-reader
balanced tables 1.55–1.82 the same way; both reordered over a million frames
per direction. Within the current design, where one flow's frames stay on
one lane so they arrive in order, the 5 Gbit/s single-flow gate cannot be
reached on a 1500-byte path on this host. Reaching it needs one of: striping
a flow across transmit workers with a receive-side reorder stage so inner
TCP sees order (a design change), a larger outer MTU (the 9000-byte path
nearly halves the per-bit cost), or a host whose NIC segments in hardware.

## Memory reserved against memory used (November 12)

The startup check reserves storage from the configuration and refuses to
start above `daemon.memory_limit` (256 MiB, 268 MB, by default). For one
session whose queue count and lane count equal the worker count, as in
every run here, the reservation (`runtime::storage_bytes`, read through a
temporary test print on `424f4f8`) and the peak RSS the harness records
under overload compare as follows:

| Workers | Reserved | Peak RSS under overload (run) |
| --- | --- | --- |
| 1 | 120 MB | — |
| 2 | 139 MB | — |
| 4 | 178 MB | 142 MB (decision workload, 5G) |
| 8 | 260 MB | 203 MB (loopback check, 21G) |
| 16 | 439 MB | 330 MB (loopback check, 21G; also the 9000-byte path) |
| 32 | 859 MB | — |

Each worker adds about 11 MB to the reservation, and the processes use
75–80% of what they reserve at overload. The default admits up to eight
workers for such a session; sixteen need a limit of about 420 MiB.

## Decision workload baseline (November 12, evening)

The full decision matrix on `3178088` (daemon SHA-256 prefix
`e6efdc20306be59d`, defaults: no hold, `probe_rtt_ack_delay` off), three
repeats in round-robin order, with the binned `udp_load`
([results](../../benches/decision-baseline-3178088.json)). Medians (ranges in the
JSON); missing is the share of sent frames never delivered, "outside stalls"
the same share outside 100 ms bins whose delay spiked (benches/udp_load.md):

| Flows, outer loss, offered | Delivered L→R / R→L Gbit/s | Missing L→R / R→L | Outside stalls L→R / R→L | CPU per Gbit/s | p99 delay L→R / R→L |
| --- | --- | --- | --- | --- | --- |
| 16, 0, 0.5G | 0.49 / 0.49 | 0.010 / 0.056% | 0.000 / 0.025% | 471% | 4.3 / 5.1 ms |
| 16, 0, 2G | 1.62 / 1.64 | 18.0 / 14.4% | 18.0 / 14.4% | 208% | 21.2 / 10.5 ms |
| 16, 0, 5G | 2.03 / 1.58 | 57.8 / 67.0% | 57.8 / 66.9% | 195% | 28.8 / 13.2 ms |
| 16, 0.1%, 0.5G | 0.49 / 0.49 | 0.43 / 0.43% | 0.002 / 0.019% | 471% | 4.6 / 4.0 ms |
| 16, 0.1%, 2G | 1.69 / 1.66 | 14.4 / 15.4% | 13.6 / 14.7% | 198% | 17.3 / 12.8 ms |
| 16, 0.1%, 5G | 1.93 / 1.38 | 60.7 / 71.5% | 60.7 / 71.5% | 198% | 21.0 / 15.9 ms |
| 4, 0, 0.5G | 0.49 / 0.49 | 0.069 / 0.032% | 0.063 / 0.023% | 474% | 3.8 / 2.7 ms |
| 4, 0, 2G | 1.31 / 1.73 | 33.2 / 12.1% | 33.1 / 12.1% | 190% | 8.7 / 14.8 ms |
| 4, 0, 5G | 0.92 / 1.38 | 80.8 / 71.4% | 80.8 / 71.4% | 200% | 14.5 / 24.9 ms |
| 4, 0.1%, 0.5G | 0.49 / 0.49 | 0.55 / 0.58% | 0.13 / 0.019% | 474% | 3.7 / 3.6 ms |
| 4, 0.1%, 2G | 1.18 / 1.77 | 39.9 / 10.2% | 39.6 / 9.0% | 198% | 10.9 / 15.2 ms |
| 4, 0.1%, 5G | 0.82 / 1.56 | 83.0 / 67.9% | 83.0 / 67.9% | 201% | 16.0 / 25.4 ms |

Every 0.5G point delivers its offer; capacity on four workers is about
1.6 Gbit/s per direction with sixteen flows, and less in the direction four
flows hash unevenly. Four flows lose L→R delivery between 2G and 5G
(1.31 → 0.92 Gbit/s), so goodput did not plateau for few flows; the read
margin below fixes that. At
0.1% outer loss and 0.5G nearly every missing frame lies in a stalled bin:
frames still waiting for a repair when the host stalls expire. Stall bins
number one to five per direction at every 0.5G point, lossy or not.

The same matrix after the read margin below landed (`3b9e86f`, daemon
SHA-256 prefix `0ae1641dec3e417a`; [results](../../benches/decision-baseline-3b9e86f.json)),
medians:

| Flows, outer loss, offered | Delivered L→R / R→L Gbit/s | Total, before → after | CPU per Gbit/s | p99 delay L→R / R→L |
| --- | --- | --- | --- | --- |
| 16, 0, 2G | 1.64 / 1.68 | 3.26 → 3.32 | 206% | 26.0 / 15.1 ms |
| 16, 0, 5G | 2.03 / 1.77 | 3.61 → 3.80 | 183% | 41.4 / 22.8 ms |
| 16, 0.1%, 2G | 1.65 / 1.71 | 3.35 → 3.36 | 193% | 22.3 / 14.7 ms |
| 16, 0.1%, 5G | 1.84 / 1.76 | 3.31 → 3.60 | 181% | 34.1 / 22.5 ms |
| 4, 0, 2G | 1.20 / 1.86 | 3.04 → 3.06 | 193% | 18.1 / 15.9 ms |
| 4, 0, 5G | 1.21 / 2.07 | 2.30 → 3.28 | 162% | 24.9 / 21.5 ms |
| 4, 0.1%, 2G | 1.43 / 1.58 | 2.95 → 3.01 | 178% | 18.9 / 26.5 ms |
| 4, 0.1%, 5G | 1.28 / 1.76 | 2.38 → 3.04 | 167% | 20.2 / 26.7 ms |

Every 5G total now matches or exceeds its 2G total, and CPU per delivered
bit at 5G falls 6–19%. The 0.5G points are unchanged (all delivered,
453–471% of a core per Gbit/s). One direction still declines: lossy
four-flow L→R, 1.43 to 1.28 Gbit/s. Delay at the overloaded points rises
on several rows (sixteen flows at 5G L→R: p99 28.8 → 41.4 ms) because more
frames now get through the same queues instead of being refused.

### Why four flows lose L→R delivery past 2G

A trace of both four-flow points ([counts](../../benches/decision-four-flows-trace.txt))
rules out CPU and the controller. At 5G the left daemon's workers run
at 37–84% of a core, less than at 2G, and BBR paces at 8.5 Gbit/s with a
16 MB window. The two workers that own the active L→R lanes send in
57–58 KB bursts, about 1,100–1,200 a second, and wait about 700 µs between
them. Meanwhile they refuse 3.28 million handed-over inputs for lack of
exchange buffers (about 5 of 128 free at each refusal, with 1–3 unexpanded
inputs queued), and 1.06 million sent frames expire unacknowledged against
117,000 at 2G. The left receive sockets overflow 12,866 times.

Doubling the buffers per worker to 256
([patch](../../benches/buffers-256-exploratory.patch),
[results](../../benches/decision-four-flows-buffers-256.json)) changes nothing:
5G L→R delivers 0.91 Gbit/s against 0.90–0.99 for `3178088` (two
alternating pairs; 2G 1.24 against 1.23–1.25). The buffer count is not the
limit; the refusals follow from whatever keeps those buffers busy. The open
question is what the owners wait for between bursts while inputs are being
refused, and whether the expired sent frames are lost ACKs (the left
sockets' overflows) or lost data.

If the left sockets drop the ACKs for L→R because receive work waits for
buffers, a larger receive reserve should help. Thirty-two receive buffers
per worker at the 5G point, two alternating pairs
([results](../../benches/decision-four-flows-receive-buffers-32.json)), do not:
L→R falls to 0.84–0.90 Gbit/s (`3178088`: 0.92–0.96) while R→L rises to
1.75–1.82 (1.34–1.55), and the left sockets overflow 22,000–28,000 times in
both arms. As on November 11, more receive buffers move capacity from L→R to
R→L. The two directions compete on the left daemon's workers: those that
write R→L frames into the TAP, carrying each through the inner stack on
their own thread, are also the ones that must read the ACKs for L→R. The
total across both directions falls from about 3.0 Gbit/s at 2G to 2.3 at
5G, so the plateau gate fails for four flows.

### Owners refusing each other: a read margin (landed)

The refusals at about 5 free buffers come from the read budget. A worker
reads its TAP until its free buffers fall to the receive reserve, and
admission refuses handed-over frames at that same level. Both active L→R
owners also read TAP queues (about 1.5 million frames each at 5G; a third
worker reads 2.0 million and transmits nothing), so an owner's own reads use
up the buffers it would need to accept frames the other readers hand it.
The owners then refuse handoffs while idle, and more buffers only feed more
reads, which is why 256 buffers changed nothing. The fix
stops TAP reads `BUFFERS / 8` (16) buffers earlier when other workers
transmit for the session, leaving owners room to accept. Stated beforehand
as an exploratory test (four flows, 2G and 5G, two alternating pairs
against `3178088`; [results](../../benches/decision-four-flows-owner-reserve.json)):

| Four flows | HEAD L→R / R→L Gbit/s | 16-buffer margin L→R / R→L |
| --- | --- | --- |
| 2G | 1.29–1.30 / 1.73–1.75 | 1.19–1.20 / 1.92 |
| 5G | 0.92–0.93 / 1.36–1.46 | 1.21–1.23 / 2.02–2.05 |

The 5G total rises from 2.29–2.37 to 3.25–3.29 Gbit/s (+40%), and neither
direction now delivers less at 5G than at 2G; the plateau holds. The price
is 7% of 2G L→R (the 2G total rises 2%). A 32-buffer margin
([patch](../../benches/owner-reserve-32-rejected.patch),
[results](../../benches/decision-four-flows-owner-reserve-32.json)) raised the
5G total by 35% too but took 25% from 2G L→R, so 16 was kept. Two more
alternating pairs after landing
([results](../../benches/decision-four-flows-owner-reserve-repeat.json)) repeat
it: 5G totals of 3.33 and 3.37 Gbit/s against 2.37 and 2.40, and 2G L→R of
1.18–1.20 against 1.19–1.35, so over four pairs the 5G total is 3.25–3.37
against 2.29–2.40. Its landing
bar, also stated beforehand, required no cost elsewhere, in one container
with alternating pairs ([results](../../benches/owner-reserve-side-effects.json)):

| Check | HEAD | Margin | Bar |
| --- | --- | --- | --- |
| Sixteen flows, 2G total | 3.25 / 3.29 Gbit/s | 3.22 / 3.28 | within −5%: −0.6% |
| Sixteen flows, 5G total | 3.55 / 3.62 Gbit/s | 3.67 / 3.69 | within −5%: +2.7% |
| Loopback check, 21G total | 11.86 / 12.20 Gbit/s | 11.94 / 12.33 | within −5%: +0.8% |
| Sixteen flows at 0.5G, CPU per Gbit/s | 460 / 462% | 453 / 459% | at most +3%: −1.1% |

All pass, and the margin landed. The measured binary computed the margin
inline in `tap_capacity`; the landed code moves it into `owner_reserve`
with the same value. A check after landing, stated beforehand as within 10%
unlimited and 5% CPU per frame paced, on the small-frame rows (untagged
64-byte frames, sixteen flows, eight workers, two alternating pairs,
[results](../../benches/small-frames-owner-reserve.json)): unlimited 6.90–7.03 M
frames/s in total against 6.93–7.20, and 190–195% of a core per M frames/s
at the paced point against 187–194%. Both within noise.

The lossy four-flow rows (0.1% outer loss), stated beforehand as needing a
5G total at least 20% above `3178088` and neither direction lower at 5G
than at 2G ([results](../../benches/decision-four-flows-lossy-owner-reserve.json)):
at 2G the margin delivers 1.39–1.41 / 1.56–1.60 Gbit/s against 1.20–1.21 /
1.58–1.73, and at 5G 1.25–1.26 / 1.76–1.78 against 0.84–0.85 / 1.49–1.54.
The 5G total rises 28% and holds the 2G total, but L→R still loses 10%
between 2G and 5G, so the second condition fails: with loss the plateau
holds in total, not yet in each direction. A trace of the margin build at
those two points ([counts](../../benches/decision-four-flows-lossy-margin-trace.txt))
shows the L→R owners' gaps between bursts down from about 700 µs to 230–240
µs at 5G. What remains coincides with the controller: the left daemon's BBR
spends 15% of the 5G point in ProbeBW_DOWN against 4% at 2G, and 675,000
sent frames still expire unacknowledged. That is a congestion-response
question for the lossy rows, not a buffer one. The busier owner also spends
5–6% of both lossy points held because its lane's sent history (65,536
packet numbers) cannot reserve another number: the floor cannot pass a
packet still charged in flight or holding an unreported delivery sample,
and under loss those wait for the controller's loss reports. Without loss
that hold takes 1–1.4%. Doubling the history to 131,072 numbers
([patch](../../benches/sent-history-2x-exploratory.patch),
[results](../../benches/decision-four-flows-lossy-history-2x.json); stated
beforehand as needing 5% more 5G L→R) changes nothing: 1.27 and 1.27 Gbit/s
against 1.24 and 1.28, two alternating pairs. Rejected; the hold is not
what limits delivery there. Nor is BBR's loss threshold: with
`loss_threshold_permille = 100` (stated beforehand as needing 5% more 5G
L→R; [results](../../benches/decision-four-flows-lossy-threshold-100.json)) L→R
stays at 1.24–1.25 Gbit/s (default: 1.26–1.28) while R→L rises to 1.85–1.95
(1.65–1.67). Per-thread CPU answers it: in all these 5G runs the busiest
left worker runs at 95–96% of a core and the other L→R owner at 78–86%. With
hash lanes two of the four flows share one owner, which becomes CPU-bound
at about 0.6 Gbit/s of 1522-byte frames, with or without loss. That is the
per-frame cost again, and the reason balanced lanes, which give each flow
its own owner, deliver more. A `profile` run of the clean 5G point
([phases](../../benches/decision-four-flows-profile-margin.txt)) splits that
owner's cycles into sender service 16% (per-frame ACK and recovery
bookkeeping), sends 15%, TAP reads 12%, TAP writes 12%, packet processing
7%, queue draining 5%, expansion 4%, buffer returns 3% and waiting 15%.
Refusing handoffs costs it only a percent or two, so the lever left is the
per-frame cost itself. With the transmit split diagnostic applied, the
`sendmmsg` calls alone take 18–21% of both owners' cycles, the send after
each claim 8%, staging ACKs 4–6% and receive admission 4–5%: about half the
owner's time is syscalls (sends, TAP reads and writes, socket receives),
whose kernel side here includes the emulated routed path. Each `sendmmsg`
call already carries about 30 datagrams as UDP GSO messages, yet costs about
220,000 cycles, some 7,300 per datagram (12,300 at 0.5G with 2.5 per call):
the routed namespaces and netem segment and forward every datagram in
software on the sending thread, which a host with GSO-capable NICs would not.

The overloaded delay the margin raised is mostly the TAP ring again. On the
decision workload at 5G, sixteen flows, `3b9e86f`, two alternating pairs
([results](../../benches/decision-tap-queue-length-3b9e86f.json)): a 64-entry ring
gives a median one-way delay of 3.7 / 4.7 ms and a p99 of 10.7–11.7 /
13.1–13.6 ms, against 6.4–6.8 / 9.6–9.8 ms and 38–42 / 25 ms with 500
entries, while delivery stays at 1.91–1.99 / 1.69–1.76 Gbit/s (500 entries:
1.96–1.97 / 1.67–1.73). The gate configuration (loopback check, sixteen
workers, thirty-two flows, `424f4f8`, two alternating pairs,
[results](../../benches/loopback-sixteen-workers-tap-queue-length.json)) agrees:
at 21G 64 entries give a 4.9–5.1 ms median and a 22 ms p99 against 32–34
ms and 55–60 ms with 500, and deliver 14.52–14.60 Gbit/s against
14.33–14.45.

TCP through the tunnel (loopback, eight workers, eight streams each way,
two alternating pairs, [runs](../../benches/tcp-owner-reserve.txt)) is unchanged:
9.66 and 9.43 Gbit/s with the margin against 9.47 and 9.41, at 98% of a core
per Gbit/s in both. The loopback check at sixteen workers per daemon with
thirty-two flows, the gate configuration (two alternating pairs,
[results](../../benches/loopback-sixteen-workers-owner-reserve.json)), is
unchanged too: 14.33 and 14.58 Gbit/s in total at 21G against 14.49 and
14.54. So is the 9000-byte outer path with sixteen workers and one tag
([results](../../benches/loopback-outer-9000-owner-reserve.json)): 25.30 and 25.31
Gbit/s against 25.21 and 24.58, no direction above 13.8. Balanced lanes, below, rescue the same four-flow point
by a different route.

### Balanced lanes on the decision workload, revisited

Four flows hash onto two of the four lanes in each direction, so two
workers carry each direction's transmit work. `daemon.balance_flows`
(off by default; round-robin lanes per new flow) spreads them over all four.
Stated beforehand: if the decline comes from that concentration, balanced
lanes keep 5G delivery each way at or above the 2G level. `3178088`, 1 GiB
`memory_limit`, two alternating pairs per flow count
([four flows](../../benches/decision-balance-flows-four.json),
[sixteen](../../benches/decision-balance-flows-sixteen.json)):

| Flows, offered | Hash lanes L→R / R→L Gbit/s | Balanced lanes L→R / R→L Gbit/s |
| --- | --- | --- |
| 4, 2G | 1.30–1.32 / 1.61–1.72 | 1.47–1.93 / 1.94 |
| 4, 5G | 0.92 / 1.27–1.32 | 1.90 / 1.59–1.77 |
| 16, 2G | 1.59–1.68 / 1.68–1.70 | 1.76–1.91 / 1.81–1.93 |
| 16, 5G | 2.03–2.09 / 1.61–1.66 | 1.70–2.00 / 1.81–1.85 |

With four flows balanced lanes double 5G L→R and lift the 5G total from
2.2–2.3 to 3.5–3.7 Gbit/s; 5G no longer delivers less than 2G, so the
plateau holds. With sixteen flows they raise 2G by 10–15% and leave the 5G
total about level (3.55–3.81 against 3.69–3.70) while moving capacity from
L→R to R→L. On November 11 balanced lanes cost the loopback overload check
and the directions hash lanes favoured up to 14%, which is why the switch is
off. Rerun on `3178088` (QinQ, eight workers, sixteen 44-segment flows, two
alternating pairs, [results](../../benches/loopback-balance-flows-3178088.json)):
at 21G hash lanes deliver 5.54–5.86 / 6.30–6.43 Gbit/s and balanced lanes
5.07–5.33 / 5.42–5.57, about 12% less in total, at 920–935% of a core
against 810–850%. Both deliver the 4G warm-up in full, balanced lanes at
about 7% more CPU. The trade holds: balanced lanes rescue few flows on the
routed path and cost the loopback check. The decision belongs to the user
(ROADMAP).

After the read margin landed, balanced lanes still add delivery for four
flows, now by spreading rather than by rescue (`3b9e86f`, two alternating
pairs, [results](../../benches/decision-balance-flows-four-margin.json)): totals
of 3.63–3.91 Gbit/s at 2G against 3.08–3.11 with hash lanes, and 3.91–3.95
at 5G against 3.25–3.29, about 20% more, at more CPU.

For one flow at 7.5 ms with 1% loss (`424f4f8`, two alternating pairs,
[results](../../benches/lossy-one-flow-balance-flows-424f4f8.json)), balanced
lanes deliver 1.25–1.92 / 1.39–1.93 Gbit/s at 5G offered against 0.96–1.03 /
0.98–1.04 with hash lanes, but by striping the flow: they reorder 0.88–2.46
million frames per direction against 35,000–59,000. Reactive traffic inside
the tunnel would pay for that reordering, which `udp_load` does not.

The same holds on the decision workload. The runs above record 0.39–1.10
million reordered frames per direction with balanced lanes for four flows
and 0.10–0.40 million for sixteen, against 0.5–22 thousand with hash lanes.
Each reader keeps its own flow table, so when tun moves a flow's reads
between readers, the next reader gives the flow another lane. The
reader-change diagnostic ([patch](../../benches/tap-reader-changes-diagnostic.patch),
[counts](../../benches/balance-flows-reader-changes.txt); four flows, 5G, one
run each) shows tun doing exactly that: a flow's reader changes 23–30 times
in 20 s with hash lanes and 75,000–103,000 times with balanced lanes, whose
changing lanes keep moving the reverse direction's writes, which tun's
reads follow. Part of balanced lanes' gain is therefore striping single
flows, at that reordering cost. A flow table shared by a session's readers
would keep each flow on one lane.

### A flow table shared by all readers (exploratory)

An exploratory patch ([patch](../../benches/shared-flow-table-exploratory.patch),
behind an environment variable, a process-wide direct-mapped table of
atomic slots claimed by compare-and-swap) gives every reader the same flow
table. Stated beforehand: if per-reader tables cause the striping, the
shared table cuts reordering and reader changes by an order of magnitude.
Profile build with the reader-change counter, four flows at 5G, two rounds
of three arms ([results](../../benches/shared-flow-table-four-flows.json),
[reader changes](../../benches/shared-flow-table-reader-changes.txt)):

| Four flows, 5G | L→R / R→L Gbit/s | Reordered frames per direction | Reader changes (left, 20 s) |
| --- | --- | --- | --- |
| Hash lanes | 1.15–1.19 / 1.92–2.00 | 1,240–23,600 | 26 |
| Balanced, per-reader tables | 1.62–1.64 / 1.92–1.99 | 258,000–699,000 | 54,764 |
| Balanced, shared table | 1.98–2.00 / 1.92–1.94 | 1,330–3,010 | 24 |

The shared table keeps flows on their readers and lanes, removes the
striping, and delivers the most L→R of the three. On the loopback overload
check (two rounds, [first](../../benches/shared-flow-table-loopback.json),
[second](../../benches/shared-flow-table-loopback-2.json)) it does not remove
balanced lanes' cost: 10.83 and 10.30 Gbit/s at 21G against 11.47 and 12.31
with hash lanes and 10.68 and 11.14 with per-reader tables, with little
reordering in any arm. That cost, 6–16%, comes from elsewhere, and not
from CPU: in the release runs above
([results](../../benches/loopback-balance-flows-3178088.json)) the busiest thread
with balanced lanes runs at 77–81% of a core against 97% with hash lanes,
yet delivers less. The same runs' counters (21G point, per daemon) point
at frame lifetimes instead: with balanced lanes each side expires
329,000–377,000 sent frames before their ACK and 181,000–208,000 frames
before sending them, against 4,000–5,000 sent and none unsent on the hash
left side (the hash right side, the direction hash lanes leave weaker,
expires 124,000–186,000 sent and 98,000–180,000 unsent). Balanced lanes cut
socket overflows (470–970 against 380–4,080) and repairs. So with every
worker transmitting and receiving, frames wait past their 20 ms lifetime
floor in queues and for ACKs. The floor itself is not the limit: with
balanced lanes in both arms, a 50 ms floor
([patch](../../benches/frame-lifetime-floor-50-exploratory.patch), stated
beforehand as needing 5% more at 21G, one pair,
[results](../../benches/loopback-balanced-lifetime-floor-50.json)) delivers 10.59
Gbit/s against 10.67 with 20 ms. The expiries are a symptom. A `trace` run
of each arm at the 21G point
([counts](../../benches/loopback-balance-flows-trace.txt)) shows the cause: with
balanced lanes the senders wait on the congestion window 35–37% of the
point (hash lanes: 1% left, 16% right) and BBR spends 37–44% in
ProbeBW_DOWN, while 385,000–468,000 sent frames reach their lifetime
unacknowledged and only 15,000–16,000 packets are declared lost. In-flight
space fills with packets that are never acknowledged, so the window, not
CPU, holds balanced lanes back on this check. The release runs' counters
(appended to the same file) narrow down why the ACKs never arrive: ACK-buffer
drops and coalescing look alike in both arms, but with balanced lanes each
daemon defers 29,000–32,000 ACK sends per point, against 0–97 with hash
lanes. A deferral means the send attempt submitted no datagram. ACKs and
other non-handshake control records always go out on lane 0's socket, and
balanced lanes give lane 0 its round-robin share of the data, so the
leading hypothesis was ACKs waiting behind data on that socket; the refusal
diagnostic below places the wait in lane 0's packet history instead.

An exploratory build that keeps lane 0 out of the balanced rotation
([patch](../../benches/balanced-skip-lane0-exploratory.patch), stated beforehand
as needing an order of magnitude fewer deferrals and 5% more at 21G; one
pair, balanced lanes in both arms,
[results](../../benches/loopback-balanced-skip-lane0.json)) confirms it: ACK
deferrals fall from 28,636 / 32,346 to zero, expired sent frames from
322,000 / 277,000 to 221,000 / 44,000, and the 21G total rises from 10.74
to 13.45 Gbit/s, above any hash-lane run today (11.47–12.31). A second
pair in reverse order ([results](../../benches/loopback-balanced-skip-lane0-2.json))
repeats it: 13.40 against 10.75. Hash lanes meet the same problem at
overload, less often: in the read-margin decision matrix
([results](../../benches/decision-baseline-3b9e86f.json), first repeat) the right
daemon defers 1,173 ACK sends at sixteen flows and 2G, 12,590 at 5G, and
1,654–3,288 at four flows past 2G, while the left defers none. Keeping ACKs
off busy data sockets is therefore an overload fix for every lane policy.
On the decision workload the lane-0 exclusion keeps balanced lanes' gain
even with three lanes left for four flows: at 5G it delivers 2.10 / 2.05
Gbit/s against 2.09 / 1.79 with lane 0 in the rotation (one pair,
[results](../../benches/decision-balanced-skip-lane0.json)). With sixteen flows at
5G it is level: 1.85 / 1.97 against 1.89 / 1.86 (one pair,
[results](../../benches/decision-balanced-skip-lane0-sixteen.json)). Against hash
lanes directly on the loopback check (one pair in one container,
[results](../../benches/loopback-hash-vs-balanced-skip-lane0.json)) it delivers
14.43 Gbit/s at 21G against 11.32, at 1,017% of a core against 773%, and a
reverse-order pair repeats it, 14.61 against 11.92
([results](../../benches/loopback-hash-vs-balanced-skip-lane0-2.json)): the
old loopback objection to balanced lanes turns into a 27% lead once ACKs
stay off the busy lane. Balanced
lanes' loopback cost was ACKs held back by data on lane 0.

The socket is not where they wait. A diagnostic that counts each refusal
cause in `Worker::send_record`
([patch](../../benches/control-refusal-diagnostic.patch), profile build, one run
of each arm, [counts](../../benches/control-refusals.txt)) finds no socket
failures in any arm. With balanced lanes it records 21,585 and 36,552
refusals by lane 0's sent history against 21,488 and 36,403 deferred ACK
sends, and 8 and 4 refusals by the control budget. Hash lanes refuse
nothing on that run. Control records take their packet numbers from lane
0's history, so when data fills that history up to its unacknowledged
floor, ACKs cannot be numbered. Sending control ahead of data on lane 0
would not help; control records need a history that data cannot fill. A
proper fix does that for every lane policy (hash lanes put data on lane 0
too), and needs tests, both suites and the full bars before it lands. The
shared flow table needs tests, a memory charge for the table and the full
bars before it can land.

## Whether the single QinQ reader limits the loopback check (November 11)

On both sides of the loopback check every TAP read lands on one worker, and
that worker runs at 98%. The gaps table blamed it for the limit. Ten-second
probes at 21 Gbit/s requested (current build, one run each, not acceptance
data) show that the concentration depends only on the tag depth. Without tags,
and with one tag whether the TAP's transmit VLAN offload is on or off, reads
spread evenly over all eight readers. With two tags every read lands on queue
3 on both sides, also with that offload off. tun picks a queue from the flow
dissector's symmetric hash, so a constant queue means the dissector produced
the same keys for every flow. A reading of the kernel source, not a trace,
suggests why. For locally routed traffic the inner tag is already in the
packet, and the network header points past it at the IP header. The
dissector parses the second tag at that offset, reads the IP header as a
VLAN header, and stops before the addresses and ports. The daemon cannot
choose the queue: tun's only other steering is eBPF, which the design
excludes.

The same probes cast doubt on the explanation itself. With the input spread,
no worker passed 89%, yet the 21G point delivered no more than with every
read on one worker.

Stated before measuring, the loopback check with one tag (1,518-byte frames,
the same 1,500-byte inner MTU) against the usual two tags, same build, three
interleaved repeats: if the single reader limits the check, then with one tag
both direction medians rise beyond the QinQ range. If they do not, the gaps
table's explanation is wrong and the limit lies elsewhere.

[Three interleaved repeats](../../benches/tap-loop-vlan-depth.json), 21G point,
medians with ranges:

| Tags | L→R Gbit/s | R→L Gbit/s | Reordered frames L→R / R→L | Busiest thread L / R |
| --- | --- | --- | --- | --- |
| Two (QinQ) | 5.852 (5.659–6.212) | 5.792 (5.565–5.932) | 2,157 / 23,071 | 97% / 83% |
| One | 4.696 (4.641–5.361) | 5.025 (4.486–5.371) | 1,287,132 / 1,363,218 | 82% / 84% |

With one tag both medians fall instead of rising, and reordering grows 60 to
600 times. The hypothesis fails as stated, but the comparison changed two
things at once. In the harness, flow j runs from port 51000 + j to 52000 + j
in both directions. tun's symmetric hash orders addresses and ports
separately, so by our reading of the source the two directions of flow j
share one hash. tun then sends each flow to the queue the daemon last wrote
the other direction on. Those writes come from whichever worker received the
outer packet, so without the QinQ misparse a flow's input moves between
readers. Each reader hashes onto its own lanes, so the flow changes lanes and
arrives out of order. QinQ input stays put because its hash never matches a
written flow. One tag therefore spread the input and also kept moving every
flow.

A `profile` build run once on the QinQ check shows the reader (worker 3)
idle 32% of its lifetime, which includes the warm-up point and setup; its
thread time at the 21G point is 95–97%. Of its busy cycles, reading the TAP
takes 18%, sender service 18%, frame flushes 17%, TAP writes 13% and packet
draining 10%. Worker 0, which runs the controllers, idles 62%, and worker 5
does nothing.

The harness now takes `REVERSE_PORT_OFFSET`, which moves the right-to-left
flows to their own ports so each direction hashes on its own. Stated before
measuring, with an offset of 2000 in both arms, three interleaved repeats:
if the single reader limits the check, one tag lifts both direction medians
beyond the QinQ range without multiplying reordering.

[Three interleaved repeats](../../benches/tap-loop-vlan-depth-ports.json), 21G
point:

| Tags, offset 2000 | L→R Gbit/s | R→L Gbit/s | Reordered frames L→R / R→L | Busiest thread L / R |
| --- | --- | --- | --- | --- |
| Two (QinQ) | 4.798 (4.796–5.006) | 6.125 (5.738–6.151) | 3,010 / 7,032 | 68% / 94% |
| One | 4.599 (4.410–4.631) | 4.540 (4.440–4.910) | 3,504 / 2,158 | 86% / 86% |

With distinct ports one tag spreads reads over six of the eight readers on
each side (first repeat) and flows stay put: reordering is as low as with
QinQ. Both medians still fall below the QinQ range, so the hypothesis fails:
spreading reads the way tun does lowers delivery even when flows stay put.
Spreading costs more CPU per bit: the two daemons together use 909% of a core
for 9.1 Gbit/s with one tag against 882% for 10.9 with QinQ, about 23% more
per Gbit/s, probably because each reader's batches are smaller. The QinQ arm
itself moved between the two port layouts (5.85 / 5.79 before, 4.80 / 6.12
here), so the direction balance depends on placement.

That does not clear the single reader. A run of the usual layout with a
`trace` build of the same commit (one run, 5.84 / 5.73 Gbit/s,
[report](../../benches/tap-loop-trace.json)) shows each direction limited by
something different at the 21G point:

- L→R is input-limited. Its senders hold their flight without asking for a
  grant 81% of the time, mostly with nothing queued. BBR is in ProbeBW_CRUISE
  84% of the time with a mean pacing rate of 16.3 Gbit/s; pacing and the
  window refuse requests only 6% and 2% of the time. The left reader, the
  busiest thread at 96%, cannot feed them, and it spends a further 19% of the point blocked by a
  full packet history.
- R→L is limited by congestion control. The right controller spends 48% of
  the point in ProbeBW_DOWN after 29,345 losses, and its senders are refused
  by pacing 21% and by the window 20% of the time; 170,927 frames expire
  unsent. The left side's 1,613 socket overflows explain few of those
  losses, so their source is not yet known.

So the single reader limits its own direction, and tun's spreading costs more
than it gains. The candidates are a cheaper reader, or spreading inside the
daemon after one large read, for L→R, and finding the R→L losses.

The R→L losses come from the left reader's own socket. Between the trace
run's snapshots the outer UDP layer counts about 1,850 receive-buffer errors,
matching the daemons' socket-overflow counters (1,613 left, 233 right), and
1,548 of the left's are on worker 3, the TAP reader. Each overflow drops a
whole GSO batch, about 12–17 packets at the run's mean datagram size, so they
account for most of the right's 29,345 losses. The right reader receives
only control traffic and barely overflows. The receive buffer is 416 KiB
because the container cannot raise the host-wide `rmem_max`, and the right's
`sendmmsg` calls average about 28 GSO datagrams, roughly 476 KB, per call.

## Receive buffers for a busy reader (November 11)

A worker reads at most eight GRO datagrams per turn from its sockets, and
holds no more than eight until it has processed them, 64 KB of datagrams per
turn. While the TAP reader's turns run long, its socket fills and drops whole
GSO batches. The November 5 audit (item A6) proposed 32 receive buffers. The
candidate sets `RECEIVE_BUFFERS` to 32 and changes nothing else; the pool
stays at 128 buffers per worker, so transmit keeps at least 96.

Stated before measuring, three interleaved repeats each against the current
build: (1) on the loopback check, left socket overflows at the 21G point fall
by at least half, the R→L median rises beyond the control's range, and L→R
does not fall below the control's minimum by more than the control's range
width; (2) on the decision workload, the median relative change over the 24
direction-points is no worse than −2%, and no direction falls below the
control's minimum by more than the control's range width. If both hold, 32
becomes the constant; otherwise the patch is kept in `benches/`.

[Loopback check](../../benches/tap-receive-buffers-32.json), three interleaved
repeats, 21G point:

| Build | L→R Gbit/s | R→L Gbit/s | Left socket overflows | Busiest thread L / R |
| --- | --- | --- | --- | --- |
| Current (8) | 6.126 (6.023–6.126) | 5.617 (5.524–5.795) | 1,405 (1,094–1,610) | 98% / 84% |
| 32 receive buffers | 5.293 (5.175–5.376) | 7.702 (7.506–8.003) | 269 (257–356) | 98% / 96% |

Overflows fall 81% and R→L rises 37%, but L→R falls 14%, far beyond the
control's 0.10 Gbit/s range. Condition (1) fails, so the decision workload
was not run and the change is
[rejected](../../benches/receive-buffers-32-rejected.patch). The total rises 11%,
from 11.74 to 13.00 Gbit/s. The left TAP reader is one worker doing two
jobs, reading every L→R frame from the TAP and receiving the R→L lanes it
owns. With more receive buffers it does more of the second and less of the
first. Neither buffer sizes nor reader spreading through tun fixes that. The
next candidate should move receive work off the worker that reads the TAP,
or split TAP reading inside the daemon, so the two directions stop sharing
one core.

An exploratory build on November 12 ([patch](../../benches/reader-skips-own-lanes-exploratory.patch),
[four alternating pairs](../../benches/tap-reader-skips-own-lanes.json)) made a
worker hash strict-path frames only onto lanes other workers own, so the
single QinQ reader sends nothing itself. Its busiest thread fell from 88–98%
to 81–86%, but L→R moved only from a 5.87 to a 6.01 Gbit/s median, R→L fell
from 6.20 to 5.36, and the left daemon used about 45% more CPU (560% against
390%): handing every frame to another worker costs more than the reader
saves. Not pursued.

Placement alone cannot reach the gate. In the control arm the two daemons
together use 866% of a core for 11.74 Gbit/s, about 0.74 of a core per Gbit/s
counting both ends. Each daemon runs on eight CPUs, so even with perfect
balance the check tops out near 21.7 Gbit/s in total, 10.8 each way. Reaching
20 each way needs the per-bit cost to fall by almost half. The `profile` run
above, summed over every worker of both daemons (both load points, busy
cycles only), shows where it goes:

| Phase | Share of busy cycles |
| --- | --- |
| `service_sender` (grants, and batches sent under them) | 20.9% |
| `flush_taps` (TAP writes) | 14.6% |
| `flush_frames` (packing and `sendmmsg`) | 14.6% |
| `drain_packets` (receive processing) | 11.4% |
| `drain_tap_inputs` | 6.4% |
| `read_socket` | 6.1% |
| `flush_notifications` | 4.9% |
| `read_tap` | 4.8% |
| everything else | 16.3% |

`sendmmsg` itself takes about 11% of busy cycles (53 billion of 488
billion). Both `service_sender` and `flush_frames` pack and send batches.

A [diagnostic patch](../../benches/profile-sender-split.patch), not committed to
`src`, splits `service_sender` into nested phases; one run of the same
check delivered 5.94 / 5.92 Gbit/s
([worker lines](../../benches/tap-loop-profile-split.txt)). Of all busy cycles in
both daemons:

| Inside `service_sender` | Share of busy cycles |
| --- | --- |
| Packing and sending under a grant (`use_sender_permit`) | 10.8% |
| Applying ACK and loss reports to frames (`stage_recovery`) | 7.6% |
| ACK report processing and loss checks | 1.1% |
| Controller owner (`advance`) | 0.4% |
| Claims, sender messages, ACK start | 0.7% |

Sending batches thus costs about 25% of busy cycles in total (10.8% under
grants plus 14.2% in `flush_frames`), and TAP writes another 15%. The
surprise is `stage_recovery` at 7.6%, as much as reading the outer
sockets: for each acknowledged packet it copies the packet's journal
pieces into a zeroed 64-entry array, marks each frame range acknowledged,
pops the journal, and releases frames whose bytes are all acknowledged.
Per-packet bookkeeping for frames that usually span one or two packets is
the next optimisation target, after batch sending and TAP writes.

The same diagnostic build on the decision workload (sixteen flows, without
and with 0.1% loss, one run each, all four load points;
[worker lines](../../benches/tap-decision-profile-split.txt)) delivered 1.94 / 1.54
and 1.93 / 1.44 Gbit/s at 5G and splits differently:

| Phase | No loss | 0.1% loss |
| --- | --- | --- |
| Sending batches (`flush_frames` plus under grants) | 29.9% | 29.3% |
| `read_tap` | 14.9% | 15.0% |
| `flush_taps` | 14.7% | 14.5% |
| `flush_notifications` | 5.8% | 5.8% |
| `read_socket` | 5.7% | 5.6% |
| `drain_packets` | 4.1% | 4.2% |
| `stage_recovery` | 3.2% | 3.2% |

Here individual 1,522-byte frames make TAP reads as costly as TAP writes,
and `stage_recovery` falls to 3.2%. Across both workloads the per-frame I/O
path dominates: sending batches takes 25–30% of busy cycles and TAP reads
and writes another 20–30%. `stage_recovery` matters mainly at loopback
rates.

## Scanning only occupied receive slots for ACKs (November 12)

At 0.5G a `profile` build puts `collect_acks` at 6.0% of busy cycles, of which
building ACKs (`take_ack`) is 0.3%: the rest is the per-turn sweep over all
64 receive slots of each session, most of them empty, with an outgoing-queue
check on each. The candidate keeps a per-session bitmask of occupied slots,
changed only through two `Session` methods, and the sweep jumps over empty
slots while still covering every position once per turn.

Stated before measuring, against the current build: on the decision workload
with sixteen flows, no loss, 0.5G each way, six pairs in alternating order,
CPU per delivered Gbit/s is lower in at least five pairs with a median of −2%
or better; and on the loopback check, four alternating pairs, the 21G total's
median paired change is no worse than −2%. Both kernel suites must pass.

[Six light-load pairs](../../benches/tap-occupied-slots-light.json): CPU per
delivered Gbit/s is lower in all six, median −4.1% (−6.3% to −2.4%).
[Four loopback pairs](../../benches/tap-occupied-slots-loop.json): the 21G total's
median paired change is +8.9%. Both kernel suites pass, including a check
that a sweep starting near the end wraps to an occupied slot. The change
lands.

A follow-up uses the same mask in the two other per-turn sweeps, the TAP
flush and the next-deadline scan, which still visit all 64 slots per
session. Same bar, stated before measuring: six alternating light-load pairs
with CPU per delivered Gbit/s lower in at least five and a median of −2% or
better, four alternating loopback pairs with the 21G total's median no worse
than −2%, and both kernel suites.

[Six light-load pairs](../../benches/tap-occupied-flush-light.json): lower in four
of six, median −2.4%; [loopback](../../benches/tap-occupied-flush-loop.json)
median +1.3%. Four of six misses the bar, so the follow-up is
[rejected](../../benches/occupied-flush-and-deadline-rejected.patch). The pairs
show an order effect: with the candidate first it used 4.5–6.2% less, and
with it second between 1.4% less and 1.7% more. Alternating order keeps the
median fair, but a sign test over six pairs cannot separate a gain of a
couple of percent from it.

## No extra turn after handing sender messages to other workers (November 12)

A `profile` build that counts which phase asks for another turn at 0.5G
([diagnostic patch](../../benches/more-turns-diagnostic.patch)) found 4.57 million
worker turns on the left daemon, of which sender-message flushing asked for an
immediate next turn 1.21 million times and sender service 0.71 million; other
phases almost never did, and due deadlines forced a poll once. Flushing counts
any moved message as progress, including one pushed to another worker's
queue, which creates no work here (the push wakes the target), so the worker
polls and runs every phase again. The candidate counts only messages it
processes itself. A sender waiting for queue room already sets a due retry,
which forces a poll on its own.

Stated before measuring, the same bar: six alternating light-load pairs with
CPU per delivered Gbit/s lower in at least five and a median of −2% or
better, four alternating loopback pairs with the 21G total's median no worse
than −2%, and both kernel suites.

[Six light-load pairs](../../benches/tap-no-extra-turn-light.json): lower in three,
median +0.3%; [loopback](../../benches/tap-no-extra-turn-loop.json) median +1.9%.
The change is [rejected](../../benches/no-extra-turn-rejected.patch): an extra
turn after a remote push costs little, likely because it finds nothing to do
and the next turn blocks. The order effect from the previous section shows
again and more plainly: in every pair the build run first used less CPU per
Gbit/s, by 0.6–5.6% with the candidate first and 1.2–2.2% with the control
first. Light-load comparisons should treat a first-run advantage of about
3% as noise; the occupied-slot sweep that landed won all six pairs in both
orders.

## A configurable loss threshold for random loss (November 12)

At 5% random loss draft 07 delivers under 11% of a 0.5G offer: any loss
round above 2% (BBRLossThresh) bounds inflight while probing, cuts the
short-term bounds, ends Startup and stops ProbeBW_UP. The candidate adds
`daemon.loss_threshold_permille`, default 20 (draft 07's 2%), applied to all
four tests only while `tolerate_random_loss` is on; the queue check still
cuts any loss round whose RTT samples show queueing. The default leaves
behaviour unchanged, so the switch can land on its tests alone; the bar
decides whether the documentation recommends raising it on lossy paths.

Stated before measuring, threshold 100 (10%) against the default, three
interleaved repeats each: (1) on the single-flow target (7.5 ms RTT, 5G
offered) at 5% loss both direction medians at least double and rise beyond
the default's range; (2) at 0.5% and 1% loss no direction median falls
below the default's minimum by more than the default's range width; (3)
against one TCP CUBIC flow at the 1 Gbit/s token bucket with a quarter-BDP
queue (160 packets) and no injected loss, the TCP median does not fall
below the default's minimum by more than the default's range width.

Both arms ran the same binary with different `[daemon]` settings
([target](../../benches/tap-loss-threshold-target.json),
[coexistence](../../benches/tap-loss-threshold-coexist.json)), 5G point, Gbit/s:

| Loss | Default (2%) L→R | Default R→L | 10% L→R | 10% R→L |
| --- | --- | --- | --- | --- |
| 5% | 0.0086 (0.0082–0.0096) | 0.0094 (0.0089–0.0097) | 0.449 (0.391–0.485) | 0.457 (0.456–0.459) |
| 0.5% | 0.923 (0.919–0.938) | 0.975 (0.851–0.977) | 0.927 (0.926–0.948) | 0.976 (0.931–0.988) |
| 1% | 0.928 (0.922–0.939) | 0.949 (0.870–0.989) | 0.900 (0.857–0.907) | 0.923 (0.825–0.934) |

At 5% loss the default collapses to under 10 Mbit/s and the 10% threshold
delivers about 50 times more, so (1) holds. Against TCP CUBIC at the
quarter-BDP bottleneck TCP receives 204 Mbit/s with the 10% threshold
against 205 (195–214) with the default, so (3) holds: the queue check still
yields. Condition (2) fails narrowly: at 1% loss L→R falls 3.0% to 0.900,
0.004 below the allowance of 0.905. The switch lands with the draft's
default; raising it is recommended only where random loss exceeds 2%,
where the default collapses, at a cost of a few percent at 1%. Even at 10%
the 5% row reaches under a tenth of the 5G offer, so that row still needs
FEC or a different response.

A [`trace` build](../../benches/tap-loss-threshold-trace.json) with the 10% threshold at 5% loss (one run, 0.39 / 0.41
Gbit/s) shows what holds it there. BBR spends 91% of the point in
ProbeBW_CRUISE and 5% in ProbeBW_UP, with `max_bw` near 790 Mbit/s but the
short-term bounds in force: `bw_shortterm` about 475 Mbit/s sets the pacing
rate, `inflight_shortterm` about 490 KB, and `inflight_longterm` 825 KB,
against a bandwidth-delay product near 4.7 MB. The smoothed RTT is 7.66 ms
against a 7.55 ms minimum, so no queue builds. Two mechanisms fit. Losing 5%
of ACKs delays the acknowledgement of whole groups of packets by up to the
1 ms ACK interval, which can lift a round's largest RTT sample past the queue
check's 0.94 ms margin and cut the short-term bounds. And with small flights
some rounds exceed 10% loss by chance and lower the long-term bound. An
exploratory run tested the first: the queue check computed from each round's
smallest RTT sample (the patch rejected on November 11) moved the row from
0.425 / 0.468 to 0.470 / 0.479 Gbit/s, about 5% in one run each. Lost ACKs
are at most a small part. The long-term bound, lowered by chance rounds and
regrown only in the short ProbeBW_UP phases, is the likelier limit, which
makes this row a job for FEC rather than another threshold.

Refreshed in the evening on `424f4f8` (read margin, `probe_rtt_ack_delay`
on), two alternating pairs ([results](../../benches/lossy-five-percent-424f4f8.json)):
with the default threshold one flow at 5% loss delivers 0.009–0.017 Gbit/s
each way at 1G and 5G offered; with 100, 0.41–0.44 at 1G and 0.45–0.46 at
5G. Today's other changes leave this row where it was.

## Cost at light load (November 12)

On the decision workload the two daemons spend about 480% of a core per
delivered Gbit/s at 0.5 Gbit/s offered each way, against 190–220% at 2G and
5G (the A/A run's control, all four combinations). A `profile` build at
0.5G, sixteen flows, no loss ([worker lines and counters](../../benches/tap-light-load-profile.txt))
shows why. Over the 20-second point the left daemon wrote 835,700 TAP
writes for about 845,000 delivered frames, USO coalescing covered 2% of
them, each TAP read returned 1.5 frames, each send grant covered 1.45
frames and each `sendmmsg` call about 1.2. Every frame pays its own read,
grant round trip, send and write. Workers block 35–75% of the time, and each
daemon made about a million voluntary context switches, roughly 0.6 per
frame event. At a few microseconds each that is a quarter of a core, not the
2.4 cores each daemon uses. The rest is per-frame syscalls whose kernel work
includes the emulated network: a TAP write carries the frame through the
inner namespace's stack to the receiving socket on the daemon's thread, and
a send carries it through the routed namespaces and netem. At high load
GSO, GRO and USO spread that cost over many frames; at light load each lane
sees about one frame per turn, so they cannot.

Batching more per syscall at light load needs either a hold time (hundreds
of microseconds per lane at this rate) or aggregation across lanes, and
fewer grant round trips needs credit the sender can spend without asking the
owner. Each is a sender change with a latency or pacing trade-off and its
own bar; none is attempted here. This harness also charges the emulated
path's kernel work to the daemons, so the light-load figure overstates what
a real host would pay.

A descriptive comparison, no bar ([three repeats](../../benches/tap-light-load-today.json)):
the build before November 11's efficiency work (`927fe18`) against the
current one (`2af674d`, with sleeping-only wakes and arming the timer only
before blocking), 0.5G each way. With sixteen flows CPU per delivered Gbit/s
fell from 490–498% to 459–473%, about 7%; with four flows it stayed within
noise (739–797% against 749–795%). These runs use the rebuilt generator,
which paces frames evenly instead of in timer-slack bursts. That leaves the
daemons fewer frames per turn, which is the likely reason four flows now
cost more than the 491% the A/A run measured with the old generator.

## Holding idle lanes for a second datagram (November 12)

The light-load profile above puts `sendmmsg` at about 10% of all worker
cycles at 0.5G, about 12,000 cycles per datagram on the emulated routed
path, and each 1522-byte frame takes two datagrams when a lane sends one
frame at a time: 1,384 bytes, then a 130-byte tail alone. A new switch,
`daemon.tx_hold_us` (0, off, by default; at most 1000), lets an idle lane
whose pending frames add up to less than two datagrams wait that long for
more. Held lanes leave the ready queue and their earliest expiry joins the
worker's timer, so a waiting worker sleeps.

Written before running: the decision workload (routed 4.5 ms, bridged
individual QinQ 1522-byte frames, four workers, sixteen flows), one binary,
0.5 Gbit/s each way, hold 0 against 200 µs in eight pairs of alternating
order, then an A/A of 0 against 0, then 5 Gbit/s in three pairs. Bar to keep
the switch: every 0.5G run within 1% of its offer; the hold lower in at
least seven of eight pairs with a median of −5% or better (light-load pairs
show a 3% order effect); the A/A at most six of eight and no better than
−3%; at 5G the median total no more than 7.5% lower
([results](../../benches/decision-tx-hold.json)). CPU per delivered Gbit/s,
both daemons:

| Arm | Pairs lower | Change per pair | Median | Missing L→R / R→L |
| --- | --- | --- | --- | --- |
| hold 0 → 200 µs, 0.5G | 8 of 8 | −6.7% to −3.2% | −5.1% | 0.00–0.01 / 0.00–0.52% |
| A/A, 0.5G | 2 of 8 | −2.8% to +2.0% | +0.4% | 0.00–0.05 / 0.00–0.23% |

At 5G the hold delivers 3.62–3.67 Gbit/s in total against 3.60–3.71
(median −0.8%). The switch meets its bar and stays, off by default. The bar
did not foresee one cost: with the hold, R→L misses 0.29–0.52% of frames in
six of eight runs, against 0.01–0.08% without it. The right daemon's
transmit admission drops rise from 52–608 per run to 32–3,677 (median 190
to 2,281), and a
`trace` run attributes them to `admit_owner_buffers`: an owner refusing
another reader's frames to keep its receive-buffer reserve. Daemon SHA-256:
`80a9d4266f7a8031191e168470a17cd0fb4ec91d16c79a62896b5b803652bc26`.

### Held data and application-limited marking

A `trace` run of each arm explains the drops. Without the hold both
controllers spend 99% of the point in Startup: light load is correctly
marked application-limited. With it the right controller leaves Startup
almost at once (Startup 2%, ProbeBW cruise 47%, up 49%). Held frames are
unsent data, and a group starts draft 07's application-limited bubble only
when new data finds no worker holding any; with sixteen flows some lane is
almost always holding, so no bubble starts, BBR takes its samples as real
bandwidth and paces near the offered rate. Bursts then queue, lanes reach
the fresh-expansion bound, unexpanded TAP inputs pin other readers' buffers
(108 of 128 inputs and 165 pending returns at one owner) and the owners
refuse foreign frames.

The fix follows Linux TCP, which counts under one MSS of unsent data as
application-limited: with the hold on, a worker supplies its group only
from two of its lane's datagrams of unsent bytes, the most a hold keeps.
With the hold off that floor is one byte, as before. Rerun with the same
design and a bar written beforehand, which added: the hold arm's R→L
missing at most the control's maximum plus 0.05 points, and its admission
drops' median within the control's range
([results](../../benches/decision-tx-hold-fixed.json)):

| Arm | Pairs lower | Change per pair | Median | R→L missing | Admission drops, median |
| --- | --- | --- | --- | --- | --- |
| hold 0 → 200 µs, 0.5G | 8 of 8 | −6.8% to −4.9% | −5.5% | 0.00–0.19% (control 0.00–0.04%) | 56 (control 26–328) |
| A/A, 0.5G | 3 of 8 | −1.3% to +4.1% | +2.3% | 0.00–0.13% | |

At 5G the hold delivers 3.56–3.82 Gbit/s against 3.47–3.68 (median +3.6%).
The CPU gain stays, so it never came from BBR leaving Startup, and the
admission drops are back in the control's range. One condition misses: the
worst hold run lost 0.19% of R→L frames against the 0.09% allowed, though
the A/A arm itself reached 0.13%. The fix lands anyway, because it changes
nothing with the switch off and strictly reduces the side effect of the
switch already in the tree (drop median 2,281 to 56, worst R→L missing
0.52% to 0.19%); the switch stays off. Daemon SHA-256:
`cad25b63ce082c48ccd29476e59dd23822362f24beccfc9fb981210fbf4d0e06`.

### What the hold costs in latency

`udp_load` now stamps each payload of at least 22 bytes with its send time
and reports one-way delay ([udp_load.md](udp-load-notes.md)). Measurement,
no candidate, same binary and workload: hold 0 against 200 µs, four pairs at
0.5G and two at 5G, written beforehand with the expectation of up to about
100 µs more at p50 and up to 200 µs at p99 under light load and no change at
5G ([results](../../benches/decision-tx-hold-latency.json)). A first run used
histogram buckets 300 µs wide near the path's 2.25 ms one-way delay and
could not resolve the hold; the generator now uses 64 buckets per power of
two (about 37 µs there) and the run was repeated. One-way delay over each
arm's eight direction-runs:

| Point | Arm | p50 | p99, median (range) | p99.9 range |
| --- | --- | --- | --- | --- |
| 0.5G | hold 0 | 2.39 ms in all | 3.36 ms (3.28–4.59) | 7.1–17.0 ms |
| 0.5G | hold 200 µs | 2.42 ms in seven, 2.39 in one | 3.59 ms (3.41–4.52) | 7.0–14.5 ms |
| 5G | hold 0 | 5.70–6.68 ms | 23–41 ms | 0.21–0.78 s |
| 5G | hold 200 µs | 5.77–6.49 ms | 21–39 ms | 0.25–0.85 s |

At 0.5G the hold adds one bucket, about 33 µs, at the median and about
0.2 ms at p99, as expected, and repeats the CPU saving (−5.2% CPU per
delivered Gbit/s across these pairs). At 5G it changes nothing. Both 5G arms
show a tail no daemon queue can explain: in the first run's receivers 2–8%
of frames arrived more than 10 ms late and up to 1.2% more than 100 ms, and
maxima reach 0.46–2.75 s, beyond the 100 ms lifetime the daemons give any
frame. In the first run three receiver processes reported
the same 3.240 s maximum. The next section traces this tail to TAP queues
left unread and removes it.

Rerun on `5863120` (after the TAP read change below), same bar as the
fixed hold, eight pairs and an A/A in one container
([results](../../benches/decision-tx-hold-5863120.json)): CPU per Gbit/s is lower
in eight of eight pairs (−2.3% to −8.5%, median −6.0%) against an A/A of
five of eight and −0.7%, and admission drops stay within the control's
range, but the hold's R→L loss is again higher: median 0.145% against
0.065%, worst run 0.43% against the 0.22% allowed. The hold costs a small,
repeatable loss, and the switch stays off.

A `trace` run of the fixed hold on `5863120` gives the next lead. Both
controllers stay in Startup 99% of the point, as without the hold, and
spend 1% (one 200 ms episode) in ProbeRTT; yet 33–43% of the frames that
expire do so during ProbeRTT, against none in a control trace. At the
admission drops, the busiest owner holds about 100 unexpanded inputs and
about 100 buffers awaiting return: its lane stops sending while ProbeRTT
caps inflight, expansion stalls behind it, and with a 20 ms frame lifetime
(four RTTs) frames expire within the episode. Why the hold makes ProbeRTT
episodes cost frames and the control does not is still open. It is not the
inflight cap alone: the controllers' max_bw averages 1.15–1.41 Gbit/s in
both traces, so ProbeRTT's half-BDP window still allows about 0.6–0.7 Gbit/s
at 4.5 ms, above the 0.5 Gbit/s offered.

Timelines of both traces in 100 ms buckets settle it, and they show two
separate loss sources:

- In both arms, frames expire in bursts at a fixed 5.1 s period (4.3, 9.4,
  14.5 and 19.6 s into the control point). At each burst both daemons stop
  for about 40–50 ms: no trace record of any kind on any worker of either
  daemon, then sent and input frames expire. A 1 ms sleep loop run beside
  a non-trace build in the container sees gaps at the same 5.12 s period,
  and the same loop on the idle test host does too, with no load and no
  `incus` polling. The test host stalls periodically; CPU steal time stays
  zero. With a 4.5 ms RTT the frame lifetime is its 20 ms floor, so each
  stall expires frames. These bursts account for most of the control's
  light-load loss (about 600 frames per 20 s point), so light-load loss
  bars on this host measure the host as much as the daemon.
- The hold arm's ProbeRTT episode costs frames because its window is too
  small, not because of the hold. In Startup at 0.5G the group carries
  320–380 KB in flight: 4.5 ms of RTT plus about 1 ms of ACK delay. ProbeRTT
  caps the window at half of max_bw × min_rtt. The hold trace's max_bw of
  1.15 Gbit/s gives 326 KB, just short, and admission drops and expiries
  follow for the 200 ms episode. The control's max_bw of 1.38 Gbit/s gives
  390 KB, enough, and its episode costs nothing. In app-limited Startup
  max_bw comes from bursts and lands at 0.6–2.2 Gbit/s in both arms of the
  eight-pair rerun, many runs below the 1.23 Gbit/s that a 0.5G offer
  needs, so either arm can lose frames to ProbeRTT.

The hold's measured loss excess sits on top of these two noise sources;
neither is the hold's doing.

### ProbeRTT's window over min_rtt plus the ACK delay (now on by default)

`daemon.probe_rtt_ack_delay` (first off by default, now on) sizes ProbeRTT's window as
half of max_bw × (min_rtt + 1 ms), the receiver's maximum ACK delay, instead
of half of max_bw × min_rtt. At half the bandwidth the bottleneck queue
still drains. Stated before running: decision workload at 0.5G, hold off,
trace builds, four alternating pairs; frames lost inside ProbeRTT episodes
(plus 50 ms) with the switch on at most 10% of the off arm's, with loss
outside and delivery within the off arm's range
([per run](../../benches/decision-probe-rtt-ack-delay.txt)).

| 0.5G, eight direction-runs per arm | Off | On |
| --- | --- | --- |
| ProbeRTT episodes | 7 | 6 |
| ProbeRTT windows | 342–558 KB | 407–572 KB |
| Episodes with over 100 controller records at the window | 4 | 0 |
| Episodes losing frames | 2 | 1 |
| Admission drops inside episodes | 356 | 72 |

It misses its bar: 72 drops is 20% of 356. The mechanism works: off, four
of seven episodes ran at the window (113–233 records at it, windows of
342–361 KB) and two of those lost frames; on, no episode spent more than 36
records at its window. The one on-arm loss came 120 ms into an episode whose
451 KB window stood above its 353–424 KB inflight, together with 151 sent
frames expiring at once, which matches a host stall rather than the window.
Loss outside ProbeRTT varies more between runs than between arms (on r1 and
r2 dropped 1,680–2,308 frames per direction outside, in bursts such as 1,341
drops in 250 ms), so this host cannot show a loss difference of this size
in four pairs. The switch landed off by default.

With the stall-aware loss from `udp_load` bins it was measured again on a
release build (`3b9e86f`, 0.5G, four alternating pairs,
[results](../../benches/decision-probe-rtt-ack-delay-bins.json)), stated
beforehand as needing the on arm's median and worst missing share outside
stalls (both directions summed per run) no higher than off's. Off: 0.0111,
0.0120, 0 and 0%, median 0.0056%. On: 0.0045, 0.0043, 0.0007 and 0%,
median 0.0025%. Raw loss was lower too (on 0.005–0.009%, off 0.005–0.030%).
The default then had to cost nothing elsewhere, against the same bar as the
read margin ([results](../../benches/probe-rtt-ack-delay-side-effects.json)):

| Check | Off | On | Bar |
| --- | --- | --- | --- |
| Sixteen flows, 2G total | 3.25 / 3.37 Gbit/s | 3.24 / 3.35 | within −5%: −0.7% |
| Sixteen flows, 5G total | 3.70 / 3.79 Gbit/s | 3.66 / 3.68 | within −5%: −1.9% |
| Loopback check, 21G total | 12.27 / 12.40 Gbit/s | 12.33 / 12.59 | within −5%: +1.0% |
| Sixteen flows at 0.5G, CPU per Gbit/s | 428 / 463% | 450 / 464% | at most +3%: +2.6% |

One off run at 0.5G delivered only 0.90 Gbit/s, which flatters its CPU
figure. All pass, and `probe_rtt_ack_delay` is now on by default.

### The hold's loss without host stalls and ProbeRTT

Stated before running: with `probe_rtt_ack_delay` on in both arms, hold 0
against 200 µs, four alternating pairs of trace runs at 0.5G, count loss
(admission drops and expired never-sent frames) outside host stalls (any
gap of 10 ms or more without a trace record from that daemon, plus 60 ms)
and outside ProbeRTT (plus 50 ms). If the hold's median per run lies within
the control's range, its earlier loss excess was those two sources
([per run](../../benches/decision-tx-hold-clean-loss.txt)).

| Frames per run, both daemons | Control | Hold 200 µs |
| --- | --- | --- |
| Outside stalls and ProbeRTT | 16, 134, 294, 760 | 13, 87, 112, 390 |
| All | 411, 515, 1,171, 1,328 | 517, 517, 615, 717 |

Each daemon stalls 3–10 times per point for 215–403 ms in total. The hold's
median outside those windows (about 100 frames) lies within the control's
range, and its total loss is no higher. The hold has no loss of its own at
this point. Its remaining cost is latency, about 33 µs at the median and
0.2 ms at p99 at 0.5G, for 5–6% less CPU per delivered bit there. That is a
policy trade, so the default stays off until the user decides.

### Leaving out stalls without a trace build

`udp_load` now also counts stamped frames in 100 ms bins of send time, with
each bin's largest delay, and `sweep_report` reports the missing share
outside bins where a delay spike shows a stall
(`{lr,rl}_missing_outside_stalls_pct`; benches/udp_load.md). Checked on a
release build, stated beforehand as the tool showing stall bins and the
hold staying within the control's loss range at lower CPU: decision
workload at 0.5G, `probe_rtt_ack_delay` on in both arms, hold 0 against 200
µs, four alternating pairs ([results](../../benches/decision-tx-hold-bins.json)).

| 0.5G, four pairs | Control | Hold 200 µs |
| --- | --- | --- |
| Both daemons, % of a core | 447–460 | 421–422 |
| Missing L→R, all / outside stalls | 0.0002–0.0129% / 0–0.0130% | 0–0.0070% / 0% |
| Missing R→L, all / outside stalls | 0.0146–0.0180% / 0–0.0180% | 0.0069–0.0206% / 0.0069–0.0208% |
| Stall bins per direction | 0–2 | 0–2 |

The hold uses 6% less CPU in all four pairs and loses no more outside
stalls; this session's host stalled less and lost an order of magnitude
fewer frames than the earlier ones. In six of sixteen direction-runs every
missing frame sat in a stall bin.

At 2G, sixteen flows, with the read margin (`3b9e86f`, two alternating
pairs, [results](../../benches/decision-tx-hold-2g.json)), the hold uses 196–198%
of a core per delivered Gbit/s against 201–208% without it, about 3% less,
with delivery (3.23–3.31 against 3.25–3.34 Gbit/s in total) and p99 delay
unchanged.

## Frames seconds old under overload (November 12)

The tail in the latency measurement above is not a start-up event. With
the receive time of each receiver's maximum and of its samples over 100 ms
([output](../../benches/decision-tap-read-gaps.txt)), a 5G run of `5f2db99`
shows late frames from 1 s to 20.4 s into the point, thousands per process,
on the flows of three of four L→R receivers, whose maxima (2.34 s) arrive
within 2 ms of each other; the fourth sees none. Frames that share a TAP
queue would behave this way. A TAP queue of 50 entries instead of 500 cut
the samples over 100 ms about tenfold and p99.9 to 51–68 ms, but left a
1.26 s maximum: the frames wait in the kernel's TAP ring, and the ring
sometimes goes unread for over a second.

A profile build with a read-gap diagnostic
([patch](../../benches/tap-read-gaps-diagnostic.patch)) confirms it. On each
daemon one worker, worker 3, pauses 35–47 times per run for more than
100 ms between reads that return frames, up to 0.74–0.80 s; the others
pause at most a few times. In the loop turns where its TAP reading is off,
the cause is a non-empty input queue (237,000–285,000 turns) far more than
an empty buffer pool (4,000–14,000). `tap_capacity()` returned zero while
any unexpanded input was queued, and worker 3 owns a busy lane, so other
readers keep handing it frames: its queue never empties, its own TAP ring
sits unread, and frames that tun queued there leave seconds later with a
fresh 100 ms lifetime.

The fix gates a worker's TAP reads only on inputs it read itself; frames
another reader handed over are marked when admitted and no longer count.
They occupy the other reader's buffer credit, not this worker's.
Registered before running: on the decision workload at 5G, three
alternating pairs, both directions' p99.9 lower than HEAD's in every pair
and every candidate maximum under 0.5 s; the 5G total no more than 7.5%
lower; at 0.5G CPU per Gbit/s within ±3%; the loopback overload check's 21G
total no more than 7.5% lower
([results](../../benches/decision-tap-own-reads.json)):

| Point | Measure | HEAD | Own reads |
| --- | --- | --- | --- |
| 5G | p99.9 L→R / R→L | 245–428 / 103–210 ms | 48–66 / 30–50 ms |
| 5G | Maximum | 0.35–1.60 s | 53–161 ms |
| 5G | p50 L→R / R→L | 6.0–6.7 / 7.1–8.2 ms | 8.5–9.0 / 6.2–7.1 ms |
| 5G | Total delivered, median | 3.40 Gbit/s | 3.27 Gbit/s (−3.8%) |
| 0.5G | CPU per delivered Gbit/s, median | 471.8% | 471.4% |
| Loopback 21G | Total delivered, median | 10.60 Gbit/s | 10.89 Gbit/s |

It meets every condition and lands. The tail of frames delayed by seconds
is gone; at 5G the L→R median rises about 2.5 ms as the busy worker reads
its ring instead of leaving it, and the R→L median falls by about 1 ms.
Candidate daemon SHA-256:
`376271e953766a9cdff1ceb5bc8bc82f447dcb181826ed9d14e0a34c8cc123dd`.

The bar checked light load only for delivery within 1% of the offer. A
later hold run on this build showed R→L loss at 0.5G of 0.01–0.21% where
earlier sessions had about 0.01%, which suggested eager reads were taking
the buffer headroom foreign admissions need. Two follow-ups settle it:

- A bounded gate ([patch](../../benches/tap-read-bounded-gate-rejected.patch))
  restored the old rule but let handed-over inputs stop reads for at most
  10 ms. Registered before running against both builds
  ([results](../../benches/decision-tap-bounded-gate.json)): at 0.5G it matched
  the old gate (R→L missing median 0.004% against 0.014%, CPU per Gbit/s
  −0.1%), but at 5G its p99.9 was 222–264 ms against 20–44 ms for the
  landed gate, far beyond the allowed twofold, though its maxima stayed
  under 0.4 s. Rejected.
- In one container, six alternating pairs of the old and landed gates at
  0.5G ([results](../../benches/decision-tap-gate-light-load.json)) give R→L
  missing medians of 0.018% and 0.022% and right-side admission-drop
  medians of 130 and 183. The higher loss seen earlier was mostly
  session-to-session variation, so the landed gate shows no clear
  light-load cost. One landed-gate run lost 0.7% / 0.8%: 14.8 s into the
  point every receiver in both directions saw a 150–194 ms delay at once,
  with frames expiring on both daemons, which points at a host-wide stall
  rather than either gate.

### TAP queue length and overload delay

Even with the fix, the loopback overload check holds frames for tens of
milliseconds at 21G: a median one-way delay of 33–52 ms. With GSO input each
TAP ring entry is a whole super-frame of about 64 KB, so a 500-entry ring
can hold about 32 MB per queue. Measurement, no candidate, written
beforehand with the expectation of a several-fold lower median and delivery
within the A/A swing: `5863120`, `TAP_TXQUEUELEN` 500 against 64, two
alternating pairs ([results](../../benches/loopback-tap-queue-length.json)):

| 21G point | 500 entries | 64 entries |
| --- | --- | --- |
| p50 L→R / R→L | 48.8–50.3 / 34.1–36.7 ms | 7.5 / 4.4–5.8 ms |
| p99 L→R / R→L | 95–106 / 62–63 ms | 26–27 / 23 ms |
| Maximum L→R / R→L | 176–204 / 98–104 ms | 76–94 / 33–40 ms |
| Total delivered | 10.87–10.88 Gbit/s | 11.13–11.26 Gbit/s |

At the 4G warm-up, where nothing overflows, both lengths give the same
sub-millisecond medians. Most overload delay is the kernel's TAP ring, not
the daemon, and a short ring loses no delivery here. The daemon leaves the
TAP queue length to the operator; README now recommends a short one.

TCP fills the ring far less. Eight iperf3 TCP streams each way through the
tunnel on loopback, eight workers, two alternating pairs
([summary](../../benches/loopback-tcp-tap-queue-length.txt)): with 500 entries the
total is 8.6–9.3 Gbit/s, the streams' mean RTT 3.1–6.6 ms and the largest RTT
28–72 ms; with 64 entries 9.1–9.7 Gbit/s, 3.1–4.0 ms and 21–28 ms. TCP backs
off on the tunnel's losses (50,000–140,000 retransmissions per direction in
20 s) before it builds a deep ring queue, so the short ring mainly trims the
worst RTTs. The UDP overload case is where it matters. The TAP statistics
show the price of a short ring for TCP: 467 and 172 dropped TSO aggregates
per run with 64 entries, none with 500. In both, TCP's retransmissions run
several times the frames the daemons drop (for example 78,000 against about
7,400 expired or refused L→R frames). These TCP runs used colliding iperf3
ports (explained below), whose reordering held TCP's windows down.

Rerun with distinct ports on `1dd3a4c`, two alternating pairs
([summary](../../benches/loopback-tcp-tap-queue-length-ports.txt)): with 500
entries the total is 9.60–9.87 Gbit/s, mean RTT 5.6–6.7 ms and largest
38–190 ms; with 64 entries 9.71–9.76 Gbit/s, 2.7–28.6 ms and 21–359 ms.
Neither ring drops anything. Without the reordering TCP builds deeper
queues, but they sit in the daemons' transmit queues (frames may wait up
to their 100 ms lifetime in each direction), not in the TAP ring, so the
ring length makes no consistent difference for TCP.

A `trace` run of the same TCP case (500 entries, distinct ports, one run,
9.29 Gbit/s) puts the losses at the receive sockets, not in a send queue.
The left daemon's workers wait for input 75% of the time (right: 58%), on
pacing 8–9% and on the window 3%. Meanwhile 16,646 / 33,127 sent frames
reach their lifetime unacknowledged, and no acknowledgement for them ever
arrives late, so they were lost: the senders declare 2,596 / 2,055 packets
lost and make 3,969 / 3,408 repairs. The receive sockets overflow 178 / 227
times, and with UDP GRO each overflow drops a whole coalesced batch of up
to 64 datagrams, which matches that scale; the container's 416 KiB receive
buffer holds only a few such batches. Frames waiting for repair then fill
the owners' frame stores, and admission refuses 9,787 / 3,963 inputs for
lack of frame slots. TCP through the tunnel on this host is therefore
limited by the same receive buffers as the 20 Gbit/s gate.

Turning UDP GRO off on the receive sockets, so that an overflow drops one
datagram instead of a coalesced batch, was tried as an exploratory patch
([patch](../../benches/receive-gro-off-exploratory.patch),
[runs](../../benches/receive-gro-off.txt)), stated beforehand as needing at least
5% more TCP goodput. Two alternating pairs: 8.27 and 8.54 Gbit/s without GRO
against 9.11 and 9.29 with it, at 133–137% of a core per Gbit/s instead of
99–100%. Without GRO the sockets overflow 22,000–89,000 times per daemon and
the senders repair up to 167,000 packets; per-datagram receive work fills
the buffer faster than coarse drops do. Rejected.

Thirty-two receive buffers per worker instead of eight, rejected on
November 11 for moving capacity between directions on the single-reader
check, were retried on this TCP case with the same 5% bar
([runs](../../benches/receive-buffers-32-tcp.txt)): overflows fall in three of
four daemon-runs, but the total is 8.91 and 9.47 Gbit/s against 9.20 and
9.96. Draining more datagrams per call does not lift TCP here. Rejected
again.

The harness now also records each inner namespace's `/proc/net/netstat`.
One more pair with it ([counters](../../benches/loopback-tcp-tcpext.txt)) showed
TCP seeing a lot of reordering: SACK-detected reordering of 12,000–38,000
events per side in 20 s, and 23,000–64,000 segments queued out of order at
the receivers, with either ring length.

The reordering comes from the harness, not the daemon. Header captures on
both TAPs (new `TAP_CAPTURE` switch, 5 s, counted with
[tcp_reorder.sh](../../benches/tcp_reorder.sh)) show whole 64 KB TSO blocks
overtaking each other: 2,834 events L→R, most under 1 ms late. A diagnostic
`profile` build
([patch](../../benches/tap-reader-changes-diagnostic.patch)) counts, at each
frame's owner, how often a flow arrives from a different TAP reader than
last time: 129,486 and 116,131 changes in 20 s, about one input in eight.
The iperf3 path ran both directions from client port 51000 to server port
5201. tun's symmetric hash then gives a forward flow and its mirror the same
key, the same collision the UDP path already avoids with
`REVERSE_PORT_OFFSET` (see "Whether the single QinQ reader limits the
loopback check" above). tun keeps moving both flows to
the queue last written for either, the frames take different handoff paths
to the owner, and whole blocks pass each other. The iperf3 reverse client
now honours `REVERSE_PORT_OFFSET` too. Two alternating pairs at 500 entries
with offsets 0 and 2000, `6bd024c`
([summary](../../benches/loopback-tcp-port-offset.txt)):

| 20 s, eight streams each way | Offset 0 | Offset 2000 |
| --- | --- | --- |
| L→R / R→L Gbit/s | 3.30–3.52 / 5.73–5.88 | 4.75–5.13 / 4.20–4.24 |
| Total Gbit/s | 9.03–9.40 | 8.99–9.33 |
| SACK reordering events, left / right | 33,381–36,058 / 10,413–13,107 | 20–288 / 20–28 |
| Out-of-order segments queued, left / right | 21,659–23,993 / 54,122–58,111 | 6,554–6,729 / 7,734–11,356 |
| Fast retransmissions, left / right | 75,211–80,656 / 116,851–123,080 | 81,771–83,004 / 51,103–76,284 |
| Segments DSACKed as spurious, left / right | 26,494–31,244 / 8,858–9,940 | 9,004–13,969 / 1,572–1,985 |

With distinct ports the diagnostic counts 19 and 28 reader changes, and
reordering all but disappears. The total stays the same; only the split
between directions moves. Retransmissions stay high, so they are real
losses: with offset 2000 the daemons expire or refuse about 26,000 L→R
frames (22,769 of them worker queue drops) and 53,000 R→L, the same order
as TCP's retransmissions. TCP through the tunnel loses about 1% of its
segments under unlimited load, and those drops, not reordering, are the
open item. The UDP decision workload uses `udp_load`, whose port layout this
does not change.

## Lane-owner alignment for TCP and QinQ (November 12, exploratory)

With distinct ports, 85–94% of TCP inputs still reach their lane's owner
through another worker: tun reads a TCP flow on the queue the daemon last
wrote its ACKs on, and that writer is the receive owner of the ACKs' lane,
`(cookie_low32 + lane − 1) mod n`, while the data's transmit owner is
`(lane − 1) mod n`. A cookie whose low 32 bits are a multiple of the
worker count makes each lane's receive owner its transmit owner on both
ends (the November 8 audit's section 9). Exploratory, two questions, no
landing decision ([runs](../../benches/lane-owner-alignment.txt)):

| Loopback TCP, eight streams each way, eight workers | Default cookie | Aligned cookie |
| --- | --- | --- |
| Total Gbit/s, two pairs in one session | 9.43, 9.62 | 11.23, 11.22 |
| Both daemons, % of a core per Gbit/s | 100.2, 98.7 | 91.0, 91.8 |

Alignment lifts TCP 17–19% at 8–9% less CPU per bit. Letting TCP use
reader-local lanes like UDP on top of it
([patch](../../benches/tcp-local-lanes-exploratory.patch)) gave 9.61 and 9.65
Gbit/s at 96–97% per Gbit/s, worse than alignment alone, and is rejected.
On the decision workload at 5G (three alternating pairs, same binary) the
aligned cookie loses instead: 1.66–1.78 / 1.48–1.54 Gbit/s against
2.00–2.06 / 1.55–1.62 with the default cookie, at about the same CPU per
bit. Per-thread CPU shows why: with alignment one or two workers per daemon
sit at 51–70% while the rest run at 87–98%, against 77–99% for every worker
with the default cookie. Alignment puts each lane's receive work on the worker that
transmits it, so when sixteen flows hash unevenly onto four lanes the busy
lanes' workers carry both directions' load; the default cookie's offset
moves a busy lane's receive work to another worker. On TCP each lane
carries one or two flows and the zero-hop ACK path wins; on the decision
workload the imbalance costs more. Placement helps one workload and hurts
the other, so the receive-owner formula stays.

## Checked indexing in the encoders and batch planner (November 12)

The last stage 4 panic-audit item converts every indexing site that Clippy's
`indexing_slicing` lint reports in `wire.rs` (51) and `pack.rs` (42) to
checked access. Encoders write through a helper that returns
`BufferTooSmall`, decoders and the flow-key parser use `get` and fixed-size
chunks, and the batch planner returns `Frame` on a broken invariant. These
run once per frame or datagram, so a no-regression check, stated before
measuring: eight interleaved loopback pairs against the current build, where
the median paired change must be no worse than −2% for the total and for
each direction; and on the decision workload, three interleaved repeats
meeting condition (2′) from the sleeping-wake section.

The [first loopback check](../../benches/tap-checked-indexing-first.json) failed:
median paired change −4.0% in total, −7.5% L→R and −1.7% R→L, with six of
eight pairs lower. Its decision-workload run was stopped. A throwaway
micro-benchmark on an idle core, timing the touched paths against the
previous commit, found two costs. Building send slices through an
`Iterator::zip`/`filter` chain was slower than the indexed loop it
replaced, and the header check compared `Option<&[u8]>` values, which calls
a generic slice comparison where the original compared three bytes inline.
After rewriting both as plain loops and fixed-size array reads, `flow_hash`
(44–46 ns per frame), batch planning with slices (33–42 ns per packet) and
datagram decoding (22–27 ns) all match the previous commit within noise.
The same bar is applied to a fresh run of the fixed build.

On the [fresh loopback pairs](../../benches/tap-checked-indexing-loop.json) the
median paired change is −1.8% in total, −1.9% L→R and +1.7% R→L, inside
the −2% bar; single pairs still range from −42% to +51% L→R. On the
[decision workload](../../benches/tap-checked-indexing-decision.json) the median
change over the 24 direction-points is 0.0%, but one point fails (2′): four
flows with 0.1% loss at 5G, L→R, delivers 15.43% of its offer where the
allowance ends at 15.46% (control 16.59–17.72%). Before deciding, an A/A run
of the current build against itself, three interleaved repeats on the same
workload, measures how often (2′) fails when nothing changed.

[The A/A run](../../benches/tap-decision-aa.json) also fails (2′) at one point:
four flows without loss at 5G, L→R, delivers 9.6% less than its identical
twin and misses the allowance by a full point of share, while the same
pair's R→L delivers 12.7% more. The median change over the 24 points is
+0.15%, with single points from −9.6% to +12.7%. One failing point, at the
placement-sensitive four-flow 5G points, is what (2′) produces with no
change at all, so the checked-indexing run's single failure, by 0.03 points
of share, is no evidence of a regression. With the micro-benchmark showing
equal per-frame cost and the loopback pairs inside their bar, the change
lands. Both kernel suites pass with it.

The A/A run used a load generator rebuilt from the current source, which
retries sends refused before a receiver binds and includes the November 9
timer-slack fix. Earlier runs used a build older than that fix; every
comparison ran both arms with the same generator, so their relative results
stand, but absolute rates before and after this point are not comparable.

From here on, the side-effect condition (2″) on the decision workload is: the
median relative change over the 24 direction-points is no worse than −2%,
and at most one direction-point fails the share criterion of (2′).

A loopback A/A follows the same idea for the paired loopback bars: eight
interleaved pairs of the current build against a byte-identical copy,
counting how many pairs the copy wins and the median paired change, to show
what the seven-of-eight sign test and the −2% median allowance face with no
change.

[The loopback A/A](../../benches/tap-loop-aa.json): the copy, always run second in
its pair, wins six of eight on the total with a median paired change of
+1.4% (−3.0% to +7.5%), and single directions swing from −11.6% to +18.3%.
Six of eight wins and +2.5%, the result that rejected arming the timer only
before blocking, is what no change produces here, so that rejection stands.
The −1.8% median of the checked-indexing pairs also lies inside this noise.
The second position may carry a small advantage, which would have favoured
every candidate tested second so far. Later paired designs alternate the
order (control first in half the pairs).

Throughput at overload is the wrong metric for an efficiency change. At the
loopback check's 4G warm-up point both arms deliver the whole offer, so
daemon CPU per delivered Gbit/s measures efficiency directly. In the A/A
pairs it spreads from −3.4% to +1.8%. Looking back at the rejected timer
change's pairs (exploratory, not a decision), all eight used less CPU per
Gbit/s at 4G, median −2.3%. A fresh, pre-registered test of that patch on
this metric: eight pairs with alternating order; it lands if its CPU per
delivered Gbit/s at 4G is lower in at least seven pairs with a median of
−1% or better, while the 21G total's median paired change is no worse than
−2%, and both kernel suites pass.

[The fresh pairs](../../benches/tap-arm-only-blocking-cpu.json) (image
`ae7d77ba9538`): CPU per delivered Gbit/s at 4G is lower in seven of eight
pairs, median −2.0% (−5.2% to +0.3%), against the A/A's 5 of 8 and −0.5%. The
21G total's median paired change is +2.3%. Both kernel suites pass. The
change lands, with its blocking decision moved into a tested function.

## Small-frame rows at the current build (November 12)

Stage 2 asks for small-frame burst rows as well as the 20 Gbit/s gate. The
last ones predate recovery and BBR, so this reruns them at `acef86d`: one
container, untagged 64-byte frames (22-byte UDP payloads, 64 segments per
send), sixteen flows, distinct ports per direction, 20-second points at 40
Mbit/s of payload per flow and then unlimited, eight and sixteen workers
alternating, two repeats, 1 GiB `memory_limit`. No candidate, so no bar; the
expectation written beforehand was delivery near the earlier build's 3.49 /
3.35 M frames/s at 40M and 5.87 / 5.74 M unlimited (eight workers,
[UDP lane locality](#udp-controls-and-remaining-declines)), possibly lower
under BBR.
[Results](../../benches/tap-small-frames.json), frames/s L→R / R→L, CPU left /
right:

| Workers | Request | Offered M frames/s | Delivered M frames/s | Missing % | Daemon CPU | Cores per M frames/s |
| --- | --- | --- | --- | --- | --- | --- |
| 8 | 40M | 3.59 / 3.59 | 2.82–2.83 / 2.52–2.62 | 20 / 26–29 | 534–544% / 497–499% | 1.89–1.95 |
| 8 | unlimited | 18.7–19.1 / 18.3–18.4 | 3.24–3.39 / 3.27–3.34 | 82–83 / 82 | 610–638% / 591–612% | 1.85–1.86 |
| 16 | 40M | 3.62 / 3.62–3.63 | 3.31 / 3.50–3.55 | 7.5 / 0.9–2.0 | 750–761% / 693–695% | 2.12 |
| 16 | unlimited | 17.7–18.8 / 18.3–19.1 | 4.23–4.53 / 4.16–4.57 | 76 / 76–77 | 931–961% / 833–873% | 2.02–2.10 |

The expectation failed. Eight workers deliver about 19% less than the
pre-recovery build at 40M and 43% less unlimited, and each frame now costs
1.85–1.95 cores per million frames/s against 1.28–1.33 then (both
daemons' CPU over both directions' frames, from the two earlier unlimited
runs). No queue, admission, handoff or ACK-buffer drops and almost no
socket overflow appear; the missing frames are TAP ingress drops at the
generator side, which the overload rows have always shown. Sixteen workers
add 30–35% unlimited at about 10% more CPU per frame.

A profile build at the eight-worker unlimited point
([profile](../../benches/tap-small-frames-profile.txt)) shows the per-frame cost
is not the whole story. tun's hash spreads sixteen flows over eight TAP
queues unevenly, and a worker with no queue gets no transmit work: on the
left, workers 5 and 6 only receive and wait 65–67% of their cycles; on the
right, worker 4 waits 100% and worker 2 59%. Transmitting workers spend
about 40–50% of their cycles building and sending batches (`flush_frames`
plus `service_sender`). `sendmmsg` averages 3.9 datagrams per call at about
8,900 cycles per datagram.

The other two frame sizes Stage 2 names, same settings at eight workers,
two repeats ([results](../../benches/tap-small-frames-sizes.json)):

| Frame bytes | Request | Offered M frames/s | Delivered M frames/s | Missing % | Daemon CPU | Cores per M frames/s |
| --- | --- | --- | --- | --- | --- | --- |
| 60 | 40M | 4.39–4.42 / 4.41–4.43 | 3.19–3.24 / 2.58–2.60 | 26–27 / 40–41 | 577% / 523–526% | 1.89–1.90 |
| 60 | unlimited | 17.8–18.5 / 17.5–18.1 | 3.41–3.42 / 3.46–3.47 | 81 / 80–81 | 636–638% / 617% | 1.82 |
| 128 | 40M | 0.93 / 0.93 | 0.92 / 0.92 | 0.0 / 0.0 | 212–213% / 195–200% | 2.22–2.24 |
| 128 | unlimited | 16.1–16.9 / 15.4–16.7 | 2.88–3.38 / 2.08–2.23 | 80–82 / 86 | 530–564% / 478–492% | 1.93–1.97 |

Cost is per frame, as expected: 60-byte frames behave like 64-byte ones.
At 128 bytes the reverse direction delivers a quarter to a third less than
the forward one under overload, which the 64-byte rows do not show. Two
repeats cannot say whether that is placement or a real asymmetry.

QinQ adds one more row. The harness needs 16 payload bytes, so with two
tags the smallest frame it can send is the 128-byte size (78-byte payload).
Same settings, `VLAN_DEPTH=2`, two repeats
([results](../../benches/tap-small-frames-qinq.json)): 40M (1.01–1.02 M
frames/s) arrives with 0.1–0.6% missing at 217–235% CPU, and unlimited
delivers 2.18–2.31 / 3.32–3.53 M frames/s at 562% / 593–598% CPU (2.03–2.05
cores per M frames/s), busiest thread 97–98%. The expectation written
beforehand, lower than untagged in both directions, was wrong: the total
(5.63–5.71 M) matches the untagged 128-byte total (5.11–5.47 M), and only
the split differs, with L→R the weaker side here.

One flow, same settings at eight workers, two repeats
([results](../../benches/tap-small-frames-one-flow.json)): 40M (0.23 M frames/s)
arrives with no missing frames at 54–58% / 54–56% CPU; unlimited delivers
0.66–0.67 / 0.61–0.62 M frames/s, 97% missing, with one right-side thread
at 97–98%. That is about four times the 166–176 thousand frames/s single-flow
plateau of the [first small-frame rows](#small-frames), and one thread is
the limit, as expected for a single flow.

Balanced lanes do not help here. Two more alternating repeats at eight
workers, hash lanes against `balance_flows = true`
([results](../../benches/tap-small-frames-balanced.json)), deliver 3.33–3.43 /
3.44–3.48 M frames/s unlimited with hash lanes and 3.30–3.36 / 3.44–3.51 M
balanced, at 643–656% / 622–630% CPU either way, with the busiest thread at
96–98% in every run. That follows from the code: unfragmented UDP with at
most one tag takes a lane owned by the worker that read it
(`prefer_local_lane`, from the UDP lane-locality change), and
`balance_flows` only applies to frames that would otherwise hash across
all lanes. These frames never reach it, so the busiest readers stay the
limit.

So the small-frame rows have two separate costs: about 45% more CPU per
frame than before recovery and congestion control, and one to one and a half
of eight workers per daemon idle because transmit work follows tun's queue
hash. Daemon SHA-256 for the release runs:
`4bb2375fc9c50e33fcf9d0c2591502d4404e1231cbd9c73d2ecd17407a9ab031`.

### Without UDP lane locality (exploratory, rejected)

The obvious candidate is to drop locality so `balance_flows` can spread
these frames. An exploratory patch makes every frame take the strict path
([patch](../../benches/no-udp-locality-exploratory.patch)). The bar was written
before the run: a switch is worth building only if the patch with balanced
lanes raises the unlimited total by more than 10% in both repeats, above
the A/A swing of ±7.5%. Same eight-worker point, three builds alternating,
two repeats ([results](../../benches/tap-small-frames-no-locality.json)), total
M frames/s over both directions and cores per M frames/s:

| Build | 40M total | 40M cores per M | Unlimited total | Unlimited cores per M |
| --- | --- | --- | --- | --- |
| `acef86d`, hash lanes | 5.44–5.45 | 1.92–1.95 | 6.87–6.89 | 1.84 |
| No locality, hash lanes | 5.55–5.68 | 2.13 | 5.11–5.56 | 2.37–2.48 |
| No locality, balanced lanes | 6.25–6.48 | 1.96–1.97 | 5.55–5.64 | 2.22–2.31 |

It misses the bar. Balanced lanes without locality do what the profile
suggested at the paced point: 15–19% more frames at the same cost per
frame, with the busiest thread down from 95–97% to 87–92%. Under overload
the cross-worker handoff costs more than the idle workers return: the
unlimited total falls 18–20%, L→R to 2.17–2.33 M frames/s, and each frame
costs 21–26% more CPU. That is the trade the UDP locality change was made
for, and it still holds at overload. A version that spreads only when
the reader is the bottleneck and the receiving worker has slack might keep
the paced gain. Patch daemon SHA-256:
`83a619c380b222c8e73ba3221c7832d7cf13ec3c39df92da8ce75797a172b299`.

### Spreading only after a full TAP read (exploratory, never fired)

A second exploratory patch tries that narrower version
([patch](../../benches/spread-on-full-read-exploratory.patch)). Frames from a
TAP read that filled a whole maximum-size batch take the balanced path;
other reads keep locality. The bar, written beforehand: unlimited total up
more than 10% in every repeat, 40M not lower, reordering under 0.1%. HEAD
with hash lanes against the patch with `balance_flows = true`, alternating,
three repeats ([results](../../benches/tap-small-frames-spread-on-full-read.json)):

| Build | 40M total M frames/s | Unlimited total M frames/s | Unlimited cores per M | Reordered (unlimited) |
| --- | --- | --- | --- | --- |
| `acef86d`, hash lanes | 5.42–5.54 | 6.38–6.80 | 1.89–1.90 | 0 |
| Spread after full reads | 5.42–5.46 | 6.65–6.75 | 1.83–1.85 | 0–704 |

Both points stay within the A/A swing, but this is not a test of the idea.
The worker counters from the unlimited runs show why: each daemon made
3.74–3.96 M TAP read batches, each holding exactly one read that returned
one UDP super-frame (`tap_gso_reads` equals the batch count). While
super-frames are pending the read limit drops to one, so no batch ever
filled and the patch never took the balanced path; the comparison was in
effect an A/A run. Patch daemon SHA-256:
`70ff19038031db542c7f702d3e80228f76b240905c71995d8f7e3d157bf6d942`.

A second patch used the session's pending TAP inputs as the signal
([patch](../../benches/spread-on-pending-input-exploratory.patch), same design,
three repeats, [results](../../benches/tap-small-frames-spread-on-pending-input.json)):
unlimited totals 6.56–6.80 M frames/s against HEAD's 6.65–6.88 M, 40M
totals 5.46–5.61 M against 5.41–5.45 M. It cannot fire either:
`tap_capacity` returns zero while inputs are pending, so `read_tap` stops
before the check whenever the backlog is non-empty. By construction a
reader is never behind at the moment it reads. A real test needs a
saturation signal from outside the read path, such as how often a read
finds data at once or the reader's share of busy cycles, with a counter
showing how often it fires. Patch daemon SHA-256:
`2ddd8c4ad993888a094bd797c820c315594443a230421b52ccbafc9069451401`.

## Where the small-frame cost comes from (November 12)

The small-frame rows above cost about 45% more CPU per frame than the
pre-recovery build. These runs locate that cost and test four ways to cut it.
All use untagged 64-byte frames, sixteen flows, eight workers and one
container, with cores per M frames/s computed from both daemons' CPU over both
directions' frames.

### Cost history

Eleven builds from `640adda` (the November 5 build behind the 5.87 / 5.74 M
row) to `acef86d`, each at 40M and unlimited, two repeats, the second in
reverse order ([results](../../benches/tap-small-frames-history.json)). The
expectation written beforehand was a step at `c999431`, where sender
histories and pacing grants enter the worker, and another at `d9867fa`,
where payloads are retained until ACK. Unlimited point:

| Build | Change | Total M frames/s | Cores per M frames/s |
| --- | --- | --- | --- |
| `640adda` | before recovery | 9.89–10.02 | 1.34–1.36 |
| `8ac7608` | ACK and sent histories | 9.59–9.64 | 1.39–1.42 |
| `c3e31cf` | pacing flight prefixes | 9.41–9.44 | 1.45–1.46 |
| `c999431` to `d4d45f1` | sender, retention, shared budget | 0.75–1.69 | not comparable |
| `0a1e1f4` | November 10 | 4.84–4.87 | 2.40–2.43 |
| `acef86d` | current | 6.46–6.85 | 1.88–1.98 |

The gap is real in today's harness, not drift: `640adda` still delivers
about 1.5 times as many frames at 70% of the CPU per frame. About 8% of
the cost arrived before the sender. The builds from `c999431` to `d4d45f1`
are paced far below saturation (0.01–0.15 Gbit/s per direction), so their
cost per frame says nothing about the per-frame work, and bisecting inside
that range cannot help. Daemon SHA-256 values are in the JSON hashes file of
each run; the eleven builds were rebuilt from their commits.

### Phase cycles per frame

The phase profiler was ported to `640adda`
([patch](../../benches/profile-640adda-diagnostic.patch)), and HEAD's profile build
gained nested phases inside the transmit path
([patch](../../benches/profile-transmit-split-diagnostic.patch)). One unlimited run
each, same container ([profiles](../../benches/tap-small-frames-cost-profile.txt)),
cycles per frame for both daemons together at the 2.0 GHz timestamp rate:

| Phase | `640adda` | HEAD |
| --- | ---: | ---: |
| Transmit: `flush_frames` and `service_sender` | 760 | 1,383 |
| Transmit: `drain_tap_inputs` | 292 | 342 |
| Transmit: `read_tap` | 156 | 134 |
| Receive: `drain_packets` | 992 | 700 |
| Receive: `flush_taps` | 158 | 322 |
| Receive: `read_socket` | 128 | 143 |
| Loop overhead | about 40 | about 200 |
| Busy total | 2,541 | 3,255 |

The receive side costs about the same; the growth is on the transmit side.
Of HEAD's transmit cycles, `sendmmsg` takes about 560 per frame (kernel work,
including the receiving veth), releasing ACKed frames 280, staging ACKs 180,
and reserving, settling and planning pieces about 215 together.

### Four candidates at overload

Each candidate ran against HEAD in alternating pairs, three repeats, at the
64-byte 40M and unlimited points and a 1514-byte unlimited guard. Bars were
written before each run. Change in cores per M frames/s, HEAD to candidate:

| Candidate | Unlimited, per pair | Unlimited median | 40M median | 1514-byte median total | Bar | Decision |
| --- | --- | --- | --- | --- | --- | --- |
| [Frame layout](../../benches/frame-layout-rejected.patch) | −4.9, −2.2, −0.1% | −2.2% | +0.9% | 9.71 → 9.80 Gbit/s | all lower, median ≥5% | rejected |
| [Release without the cleanup queue](../../benches/hot-release-rejected.patch) | −1.8, +0.4, +1.0% | +0.4% | 0.0% | 9.80 → 9.77 Gbit/s | all lower, median ≥4% | rejected |
| [Expiry heap](../../benches/expiry-heap.patch) | −3.2, −5.6, −1.9% | −3.2% | −3.0% | 10.05 → 10.16 Gbit/s | all lower, median ≥4% | missed; landed after the offer-limited test below |
| [Heap and coverage order](../../benches/compact-frame-state-rejected.patch) | −5.3, −2.1, −0.4% | −2.1% | −5.7% | 9.84 → 9.85 Gbit/s | all lower, median ≥4% | missed |

Results: [layout](../../benches/tap-small-frames-layout.json),
[release](../../benches/tap-small-frames-hot-release.json),
[heap](../../benches/tap-small-frames-expiry-heap.json),
[heap and order](../../benches/tap-small-frames-compact.json).

- The frame layout patch keeps each expiry deadline inside the heap, puts
  `FrameRecovery`'s counters before its 3.4 KB coverage array, and asks for
  huge pages on the large stores. Its profile build moved `sub_cleanup` from
  5.8% to 4.5% of worker cycles and `drain_tap_inputs` down 0.5 points,
  which matches the small end-to-end change.
- Releasing a fully ACKed frame at once, instead of queueing it for cleanup,
  rests on a wrong guess that the cost was cache misses on cold frames. The
  profile shows the cost moved, not removed: `sub_cleanup` fell from 5.9% to
  zero and `sub_stage` rose from 3.7% to 9.4%.
- A release-path split then put about 185 cycles per frame inside
  `Store::release`, mostly the expiry heap: releases remove the oldest frame,
  so the newest entry sinks about ten levels past near-equal deadlines. The
  heap candidate stores nanosecond keys inline and picks the smaller child
  without a branch. Its profile pair confirms part of the mechanism
  (`sub_cleanup` 5.85% to 4.54%, `drain_tap_inputs` 7.14% to 6.66%), and it
  raised unlimited delivery 2.2–6.6%, but its median missed the bar.
- Adding the counter-first `FrameRecovery` layout to the heap, decided as a
  last recombination before the run, missed by more.

Over the heap and combined runs, all twelve paired 64-byte points moved
toward lower cost per frame. The effect is real but 2–3%, below what three
pairs can confirm at overloaded points, where delivery moves with the busiest
reader. The remaining per-frame cost is spread across many small steps of
the recovery path, with no single large target left. Daemon SHA-256: layout
`b381a5da7bee7b181ddc05cf86d73fb652ba808bdd6f008f0398b7ad950115f6`, release
`1ad69a4ee79b9d4f622200647b150765cbf05108b1cce700ee386f8610613b85`, heap
`9a8a5a0deffa0125a762c7d943615cee5f8ab8e248356179dc5a4375c9336f22`, heap and
order `3b7fa971c64bdb14e2ad71f1e5e91cfcc7a2931d2434633372a2a9180c9a4e24`,
`640adda` `79b1225b561254ef27cc3edb495951b6d07ef031b1c869c36cb0bcdc3c1e8979`.

### The expiry heap at an offer-limited point (landed)

Both overload tests used points with 20–80% missing. The project's method
for efficiency changes is different: CPU per delivered unit at an
offer-limited load, in alternating pairs, against an A/A run in the same
container. That method landed the timer-arming change at −2.0%. This third
test of the heap was registered before running as its last: 64-byte frames,
sixteen flows, eight workers, 20 Mbit/s of payload per flow (about 1.8 M
frames/s each way), eight HEAD/heap pairs with alternating order, then eight
A/A pairs of HEAD and a byte copy. The bar: under 1% missing in every run;
the heap lower in at least seven of eight pairs with a median of −2% or
better; the A/A no better than six of eight and −1%
([results](../../benches/tap-small-frames-expiry-heap-offer-limited.json)):

| Arm | Pairs lower | Change per pair | Median |
| --- | --- | --- | --- |
| HEAD → heap | 8 of 8 | −1.2% to −5.9% | −4.2% |
| HEAD → HEAD copy | 4 of 8 | −1.0% to +2.2% | +0.2% |

Every run delivered at least 99.6% of its offer. The heap meets the bar and
lands. Its change is local to the transmit frame store: heap entries carry
their deadline as saturating nanoseconds beside the slot, so sifts never read
frame records, and the sift moves a hole and picks the smaller child without
a branch. Deadlines centuries away share one key, which only orders them
among themselves; `deadline()` still returns the root frame's exact value.
Daemon SHA-256:
`9a8a5a0deffa0125a762c7d943615cee5f8ab8e248356179dc5a4375c9336f22`.

The small-frame rows rerun on `5863120`, which has the heap and the TAP read
change below, two repeats ([results](../../benches/tap-small-frames-5863120.json)):
eight workers deliver 3.24–3.37 / 3.37–3.44 M frames/s unlimited at
1.85–1.86 cores per M frames/s and 2.86–2.88 / 2.62–2.63 M at 40M; sixteen
workers 4.52 / 4.53–4.79 M unlimited at 1.98–2.00. Eight workers are
unchanged from `acef86d` and sixteen slightly better: at overload the busiest
readers, not the per-frame cost, set the rate.

### At the offer-limited point, and compact reassembly sequences (rejected)

A profile of `5f2db99` at the same 20 Mbit/s point, with the transmit split
and a new receive split ([profile](../../benches/tap-small-frames-offer-limited-profile.txt),
[patch](../../benches/profile-transmit-split-diagnostic.patch)), has workers busy
about 40% of their cycles. Of that busy time, receive processing takes 21%
(`drain_packets` 8.3% of all cycles: handing ready frames to the TAP 3.8%,
reassembly admission 3.1%, decoding and the record walk 1.2%), `sendmmsg`
17%, `flush_taps` 9%, TAP input expansion 9%, and releasing and staging
ACKed frames 11% together. TAP writes in both phases make up about a fifth
of busy time, kernel work the daemon issues once per frame.

Reassembly admission is about 280 cycles per 64-byte frame. Once a lane has
seen 65,536 frames, each datagram with new frames moves the terminal
window, and `advance_frames` then reads the sequence of all 64 slots, which
sit inside 10 KB frame buffers; each DATA record's two hash lookups read a
slot's sequence too. A candidate kept the 64 sequences in one 512-byte
array ([patch](../../benches/compact-reassembly-sequences-rejected.patch)). Same
method and bar as the heap, registered before running
([results](../../benches/tap-small-frames-compact-sequences.json)): six of eight
pairs lower, median −0.5% (−4.9% to +3.1%), against an A/A of one of eight
and +0.9%. Rejected: the scans evidently stay in cache while the slots are
in use, so admission's cost lies in the piece copies and index work instead.
Candidate daemon SHA-256:
`cb2da037b1b612faaf5f6fc8c468829c451ed0b5fe3b8c92345b3aa369f37b8e`.

The decision workload is different. At 2 Gbit/s each way it saturates near
1.5 Gbit/s per direction with the busiest worker at 91–94%, and a profile
with the same splits ([profile](../../benches/decision-2g-profile.txt)) puts about
two-thirds of busy cycles in kernel I/O on the emulated path: `sendmmsg`
16–18% of all worker cycles, TAP reads 11–13%, TAP writes 10% and socket
reads 3.5%. Bridged individual frames give no GSO on input, so each frame
pays its own TAP read and, through the routed namespaces and netem, about
one send. The daemon's own work is a minority: ACK staging and reassembly
admission about 3% each, cross-worker queues 2.5–2.9%. Per-frame
bookkeeping is not the lever on this row.

## A 9000-byte outer path on the loopback check (November 12)

Throughput sweeps had capped outer packets at 1500 bytes, though PMTU
discovery and the encoders support 8952-byte UDP payloads. The gate fixes
only the inner MTU. The harness now accepts `OUTER_PAYLOAD_LIMIT` up to 8952
(routed veths get that limit plus 48 as their MTU; loopback carries it
already). Measurement, no candidate: the loopback overload check (1518- or
1522-byte frames, thirty-two 44-segment flows, two generator processes per
direction, distinct ports, 4G warm-up then 21G, 1 GiB `memory_limit`) at
limits 1452 and 8952, alternating, three repeats, `acef86d`
([results](../../benches/loopback-outer-9000.json)). The expectation written
beforehand: about five inner frames per datagram would cut per-datagram
kernel work, raising the 21G total 30–60%. Median (range), 21G point:

| Workers / tags | Outer limit | L→R Gbit/s | R→L Gbit/s | Total | CPU per delivered Gbit/s |
| --- | --- | --- | --- | --- | --- |
| 16 / QinQ | 1452 | 7.32 (7.29–7.76) | 7.33 (7.07–7.66) | 14.83 | 92% |
| 16 / QinQ | 8952 | 10.27 (9.72–11.90) | 13.90 (13.72–15.46) | 25.17 | 61% |
| 16 / one | 1452 | 6.54 (5.85–6.66) | 6.51 (6.33–6.69) | 12.86 | 108% |
| 16 / one | 8952 | 10.78 (9.65–11.19) | 17.82 (15.07–18.44) | 27.47 | 60% |
| 8 / QinQ | 1452 | 4.35 (4.34–4.70) | 6.09 (5.78–6.48) | 10.79 | 84% |
| 8 / QinQ | 8952 | 13.36 (11.92–13.67) | 11.77 (11.02–12.14) | 24.38 | 46% |

The gain beat the expectation: the total rises 70–126%, and both daemons
together spend 34–45% less CPU per delivered bit. At the 4G warm-up, where
both limits deliver everything, daemon CPU falls 21–28%. Outer GSO packets
average 33.8 KB instead of 18.7 KB in the outer namespace's counters. With
the large path eight workers do as well as sixteen. At sixteen no thread
saturates (busiest 76–93%), so CPU no longer sets the limit: reordering
rises to 15–71 thousand frames per direction (1–22 thousand at 1452) and
receive-socket overflows stay at one to four thousand. The single direction reaching 18.4 Gbit/s is
the closest the local gate has come, but no configuration gives 20 each way.

A `trace` build of the sixteen-worker one-tag case at 8952
([report](../../benches/loopback-outer-9000-trace.json); this run delivered
9.07 / 12.75 Gbit/s) shows the same limit as the November 11 trace at 1452.
Both controllers spend about half of the 21G point in ProbeBW_DOWN (0.50 /
0.50, cruise 0.38 / 0.38), and workers wait on pacing 53% / 45% of the time
and on the window 15% / 11%. The senders count 13,327 / 7,822 lost packets,
against 2,180 / 3,416 receive-socket overflows on the far side, and
349,000 / 197,000 frames expire after they were sent. That fits losses
arriving in bursts at overflowing 416 KiB receive buffers, which a root
deployment raises to the 8 MiB the daemon requests. This host cannot raise
them for a test (`rmem_max` is global on Linux 6.8 and not visible inside a
container), and the remote test host has eight CPUs, too few for this check.
Two earlier traced attempts stopped during the warm-up point with no error
in the logs; the archived run completed both points. Trace daemon SHA-256:
`132c39816bcc7ca7aa9da42dc294a84a246d8f0ec3444bc333dce838149a2c9e`.

Later the same day, on `5863120` (after the TAP read change), sixteen
workers with one tag at 8952 deliver 23.7–25.3 Gbit/s in total at 21G with
the 500-entry TAP queue, and a 64-entry queue cuts the median one-way delay
from 172–214 ms to 19–26 ms while delivering 22.5–23.4
([results](../../benches/loopback-outer-9000-5863120.json)). Against the morning's
26–29 Gbit/s this looks like a loss, but an alternating comparison in one
container of `5f2db99` and `5863120` gives 24.0–24.3 and 24.1–25.5
([results](../../benches/loopback-outer-9000-read-gate.json)): the read change
costs nothing here, and the morning's totals reflect session variation.

The routed decision workload (4.5 ms through private routers with netem,
bridged individual QinQ frames, four workers, sixteen flows, 5G offered)
gains as much, written beforehand with the expectation of a large rise
because per-datagram kernel work dominates that row. Two alternating pairs
on `bce6bfe` ([results](../../benches/decision-outer-9000.json)); the first 1452
run failed at start-up with no error in its logs, so that limit has one run:

| Outer limit | L→R Gbit/s | R→L Gbit/s | Daemon CPU | CPU per delivered Gbit/s |
| --- | --- | --- | --- | --- |
| 1452 | 1.96 | 1.56 | 679% | 193% |
| 8952 | 2.80–2.89 | 2.50–2.63 | 650–669% | 123–125% |

Delivery rises 50–56% and CPU per bit falls about 36%, with the busiest
worker still at 95–97%, matching earlier sessions' 3.5–3.7 Gbit/s totals at
1452. Two first runs in fresh containers failed today without log errors
(here and in the traced 9000-byte run). In the failed run every sender
finished but all eight receivers left empty output and the harness could
not signal them: the harness sends receivers SIGUSR1 0.2 s after starting
them, and `udp_load` installed its handler only after allocating its
sequence windows, so a cold start let the default action kill them.
Receivers now install the handler first; two fresh-container first runs
then succeeded.

This changes what the gate needs. At 1500 bytes the per-bit cost has to
halve; a 9000-byte outer path halves it. A deployment whose outer path
carries jumbo frames can expect the larger gain, while the 1500-byte NGN
path cannot use it, so both rows stay in the gaps table. Daemon SHA-256:
`4bb2375fc9c50e33fcf9d0c2591502d4404e1231cbd9c73d2ecd17407a9ab031`.

## Sixteen workers per daemon (November 11, exploratory)

The harness now accepts `WORKERS=16`. One run each, current build, 21G
requested over thirty-two 44-segment flows, distinct ports per direction,
two generator processes per direction and a 1 GiB `memory_limit` (the
256 MiB default refuses sixteen workers):

| Workers / tags | L→R | R→L | Total | CPU L / R | Busiest thread L / R |
| --- | --- | --- | --- | --- | --- |
| 8 / one | 4.50 | 4.83 | 9.33 | 516% / 500% | 81% / 80% |
| 16 / one | 6.53 | 6.13 | 12.66 | 724% / 734% | 76% / 81% |
| 8 / QinQ | 4.71 | 6.05 | 10.76 | 446% / 517% | 64% / 91% |
| 16 / QinQ | 8.16 | 6.70 | 14.85 | 713% / 711% | 76% / 81% |

A follow-up on November 12 repeats the QinQ and one-tag cases at eight and
sixteen workers, three interleaved repeats each, current build, to give the
gaps table medians and ranges instead of single runs (no candidate, no bar).
[Results](../../benches/tap-sixteen-workers.json), 21G point:

| Workers / tags | L→R Gbit/s | R→L Gbit/s | CPU left | Busiest thread left |
| --- | --- | --- | --- | --- |
| 8 / QinQ | 4.40 (4.34–4.53) | 5.94 (5.74–5.95) | 431% | 62% |
| 16 / QinQ | 7.11 (6.90–7.19) | 7.03 (5.85–7.08) | 687% | 75% |
| 8 / one | 4.79 (4.71–4.92) | 4.10 (4.02–4.32) | 529% | 83% |
| 16 / one | 6.33 (6.14–6.33) | 6.19 (6.09–6.33) | 728% | 78% |

Sixteen workers raise the total 36% with QinQ and 40% with one tag.

Doubling the workers raises the total by 36–38%, and no thread saturates,
even with every QinQ read on one worker. A trace of the 16-worker QinQ case
shows both directions held back by BBR (ProbeBW_DOWN 49% and 65% of the
point) after losses that match the far side's receive-socket overflows.
Those overflows persist while the workers have slack: profile counters
show reads almost always finding free buffers and almost never filling
every buffer offered, so the sockets overflow between reads. In the
container the receive buffer stays at 416 KiB, because `SO_RCVBUFFORCE`
needs `CAP_NET_ADMIN` in the initial user namespace and `rmem_max` is
host-wide; a root deployment gets the 8 MiB the daemon requests. Reading
the sockets twice more per turn did not reduce overflows or raise
delivery, and 32 receive buffers made no clear difference at sixteen
workers. The local gate therefore runs with a receive-buffer limit that a
privileged deployment does not have.

## Arming the timer only before blocking (November 11)

A `profile` build that also times `timerfd_settime` shows the loopback check
re-arming each worker's timer about once per turn: 4.0 million calls over
the run (1.5 million left, 2.5 million right) at about 3,300 cycles each,
2.7% of all busy cycles and 70% of the `arm` phase. When work is due at
once, the next deadline is the turn's start time. The worker arms a timer
for that instant, blocks in `epoll_wait`, wakes when it fires, reads the
timerfd and re-arms on the next turn. The candidate polls instead of
blocking when a deadline is already due, and arms the timer only when it
will block. In one profiled run it cut `timerfd_settime` calls by 61% and
44%, the `arm` phase from 3.6% to 2.4% of busy cycles, and `reactor_drain`
from 3.0% to 2.3%.

Stated before measuring, three interleaved repeats each against the current
build, with the bars used for waking only sleeping workers: (1) on the
loopback check the total median rises beyond the control's range and
neither direction falls below the control's minimum by more than the
control's range width; (2′) on the decision workload the median relative
change over the 24 direction-points is no worse than −2%, and no
direction's delivered share of its offer falls below the control's minimum
share by more than the control's range of shares or 0.5 percentage points,
whichever is larger. If both hold and both kernel suites pass, the change
lands; otherwise the patch is kept in `benches/`.

[Loopback check](../../benches/tap-arm-only-blocking-loop.json), three interleaved
repeats, 21G point:

| Build | L→R Gbit/s | R→L Gbit/s | Total Gbit/s |
| --- | --- | --- | --- |
| Current | 6.310 (6.165–6.751) | 6.023 (5.990–6.725) | 12.774 (12.155–13.035) |
| Arm only before blocking | 6.710 (6.553–6.990) | 6.209 (6.189–6.377) | 12.899 (12.762–13.368) |

Both direction medians rise (6.3% and 3.1%), but the total median rises
only 1.0% and stays inside the control's range, which this time spans 7%.
Condition (1) fails. Three repeats cannot resolve a gain of a few percent
against that spread.

A paired design, stated before running it, tests the same builds with more
data: eight interleaved pairs of loopback runs. The candidate passes if its
total beats the paired control's total in at least seven of the eight pairs
(a one-sided sign test, p ≈ 0.035 if the builds were equal), and the median
paired change in each direction is no worse than −2%. Condition (2′) on the
decision workload is unchanged. Both results are reported.

[Eight interleaved pairs](../../benches/tap-arm-only-blocking-paired.json): the
candidate's total beats its paired control in six of the eight, short of
the seven required. The median paired change is +2.5% in total, +3.5% L→R
and +2.7% R→L; the two lost pairs fell 2.1% and 1.0%. The change is
[rejected](../../benches/arm-only-blocking-rejected.patch) as stated, and the
decision workload was not run. The patch also carries the `profile`
counter for `timerfd_settime`. The likely gain is real but no larger than a
few percent, which this harness cannot separate from run-to-run spread
without many more pairs.

## Waking only sleeping workers (November 11)

`flush_notifications` takes 5–6% of busy cycles on both workloads. After any
turn that queued work for another worker, the worker writes that worker's
eventfd, even when the target is busy and will drain its queues on its next
turn anyway. The candidate gives each worker a sleeping flag. A worker about
to block sets it, issues a sequentially consistent fence and checks its
incoming queues once more; a producer that queued work fences, and writes the
eventfd only if the flag is set. One of the two always sees the other, so no
queued work is left asleep. The one notification that follows a shared-state
store rather than a queue push stays unconditional.

Stated before measuring, three interleaved repeats each against the current
build: (1) on the loopback check the row total rises beyond the control's
range and neither direction falls below the control's minimum by more than
the control's range width; (2) on the decision workload the median relative
change over the 24 direction-points is no worse than −2%, and no direction
falls below the control's minimum by more than the control's range width.
If both hold and both kernel suites pass, the change lands; otherwise the
patch is kept in `benches/`.

[Loopback check](../../benches/tap-wake-sleeping-loop.json), three interleaved
repeats, 21G point:

| Build | L→R Gbit/s | R→L Gbit/s | Total Gbit/s | CPU L / R |
| --- | --- | --- | --- | --- |
| Current | 6.004 (5.641–6.100) | 5.796 (5.778–5.812) | 11.817 (11.419–11.896) | 389% / 457% |
| Sleeping-only wakes | 6.122 (5.804–6.469) | 5.756 (5.693–5.996) | 12.118 (11.497–12.225) | 388% / 462% |

The total median rises 2.5%, beyond the control's range. R→L sits 0.022
Gbit/s below the control's minimum, inside the 0.035 allowed by the
control's range. Condition (1) holds, narrowly.

On the [decision workload](../../benches/tap-wake-sleeping-decision.json) the
median change over the 24 direction-points is +0.75%. The largest gains are
at 5G with sixteen flows (L→R +4.4% without loss, +5.6% with) and 2G with
four flows (R→L +12.2% and +11.6%); the largest falls are −3.2% and −3.6%,
inside their control ranges' margins. One point fails condition (2) as
written: sixteen flows without loss at 0.5G, R→L, delivers 0.4929 Gbit/s
against a control range of 0.4936–0.4939, 0.0007 below its minimum where
the allowance is the 0.0003 range width. That point is offer-limited, and the
generator offered 0.15% less in the candidate's runs (0.4977–0.4982 against
0.4987–0.4989); delivered over offered is 98.9–99.0% in both builds. The
candidate fails the bar as written and does not land on this run.

The criterion is degenerate where every repeat delivers the whole offer:
the control's range shrinks to the generator's jitter. A revised condition
(2′), stated before a fresh rerun of both builds: the median relative change
in delivered Gbit/s over the 24 direction-points is no worse than −2%, and
no direction's delivered share of its offered load falls below the
control's minimum share by more than the control's range of shares or 0.5
percentage points, whichever is larger. Condition (1) stands from the
loopback run above. If (2′) holds on the rerun, the change lands.

[The rerun](../../benches/tap-wake-sleeping-decision-rerun.json) passes (2′): no
direction-point fails, and the median change is +0.9%. Sixteen flows at 5G
gain 2.9% / 4.8% without loss and 3.3% / 1.1% with it; the largest falls
are −3.6% and −2.7% (four flows with loss at 5G), inside their control
ranges. One point relies on the 0.5-point floor: sixteen flows with loss at
0.5G, L→R, delivers 98.72% of its offer against a control minimum of
98.98%. Both kernel suites pass with two new tests: a busy owner gets no
eventfd write, and a producer thread pushing 200,000 items never leaves a
blocked consumer asleep. The change lands. Its gain is small, about 1% on
the decision workload and 2.5% on the loopback check, as the 5–6% share of
`flush_notifications` predicted.

## Balanced lanes after the window floor (November 11)

Balanced lanes went back off because the loopback check fell from 6.54 /
2.30 to 1.49 / 1.45 Gbit/s, but that check was then window-limited, which
the window RTT floor has since fixed; one exploratory repeat with the floor
gave 4.63 / 5.40 against 5.39 / 5.92. They also lift the single-flow target
by 50–100% in one exploratory repeat.

Stated before measuring, the current build with the switch off and on,
three interleaved repeats of each workload: (1) decision workload: the
median relative change of the sixteen 2G and 5G direction medians is at
least +5%, and no direction at any point falls below the off range by more
than its width; (2) loopback check: neither direction's median falls below
the off range by more than its width, and the row total falls by no more
than 10%; (3) single-flow target: every 5G direction median rises beyond the
off range. If all three hold, the switch becomes the default.

[Three interleaved repeats of each](../../benches/tap-balance-flows-floor.json):

- Single-flow target: every 5G direction rises beyond the off range, by
  42–58% (1.46 / 1.45 against 0.98 / 1.02 Gbit/s at 0.5% loss, 1.53 / 1.48
  against 0.96 / 1.02 at 1%). Condition (3) holds.
- Loopback check: the total falls 9.9%, inside the allowance, but both
  directions fall below the off range by more than its width (L→R 5.31
  against 5.93–6.51, R→L 5.50 against 5.68–5.83). Condition (2) fails.
- Decision workload: the median change of the sixteen 2G and 5G medians is
  +19.0% (first reported as +17.3%, the lower of the two middle values), the
  formerly starved directions rising up to +121%, but the
  formerly favoured ones fall up to 14% at 5G (sixteen flows without loss
  L→R: 1.87 against 2.16–2.18), and one 0.5G cell dips 1.3%. Condition (1)
  fails.

The switch stays off. It moves capacity from the direction hashing favoured
to the starved one and raises totals, which the bar, written to protect every
direction, does not accept.

A profile of the single flow shows where its gain comes from. With hash lanes
one worker reads the whole flow from the TAP and another sends it all (about
80% busy) while two workers idle. With balanced lanes all four read and send,
each 45–55% busy: the tun driver steers a flow's packets to the queue the
daemon last wrote that flow's reverse direction on, those writes move between
workers, and each new reader's table gives the flow a new lane. Balanced
lanes thus stripe a single flow in effect, which is where its 42–58% comes
from.

## The queue check from each round's smallest RTT (November 11)

The queue check below uses the largest RTT sample in a loss round, so one
sample delayed by a busy host is enough to cut. A standing queue raises every
sample in the round, so the round's smallest sample should separate a queue
from jitter better. Stated before measuring, the candidate (smallest sample)
against the current default (largest sample), both with the switch on, three
interleaved repeats each: (1) at the quarter-BDP bottleneck the competing TCP
median must not fall below the default's range by more than its width; (2) on
the single-flow target at least three of the four 5G direction medians must
rise beyond the default's range and none may fall below it. If both hold the
candidate replaces the check; otherwise it is kept as a patch.

[Three interleaved repeats](../../benches/tap-queue-check-minimum.json): the TCP
median is 185 Mbit/s against the default's 193–222, inside the allowed
margin, but all four 5G target medians fall inside the default's ranges
(1.002 / 1.044 at 0.5% loss, 0.939 / 1.010 at 1%). The candidate is rejected
and kept as [a patch](../../benches/queue-check-minimum-rejected.patch).

The premise was also wrong. The 1.5 Gbit/s target result for tolerance
without the check came from the striping control, built while balanced
lanes were the default, and for one flow balanced lanes choose a different
lane and transmit worker. One exploratory repeat of the current default
shows it: hash lanes deliver 0.98 / 1.06 Gbit/s at 0.5% loss and 0.96 / 1.00
at 1%, balanced lanes 1.50 / 1.45 and 2.01 / 1.62. The queue check gave up
nothing; the single flow's lane placement is worth 50–100%.

## Tolerating random loss only without queueing delay (November 11)

Congestion loss arrives with a filled queue and random loss does not. The
candidate keeps `tolerate_random_loss` but also cuts the short-term bounds
after a loss round whose RTT samples exceed min_rtt by more than
max(min_rtt / 8, 250 µs): about 0.94 ms at 7.5 ms, where a full quarter-BDP
queue adds about 1.9 ms.

Stated before measuring, the switch off (the default) against on with the
candidate, three interleaved repeats each: (1) at the quarter-BDP
token-bucket bottleneck below, the competing TCP median with the switch on
must not fall below the off range by more than its width; (2) on the stage 3
single-flow target (7.5 ms RTT, 0.5% and 1% random loss, 5G offered, four
workers), every direction's 5G median with the switch on must rise beyond the
off build's range. If both hold, the switch becomes the default; otherwise
it stays off.

[Coexistence](../../benches/tap-coexist-queued.json), quarter-BDP token bucket,
Mbit/s over 20 s:

| Switch | Tunnel L→R | Tunnel R→L | Competing TCP L→R |
| --- | --- | --- | --- |
| Off | 641 (636–650) | 818 (806–821) | 212 (199–218) |
| On, with the queue check | 644 (617–664) | 808 (765–827) | 211 (197–213) |

[Single-flow target](../../benches/tap-tolerate-queued.json), 5G point, Gbit/s:

| Loss | Off L→R / R→L | On L→R / R→L |
| --- | --- | --- |
| 0.5% | 0.935 (0.927–0.997) / 0.981 (0.966–0.988) | 1.014 (0.958–1.078) / 1.024 (1.003–1.024) |
| 1% | 0.817 (0.771–0.832) / 0.810 (0.797–0.818) | 0.966 (0.941–0.995) / 1.024 (0.984–1.029) |

Both conditions hold. The TCP flow keeps its share, which the switch without
the check took 20% of, and every target direction rises beyond the off range,
by 4–26%. `tolerate_random_loss` is now on by default. (A 1.5 Gbit/s target
result earlier today came from balanced lanes, not from the missing check;
see the section above.)

## Coexistence with `tolerate_random_loss` (November 11)

The switch cuts the short-term bounds only after a round above 2% loss.
Queue overflow at a shared bottleneck often loses less than that, so a
tolerant sender might keep its rate and starve competing traffic. The
harness now has an optional rate-limited outer bottleneck
(`OUTER_RATE_MBIT`, `OUTER_QUEUE_PACKETS`) and an outer TCP flow through it
(`COMPETING_TCP`).

Stated before measuring: routed 7.5 ms RTT, a 1000 Mbit/s bottleneck each
way with a 640-datagram queue (about one BDP), no random loss, one bridged
QinQ flow each way offered 1 Gbit/s through the tunnel (four workers), and
one Linux TCP CUBIC flow left to right through the same bottleneck. Three
interleaved repeats with the switch off and on. If the TCP flow's median
throughput with the switch on falls below the off build's range by more
than that range's width, the switch harms coexistence and stays off by
default. Otherwise coexistence is no worse at this bottleneck, and the
switch becomes a candidate for the default, to be decided with the target
evidence.

The more adversarial shallow-buffer case was stated before running, with the
same bar: a 160-datagram queue, a quarter of a BDP, everything else
unchanged.

The first runs of both cases were invalid. They set the rate and queue on the
router's netem, whose `limit` also counts packets waiting out the 3.75 ms
delay, about 590 at this rate and packet mix. The "one BDP" run therefore had
about 50 packets of real queue, and the "quarter BDP" run capped the emulated
link itself near 0.3 Gbit/s, which is why both builds then delivered only
about a third of it. The harness now puts a token-bucket bottleneck with a
byte queue on each outer namespace's egress, before the delay line. Alone, the
tunnel fills it (about 800 Mbit/s of inner goodput each way through 1 Gbit/s
with a 160-packet queue, 16 drops).

[Three interleaved repeats per queue](../../benches/tap-coexist.json), Mbit/s over
20 s (tunnel figures are inner goodput):

| Queue | Switch | Tunnel L→R | Tunnel R→L | Competing TCP L→R |
| --- | --- | --- | --- | --- |
| 640 (1 BDP) | Off | 417 (403–423) | 754 (753–761) | 475 (473–492) |
| 640 (1 BDP) | On | 423 (423–425) | 812 (800–821) | 468 (468–470) |
| 160 (¼ BDP) | Off | 629 (628–653) | 812 (803–814) | 223 (207–226) |
| 160 (¼ BDP) | On | 689 (680–707) | 820 (814–825) | 179 (156–188) |

With a one-BDP queue draft 07 and CUBIC share the bottleneck about evenly and
the switch changes nothing. With a quarter-BDP queue the bottleneck drops
about 1,100–1,500 packets per run, the low-loss regime a tolerant sender
ignores: the switch moves bandwidth from TCP to the tunnel, and TCP's median
falls 20%, below the off range by more than its width. The switch harms
coexistence with shallow buffers and stays off by default.

## Arming the worker timer only before sleeping, rerun (November 11)

The first run of this candidate (below) was judged by the flawed criterion.
This rerun uses the current build, with the window RTT floor, and a bar
stated before running: three interleaved repeats of the decision workload;
adopt if the median relative change of the eight 5G direction medians is at
least +3% and no direction at any point falls below the control's minimum by
more than the control's own range width. Otherwise the patch stays rejected.

[Three interleaved repeats](../../benches/tap-lazy-arm-rerun.json). The 5G medians
change by +6.1% / +2.5% (sixteen flows, no loss), +2.7% / +8.0% (sixteen,
0.1%), +4.0% / +5.0% (four, no loss) and +0.3% / +1.2% (four, 0.1%): a
median of +3.3%, which meets the first condition. Every 2G direction is
within or above the control's range. The second condition fails at 0.5G,
where the control ranges are 0.3–1.6 Mbit/s wide: four flows with 0.1% loss
fall to 0.486 / 0.488 Gbit/s against a control of 0.491–0.493, and sixteen
flows without loss L→R to 0.4934 against 0.4941–0.4944. Each of those
candidate cells has one repeat that dipped to 0.471–0.475 Gbit/s, the
bimodal light-load behaviour recorded on November 9, but the bar counts
them. The patch stays rejected. The rerun overlapped by a few seconds with
the start of another container at its very end.

## Sizing windows from at least one ACK delay (November 11)

On the loopback check, traces show the two lane placements differ in BBR's
state, not in CPU. With hash lanes some workers idle, the group is marked
application-limited, BBR never confirms full bandwidth and stays in Startup
with a window averaging 245 MB. With balanced lanes every worker has data,
BBR reaches ProbeBW and its window falls to 208 KB: twice a BDP computed from
a min_rtt of tens of microseconds, plus draft 07's three-quantum offload
budget. At the delivered rate that window implies a feedback loop of about
1.1 ms. RTT samples exclude the receiver's reported ACK delay, but a lane
holds feedback for up to 1 ms (sixteen packets or 1 ms) and loaded workers
batch their own work, so the loop is far longer than min_rtt. Shortening the
ACK delay to 100 µs made both placements worse (0.90 / 0.89 and 5.09 / 1.34
Gbit/s in one run), because it only adds ACK work.

The candidate sizes windows from at least the receiver's maximum ACK delay:
draft 07's BDP uses `max(min_rtt, 1 ms)`. Paths longer than 1 ms are
unchanged. In one exploratory run it moved the loopback check to 5.39 / 5.92
Gbit/s with hash lanes and 4.63 / 5.40 with balanced lanes.

Stated before measuring, three interleaved repeats each: on the loopback
check, the weaker direction's median rises beyond the control's range and
the row total does not fall beyond it; on the decision workload, whose
paths are all above 1 ms, no direction at any point falls beyond the
control's range. If both hold, the floor is adopted; otherwise it is kept as
a patch.

[Loopback check](../../benches/tap-window-floor-loop.json), three interleaved
repeats, Gbit/s:

| Build | L→R | R→L | Total | Busiest thread L / R |
| --- | --- | --- | --- | --- |
| Base | 6.189 (5.845–6.293) | 2.550 (2.546–2.680) | 8.735 (8.524–8.843) | 93% / 75% |
| Floor | 5.487 (5.388–5.652) | 5.698 (5.564–5.788) | 11.216 (11.085–11.275) | 98% / 83% |

The weaker direction more than doubles, the total rises 28%, and the busiest
thread is now saturated: the loopback check is CPU-bound. That half of the
bar holds by a wide margin.

On the [decision workload](../../benches/tap-window-floor.json) six of the 24
direction-points fall below the control's range, by 0.02–2.5%, and two rise
above it. That fails the second half as written, but the criterion was
wrong. Every decision-workload path has a min_rtt of at least 4.5 ms, so
`max(min_rtt, 1 ms)` returns `min_rtt` and the two builds compute identical
windows. For a change that does nothing, the chance that a three-repeat
median falls below a three-repeat control's minimum is one in five per
direction-point (the two lowest of six exchangeable values are both the
candidate's), so "none of 24 below" fails 99.5% of the time; six below and two
above is what chance gives. The floor is adopted on the loopback evidence,
overriding the stated bar, and this note records the override.

Later bars must not use that criterion. A side-effect check should instead
require that the median relative change over all direction-points is within
±2% and that no direction falls below the control's minimum by more than the
control's own range. The lazy-arming decision above used the flawed
criterion and should be rerun with a valid bar.

## Striping one flow across lanes (November 11)

A switch, `daemon.stripe_flows`, off by default, sends each run of sixteen
frames on the strict-hash path to the session's next lane, whatever their
flow, so one flow can use every transmit worker. Frames of one flow then
complete on several lanes and can arrive out of order; the receiver keeps no
reorder queue.

Stated before measuring, on the stage 3 single-flow target (7.5 ms RTT,
0.5% and 1% loss, four workers per daemon, 1G warm-up then 5G offered,
`tolerate_random_loss` on in both builds, three interleaved repeats on CPUs
0–19): with striping, both directions at both loss rates should deliver beyond
the control's range at 5G, with reordering reported. If so the switch is kept
as a stage 5 option, still off by default because reordering harms inner TCP;
otherwise it is removed and kept as a patch.

[Three interleaved repeats](../../benches/tap-stripe-flows.json), 5G point,
medians with ranges:

| Loss | Direction | Control Gbit/s | [Striped](../../benches/stripe-flows-rejected.patch) Gbit/s | Reordered frames, control / striped |
| --- | --- | --- | --- | --- |
| 0.5% | L→R | 1.537 (1.354–1.826) | 1.952 (1.909–1.992) | 1.17M / 2.80M |
| 0.5% | R→L | 1.459 (1.237–2.053) | 1.978 (1.926–1.987) | |
| 1% | L→R | 1.549 (1.539–1.775) | 1.918 (1.746–1.994) | 1.47M / 2.81M |
| 1% | R→L | 1.437 (1.073–1.734) | 1.897 (1.894–1.931) | |

Striping raises every median by 24–36% and narrows the ranges, but the
0.5%-loss R→L median stays inside a control range stretched by one 2.05 Gbit/s
repeat, so the bar rejects it: the switch is removed and kept as a patch.
Reordering roughly doubles. Even striped, one flow stops near 1.95 Gbit/s
with the busiest thread at 88–90%, so spreading the flow over four transmit
workers moves the limit rather than lifting it; the controls already reach
1.5 Gbit/s, up from about 1 Gbit/s on November 10.

## What limits one flow at 7.5 ms (November 11)

Perf cannot run on either test host: here `perf_event_paranoid` is 4, and the
remote Linux 7.0 kernel refuses `perf_event_open` even to root and denies
writes to the sysctl. Sampling with SIGPROF timers on worker threads crashed
the daemon through a jump to address zero, which a plain test thread with the
same timers did not reproduce, so that approach was dropped. Instead a
diagnostics-only `profile` feature adds timestamp-counter cycles per phase of
each worker's loop, `sendmmsg` time, and transmit admission drops by cause,
and prints them when the worker stops.

The workload is the stage 3 target on the remote host: one bridged QinQ flow
each way, 1522-byte frames, 7.5 ms RTT, `tolerate_random_loss`, 5 Gbit/s
offered, two workers per daemon because the host has eight CPUs. Each
direction delivers about 1.5–1.6 Gbit/s at 0.5% loss and 1.6 Gbit/s at none,
so loss is not the limit. The transmit worker spends its cycles in sending
(27–30%), `flush_frames` (17–24%), blocking waits (17–21%), deadline
computation and timer arming (8.6–8.9%), TAP input expansion (8%), buffer
returns (6%) and queue draining (5%). `sendmmsg` itself takes 24% of the
worker at 34 datagrams per call.

Almost every refused frame is refused because the transmit worker's 128
exchange buffers are exhausted (1.5–1.95 million per run, against 28,000–
194,000 for the frame quota and none for the other causes). A `trace` build
shows why: at each refusal 96 of the 119 occupied buffers hold queued,
unexpanded inputs of one frame each, because the lane's 2 MiB unsent backlog
is full. The sender is waiting on pacing (74,006 pacing refusals against
4,142 window refusals in 4.6 s). BBR paces at 1.59 Gbit/s on a 1.54 Gbit/s
bandwidth estimate. In ProbeBW_UP it paces at 1.88 Gbit/s and inflight grows
from 1.2 to 2.0 MB while the estimate stays at 1.52, so a queue forms beyond
the sender: on this host the emulated routed path or the receiver caps one
flow, not the sender's CPU. Giving each worker 512 buffers lowered delivery
by 24–36%, because the longer input queue makes the per-turn deadline walk
and buffer scans costlier.

## Arming the worker timer only before sleeping (November 11)

In the single-flow profile above, the transmit worker spends 8.6–8.9% of its
cycles computing the next deadline and re-arming its timer on every turn. The
deadline walks every queued TAP input and receive lane, so the cost grows
with the queues it is meant to drain. A busy turn polls with a zero timeout
and loops again, so the deadline only matters before a blocking wait.

Stated before measuring: computing the deadline only before a blocking wait
frees that share of a saturated worker. On the decision workload's CPU-bound
5G points, at least half of the directions should rise beyond the control's
range, and no direction at any point may fall beyond it. If both hold, the
change is adopted; otherwise it is reverted and kept as a patch here.

[Three interleaved repeats](../../benches/tap-lazy-arm.json), both builds with
balanced lanes, 5G medians with ranges (Gbit/s, L→R / R→L):

| Flows, loss | Base | [Candidate](../../benches/lazy-arm-rejected.patch) |
| --- | --- | --- |
| 16, 0% | 1.677 (1.544–1.994) / 1.887 (1.868–1.962) | 1.853 (1.795–1.968) / 1.836 (1.788–2.076) |
| 16, 0.1% | 1.795 (1.663–1.836) / 1.665 (1.625–2.066) | 1.869 (1.804–1.937) / 1.886 (1.720–1.906) |
| 4, 0% | 1.407 (1.358–1.827) / 1.313 (1.167–1.920) | 1.784 (1.631–2.176) / 1.621 (1.324–1.783) |
| 4, 0.1% | 1.504 (1.495–1.669) / 1.580 (1.474–1.848) | 1.425 (1.255–2.009) / 1.882 (1.691–1.988) |

Six of the eight 5G medians are higher, but only two clear the control's
range, and two fall below it (sixteen flows without loss R→L, four flows with
loss L→R). At 0.5G and 2G every direction stays within or above range. The
bar rejects the change: three repeats cannot separate it from this workload's
noise. The patch is kept for a later run with more repeats or a less noisy
workload. (Later the same day the "no direction below the control's range"
criterion turned out to fail for a no-op 99.5% of the time across 24
direction-points; see the window floor section above. This decision needs a
rerun under a valid bar, now that the loopback check is CPU-bound and can
show a CPU saving.)

## Round-robin lanes by default? (November 11)

The November 10 run below rejected `daemon.balance_flows` because, at 5G
where both daemons are CPU-bound, the direction that hashing had favored lost
4–18% while every row total rose. That bar treated CPU moving from a favored
direction to a starved one as a loss. This run uses a new bar, stated before
measuring, on the current build (`0a1e1f4`), one binary with the switch off
and on, three interleaved repeats of the decision workload:

- Unsaturated points (0.5G and 2G offered): no direction falls beyond the
  control's range.
- 5G points: no row's total (L→R plus R→L medians) falls beyond the control's
  range of totals, and no row's weaker direction falls beyond the control's
  range for that direction.

If both hold, the switch becomes the default. Otherwise it stays off.

[Three interleaved repeats](../../benches/tap-balance-flows-default.json), medians
with ranges, Gbit/s. "Weaker" is each repeat's lower direction:

| Flows, loss | Offered | Hash L→R / R→L | Balanced L→R / R→L |
| --- | --- | --- | --- |
| 16, 0% | 0.5G | 0.492 / 0.492 | 0.493 / 0.493 |
| 16, 0.1% | 0.5G | 0.4914 (0.4913–0.4917) / 0.4921 (0.4919–0.4925) | 0.4907 (0.4729–0.4914) / 0.4902 (0.4721–0.4912) |
| 4, 0% | 0.5G | 0.475 / 0.475 | 0.492 / 0.491 |
| 4, 0.1% | 0.5G | 0.491 / 0.491 | 0.490 / 0.487 |
| 16, 0% | 2G | 1.519 / 1.523 | 1.838 / 1.799 |
| 16, 0.1% | 2G | 1.540 / 1.506 | 1.728 / 1.800 |
| 4, 0% | 2G | 1.099 / 1.350 | 1.872 / 1.630 |
| 4, 0.1% | 2G | 0.992 / 1.383 | 1.799 / 1.721 |

| Flows, loss (5G) | Hash total | Balanced total | Hash weaker | Balanced weaker |
| --- | --- | --- | --- | --- |
| 16, 0% | 3.423 (3.315–3.427) | 3.582 (3.382–3.590) | 1.377 (1.326–1.391) | 1.729 (1.638–1.788) |
| 16, 0.1% | 3.175 (3.171–3.253) | 3.340 (3.300–3.509) | 1.311 (1.304–1.397) | 1.593 (1.439–1.625) |
| 4, 0% | 2.472 (2.471–2.493) | 2.960 (2.827–3.338) | 0.721 (0.719–0.754) | 1.302 (1.291–1.557) |
| 4, 0.1% | 2.358 (2.208–2.384) | 3.077 (2.632–3.103) | 0.678 (0.655–0.728) | 1.261 (0.911–1.511) |

Every 2G direction rises beyond the control's range, by 12–89%. At 5G every
row total rises by 5–30% and every weaker direction by 16–86%, all medians
above the control's whole range. One point fails the bar: at 0.5G with
sixteen flows and 0.1% loss, the balanced medians sit 0.1–0.35% below a
control range only 0.4–0.6 Mbit/s wide, and one balanced repeat lost 4%.
The switch therefore stays off.

Light load was bimodal in the November 9 noise study, so this point gets a
follow-up, stated before running: five interleaved repeats of the
sixteen-flow 0.1%-loss row only. If the balanced 0.5G medians lie within or
above the control's range in both directions, and the 2G and 5G points of
that row again meet the bar above, the switch becomes the default; otherwise
it stays off.

[The follow-up](../../benches/tap-balance-flows-followup.json), sixteen flows with
0.1% loss, five interleaved repeats (medians with ranges, Gbit/s):

| Point | Hash | Balanced |
| --- | --- | --- |
| 0.5G L→R | 0.4926 (0.4900–0.4934) | 0.4925 (0.4903–0.4932) |
| 0.5G R→L | 0.4923 (0.4888–0.4928) | 0.4925 (0.4920–0.4930) |
| 2G L→R / R→L | 1.542 (1.426–1.553) / 1.501 (1.422–1.571) | 1.896 (1.626–1.922) / 1.767 (1.619–1.884) |
| 5G total | 3.193 (3.168–3.241) | 3.457 (3.343–3.616) |
| 5G weaker direction | 1.335 (1.312–1.366) | 1.672 (1.577–1.783) |

Both 0.5G medians lie within the control's range, and the 2G and 5G points
again clear it. `daemon.balance_flows` was turned on by default.

It went back off the same morning. The loopback overload check (eight
workers, sixteen 44-segment GSO flows each way, QinQ, 21 Gbit/s requested,
[three interleaved repeats](../../benches/tap-balance-flows-loop.json), one binary)
was not part of the bar and should have been:

| Lanes | L→R Gbit/s | R→L Gbit/s | Busiest thread L / R |
| --- | --- | --- | --- |
| Hash | 6.54 (6.14–6.69) | 2.30 (2.23–2.41) | 93.8% / 76.5% |
| Balanced | 1.49 (1.42–1.49) | 1.45 (1.44–1.51) | 53.5% / 56.7% |

Balanced lanes cut L→R by 77% and R→L by 37% while no thread is busy, so
something waits rather than computes; the cause is not yet known. The
decision workload alone cannot adopt a lane-placement change: such changes
must also clear the loopback check.

## Round-robin lanes for new flows (November 10)

The section below shows four flows hashing onto two lanes in one direction.
A switch, `daemon.balance_flows`, off by default, gives each TAP reader a
fixed four-way flow table: a flow's first frame takes the session's next lane
round-robin, and the flow keeps that lane while it sends. It may move only
after a second of silence, beyond any frame's lifetime, so a move cannot
reorder frames. A full table set falls back to the hash lane. A flow the
kernel moves to another TAP queue meets a new reader's table and can change
lanes, which may reorder frames once; the design already accepts this for
reader-local lanes.

Stated before measuring: on the decision workload's four-flow rows, L→R at 2G
and 5G should rise beyond the control's range toward the R→L level, since all
four transmit workers then carry traffic. Sixteen-flow rows should stay within
range or rise slightly. A direction that falls beyond the control's range
rejects the switch.

[Three interleaved repeats](../../benches/tap-balance-flows.json), one binary with
the switch off and on (medians, L→R / R→L, Gbit/s):

| Flows, loss | Offered | Hash lanes | Balanced lanes |
| --- | --- | --- | --- |
| 16, 0% | 2G | 1.520 / 1.525 | 1.855 / 1.749 |
| 16, 0% | 5G | 1.995 / 1.355 | 1.795 / 1.732 |
| 16, 0.1% | 2G | 1.545 / 1.503 | 1.855 / 1.814 |
| 16, 0.1% | 5G | 1.818 / 1.323 | 1.753 / 1.661 |
| 4, 0% | 2G | 0.957 / 1.449 | 1.928 / 1.780 |
| 4, 0% | 5G | 0.745 / 1.774 | 1.706 / 1.459 |
| 4, 0.1% | 2G | 0.941 / 1.365 | 1.706 / 1.834 |
| 4, 0.1% | 5G | 0.732 / 1.628 | 1.306 / 1.381 |

At 2G, where the daemons have CPU to spare, all eight directions rise beyond
the control's range, by 15–101%. At 5G both daemons are CPU-bound, and every
row's total rises, by 5–26%. The direction that hashing had favored falls in
each 5G row: sixteen-flow L→R by 10% and 4%, four-flow R→L by 18% and 15%,
all beyond the control's range, as CPU moves to the other direction. The bar
above rejects the switch on those four directions. It stays off by default,
as stage 5 requires until a candidate shows a win; turning it on by default
would need a new bar, stated first, and a fresh run.

## The four-flow asymmetry is a lane-hash collision (November 10)

Four-flow decision rows have shown L→R near 0.6–0.8 Gbit/s at 5G while R→L
reaches 1.8 in every build since November 9. Per-worker counters from the
application-limited run explain it. Each direction's four flows hash onto
lanes, and a lane's transmit owner is fixed. L→R's flows land on only two
lanes: left workers 2 and 3 send 4.8 and 4.4 GB in 20 s while worker 1 sends
141 KB and runs at 0% CPU. R→L's flows land on three lanes, sent by three right
workers. The kernel's TAP queue steering collides the same way, two flows in
one queue and none in another. Flow tuples and hashes are fixed, so all three
repeats match. With 16 flows on 8 workers about one worker per daemon still
idles by chance; on the loopback check two left workers run at 0% and 6%.
Four-flow rows therefore measure hash placement as much as transport cost.
Balancing a few heavy flows needs flow-aware lane assignment or stage 5's
single-flow striping.

## Three-quantum offload budget (November 10)

A traced loopback overload check (QinQ, eight workers, 44-segment GSO,
21 Gbit/s requested) now delivers 5.32 Gbit/s L→R but 1.54 R→L, and 1.68 R→L
even at 4G offered, with no worker above 81% of a core. The R→L sender is
window-limited half the time: its mean window is 115–128 KB against 380 KB
and more on the left. Its `min_rtt` is 24–38 µs while its smoothed RTT is
74–580 µs, so twice the BDP is only about 20 KB and the window rests on the
offload floor of one send quantum plus the aggregation estimate. Window-limited
delivery then lowers the bandwidth estimate itself.

Draft 07 gives two offload budgets: TCP's three send quanta (one queued at the
sender, one in segmentation offload, one in the receiver's GRO or delayed ACK)
and, in the simplest QUIC case, one, which it says should grow when sends are
scheduled ahead. The design chose one. Here several workers each claim up to
one quantum per syscall batch and the receiver acknowledges every 16
datagrams, so the TCP reasoning applies. The change raises the budget to three
quanta, 192 KB at full rate.

Stated before measuring: on the loopback check R→L delivery should rise beyond
the control's range at both points. On the 4.5 ms decision workload twice the
BDP exceeds 192 KB at every measured rate, so delivery should stay within the
control's range; a fall there rejects the change.

On the [loopback check](../../benches/tap-offload-loop.json), three interleaved
repeats (medians, L→R / R→L, Gbit/s):

| Offered | Current head | Three quanta |
| --- | --- | --- |
| 4G | 3.93 / 2.64 | 3.96 / 3.95 |
| 21G | 6.15 / 1.64 | 5.77 / 2.81 |

R→L rises beyond the control's range at both points, by 50% and 71%. At 21G
L→R falls 6%, just below its range: the left daemon also receives the larger
R→L stream, and its busiest worker stays near 90% of a core. The sum rises 10%.

The first three-repeat [decision pass](../../benches/tap-offload-budget.json) put five
directions 0.3–6% below the control's range and one 6% above. The bar above
would reject that, but at these rates the floor cannot bind, so a second
independent pass checked whether the falls replicate. They did not: that pass's
two clear falls, 5% and 5.5%, were in cells the first pass had within or at
its range, and no cell fell clearly in both. Pooled over all six repeats per
build, every one of the sixteen medians lies within the control's six-repeat
range. Adopted. Draft 07's TCP budget becomes the transport's; design
section 9 records the change.

## Stage 3 loss sweep (November 10)

[One pass](../../benches/tap-loss-sweep.json) over the routed path at 4.5 and 7.5 ms
RTT, with no loss, 0.1%, 1% and 5% loss, each independent and in bursts of
four datagrams (netem's Gilbert model at the same mean rate). Four bridged
QinQ flows offer 0.5, 2 and 5 Gbit/s in aggregate on four workers. Both arms run
the same binary, with `tolerate_random_loss` off and on. This is a
characterization, not a decision: the 2G points are bimodal, and the two
lossless arms, which run identical code, differ by up to 25% in one direction.

Delivery, L→R / R→L in Gbit/s:

| RTT | Loss | 0.5G, draft | 0.5G, switch | 2G, draft | 2G, switch |
| --- | --- | --- | --- | --- | --- |
| 4.5 ms | none | 0.493 / 0.493 | 0.469 / 0.469 | 1.126 / 1.382 | 0.886 / 1.604 |
| 4.5 ms | 0.1% | 0.492 / 0.493 | 0.494 / 0.494 | 1.039 / 1.411 | 1.054 / 1.438 |
| 4.5 ms | 0.1%, bursts | 0.489 / 0.491 | 0.493 / 0.494 | 1.025 / 1.509 | 1.029 / 1.597 |
| 4.5 ms | 1% | 0.484 / 0.488 | 0.488 / 0.487 | 0.514 / 1.510 | 0.681 / 1.738 |
| 4.5 ms | 1%, bursts | 0.467 / 0.466 | 0.420 / 0.479 | 0.658 / 1.137 | 0.784 / 1.294 |
| 4.5 ms | 5% | 0.024 / 0.006 | 0.022 / 0.008 | 0.013 / 0.014 | 0.008 / 0.010 |
| 4.5 ms | 5%, bursts | 0.034 / 0.046 | 0.057 / 0.057 | 0.050 / 0.041 | 0.020 / 0.033 |
| 7.5 ms | none | 0.471 / 0.460 | 0.492 / 0.492 | 0.876 / 1.634 | 1.019 / 1.248 |
| 7.5 ms | 0.1% | 0.491 / 0.491 | 0.494 / 0.494 | 1.045 / 1.434 | 1.116 / 1.314 |
| 7.5 ms | 0.1%, bursts | 0.490 / 0.492 | 0.490 / 0.493 | 1.006 / 1.372 | 0.944 / 1.495 |
| 7.5 ms | 1% | 0.466 / 0.480 | 0.490 / 0.493 | 0.458 / 1.517 | 0.895 / 1.505 |
| 7.5 ms | 1%, bursts | 0.445 / 0.451 | 0.482 / 0.454 | 0.694 / 1.128 | 0.697 / 1.149 |
| 7.5 ms | 5% | 0.012 / 0.039 | 0.026 / 0.009 | 0.005 / 0.006 | 0.009 / 0.006 |
| 7.5 ms | 5%, bursts | 0.043 / 0.043 | 0.056 / 0.059 | 0.030 / 0.025 | 0.030 / 0.018 |

At 0.1% loss nothing changes measurably. At 1% the light 0.5G points still
deliver 89–99%, and the 2G L→R direction loses about half under draft 07 with
independent loss; the switch recovers part of it, as on the single-flow
target. The 5G points are CPU-bound overload in every row, as on the decision
workload.

At 5% loss delivery collapses to 0.5–11% of even the 0.5G offer, with either
arm, at both RTTs, independent or in bursts. A traced single flow at 7.5 ms
and 5% loss shows why: within three seconds `inflight_longterm` falls from
104 KB to 6–15 KB, a handful of datagrams per round, and `max_bw` follows the
window down from 311 Mbit/s to 10–20 Mbit/s. Repairs do deliver; measured loss
stays near 6%. Draft 07 reads sustained loss above its 2% threshold as
congestion, so every probe cuts the long-term bound and the controller never
recovers. Holding throughput at 5% random loss needs either a loss-agnostic
response or forward error correction, one of stage 5's candidates in the
roadmap.

## Tolerating random loss below BBR's loss threshold (November 10)

Draft 07 cuts `bw_shortterm` and `inflight_shortterm` after any loss round
outside bandwidth probing, to the larger of the round's delivery and 70% of
the old bound. Under steady random loss nearly every round loses something, so
Cruise ratchets the bound down to the latest round's delivery and never back
up; traced 1% runs pace at about half of `max_bw`.

A switch, `daemon.tolerate_random_loss`, off by default, deviates from the
draft: the cut applies only when the ACK that ends the loss round shows more
than 2% loss over its flight, the test the draft already uses to stop probing.
A round that loses more than 2% still cuts at once; lower loss is left to the
probing bound, `inflight_longterm`.

Stated before measuring: on the single-flow target with the switch on,
delivery at 0.5% and 1% loss should rise beyond the control's range in every
direction, toward the generator's 2.5 Gbit/s or the daemons' CPU. On the
decision workload the 0% rows have no loss rounds, so they cannot change, and
the 0.1% rows should stay within or above the control. If target delivery
does not rise, the short-term bounds are not the limit and the switch is
rejected.

Both arms run one binary; only the switch differs. On the target,
[three interleaved repeats](../../benches/tap-single-flow-random-loss.json) on CPUs
20–31 (medians, L→R / R→L, Gbit/s):

| Loss | Offered | Draft 07 | Switch on |
| --- | --- | --- | --- |
| 0.5% | 1G | 0.800 / 0.901 | 0.895 / 0.974 |
| 0.5% | 2.4G | 0.685 / 0.924 | 0.841 / 1.022 |
| 1% | 1G | 0.486 / 0.798 | 0.836 / 0.941 |
| 1% | 2.4G | 0.436 / 0.779 | 0.790 / 0.977 |

All eight directions rise beyond the control's range, by 8–81%. The limit
moves to CPU: with the switch on, the right daemon's busiest worker runs at
95–97% of a core. One flow hashes to one lane and so to one transmit worker,
and each 1522-byte frame needs two 1452-byte datagrams, so a single flow
stops near 1 Gbit/s per direction, about 170 thousand datagrams per second
on one core. Reaching 5 Gbit/s with one flow needs the design's stage 5
candidate, striping one flow across lanes, and a generator that can offer it.

On the [decision workload](../../benches/tap-random-loss.json), with the switch off
as control:

| Flows, loss | Offered | Switch off | Switch on |
| --- | --- | --- | --- |
| 16, 0% | 2G | 1.564 / 1.602 | 1.568 / 1.652 |
| 16, 0% | 5G | 2.136 / 1.511 | 2.156 / 1.510 |
| 16, 0.1% | 2G | 1.639 / 1.606 | 1.575 / 1.620 |
| 16, 0.1% | 5G | 1.960 / 1.425 | 2.144 / 1.498 |
| 4, 0% | 2G | 1.282 / 1.438 | 1.299 / 1.374 |
| 4, 0% | 5G | 0.830 / 1.796 | 0.830 / 1.812 |
| 4, 0.1% | 2G | 1.122 / 1.434 | 1.180 / 1.401 |
| 4, 0.1% | 5G | 0.806 / 1.752 | 0.785 / 1.777 |

The 0% rows run identical code; their medians still land 2–3% outside the
other arm's range in two directions, which shows this run's noise. At 0.1%
loss, sixteen-flow 5G rises 9% and 5% beyond the control's range and four-flow
2G L→R rises 5%; sixteen-flow 2G L→R sits 1% below, within that noise. CPU is
unchanged.

The switch meets its bar and is kept, off by default. Coexistence with
competing flows is not measured: a flow that ignores loss below 2% may take
more than its share from draft-07 or loss-based neighbours. Turning it on by
default needs that measurement.

## Application-limited bubbles from unsent data (November 10)

The rarer warm-up failure in the step 5 target below is traced. In a traced
1% loss run at 1 Gbit/s offered, one direction delivered 0.21 Gbit/s where
the other three traced repeats delivered 0.42–0.45. Its controller left
Startup on the first data ACK, 11 ms after traffic began, with a bandwidth
estimate of 4.9 Mbit/s left over from the sparse traffic before the load
started, then took five seconds of ProbeBW cycles to pass 0.2 Gbit/s. Stage 3
had listed the cause as open: only ProbeRTT ever marked an
application-limited bubble, so ACKs of idle-period sends counted as full
rounds without growth and completed the three-round plateau before any load
arrived.

The change implements draft 07's detection with the shared budget. Each
worker tracks its unsent fresh bytes per path group and holds a bit in the
group's mask while it has any. New data that finds the mask empty, inflight
below the window, none of this worker's frames waiting for repair, and no
refused admission since the worker last held unsent data marks the bubble at
delivered plus inflight. Sends stamp their records from that marker until the
published delivery count passes it. A worker sees other workers' unsent data
through the mask but only its own repairs.

Stated before measuring: every traced 1% run should leave Startup near or
above 1 Gbit/s, with no early exit. On the target workload, with ACK
coalescing as control, delivery should stay within or above the control's
range, since only warm-up and light-load samples change. The decision
workload keeps backlogs on every worker, so it should be neutral there; a
direction falling beyond the control's range rejects the change.

Four traced repeats at 1 and 2 Gbit/s offered with 1% loss left Startup with
max_bw at 1.2–1.8 Gbit/s in all eight directions. On the target,
[three interleaved repeats](../../benches/tap-single-flow-app-limited.json) on CPUs
20–31 (medians, L→R / R→L, Gbit/s; the 2.4–2.6 Gbit/s rows are what one
generator offers when asked for 5 Gbit/s):

| Loss | Offered | Coalescing | Plus application-limited bubbles |
| --- | --- | --- | --- |
| 0.5% | 1G | 0.526 / 0.767 | 0.594 / 0.922 |
| 0.5% | 2.4G | 0.519 / 0.888 | 0.575 / 0.919 |
| 1% | 1G | 0.234 / 0.614 | 0.448 / 0.768 |
| 1% | 2.5G | 0.461 / 0.734 | 0.444 / 0.794 |

The control collapsed in four 1% directions, to 0.19–0.40 Gbit/s; the new
build's lowest repeat is 0.41. Six of eight directions rise beyond the
control's range and two stay within it. The first repeats overlapped the
decision run below on CPUs 0–19; both builds were interleaved.

On the [decision workload](../../benches/tap-app-limited.json), coalescing as
control:

| Flows, loss | Offered | Coalescing | Plus application-limited bubbles |
| --- | --- | --- | --- |
| 16, 0% | 2G | 1.612 / 1.621 | 1.596 / 1.614 |
| 16, 0% | 5G | 2.164 / 1.467 | 2.179 / 1.507 |
| 16, 0.1% | 2G | 1.622 / 1.614 | 1.622 / 1.594 |
| 16, 0.1% | 5G | 1.965 / 1.464 | 1.979 / 1.447 |
| 4, 0% | 2G | 1.083 / 1.422 | 1.360 / 1.456 |
| 4, 0% | 5G | 0.761 / 1.906 | 0.815 / 1.873 |
| 4, 0.1% | 2G | 1.084 / 1.426 | 1.144 / 1.492 |
| 4, 0.1% | 5G | 0.773 / 1.782 | 0.818 / 1.769 |

Four directions rise beyond the control's range, by 3–26%, and eleven stay
within it. Sixteen-flow 2G L→R sits 0.06% below the control's minimum, which
the stated bar counts as a fall; the margin is a twentieth of the control's
own 1.3% spread, so I treat it as noise. Adopted.

One cost was not predicted. At the 0.5 Gbit/s points, light load is now
application-limited, so the controller stays in Startup as draft 07 intends,
paces at 2.77 times its estimate, and sends frames as they arrive instead of
batching them behind pacing. Claims rise 1.6–3.7 times, to about 1.4 frames
each, and daemon CPU rises from 179–238% to 232–245% with unchanged
delivery. At 2G and 5G, CPU is within a few percent of the control. Batching
while application-limited is left to stage 5's efficiency work.

## Whole-plan claims and ACKs routed to their peer owner (November 10)

Two changes follow the shared-budget results, measured on the decision
workload in one interleaved run with the shared budget as control:

- **Whole-plan claims.** A claim takes the plan up to the smaller of one
  quantum and the whole window, and waits rather than claiming only the part
  that fits the window's remaining room. Stated before measuring: fewer,
  larger sends should cut claim counts and CPU without lowering delivery; if
  delivery falls beyond the control's range in most directions, reject it.
- **ACK lanes.** Each ACK leaves on the transmit lane whose peer receive owner
  is the peer's transmit owner of the acknowledged lane, sent by that lane's
  owner with a 4 MiB/s control ceiling per worker. Stated before measuring:
  incoming ACK-buffer drops should fall sharply, the busiest worker should
  leave saturation, and 2G and 5G delivery should rise beyond the whole-plan
  build's range in most directions. If drops fall but delivery does not move,
  the report round trip, not ACK forwarding, is the limit.

The container image was refreshed to a newer Ubuntu noble build between these
runs and the previous section's; both builds in each comparison share one
image.

[Three interleaved repeats](../../benches/tap-whole-claim-ack-lanes.json) compared the
shared budget, whole-plan claims, and whole-plan claims plus ACK lanes in a
first, steered form: every ACK left on the lane mapped to the peer's owner,
handed there by its receive owner. Medians at 2G and 5G:

| Flows, loss | Offered | Shared budget | Whole-plan claims | Plus steered ACK lanes |
| --- | --- | --- | --- | --- |
| 16, 0% | 2G | 1.539 / 1.572 | 1.493 / 1.590 | 1.446 / 1.499 |
| 16, 0% | 5G | 1.808 / 1.562 | 1.804 / 1.519 | 1.999 / 1.622 |
| 16, 0.1% | 2G | 1.579 / 1.474 | 1.600 / 1.485 | 1.538 / 1.472 |
| 16, 0.1% | 5G | 1.801 / 1.404 | 1.785 / 1.414 | 1.813 / 1.432 |
| 4, 0% | 2G | 1.043 / 1.528 | 1.059 / 1.540 | 0.973 / 1.651 |
| 4, 0% | 5G | 0.628 / 1.861 | 0.710 / 1.524 | 0.615 / 1.775 |
| 4, 0.1% | 2G | 1.044 / 1.461 | 1.081 / 1.490 | 1.184 / 1.222 |
| 4, 0.1% | 5G | 0.590 / 1.821 | 0.618 / 1.500 | 0.742 / 1.311 |

Whole-plan claims stay within the control's range in thirteen of sixteen
directions and lose about 18% beyond it in four-flow 5G R→L, with and without
loss. They do not meet the stated bar and are rejected; their loopback benefit
stays a diagnostic. The steered ACK lanes cut sixteen-flow ACK-buffer drops by
60–70% but move delivery between directions, with new outliers near 0.6 Gbit/s.

The simpler [own-lane form](../../benches/ack-own-lane-rejected.patch), where each
receive owner sends its ACKs on one of its own lanes, was then compared with
the shared budget alone ([data](../../benches/tap-ack-own-lane.json)). It cuts
ACK-buffer drops by 40–70% but shifts delivery between directions: four-flow
2G L→R falls from 0.990 to 0.625 and 1.039 to 0.756 while R→L rises from 1.487
to 1.944 and 1.513 to 1.899; sixteen-flow 2G falls 5–9% and 5G rises 3–8%. Six
directions move up beyond the control's range and six down. Rejected.

Per-thread CPU explains why moving ACK work around does not help. At
sixteen-flow 5G every worker on both daemons runs at 79–99% of a core, with
55–65% of that in the kernel. That kernel time includes the harness itself:
transmitting into a veth runs the routed netem path in the sender's context.
TAP input is also uneven, one left worker reading three million frames in 20 s
and another ten thousand. On this workload the transport now sits near step
3's no-coordinator ceiling of 2.0–2.3 Gbit/s on four cores; the remaining
limit is per-frame CPU on individual frames, not coordination.

A [report pool](../../benches/report-pool-rejected.patch) of four reports per worker,
completing a lane's report state at handoff so its next ACK need not wait for
worker zero's round trip, changed nothing on the single-flow target below.
Rejected.

### Audit step 5 target, measured

The target is one flow at 5 Gbit/s over 7.5 ms with 0.5% and 1% loss on four
workers. [Three repeats](../../benches/tap-single-flow-loss.json) of the shared budget
(L→R / R→L, Gbit/s):

| Loss | Offered | Delivered |
| --- | --- | --- |
| 0.5% | 2.45–2.73 / 2.49–2.73 | 0.81–0.89 / 0.84–0.89 |
| 1% | 2.48–2.82 / 2.40–2.86 | 0.70–0.79 / 0.75–0.80 |

One generator process offers only about 2.5 Gbit/s for a single flow, so the
5 Gbit/s point cannot be offered with this harness. The daemons are not
CPU-bound here (127–146% of 400%). Even at 1 Gbit/s offered, 20–30% of frames
go missing. A traced run at 1 Gbit/s and 1% loss shows why: the controller
spends 83% of the time in ProbeBW Cruise, nearly always in recovery, pacing at
about 0.48–0.55 Gbit/s with max_bw stuck near 68 MB/s and the window near one
BDP. Draft 07 cuts its short-term bounds after any loss round outside probing,
so steady random loss pins the rate; the owner's backlog then refuses
200–590 thousand input frames per run. The same run drops 11,516 ACK records
(20–25 thousand per untraced run), which delay delivery evidence and can turn
into spurious losses. Early warm-up points also show a rarer failure: one
direction falls to about 1% delivery at 0.125 Gbit/s offered with zero repairs
sent while its pacing rate collapses.

### More ACK boxes, and coalescing

Stated before measuring: eight times the ACK-transfer boxes, 32 per worker,
should remove the drops and raise delivery on the target. If the rate stays
pinned without drops, the controller's response to random loss is the limit.

[32 boxes alone](../../benches/tap-single-flow-ack-boxes.json) cut drops from 15–27
thousand per run to about one thousand, but delivery fell by about 30% in
every direction, to 0.50–0.56 Gbit/s. The extra boxes let stale ACKs queue
behind a lane's busy report, so the owner applied old evidence late. Rejected
on their own.

Coalescing keeps one waiting ACK per lane. A newer ACK for a lane whose
earlier ACK still waits replaces it, and the older box goes back to its sender
at once; the `ack_coalesced` counter counts these replacements, which are not
drops. With 32 boxes and coalescing, [the target](../../benches/tap-single-flow-coalescing.json)
drops no ACKs and gains 6–9% at its 2.5 Gbit/s point with 0.5% loss. At
1 Gbit/s with 1% loss, two of three left-to-right runs collapsed; the section
above traces that to Startup.

On the [decision workload](../../benches/tap-ack-coalescing.json), three
interleaved repeats with the shared budget as control (medians, L→R / R→L,
Gbit/s):

| Flows, loss | Offered | Shared budget | Coalescing |
| --- | --- | --- | --- |
| 16, 0% | 2G | 1.503 / 1.586 | 1.588 / 1.588 |
| 16, 0% | 5G | 1.832 / 1.506 | 2.156 / 1.493 |
| 16, 0.1% | 2G | 1.521 / 1.463 | 1.646 / 1.616 |
| 16, 0.1% | 5G | 1.845 / 1.318 | 1.966 / 1.426 |
| 4, 0% | 2G | 0.967 / 1.508 | 1.302 / 1.364 |
| 4, 0% | 5G | 0.638 / 1.868 | 0.803 / 1.860 |
| 4, 0.1% | 2G | 1.029 / 1.503 | 1.104 / 1.451 |
| 4, 0.1% | 5G | 0.584 / 1.840 | 0.762 / 1.760 |

ACK-buffer drops fall from 24–106 thousand per run to none. Ten directions
rise beyond the control's range, by 5–37%. Three fall below it: four-flow 2G
R→L by 10%, four-flow 5G R→L with loss by 4%, and sixteen-flow 5G R→L by 1%.
Summed delivery rises 6%. Adopted. One repeat's four-flow 5G point with loss
overlapped an unpinned compile on the host; it has the cell's lowest offered
load and delivery, and the other two repeats lead to the same conclusion.

## Replacing grants with a shared send budget (November 9)

Design section 9's replacement sender is now the runtime's. Workers claim
inflight and pacing credit from their group's atomic budget immediately before
each syscall and keep each send's delivery snapshot in a per-worker record slab.
Lane owners settle ACKs and losses locally and send worker zero one report per
ACK chunk. Worker zero applies reports and publishes limits; it no longer issues
grants or commits sends in order.

Stated before measuring: if grants and ordered commits were the limit, 2G and
5G delivery should rise toward the no-coordinator diagnostic below. Confirmation
needs gains beyond production's min–max range in most 2G and 5G directions,
with 0.5G staying at or under about 1% missing. If nothing moves beyond that
range, the replacement does not remove the limit. If the busiest worker then
saturates while ACK-buffer drops grow, the ACK hub is next: every ACK still
leaves one worker on lane 1 and reaches one peer worker.

[Three interleaved repeats](../../benches/tap-shared-budget.json) against unchanged
production `f7db9dc`, delivered Gbit/s L→R / R→L (medians):

| Flows, loss | Offered | Production | Shared budget |
| --- | --- | --- | --- |
| 16, 0% | 0.5G | 0.493 / 0.493 | 0.493 / 0.492 |
| 16, 0% | 2G | 1.191 / 1.031 | 1.446 / 1.575 |
| 16, 0% | 5G | 0.969 / 1.151 | 1.755 / 1.463 |
| 16, 0.1% | 0.5G | 0.487 / 0.485 | 0.491 / 0.492 |
| 16, 0.1% | 2G | 0.907 / 0.884 | 1.465 / 1.403 |
| 16, 0.1% | 5G | 0.767 / 0.945 | 1.754 / 1.276 |
| 4, 0% | 0.5G | 0.490 / 0.492 | 0.493 / 0.492 |
| 4, 0% | 2G | 0.942 / 1.273 | 0.898 / 1.482 |
| 4, 0% | 5G | 0.568 / 1.304 | 0.582 / 1.862 |
| 4, 0.1% | 0.5G | 0.484 / 0.487 | 0.492 / 0.491 |
| 4, 0.1% | 2G | 0.700 / 1.002 | 0.888 / 1.481 |
| 4, 0.1% | 5G | 0.482 / 1.058 | 0.565 / 1.761 |

Fourteen of the sixteen 2G and 5G directions rise beyond production's whole
min–max range, by 16–129%. The two that do not are four-flow L→R at 2G and 5G,
whose ranges overlap production's. At 0.5G with 0.1% loss, median missing
falls from 1.6–2.2% to 0.64–0.75%; without loss both builds stay near 0.5%.
The hypothesis is confirmed, and the replacement is adopted.

The next limit shows in the same runs. The busiest worker on each daemon now
sits at 94–98% of a core at 2G and 5G, against 68–96% for production, and
daemon CPU rises with the delivered rate. Incoming ACK-buffer drops grow from
1–45 thousand per run to 25–103 thousand: the peer worker that receives every
ACK packet runs out of transfer buffers while lane owners wait on worker zero's
report round trip. Roadmap item 2, ACKs from receive owners, and the ACK-box
pool of audit step 5 address this.

The zero-delay loopback overload check regresses. In
[two interleaved repeats](../../benches/tap-shared-budget-loopback.json) at 21 Gbit/s
requested each way, production delivers 2.50–2.81 / 1.91–1.96 Gbit/s and the
shared budget 1.97–2.42 / 1.46–1.48. Its busiest thread reaches only 55–59%
of a core, so CPU does not explain the loss. Audit step 1 keeps this check as
an overload signal, not an adoption basis, so the decision above stands, but
the regression is unexplained. One lead: the shared budget makes 30–50% more
claims than production made grants (246–284 thousand against 181–199 thousand
on the left) while delivering less, so each send averages about 20 KB against
about 35 KB. Eight workers splitting a small zero-RTT window into partial
claims would explain that. Candidates to test first: that fragmentation, one
pacing clock that never banks credit, the 50 µs retry while the window is
full, and the single report per worker.

Two diagnostic builds then tested the first and third candidates on the same
check, two interleaved repeats each, never production:

- [Whole-plan claims](../../benches/whole-claim-diagnostic.patch) take up to one
  quantum but wait until it fits the window instead of claiming the part that
  fits. Claims fall from 271–285 thousand to 104–106 thousand, daemon CPU from
  263–274% to 234–245%, and delivery moves from 2.26–2.40 / 1.54–1.57 to
  2.12–2.18 / 2.11–2.17 Gbit/s
  ([data](../../benches/tap-whole-claim-loopback.json)). Fragmentation explains the
  reverse direction's loss and the extra CPU, not the forward deficit against
  production.
- [Whole-plan claims with a 10 µs window retry](../../benches/whole-claim-fast-retry-diagnostic.patch)
  deliver 1.98–2.10 / 2.15–2.21 Gbit/s at 391–436% CPU
  ([data](../../benches/tap-whole-claim-fast-retry-loopback.json)). The retry
  interval is not the cap; faster polling only burns CPU.

Both directions now stop near 2.15 Gbit/s with the busiest thread at about
51%. Whole-plan claims look worth adopting, after the decision workload and
both kernel suites. The remaining cap is probably the ACK return path setting
the effective round trip, which roadmap item 2 changes.

Kernel suites: all 100 ignored tests pass on Linux 6.8 and 7.0, along with the
ordinary release-musl suite and strict Clippy.

## The shared-owner sender is the throughput limit (November 9)

Audit step 3 asks whether coordination itself caps throughput. Two diagnostic
builds, never production, test it against unchanged production `f7db9dc`:

- [Controller bypass](../../benches/controller-bypass-diagnostic.patch) keeps the
  grant path but fixes pacing at 5 GB/s, the window at 64 MiB and the quantum
  at 64 KiB.
- [No coordinator](../../benches/no-coordinator-diagnostic.patch) disables the
  shared sender: workers send without grants, ordered commits, pacing, window
  or recovery. It shows the data path's ceiling, not a usable transport.

Stated beforehand: if the no-coordinator build recovers most of the
pre-integration rate and the bypass does not, the shared-owner protocol is the
limit. If the bypass recovers most, BBR or pacing is. If neither does, the data
path is.

[Two interleaved repeats](../../benches/tap-coordination-ceiling.json) of the
decision workload without loss, delivered Gbit/s L→R / R→L (medians):

| Flows | Offered | Production | Controller bypass | No coordinator |
| --- | --- | --- | --- | --- |
| 16 | 2G | 1.133 / 1.001 | 1.283 / 1.075 | 1.975 / 1.672 |
| 16 | 5G | 0.948 / 1.085 | 1.110 / 1.116 | 2.271 / 2.034 |
| 4 | 2G | 0.851 / 1.227 | 0.927 / 1.223 | 1.879 / 1.711 |
| 4 | 5G | 0.579 / 1.253 | 0.558 / 1.332 | 0.700 / 2.967 |

With no coordinator, the busiest worker on each daemon reaches 97–98% of a core
and the four-worker daemons use 335–391% CPU: the data path itself is then
CPU-bound near 2–3 Gbit/s per direction on four cores.

The same builds on the zero-delay loopback overload check (QinQ, eight
workers, sixteen 44-segment GSO flows, 21 Gbit/s requested each way):

| Build | Delivered Gbit/s L→R / R→L | Daemon CPU % | Busiest thread % |
| --- | --- | --- | --- |
| Production | 2.019 / 1.843 | 221 / 204 | 51 / 63 |
| Controller bypass | 3.148 / 3.469 | 308 / 283 | 68 / 76 |
| No coordinator | 6.750 / 15.657 | 476 / 476 | 99 / 98 |

The last pre-integration build delivered 7.76 / 16.70 Gbit/s on this harness.
**The no-coordinator build recovers most of that rate and the controller
bypass does not. The shared-owner protocol is the limit, and further tuning
inside it will not reach the gates.** Fixing BBR's outputs gains only 5–16% on
the delayed path; on loopback its 32 µs window costs more, as the November 8
audit predicted. The traces above show the mechanism on one busy lane: each
~66 KB grant costs a request, a pacing or closed-issuance wait, the sends, and
an ordered commit that waits for the slowest worker, about 720 µs per cycle.

Next is audit step 4: amend design section 9 for a sender that leases rate and
inflight shares to workers instead of granting each batch, then prove it
against the chronological oracle and draft-07 vectors before any rate sweep.

## High-load input drops come from one starved buffer pool (November 9)

After the history fix, frames that reach a sender rarely expire at 2G. The
missing frames are lost earlier, in `queue_drops`, which until now merged
several unrelated rejections. Two new subset counters separate them:
`tx_admission_drops` (worker retention quotas, the receive-buffer reserve or a
full owner input queue) and `handoff_drops` (another worker's handoff queue was
full). Neither is additive with `queue_drops`.

[Two repeats of the decision workload](../../benches/tap-queue-drops.json), with
behaviour unchanged, put nearly every drop in admission: 0.75–2.9 million per
endpoint at 2G and 5G, and fewer than 100,000 elsewhere. `handoff_drops` is zero
at every point, so no handoff queue overflows.

A trace event then recorded which admission check failed. At 2G every one of
the 0.7–1.6 million refusals per endpoint is the owner's buffer reserve: the
owner cannot give the reader an empty buffer for a foreign source and still
keep its receive reserve. Averaged over refusals on the R→L sender with
sixteen flows:

| Worker | Refusals | Sources and slabs | Free buffers | Queued TAP inputs | Buffers awaiting return |
| --- | ---: | ---: | ---: | ---: | ---: |
| 0 | 699,487 | 1.0 | 8.7 | 0.2 | 0.4 |
| 1 | 5,660 | 8.4 | 8.7 | 5.2 | 7.2 |
| 3 | 508,423 | 107.9 | 8.2 | 96.9 | 169.1 |

Each worker has 128 buffers of 64 KiB. Worker 3 owns lane 4 and also receives
the peer's lane 1, which carries every ACK-only packet. It holds 97 queued
sources and 169 empty buffers owed to readers, while worker 0 refuses input
with almost no buffers of its own in use. Credit therefore piles up behind the
busiest worker, which runs at 84–93% of a core at 2G, and starves the other
readers. Its incoming ACK fan-out also drops 21,000–25,000 records per
twenty-second point. This matches the November 8 audit's case for sending ACKs
from the receive owner, which would spread ACK reception across workers.

## Sent-history headroom removes the lane stall (November 9)

The trace below found one lane unable to reserve sent-history numbers behind
an unacknowledged tail. The fix keeps the history's limit away from ordinary
traffic and keeps one escape open:

- Resolved entries without a sampling handle (acknowledged packets, canceled
  holes, uncharged feedback) retire as each ACK finishes, without an owner
  report. Retirement reports carry only entries that hold a handle.
- A declared loss keeps its handle for a late ACK and stops that local
  retirement. Once the span passes half the history, the lane requests
  reported retirement, long before DATA approaches the limit.
- Workers check that a number can be reserved before allocating it. A refused
  DATA plan keeps its numbers for the next attempt; refused probes and control
  records allocate nothing.
- Probes alone may use the last 64 numbers, control the 64 before them, and
  DATA, including refreshed DATA, stops 128 short. A PTO probe can therefore
  always reach the lane whose tail pins the floor.

Regression tests reproduce each part: a pinned tail with DATA two plans from
the limit, which used to consume the last numbers and leave no room for a
probe; refused probes and plans that consumed packet numbers on every retry;
an ACK whose acknowledged prefix stayed in history; and a loss handle that
pinned more than half the history. Existing tests that read entries the new
rule retires now assert the retirement instead.

[Two matched comparisons](../../benches/tap-history-fix.json) run the decision
workload with production and candidate interleaved, three repeats each. The
first candidate lacked the half-history trigger and the refreshed-DATA headroom;
it fixed the stall but missed 9.2–22.2% of four-flow 0.5G R→L frames in all
three runs, through lanes waiting on reported retirement behind loss handles.
The final candidate below adds both.

Delivered Gbit/s, median [minimum–maximum]:

| Flows / loss | Offered | Production L→R | Candidate L→R | Production R→L | Candidate R→L |
| --- | --- | --- | --- | --- | --- |
| 4 / none | 0.5G | 0.491 [0.489–0.491] | 0.489 [0.489–0.491] | 0.480 [0.470–0.488] | 0.489 [0.488–0.490] |
| 4 / none | 2G | 0.837 [0.837–0.869] | 0.875 [0.822–0.900] | 0.652 [0.651–0.665] | 1.248 [1.214–1.262] |
| 4 / none | 5G | 0.628 [0.616–0.646] | 0.539 [0.535–0.542] | 0.704 [0.701–0.712] | 1.252 [1.247–1.276] |
| 16 / none | 0.5G | 0.492 [0.492–0.494] | 0.492 [0.492–0.493] | 0.492 [0.489–0.492] | 0.492 [0.491–0.493] |
| 16 / none | 2G | 0.603 [0.595–0.757] | 1.116 [1.066–1.117] | 0.451 [0.396–0.531] | 0.974 [0.965–0.998] |
| 16 / none | 5G | 0.796 [0.517–0.821] | 0.968 [0.919–0.987] | 0.600 [0.573–0.612] | 1.084 [1.064–1.102] |
| 4 / 0.1% | 0.5G | 0.473 [0.464–0.473] | 0.483 [0.480–0.485] | 0.478 [0.472–0.480] | 0.485 [0.484–0.485] |
| 4 / 0.1% | 2G | 0.602 [0.553–0.682] | 0.657 [0.651–0.667] | 0.639 [0.525–0.726] | 0.972 [0.946–0.979] |
| 4 / 0.1% | 5G | 0.479 [0.465–0.536] | 0.445 [0.436–0.471] | 0.612 [0.562–0.679] | 1.008 [0.976–1.016] |
| 16 / 0.1% | 0.5G | 0.481 [0.461–0.481] | 0.487 [0.487–0.490] | 0.466 [0.466–0.468] | 0.483 [0.480–0.485] |
| 16 / 0.1% | 2G | 0.705 [0.531–0.790] | 0.890 [0.877–0.897] | 0.631 [0.439–0.676] | 0.805 [0.766–0.810] |
| 16 / 0.1% | 5G | 0.715 [0.702–0.720] | 0.745 [0.732–0.770] | 0.648 [0.495–0.704] | 0.841 [0.792–0.863] |

**The fix is adopted.** At 2G and 5G, delivery rises 22–116% in eleven of the
sixteen direction/point pairs, and the candidate's ranges are narrow. With
0.1% loss, light-load missing frames fall from 2.7–5.6% to 1.4–2.3%. Production
collapsed again in two of three sixteen-flow warm-ups (R→L 0.328 Gbit/s); no
final-candidate run collapsed. Production collapsed in 8 of its 44 invocations
across the noise run and both comparisons, and the final candidate in none of
12. Twelve runs give only about 90% confidence that the collapse rate fell, so
later comparisons should keep counting collapses.

Four-flow L→R at 5G falls 14% (7% with loss). Its sender expires only about
1,000 frames unsent; instead, the left daemon's busiest worker rises from 88%
to 96% of a core, because R→L delivery doubled and that daemon now receives
and acknowledges twice as much. Total four-flow 5G delivery rises from 1.33
to 1.79 Gbit/s. This is the next limit: per-worker CPU, not sender stalls.

At 2G the traced first candidate attributes the remaining unsent expiry to
group PTO stalls and short history waits behind loss handles; the R→L sender
expired 30,000–36,000 frames instead of 165,000–175,000. Left-side input
drops (1.5 million at four-flow 2G) remain and are counted together under
`queue_drops`; they need separate attribution. No performance gate is met.

Validation: 364 ordinary release-musl all-feature tests and 354 default
tests pass, as do strict Clippy and formatting. On each of Linux 6.8 and 7.0,
all 99 ignored kernel tests pass, including the 90 library tests, three
runtime tests and the routed PMTU discovery test.

## Light-load expiry traced to a stalled lane (November 9)

The question for this trace: for each frame that expired before submission,
what was its sender waiting for during its life? Counters had only shown that
98% of light-load missing frames were never submitted.

The new `trace` feature is diagnostics only and off by default; production and
acceptance builds use `--features bin,uuid-compat`. Each worker owns one fixed
ring of 65,536 eight-word records, allocated when the runtime starts. A push
takes no lock and allocates nothing; a reader that falls a full ring behind
loses records and reports how many. With `UNQUIC_TRACE_DIR` set, the daemon
drains the rings every 50 ms into `<first session>.trace` and writes a marker
at each SIGUSR1, which splits the file at the harness's before, sent and after
snapshots. `examples/trace_report.rs` rebuilds each worker's sender state:

- holding its flight without a request, refined by the reason it skipped one
  (expired batch, blocked socket, no MTU, history full, overtaken numbers);
- request queued at the owner, or refused by issuance phase, pacing, burst,
  window or a stalled PTO;
- grant in transit, permitted, or waiting for the ordered commit.

It also tracks the issuance phase, the BBR state and model every 100 µs,
losses, late ACKs, ACK-transfer drops, retirement passes and the ACK ranges
each TX owner applies. Each never-submitted frame is attributed to the states
its worker occupied during the 20 ms before its deadline; 4 × the 4.6 ms
smoothed RTT is below the 20 ms floor, so that is the frame's whole life.

Before tracing, these hypotheses were stated with what would confirm each:
expired lifetimes dominated by a reduced pacing rate or cut window (spurious
loss from dropped ACKs), by ProbeRTT or Drain, by burst refusal, by closed
issuance (ordered commit or feedback), or by one worker idling while others
had credit.

The first traced run (16 flows, 0.5G) caught a collapse: L→R delivered
0.330 Gbit/s with 66,475 frames expired unsent. Worker 3 expired 63,857 of
them. Its frames spent 92.8% of their lives with worker 3 holding its flight
and requesting nothing; pacing, window and closed issuance together cover
under 7%. Worker 3 sent no request for 9.9 seconds. The trigger was a grant
that reached it 10.76 ms after issue, long past its 100 µs lifetime; the
zero-byte completion was followed by incoming ACK-transfer drops on the same
worker.

Skip-reason tracing then explained the hold. At 2G every run showed it: 98.7%
and 99.5% of never-submitted lifetimes in the two traced runs were spent with
the frame's sender unable to reserve a sent-history number, and one worker
held 169,000–174,000 of the 170,000–176,000 unsent expiries. A retirement
trace on the R→L sender found one packet, number 701,617, at the history floor
from 0.47 s to the end of the 20-second window. 1,205,940 of 1,208,316
retirement passes stopped at it. A further run traced every applied ACK range;
no ACK was rejected, and its stall at packets 849,164–849,175 showed the
mechanism:

1. The lane's 65,536-number history is full in steady state, so each new
   number requires retiring the oldest. Retirement ran only after a refused
   reservation and only between ACKs, so a busy lane fell behind it.
2. The ACK for the lane's final batch was dropped at the receiving worker,
   which receives every ACK packet and has four transfer buffers.
3. Without later sends on that lane, packet-threshold loss detection never
   reaches the batch. The group PTO targets the lane, but its probe needs a
   history number too, and other lanes' ACKs reset the backoff.
4. Every refused attempt had already allocated its packet numbers. One run
   moved the lane's next number from about 849,000 to 45,680,127, so even a
   resolved tail would leave the history unable to reach the next number.

Verdicts: one worker stalls while others have credit (confirmed); dropped ACK
records matter through stranded history, not through a congestion response
(controller limits cover under 4% of expired lifetimes); ProbeRTT, Drain,
burst refusal and closed issuance are rejected as causes, below 5% each.
During the collapse BBR sat in Down with a halved bandwidth estimate, which
follows from the stalled lane rather than causing it.

[Trace attributions](../../benches/tap-sender-trace.json) are archived; raw trace
files are 0.2–0.3 GB each and are not kept. Traced builds are not used for any
performance number.

## Decision workload and its noise (November 9)

The November 8 candidates were judged by one sweep per build. That cannot
separate their 10–30% effects from run-to-run variation, so this section fixes
a decision workload and measures how much unchanged production varies on it.

The decision workload uses the routed harness with 4.5 ms RTT, bridged
individual QinQ 1,522-byte frames with completed checksums, four workers and
lanes, 500-entry TAP queues and a 1,452-byte outer UDP ceiling with active
discovery. It runs 4 and 16 flows per direction, paced at 0.5, 2 and 5 Gbit/s
per direction, with no loss and with 0.1% independent datagram loss. Each
invocation starts fresh daemons, runs a discarded 0.5G warm-up, then the three
measured points for twenty seconds each with a two-second drain.
Sixteen-flow 44-segment GSO remains an overload check, not a decision basis.

Two generator limits had to be removed before the 2G and 5G points could be
offered at all:

- One individual-frame sender process tops out near 2.5 Gbit/s on the bridged
  path. `GENERATOR_PROCESSES=4` now splits each direction's flows across four
  pinned senders and receivers.
- The sender slept with Linux's default 50 µs timer slack, and its
  two-aggregate token bucket lost credit above about 40,000 sends per second
  per flow. Four flows asking for 1.25 Gbit/s each offered 1.9 Gbit/s in total.
  Senders now set a 1 ns slack and offer 4.87–4.96 Gbit/s at the 5G point.

Every earlier bridged 5G and unlimited point therefore offered only
2.3–2.8 Gbit/s. The daemon needs no such change: it arms `timerfd` deadlines
and blocks in `epoll_wait(-1)`, and timerfd expiry takes no slack.

Production `781d064` ran five interleaved repeats (twenty invocations) with
nothing else on the load CPUs. [The JSON](../../benches/tap-decision-noise.json)
holds every point, per-worker counters and the analysis inputs;
`examples/sweep_report.rs` produced it.

Delivered Gbit/s, median [minimum–maximum] over five runs, and median missing
percentage:

| Flows / loss | Offered each way | Delivered L→R | Delivered R→L | Missing % L→R / R→L |
| --- | --- | --- | --- | --- |
| 4 / none | 0.50 | 0.490 [0.487–0.492] | 0.479 [0.160–0.487] | 0.53 / 2.95 |
| 4 / none | 1.97 | 0.835 [0.788–0.852] | 0.671 [0.655–0.714] | 57.2 / 66.0 |
| 4 / none | 4.87 | 0.642 [0.633–0.653] | 0.721 [0.702–0.723] | 86.7 / 85.3 |
| 16 / none | 0.50 | 0.491 [0.210–0.492] | 0.491 [0.372–0.492] | 0.42 / 0.56 |
| 16 / none | 2.00 | 0.746 [0.677–0.774] | 0.685 [0.628–0.783] | 62.2 / 64.9 |
| 16 / none | 4.96 | 0.741 [0.682–0.766] | 0.421 [0.218–0.632] | 84.9 / 91.4 |
| 4 / 0.1% | 0.50 | 0.473 [0.471–0.481] | 0.481 [0.472–0.484] | 4.17 / 2.04 |
| 4 / 0.1% | 1.98 | 0.634 [0.603–0.694] | 0.510 [0.445–0.670] | 67.7 / 74.0 |
| 4 / 0.1% | 4.88 | 0.497 [0.469–0.539] | 0.652 [0.557–0.731] | 89.7 / 86.5 |
| 16 / 0.1% | 0.50 | 0.484 [0.477–0.484] | 0.471 [0.469–0.479] | 2.11 / 4.45 |
| 16 / 0.1% | 1.99 | 0.696 [0.563–0.784] | 0.576 [0.386–0.726] | 64.7 / 70.7 |
| 16 / 0.1% | 4.96 | 0.722 [0.523–0.729] | 0.715 [0.667–0.739] | 85.3 / 85.5 |

What the spread shows:

- Light load without loss is bimodal rather than noisy. The median direction
  misses 0.4–0.6%, but 4 of the 80 direction observations at 0.5G (warm-up and
  measured points) collapse to 0.16–0.37 Gbit/s with 25–67% missing. Each
  collapse is never-submitted expiry on one sender, 66,000–165,000 frames,
  with no repair and no injected loss. That is a transport defect; the next
  section traces it.
- No 2G or 5G point reaches its offered rate: delivery is 0.42–0.84 Gbit/s per
  direction. Without loss, one point's range spans 7–25% of its median; with
  0.1% loss, up to 45%.
- 0.1% independent loss raises light-load missing frames to 2–4.5%, twenty to
  forty times the injected rate.

Without the collapses, a 2G point varies by about ±5–10% around its median.
Three interleaved repeats per build therefore separate effects above about
20%, and five above about 10%. Showing that a change removes a collapse seen in
one run of five needs about fourteen clean runs (0.8^14 is 4%). One sweep per
build could resolve neither.

Noise sources examined: daemon, sender and receiver CPUs stay pinned as before
on one socket, and the other socket ran nothing during load. The warm-up and
measured 0.5G medians agree within 0.012 Gbit/s apart from the same collapses,
so Startup and PMTU probing do not explain the spread. One container image
served every run. The generator's timer slack was a real source and is fixed.

## Successor requests and ACK retention do not fix both input paths (November 8)

[Twenty-four matched release points](../../benches/tap-refill-candidates.json) compare
production `35ed011`, two separate candidates, then production again.
Each build runs ascending 0.5G, 5G and unlimited requested load in both
directions for twenty seconds, followed by a two-second drain. All runs use
one container image, the corrected routed NAPI harness, 4.5 ms RTT, no injected
loss, QinQ, active PMTU discovery and a 1,500-byte outer IPv6 ceiling.
GSO uses eight workers and sixteen flows per direction; bridged individual
frames use four workers and four flows. No local compilation, tests or Git
packing ran during load.

[The successor candidate](../../benches/successor-flight-35ed011.patch) adds one
startup-allocated Flight per worker. After a fully successful DATA submission,
the worker can submit its next request while the old completion waits for
ordered sampling. Existing busy-worker and ACK barriers still govern grants.
Partial sends and probe completions remain serialized; due probes can use the
spare flight. The tests caught and removed an initial guard that starved
liveness probes under continuous DATA.

[The ACK-retention candidate](../../benches/ack-resume-35ed011.patch) keeps a received
buffer and exact record index when the four ACK transfer boxes are busy.
It resumes without admitting DATA twice, changing its timestamp or discarding
the GRO suffix. A separate deferral counter replaces ACK drops at that point.
Blocked buffers rotate so other receive work can progress. Review found a
busy loop with more than 64 blocked buffers; a regression test covers its fix.

Neither candidate is adopted. The unlimited results are:

| Build | Input | Delivered Gbit/s L→R / R→L | Actual offered Gbit/s | Missing % | Daemon CPU %, left/right |
| --- | --- | ---: | ---: | ---: | ---: |
| Control | GSO | 1.059 / 0.670 | 57.68 / 60.69 | 98.13 / 98.87 | 238.7 / 189.8 |
| Successor | GSO | 0.319 / 1.145 | 62.53 / 56.13 | 99.47 / 97.92 | 169.0 / 258.5 |
| ACK retention | GSO | 1.443 / 1.511 | 60.54 / 58.85 | 97.57 / 97.38 | 240.9 / 228.8 |
| Repeated control | GSO | 0.602 / 0.696 | 63.71 / 60.58 | 99.03 / 98.82 | 165.8 / 171.1 |
| Control | Bridge | 0.770 / 0.729 | 2.53 / 2.43 | 69.32 / 69.74 | 211.0 / 248.1 |
| Successor | Bridge | 0.810 / 0.808 | 2.48 / 2.56 | 67.07 / 68.14 | 218.6 / 250.5 |
| ACK retention | Bridge | 0.480 / 0.573 | 2.51 / 2.48 | 80.69 / 76.62 | 164.5 / 142.4 |
| Repeated control | Bridge | 0.876 / 0.761 | 2.55 / 2.44 | 65.27 / 68.50 | 227.8 / 257.9 |

CPU 100% means one logical CPU. Goodput uses receiver snapshots during load;
missing fractions include the drain. CPU and context-switch deltas stop when
the generators finish; protocol counters include the drain. Bridge generators
also fall short of the requested 5G point, offering 2.40–2.67 Gbit/s per
direction. The JSON retains every paced point and its actual offered rate.

At 5G requested, the successor delivers 0.957 / 0.948 Gbit/s with GSO.
Its forward goodput falls 66.7% under unlimited load. The bridge result is
within the controls' forward variation, with only a small reverse increase.
ACK retention sustains 1.432 / 1.499 at 5G and 1.443 / 1.511 unlimited with
GSO, but its unlimited bridge result is 38–45% below the controls forward
and 21–25% below them reverse. Removing local ACK drops alone is insufficient.

Unlimited drop attribution, left/right endpoint counters:

| Build/input | ACK records dropped | ACK deferrals | Queue drops, including ACK drops | Socket overflow | Incomplete RX frame expiry |
| --- | ---: | ---: | ---: | ---: | ---: |
| Control/GSO | 754 / 549 | n/a | 754 / 551 | 0 / 0 | 3100 / 154 |
| Successor/GSO | 148 / 251 | n/a | 148 / 259 | 0 / 0 | 4835 / 13 |
| ACK retention/GSO | 0 / 0 | 1419 / 901 | 0 / 25 | 4 / 0 | 8790 / 31 |
| Repeated control/GSO | 282 / 240 | n/a | 282 / 256 | 0 / 0 | 2964 / 78 |
| Control/bridge | 31607 / 1890 | n/a | 2046656 / 855265 | 0 / 0 | 25 / 17 |
| Successor/bridge | 33147 / 2277 | n/a | 1940875 / 898065 | 0 / 164 | 23 / 33 |
| ACK retention/bridge | 0 / 0 | 29947 / 3907 | 1562978 / 632087 | 11521 / 4 | 477 / 16 |
| Repeated control/bridge | 35688 / 1434 | n/a | 2109925 / 944694 | 0 / 22 | 12 / 16 |

Admission pressure, expired ready RX frames, router/veth drops and outer IPv6
fragments are zero at all 24 points. Inner UDP receive-buffer errors are zero
except for three left-side errors at the ACK-retention bridge 5G point.
The archive separately records TAP ingress drops and unsent, partial, fully
sent and unexpanded transmit expiry. These counters have different units and
cannot be added to explain the missing-frame percentage.

All ACK-box drops in both unlimited bridge controls occur on receive worker 3:
31,607 / 1,890 initially and 35,688 / 1,434 in the repeat. With ACK retention,
all 29,947 / 3,907 deferrals also occur on worker 3; the left socket's 11,521
overflows occur there too. This concentration differs from the shared sender
coordinator's worker-0 role.

The code gives each receiving worker four ACK boxes total, shared across
sessions and destination history owners. It routes each ACK to
`(lane - 1) % workers`; a valid box returns after history admission, which
waits for pending loss checks, loss fences and lane report ownership.
Consequently, the receiver's four-box pool can be occupied by work waiting
on several owners. These are verified ownership rules; the saved counters
do not measure how long each wait lasts or establish which one dominates.

Retaining ACKs consumes receive credits while feedback waits for its owner.
The measured bridge socket overflow and reduced CPU use are consistent with
moving pressure into the receive queue. Follow-up instrumentation should
separate receive→history-owner handoff, history/loss-fence wait and return
handoff, recording box occupancy at the receiving worker. It must also track
retained receive credits so a faster ACK stage does not conceal a stalled
receive queue. The existing measurements do not isolate those costs.
The successor result also leaves ordered sender sampling as a possible cost,
but does not justify removing the ordering required by ACK and loss accounting.

Per-thread data corrects the earlier audit's blanket serialization-only
diagnosis. In the repeated unlimited bridge control, the busiest right worker
uses 95.5% of a CPU while its daemon totals 257.9%. That endpoint's daemon threads
make 18,712 voluntary context switches per second. On the affined CPUs,
the busiest CPU is 96.0% busy; another spends 25.3% in softirq.
Per-CPU counters include other host work, so they are evidence to investigate
kernel cost and placement, not a daemon-only profile or a theoretical ceiling.
The GSO ACK-retention run has busiest workers of 53.1 / 57.8%, leaving a
different bottleneck. The JSON preserves raw CPU and context-switch snapshots.

Both candidates pass 360 ordinary release-musl tests, 93 ignored library tests
on Linux 6.8, and 93 library plus three runtime tests on Linux 7.0.
Successor also passes strict Clippy. ACK-retention Clippy and the candidates'
full Linux 6.8 runtime suites were not run. Regression coverage includes
retained DATA suffixes, old/new flight ownership, early probe cancellation,
mixed DATA/control/ACK records, GRO resumption, stale owners and blocked-pool
sleeping. These tests establish correctness of the tested paths, not
performance acceptance.

The two controls bracket the pair of candidates; each candidate has one
sweep. Neither candidate received a new TCP, injected-loss or real-access
throughput run because it already fails the no-injected-loss comparison.
The next performance investigation should trace ACK-box residence and receive
credit occupancy alongside owner scheduling, then profile the busy bridged
worker and softirq cost. Keep ordered sampling until a replacement preserves
physical-send order, partial-send accounting and ACK/loss barriers. Stage 5
must return to the original 20G local, 5G routed-loss and overload-plateau gates.

## Measure sender refill before changing its ownership (November 8)

[A diagnostic-only release sweep](../../benches/tap-sender-refill.json) measures
completion→Recycle, Recycle→next DATA Request and Request→owner receipt.
[The archived patch](../../benches/sender-refill-diagnostic.patch) samples one in
64 DATA completions, including zero and partial sends. It changes no grant,
congestion-control or queue policy and is not compiled into production.
Successor samples require same-group admitted unsent bytes at Recycle; probes,
group changes and expired samples are censored. Separate sample populations
have separate denominators.

The six twenty-second points use the corrected routed harness, 4.5 ms RTT,
no injected loss, QinQ and active PMTU capped at 1,500 outer IPv6 bytes.
GSO uses eight workers/sixteen flows; bridge uses four workers/four flows.
The test image refreshed to Ubuntu 24.04's November 8 image before this run.
These are timing observations, not a matched performance comparison.

Mean timing in microseconds, left/right; goodput is L→R / R→L:

| Input | Requested Gbit/s each way | Delivered Gbit/s | Completion→Recycle | Recycle→Request | Request→owner |
| --- | ---: | ---: | ---: | ---: | ---: |
| gso | 0.5 | 0.494 / 0.485 | 82.7 / 54.4 | 7.5 / 6.0 | 19.0 / 10.8 |
| gso | 5 | 0.238 / 0.351 | 88.7 / 53.2 | 44.8 / 6.4 | 13.7 / 13.3 |
| gso | unlimited | 0.279 / 1.032 | 68.2 / 48.1 | 11.9 / 6.9 | 19.8 / 11.9 |
| bridge | 0.5 | 0.490 / 0.491 | 30.8 / 29.1 | 4.7 / 2.8 | 13.4 / 12.3 |
| bridge | 5 | 0.855 / 0.725 | 87.1 / 75.5 | 63.1 / 12.6 | 21.7 / 22.7 |
| bridge | unlimited | 0.911 / 0.737 | 96.9 / 73.1 | 43.5 / 12.5 | 22.4 / 19.3 |

At the two overloaded bridge points, the left owner is Open with no pending
request and previously reported materialized backlog for 15.4% and 19.0% of
uncensored observation time. Coverage is 75.1% and 70.3%, respectively; owner
execution and intervals containing Request, Complete or Report events are
excluded. Right-side fractions are 0.14% and 0.08%, with about 46% coverage.
This motivates a bounded successor-request experiment, not an assertion that
handoffs explain all collapse.

The backlog observation is taken only after submitted-byte accounting.
A regression reproduces the earlier diagnostic bias where the just-submitted
batch looked like remaining work, and verifies both empty and nonempty
remaining backlog. Even the corrected observation excludes source frames
not yet expanded and can become stale after publication. The GSO fractions
below 0.3% therefore do not establish that a worker could prepare no more work.

All six points have zero clock anomalies. The JSON preserves sample counts,
censor counts, coverage, CPU, loss and per-worker snapshots. All 360 ordinary
release-musl tests and the focused kernel regression pass. The trace supplies
no evidence for removing the sender's ordered sampling or ACK barriers.

## ACK pruning on the corrected routed path (November 8)

[An eighteen-point release comparison](../../benches/tap-ack-pruning-napi.json)
retests [exact three-success pruning](../../benches/ack-pruning-35ed011.patch) on
`35ed011`, including early ACK-buffer recycling and bounded fresh expansion.
The patch is archived, not applied. It preserves failed-send snapshots and
counts only the ranges actually submitted. Two fixed bitplanes cost 16 KiB
per receive lane; duplicate suppression remains separate.

Control, candidate, then control each ran ascending 0.5G, 5G and unlimited
bidirectional loads for twenty seconds per point, with a two-second drain.
The corrected NAPI harness uses 4.5 ms routed RTT, no configured loss, QinQ
1,522-byte frames and a 1,500-byte outer IPv6 ceiling with active discovery.
GSO uses eight workers, sixteen flows and 44-segment input. Bridged UDP uses
four workers, four flows and individual frames. No local build or other
test load overlapped the sweep. CPU excludes the drain; counters include it.

Unlimited results, L→R / R→L (CPU is left/right, 100% = one core):

| Input | Build | Delivered Gbit/s | Actually offered Gbit/s | Missing % | CPU % |
| --- | --- | ---: | ---: | ---: | ---: |
| gso | baseline | 0.943 / 0.416 | 58.25 / 58.92 | 98.34 / 99.27 | 247.1 / 179.8 |
| bridge | baseline | 0.873 / 0.756 | 2.47 / 2.55 | 64.30 / 70.12 | 239.0 / 253.5 |
| gso | pruning | 0.772 / 1.376 | 58.39 / 57.06 | 98.65 / 97.55 | 322.3 / 241.3 |
| bridge | pruning | 0.602 / 0.777 | 2.82 / 2.57 | 78.40 / 69.50 | 187.3 / 238.0 |
| gso | baseline_repeat | 0.902 / 1.095 | 58.85 / 57.91 | 98.43 / 98.08 | 277.5 / 260.2 |
| bridge | baseline_repeat | 0.794 / 0.772 | 2.58 / 2.49 | 68.98 / 68.66 | 213.3 / 242.0 |

The bridge generator reaches only 2.36–2.82 Gbit/s at the requested 5G and
unlimited points. Pruning lowers unlimited forward bridge delivery by 24–31%
against the surrounding controls; the reverse direction barely changes.
Its mean ACK size falls to 2.28 / 1.12 ranges, and ACK-buffer drops fall by
about 92% on the left, yet throughput does not recover. GSO remains unstable:
the candidate delivers 1.088 / 0.252 Gbit/s at 5G requested and
0.772 / 1.376 unlimited; the controls also show large asymmetric collapses.
These observations reject pruning as a standalone performance fix.

Unlimited bridge drop attribution, left/right endpoint counts:

| Build | ACK-buffer drops | All queue drops | Unsent frame expiry | Fully sent frame expiry | Socket overflow |
| --- | ---: | ---: | ---: | ---: | ---: |
| baseline | 34080 / 2299 | 2084240 / 873477 | 4626 / 155795 | 16904 / 4027 | 22 / 72 |
| pruning | 2790 / 1370 | 2172317 / 861564 | 1873 / 145060 | 2945 / 3789 | 0 / 0 |
| baseline_repeat | 32719 / 1920 | 2095617 / 864577 | 1876 / 157868 | 18588 / 4999 | 65 / 28 |

ACK-buffer drops are included in queue drops; these columns must not be added.
All eighteen observations have zero netem drops, veth receive-ring drops,
inner UDP receive-buffer errors and outer fragments. One final-control
0.5G bridge point records 38 admission-pressure attempts; all other points
record zero. Full per-worker counters, TAP drops and per-flow records remain
in the JSON. Smaller ACKs do not explain the remaining loss by themselves.
Three successful local submissions also do not prove remote receipt, especially
when ACK loss is correlated.

The candidate passes 365 ordinary release-musl tests, all 90 library kernel
checks on Linux 6.8 and 7.0, and all three runtime checks on Linux 7.0.
This retest adds no lossy-path or TCP measurements because it already loses
forward bridged goodput without injected loss. Production keeps the existing
ACK history; neither performance target nor the overload plateau is achieved.

## Return incoming ACK transfer buffers after validation (November 8)

The sender history already copies validated ACK ranges into fixed pending
storage. Retaining the transfer box until the final coordinator report therefore
held scarce receive capacity unnecessarily. The TX lane now retains only ACK
timing; the box returns immediately after validation. Pending-ACK accounting,
loss protection, generation barriers and final report completion are unchanged.
No pool grows, and no hot allocation, lock or syscall is added.

[Eighteen release observations](../../benches/tap-ack-early-recycle.json) compare
`6010f94`, early recycling, then the repeated control on the corrected routed
harness. They use the same twenty-second ascending loads, two-second drain,
4.5 ms RTT and no configured loss. No local build, kernel test or Git packing
overlaps load; separate-machine kernel checks do not share these CPUs.

| Input | Build | Requested each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R | ACK-buffer drops L / R |
| --- | --- | --- | --- | --- | --- | --- |
| gso | baseline | 0.5G | 0.494 / 0.494 | 0.02 / 0.04 | 77.9 / 74.5 | 736 / 379 |
| gso | baseline | 5G | 0.914 / 0.334 | 81.32 / 93.11 | 251.4 / 260.2 | 1035 / 232 |
| gso | baseline | unlimited | 0.169 / 0.282 | 99.71 / 99.51 | 134.9 / 140.9 | 123 / 394 |
| bridge | baseline | 0.5G | 0.492 / 0.491 | 0.54 / 0.60 | 197.1 / 217.9 | 88 / 95 |
| bridge | baseline | 5G | 0.817 / 0.698 | 65.06 / 71.29 | 223.7 / 244.5 | 35057 / 936 |
| bridge | baseline | unlimited | 0.780 / 0.735 | 68.93 / 70.61 | 215.8 / 245.5 | 30565 / 2098 |
| gso | recycle | 0.5G | 0.494 / 0.494 | 0.00 / 0.01 | 77.0 / 73.6 | 144 / 124 |
| gso | recycle | 5G | 0.939 / 0.389 | 80.80 / 91.92 | 252.0 / 179.1 | 262 / 184 |
| gso | recycle | unlimited | 0.902 / 0.765 | 98.41 / 98.63 | 260.1 / 231.0 | 395 / 578 |
| bridge | recycle | 0.5G | 0.475 / 0.491 | 3.90 / 0.65 | 191.3 / 215.0 | 35 / 39 |
| bridge | recycle | 5G | 0.768 / 0.700 | 67.37 / 70.96 | 212.7 / 252.5 | 28815 / 1549 |
| bridge | recycle | unlimited | 0.855 / 0.742 | 66.40 / 70.89 | 223.7 / 243.7 | 34012 / 1573 |
| gso | baseline_repeat | 0.5G | 0.494 / 0.494 | 0.02 / 0.03 | 78.0 / 73.2 | 283 / 272 |
| gso | baseline_repeat | 5G | 0.913 / 1.077 | 81.32 / 78.02 | 269.2 / 268.4 | 987 / 1631 |
| gso | baseline_repeat | unlimited | 0.964 / 0.922 | 98.31 / 98.23 | 278.1 / 279.6 | 825 / 423 |
| bridge | baseline_repeat | 0.5G | 0.491 / 0.491 | 0.70 / 0.62 | 197.1 / 213.9 | 49 / 56 |
| bridge | baseline_repeat | 5G | 0.835 / 0.700 | 64.88 / 73.45 | 222.2 / 248.9 | 35632 / 1805 |
| bridge | baseline_repeat | unlimited | 0.856 / 0.724 | 64.17 / 70.90 | 222.7 / 251.1 | 36792 / 1458 |

At light GSO load, ACK-buffer drops fall to 144 / 124 from 736 / 379 before
and 283 / 272 after, with the same delivered goodput. High-rate bridged ACK
pressure remains: unlimited recycling still drops 34,012 / 1,573 incoming
ACK records. Its 0.855 / 0.742 Gbit/s goodput overlaps the controls.
GSO results remain unstable: the opening control collapses to 0.169 / 0.282
unlimited, while the repeated control reaches 0.964 / 0.922. Recycling reaches
0.902 / 0.765. This comparison does not establish a consistent throughput gain
or identify the remaining collapse's cause.

One recycled light-bridge observation has 31 receive-admission rejections on
the right; the other seventeen observations have none. The JSON retains expiry,
queue, socket-overflow and TAP-drop counters separately. The change passes
360 ordinary release tests, strict Clippy, and 89 kernel library plus three
runtime tests on each of Linux 6.8 and 7.0. A regression holds the final report
while reusing every transfer buffer and verifies unchanged timing, loss fences,
duplicate completion and invalid/stale rejection.

## Corrected-path gate comparison still exposes GSO collapse (November 8)

[Eighteen production release observations](../../benches/tap-materialization-napi.json)
repeat the source-expansion comparison with the corrected NAPI harness.
The baseline includes outgoing ACK retry (`d50d748`); the candidate is the
daemon code in `6010f94`. Each phase starts fresh daemons, then runs ascending
twenty-second loads with a two-second drain. Frames, workers, flows and the
4.5 ms routed RTT match the preceding comparison. No loss is configured.
Bridged high-rate trials actually offer 2.33–2.57 Gbit/s per direction.
No local build, kernel test, capture or Git packing overlaps these runs.

| Input | Build | Requested each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- | --- |
| gso | baseline | 0.5G | 0.407 / 0.479 | 17.52 / 2.89 | 131.5 / 68.9 |
| gso | baseline | 5G | 0.786 / 0.972 | 83.97 / 80.18 | 347.8 / 273.2 |
| gso | baseline | unlimited | 0.794 / 0.933 | 98.59 / 98.02 | 266.1 / 291.4 |
| bridge | baseline | 0.5G | 0.491 / 0.464 | 0.66 / 6.11 | 194.1 / 220.0 |
| bridge | baseline | 5G | 0.350 / 0.631 | 86.06 / 73.91 | 277.3 / 370.2 |
| bridge | baseline | unlimited | 0.501 / 0.627 | 79.73 / 74.95 | 270.9 / 319.5 |
| gso | gate | 0.5G | 0.494 / 0.494 | 0.00 / 0.01 | 75.7 / 72.8 |
| gso | gate | 5G | 0.934 / 0.960 | 80.89 / 80.38 | 283.8 / 278.4 |
| gso | gate | unlimited | 0.982 / 0.247 | 98.28 / 99.55 | 258.3 / 174.6 |
| bridge | gate | 0.5G | 0.491 / 0.483 | 0.56 / 2.23 | 197.0 / 216.1 |
| bridge | gate | 5G | 0.846 / 0.685 | 63.90 / 73.06 | 230.3 / 251.2 |
| bridge | gate | unlimited | 0.763 / 0.785 | 69.09 / 68.41 | 212.5 / 252.4 |
| gso | baseline_repeat | 0.5G | 0.493 / 0.494 | 0.21 / 0.13 | 77.1 / 72.6 |
| gso | baseline_repeat | 5G | 0.837 / 1.077 | 82.95 / 78.10 | 296.1 / 285.5 |
| gso | baseline_repeat | unlimited | 0.861 / 1.014 | 98.52 / 98.08 | 290.4 / 273.1 |
| bridge | baseline_repeat | 0.5G | 0.459 / 0.462 | 7.12 / 6.43 | 196.0 / 215.7 |
| bridge | baseline_repeat | 5G | 0.442 / 0.379 | 80.83 / 83.95 | 272.1 / 348.7 |
| bridge | baseline_repeat | unlimited | 0.406 / 0.613 | 82.89 / 74.49 | 268.8 / 297.7 |

The candidate preserves the bridged improvement: unlimited delivery reaches
0.763 / 0.785 Gbit/s at 213 / 252% CPU, above both controls and with zero
receive admission pressure. Unsent expiry is 5,401 / 149,173 frames, versus
1,893,266 / 2,490,022 before and 2,039,298 / 2,355,405 after. Earlier pressure
still drops input: TAP ingress drops are 921,192 / 1,784,166 and worker queue
drops 2,030,875 / 988,538. ACK-buffer drops are 30,753 / 3,427, socket overflow
102 / 58, and incomplete receive expiry 22 / 33. These units cannot be summed.

GSO reverse unlimited delivery instead falls to 0.247 Gbit/s from its 0.960
paced point, despite zero admission pressure and socket overflow. It records
220 incoming ACK-buffer drops on the right, 96,449 unsent frame expiries and
20,280 sent frame expiries there. That is a remaining collapse, not a plateau.
Forward unlimited delivery reaches 0.982 Gbit/s. Placement and controller-state
variation remain unresolved; the counters do not identify one sufficient cause.

All eighteen runs have zero netem and endpoint veth queue drops, zero inner UDP
receive-buffer errors and zero outer fragmentation. Increasing veth NAPI packet
counters verifies that the corrected path is in use. A separate
[Linux 7.0 diagnostic check](../../benches/tap-veth-order-linux7.json), with two workers
per daemon and four flows each way, also reports zero raw reordering, ordinary
loss declarations, socket overflow and veth queue drops in both ten-second
0.5G profiles. These are local namespace checks, not real-access measurements.
Both performance targets and the general overload requirement remain open.

## Remove unintended veth reordering from routed trials (November 8)

[Raw socket diagnostics](../../benches/tap-raw-rx-order.json) separate socket-read order
from successful admission using a [bounded diagnostic patch](../../benches/raw-rx-order-diagnostic.patch).
At 0.5G offered each way, the original routed harness receives thousands of
out-of-order DATA datagrams before any userspace handoff. Every packet reaches
the expected reuseport owner. Disabling receive UDP_GRO with the
[comparison patch](../../benches/raw-rx-gro-off.patch) does not remove reordering;
neither variant receives any GRO aggregates on that harness.

[Simultaneous router and endpoint captures](../../benches/tap-veth-order.json) locate
the change between router egress and endpoint ingress. In the five-second GSO
trial, router ingress and egress have zero reordered packets; endpoint ingress
has 1,764 / 2,339 reordered DATA packets. The bridged trial has 331 / 528.
All captures report zero capture-buffer drops. Router traffic consists of
individual IPv6 datagrams of at most 1500 bytes, with no outer fragments.

The original veth path dispatches incoming packets through per-CPU backlogs.
The corrected harness enables endpoint GRO/NAPI and disables router TSO, making
forwarded packets eligible for the endpoint's single NAPI receive queue.
Router GRO stays disabled and endpoint transmit segmentation stays disabled, so
netem still sees individual outer datagrams. The
[Linux veth implementation](https://github.com/torvalds/linux/blob/v6.8/drivers/net/veth.c)
explains both the backlog path and NAPI eligibility; this is a harness
correction, not a daemon dependency on this kernel version.

With that change, raw socket and admission reordering fall to zero in both
five-second profiles. Ordinary packet/time-threshold loss declarations fall
from 958 / 862 to zero for GSO, and from 119 / 242 to zero for bridged input.
Endpoint captures now contain GRO aggregates and expose only their first
captured header; the raw socket counters cover every expanded datagram.
The production harness records endpoint veth statistics and link drops so
queue pressure can be separated from configured netem loss.

This verifies an unintended reordering source in the delayed local harness.
It does not establish that all earlier false losses had this cause, that real
paths never reorder, or that throughput is fixed. These short instrumented
trials are not acceptance measurements. Earlier delayed runs remain valid as
measurements of their original, unintentionally reordered path.

## Bound fresh expansion before frame materialization (November 8)

[Thirty-six release observations](../../benches/tap-materialization-gate.json) compare the
`cff9b08` baseline, outgoing ACK retry, bounded source expansion, and a rejected
recovery-undo experiment. Each phase starts fresh daemons and runs ascending
fifteen-second points with a two-second drain. The routed path adds 4.5 ms RTT
and no deliberate loss; both profiles use QinQ and 1,522-byte frames. GSO uses
eight workers and sixteen flows; bridged individual frames use four workers and
four flows. The bridge generator actually offers only 2.34–2.77 Gbit/s at the
requested 5G point and 2.35–2.58 Gbit/s unlimited. Requested rates are not
measured ingress capacity.

The candidate stops materializing fresh frames after 64 discovered UDP payloads
per lane, with at most one frame of overshoot. Remaining GSO children stay in
their bounded source queue. Foreign transmit replacement credits wait while
that lane is full, so input backpressure reaches the TAP reader. Receive credits
and stale-connection returns bypass the gate. Send completion or expiry reopens
it, and a blocked lane does not stop other lanes. The existing 2 MiB fresh limit,
frame deadlines and reassembly capacities remain in force.

| Input | Build | Requested each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- | --- |
| gso | baseline | 0.5G | 0.471 / 0.484 | 4.4 / 1.7 | 92.9 / 89.6 |
| gso | baseline | 5G | 0.318 / 1.053 | 93.5 / 78.5 | 197.6 / 184.4 |
| gso | baseline | unlimited | 0.557 / 0.990 | 99.0 / 98.0 | 224.4 / 192.6 |
| bridge | baseline | 0.5G | 0.466 / 0.484 | 5.5 / 1.6 | 182.2 / 207.8 |
| bridge | baseline | 5G | 0.201 / 0.170 | 91.3 / 92.9 | 264.9 / 359.6 |
| bridge | baseline | unlimited | 0.301 / 0.147 | 87.7 / 93.9 | 270.0 / 358.3 |
| gso | retry | 0.5G | 0.482 / 0.480 | 2.1 / 2.4 | 92.0 / 89.8 |
| gso | retry | 5G | 0.530 / 1.023 | 89.2 / 79.1 | 259.4 / 193.0 |
| gso | retry | unlimited | 0.626 / 0.612 | 98.9 / 98.9 | 176.0 / 243.7 |
| bridge | retry | 0.5G | 0.444 / 0.427 | 9.6 / 13.0 | 181.8 / 207.1 |
| bridge | retry | 5G | 0.222 / 0.378 | 90.7 / 83.8 | 252.1 / 376.9 |
| bridge | retry | unlimited | 0.277 / 0.085 | 88.6 / 96.3 | 270.2 / 319.6 |
| gso | gate | 0.5G | 0.491 / 0.488 | 0.3 / 0.9 | 96.7 / 93.2 |
| gso | gate | 5G | 0.903 / 0.537 | 81.4 / 88.9 | 176.2 / 225.1 |
| gso | gate | unlimited | 0.652 / 0.894 | 98.9 / 98.4 | 162.2 / 156.9 |
| bridge | gate | 0.5G | 0.479 / 0.481 | 2.9 / 2.4 | 184.5 / 203.7 |
| bridge | gate | 5G | 0.737 / 0.564 | 69.0 / 77.3 | 206.0 / 221.9 |
| bridge | gate | unlimited | 0.855 / 0.606 | 65.7 / 76.2 | 220.7 / 242.2 |
| gso | baseline_repeat | 0.5G | 0.491 / 0.476 | 0.1 / 3.2 | 91.0 / 88.7 |
| gso | baseline_repeat | 5G | 0.630 / 0.897 | 87.1 / 81.7 | 234.7 / 216.3 |
| gso | baseline_repeat | unlimited | 0.840 / 0.751 | 98.6 / 98.6 | 193.6 / 220.4 |
| bridge | baseline_repeat | 0.5G | 0.404 / 0.483 | 18.1 / 2.0 | 189.5 / 207.2 |
| bridge | baseline_repeat | 5G | 0.203 / 0.371 | 91.4 / 86.0 | 270.6 / 365.7 |
| bridge | baseline_repeat | unlimited | 0.399 / 0.349 | 83.7 / 85.8 | 274.9 / 368.5 |

At bridged unlimited load, the candidate delivers 0.855 / 0.606 Gbit/s using
221 / 242% daemon CPU, versus 0.301 / 0.147 at 270 / 358% before and
0.399 / 0.349 at 275 / 369% in the repeated control. Unsent frame expiry drops
from 1,627,108 / 2,387,857 to 1,411 / 102,969; transmit-backlog drops fall from
1,114,867 / 534,066 to zero. Receive admission pressure also falls to zero.
This reduces work spent expanding frames that cannot be sent.

Pressure moves earlier: TAP ingress drops rise to 610,428 / 1,823,399, while
worker queue drops remain 1,540,605 / 575,414. ACK-buffer drops are
42,662 / 3,095, socket overflow 1,193 / 263, and incomplete receive expiry
21 / 8. Inner UDP receive-buffer errors stay zero. These are separate units;
a TAP source can contain several frames, so they cannot be added into a frame
loss total. GSO results vary across placements and do not prove a general gain.
Neither a universal overload plateau nor either performance target is met.

Release tests and strict Clippy pass. Kernel library tests pass 88 cases on
each of Linux 6.8 and 7.0, and all three runtime tests pass on both. Four further
6.8 migration/restart repeats pass. A separate repeated run exceeded the old
12-second generation deadline; a deterministic handshake test demonstrates
21.2-second convergence when fixed ten-second attempts overlap. The runtime
test now allows 30 seconds, without changing production handshake deadlines.
The earlier one-shot post-migration delivery timeout has not reproduced;
failure diagnostics remain, and it is not attributed to the input gate.

The recovery-undo variants are retained only as rejected experiments:
[exact measured v0 patch](../../benches/spurious-recovery-undo-v0.patch) and
[subsequent guard](../../benches/spurious-recovery-undo-guard.patch). V0 can restore
congestion bounds while an older episode still has genuine loss awaiting
adaptation. The guard has regression coverage but no throughput measurement.
V0 also raises CPU without a consistent goodput gain; neither version is in
production.

## False loss and ordinary-frame overload (November 8)

[Six diagnostic observations](../../benches/tap-loss-provenance.json) add
[bounded loss/ACK timestamp instrumentation](../../benches/ack-loss-provenance.patch)
to `cff9b08` plus outgoing ACK retry. They retain the previous eight-worker GSO
profile and add four-worker bridged individual frames. Both use QinQ, 1,522-byte
frames, a routed 4.5 ms RTT, zero injected loss and fifteen-second ascending
loads. These instrumented rates are diagnostic evidence, not production
performance acceptance.

| Input / requested each way | Delivered Gbit/s L→R / R→L | CPU % L / R | Ordinary loss declarations L / R | Late original ACKs L / R |
| --- | --- | --- | --- | --- |
| gso / 0.5G | 0.449 / 0.470 | 89.0 / 86.1 | 3771 / 4011 | 3771 / 4011 |
| gso / 5G | 0.806 / 0.794 | 212.5 / 203.0 | 8768 / 8136 | 8768 / 8136 |
| gso / unlimited | 0.750 / 0.776 | 178.4 / 232.2 | 7323 / 8303 | 7323 / 8303 |
| bridge / 0.5G | 0.471 / 0.477 | 183.5 / 212.5 | 1952 / 1087 | 1952 / 1077 |
| bridge / 5G | 0.286 / 0.428 | 265.8 / 372.9 | 1557 / 5780 | 923 / 221 |
| bridge / unlimited | 0.198 / 0.406 | 260.2 / 366.6 | 2365 / 8814 | 540 / 314 |

At the light GSO point, all 3,771 / 4,011 ordinary losses were later ACKed
as the original packet numbers. Repairs use new numbers, so these are proven
spurious loss declarations. None fell below the last processed ACK's oldest
range. Only 103 / 55 of their ACKs had reached userspace before loss declaration;
the rest arrived on average 0.508 / 0.614 ms afterwards. The fixed timestamp
table had no identity misses. This narrows the explanation beyond local queued
ACK processing, without attributing every loss to one cause.

[A separate two-point receive-order run](../../benches/tap-rx-order.json), using the
[additional receive-order patch](../../benches/rx-order-diagnostic.patch), counts
only successful fresh admissions. GSO input produces 8,512 / 9,688 reordered
outer DATA packets out of 688,022 / 693,732 accepted DATA packets; reordered
control packets number 12 / 6. Bridged individual input produces 4,087 / 4,371
reordered DATA packets and 0 / 4 reordered control packets. This locates
reordering before ACK generation, but does not yet distinguish send ordering,
kernel delivery and receive handoff. Inner application reordering is a separate
measurement.

The bridged overload is also CPU-bound on active workers. In the preceding
production-fix lossy run, reverse goodput falls from 0.712 to 0.214 Gbit/s while
daemon CPU rises from 231% to 368%. Individual workers reach 86–99% CPU.
Two busy transmit workers' grants fall from 20,808 / 21,905 to 2,820 / 4,464;
cancellations rise from 171 / 248 to 2,088 / 3,195. Unsent expiry and repeated
fresh-input work need separate treatment from false congestion feedback.

The outgoing ACK retry fixes a separate failure: consuming a due schedule
before a failed send discarded its reserved snapshot. Failed submissions now
retain that snapshot with a 1 ms retry, bounded by the existing feedback pool;
stale connection or receive-owner identities release it. `ack_send_deferred`
counts attempts that submitted no datagram. Diagnostic observations record
such deferrals, but do not isolate their throughput effect.

## Queued ACKs and PMTU capacity evidence (November 8)

Two correctness fixes follow the audit experiments. A TX owner previously
allowed a mandatory loss pass to overtake an already-received ACK waiting in
its local queue. Queued ACKs now validate before enqueue and protect covered
packets during finite loss scans. Future, known-unsent and stale-connection
claims cannot protect packets. An all-protected final pass schedules another
turn for waiting ACKs. The scan still finishes, including during forced cleanup.

Sparse PMTU traffic also ended Startup before the benchmark sent bulk traffic.
Successful PMTU transmissions now retain provenance through delivery sampling.
An ACK containing only newly delivered PMTU probes cannot establish the
three-round bandwidth plateau. Mixed DATA/probe ACKs retain normal eligibility;
probe delivery, loss, RTT and congestion charges remain accounted. This does
not implement general application-limited detection.

[Twenty production release comparisons](../../benches/tap-feedback-fixes.json) use
the previous eight-worker QinQ workload, with diagnostics removed. `queued`
contains only queued-ACK protection; `combined` adds PMTU provenance.
The five earlier experimental changes are absent. Each phase starts fresh
daemons, then runs ascending twenty-second rates with a two-second drain.

| Path | Build | Requested each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- | --- |
| delayed | production | 0.5G | 0.465 / 0.462 | 6.02 / 6.60 | 89.5 / 86.1 |
| delayed | production | 5G | 0.689 / 0.618 | 86.01 / 87.40 | 200.3 / 235.3 |
| delayed | production | unlimited | 0.440 / 0.630 | 99.21 / 98.80 | 244.8 / 219.2 |
| delayed | queued | 0.5G | 0.463 / 0.474 | 6.24 / 4.14 | 90.0 / 88.4 |
| delayed | queued | 5G | 0.513 / 0.997 | 89.59 / 79.77 | 207.1 / 206.5 |
| delayed | queued | unlimited | 0.675 / 0.548 | 98.84 / 99.00 | 223.9 / 271.7 |
| delayed | combined | 0.5G | 0.484 / 0.459 | 2.02 / 7.16 | 90.2 / 86.0 |
| delayed | combined | 5G | 0.880 / 0.745 | 82.06 / 84.89 | 196.1 / 237.4 |
| delayed | combined | unlimited | 0.542 / 0.886 | 99.09 / 98.39 | 264.1 / 211.0 |
| delayed | after | 0.5G | 0.472 / 0.449 | 4.58 / 9.26 | 89.9 / 87.0 |
| delayed | after | 5G | 0.761 / 0.815 | 84.51 / 83.40 | 190.1 / 193.3 |
| delayed | after | unlimited | 0.583 / 0.504 | 99.07 / 99.07 | 240.4 / 272.0 |
| loopback | production | 4G | 1.747 / 1.582 | 55.61 / 59.86 | 221.7 / 211.4 |
| loopback | production | unlimited | 1.726 / 1.568 | 96.99 / 97.36 | 216.5 / 209.4 |
| loopback | queued | 4G | 1.879 / 1.607 | 52.29 / 59.22 | 224.6 / 213.3 |
| loopback | queued | unlimited | 1.709 / 1.585 | 97.06 / 97.31 | 216.5 / 209.1 |
| loopback | combined | 4G | 1.846 / 1.613 | 53.09 / 59.06 | 220.2 / 213.7 |
| loopback | combined | unlimited | 1.725 / 1.572 | 96.91 / 97.31 | 216.0 / 209.7 |
| loopback | after | 4G | 1.598 / 1.624 | 58.70 / 58.39 | 217.2 / 206.7 |
| loopback | after | unlimited | 1.726 / 1.585 | 96.92 / 97.15 | 216.0 / 207.7 |

These fixes do not restore general throughput. Combined loopback unlimited
delivery is 1.725 / 1.572 Gbit/s, within the production controls' variation.
Delayed 5G delivery improves forward to 0.880 Gbit/s, but reverse is between
the controls; unlimited and light-load results also remain asymmetric.
The original 20G local and 5G lossy-path gates remain unmet.

All routed observations have zero admission pressure and zero netem drops.
The opening production and queued-only 5G points record 18 and 43 outer
socket-overflow SKBs on the left; the other eighteen points record none.
All twenty have zero inner UDP receive errors, invalid/duplicate/out-of-window/
wrong-run receiver records, and outer fragmentation. Loopback combined
unlimited still rejects 16860 / 6957 datagrams under admission pressure and
expires 1090283 / 1657555 unsent frames. ACK-buffer drops remain separate from
DATA admission: the same point drops 11 / 34 ACK buffers. The JSON retains
offered rates, per-worker CPU, context switches and every drop counter.

[Temporary diagnostic snapshots](../../benches/tap-sender-duty.json) isolate the queued-ACK correction on top of the
five experimental changes: at 0.5G offered it reduces declared losses from
7767 / 7147 packets to 5582 / 6455, while delivery changes only from
0.446 / 0.440 to 0.448 / 0.443 Gbit/s. Both paths have zero injected loss.
Local ACK-buffer drops remain, so queued coverage is only part of the feedback
problem. ProbeRTT occupies roughly 0.2 seconds per endpoint and cannot alone
explain a twenty-second slowdown.

A separate instrumented production-fix run verifies the PMTU correction:
both controllers remain in Startup before bulk traffic, retaining the initial
35.456 MB/s pacing rate. Previously both had left Startup with about
0.5 MB/s estimated bandwidth. The corrected run leaves Startup after
0.267 / 0.152 seconds of actual load; steady-state false-loss and rate-limit
attribution still need work. The [production diagnostic patch](../../benches/sender-duty-diagnostic.patch) is excluded
from production measurements and code. The earlier instrumented comparison uses
[the pre-fix diagnostic patch](../../benches/sender-duty-before.patch) and
[queued-ACK candidate patch](../../benches/queued-ack-loss-candidate.patch) after the
archived five-candidate patch.

Validation: 359 ordinary release-musl all-feature tests, strict musl Clippy,
83 library kernel tests and three runtime tests on both Linux 6.8 and 7.0.
Regressions cover queued ACK protection and continuation, invalid claims,
stale cleanup, mixed probe/DATA ACK order, late/duplicate ACKs, partial sends
and flight reuse. The fixes add no hot-path allocation, lock or syscall.
General application-limited detection, ACK-buffer pressure, sender scheduling,
single-flow capacities and repeated overload/real-path acceptance remain open.
Re-evaluate exact ACK pruning with these fixes before reconsidering it for
production.

## Incremental audit candidates (November 8)

[Thirty release observations](../../benches/tap-audit-candidates.json) compare production
with [cumulative experimental changes](../../benches/audit-candidates.patch): exact ACK pruning plus rolling commits (`rolling`),
then at most four ACK records per datagram (`packed`), a local return for wholly
duplicate ACK reports (`empty`), and a per-grant quantum (`quantum`). The final
`after` phase repeats production. Each phase uses fresh daemons and ascending
twenty-second rates, with a two-second receiver drain. The workload and CPU
placement match the earlier eight-worker pruning sweep. The routed path adds
4.5 ms RTT without injected loss.

| Path | Build | Requested each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- | --- |
| delayed | production | 0.5G | 0.460 / 0.455 | 6.91 / 7.99 | 90.2 / 88.7 |
| delayed | production | 5G | 0.484 / 0.489 | 90.16 / 90.09 | 206.9 / 249.7 |
| delayed | production | unlimited | 0.611 / 0.498 | 98.93 / 99.04 | 152.7 / 263.6 |
| delayed | rolling | 0.5G | 0.423 / 0.448 | 13.81 / 9.06 | 87.2 / 85.7 |
| delayed | rolling | 5G | 0.470 / 0.710 | 90.40 / 85.56 | 175.0 / 170.3 |
| delayed | rolling | unlimited | 0.471 / 0.740 | 99.19 / 98.62 | 157.2 / 170.6 |
| delayed | packed | 0.5G | 0.416 / 0.377 | 15.74 / 23.74 | 81.9 / 148.2 |
| delayed | packed | 5G | 0.501 / 0.747 | 89.81 / 84.82 | 212.0 / 172.3 |
| delayed | packed | unlimited | 0.496 / 0.518 | 99.15 / 99.06 | 211.4 / 259.1 |
| delayed | empty | 0.5G | 0.453 / 0.454 | 8.34 / 8.09 | 92.3 / 87.0 |
| delayed | empty | 5G | 0.626 / 0.704 | 87.25 / 85.70 | 206.4 / 194.6 |
| delayed | empty | unlimited | 0.544 / 0.499 | 99.08 / 99.10 | 212.9 / 265.8 |
| delayed | quantum | 0.5G | 0.396 / 0.458 | 19.92 / 7.27 | 125.5 / 81.9 |
| delayed | quantum | 5G | 0.472 / 0.639 | 90.39 / 87.02 | 245.5 / 230.7 |
| delayed | quantum | unlimited | 0.681 / 0.465 | 98.80 / 99.17 | 160.3 / 256.1 |
| delayed | after | 0.5G | 0.475 / 0.466 | 3.86 / 5.65 | 91.8 / 88.8 |
| delayed | after | 5G | 0.725 / 0.805 | 85.28 / 83.60 | 213.2 / 188.9 |
| delayed | after | unlimited | 0.516 / 0.602 | 99.09 / 98.94 | 231.8 / 246.0 |
| loopback | production | unlimited | 1.730 / 1.573 | 96.88 / 97.07 | 216.6 / 206.2 |
| loopback | rolling | unlimited | 2.370 / 2.273 | 95.75 / 96.28 | 256.7 / 242.9 |
| loopback | packed | unlimited | 2.478 / 2.442 | 95.89 / 95.48 | 254.7 / 243.7 |
| loopback | empty | unlimited | 2.698 / 2.279 | 95.22 / 95.94 | 256.9 / 246.8 |
| loopback | quantum | unlimited | 2.006 / 2.150 | 96.41 / 96.10 | 226.7 / 219.2 |
| loopback | after | unlimited | 1.774 / 1.579 | 96.90 / 97.20 | 214.7 / 206.4 |

None of the additional candidates establishes a consistent gain. Packing
averages only 1.02 to 1.06 ACK records per datagram; the due snapshots rarely
coincide. The empty-report bypass runs zero times on loopback and only 1 to 13
times per endpoint in each delayed observation. It cannot explain those
throughput differences. Allowing each grant a quantum lowers loopback
unlimited delivery to 2.006 / 2.150 Gbit/s from 2.698 / 2.279 in the preceding
phase and also regresses delayed forward light-load delivery. These changes
remain experimental; the aggregate burst contract stays unchanged.

All delayed observations have zero receive-admission pressure and zero netem
drops. One `empty` 5G point has 18 outer socket-overflow SKBs; the other
twenty-nine points have none. All have zero inner UDP receive errors, invalid,
duplicate, out-of-window or wrong-run receiver records, and outer fragmentation.
Loopback still reports admission pressure: unlimited production has
15407 / 4341 rejected datagrams in the closing control, versus 555 / 0 with
packing. Lower pressure alone does not establish the CPU ceiling.

Unsent expiry remains substantial even at 0.5G offered. Production controls
expire 32212 to 66915 unsent frames per endpoint; the per-grant candidate
expires 167644 / 60980. High-rate TAP drops and expiry dominate missing data,
but those counters have different units and cannot be summed. The JSON retains
offered rates, every drop counter, per-worker CPU and context-switch deltas.
Controller state and queued-ACK timing need direct measurement before attributing
the delayed-path limit.

The full candidate passes 367 ordinary release-musl all-feature tests, strict
Clippy, and 88 library plus three runtime kernel tests on both Linux 6.8 and
7.0. Tests cover exact ACK snapshot accounting, chronological sender commits,
packed-ACK budgets and failure returns, duplicate-ACK loss fairness, and
aggregate window accounting with concurrent grants. Correctness checks do not
make this a performance acceptance result.

## Rolling ordered sender commits (November 8)

[Twenty-four release comparisons](../../benches/tap-rolling-sender.json) isolate
[rolling commits](../../benches/rolling-sender.patch) on top of the exact ACK-pruning candidate. The earlier
production daemon is not this comparison's baseline. Path, rate, CPU placement
and duration match the preceding twenty-second pruning sweep.

A completed flight can now commit and return when its actual send keys precede
every unreported grant's earliest possible send key. Later grants need not
finish first. Feedback still closes issuance and waits for the outstanding
sends, preserving the shared delivery sampler's ordering. This experiment
retains the aggregate quantum limit and uses no reservation-time approximation.

| Path | Build | Requested each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- | --- |
| delayed | before | 0.5G | 0.443 / 0.463 | 10.42 / 6.39 | 88.0 / 85.4 |
| delayed | before | 5G | 0.537 / 0.517 | 89.06 / 89.50 | 153.2 / 226.9 |
| delayed | before | unlimited | 0.487 / 0.525 | 99.15 / 98.96 | 145.4 / 247.0 |
| delayed | candidate | 0.5G | 0.411 / 0.459 | 16.79 / 7.04 | 86.5 / 84.1 |
| delayed | candidate | 5G | 0.629 / 0.492 | 87.17 / 90.02 | 161.0 / 241.2 |
| delayed | candidate | unlimited | 0.477 / 0.802 | 99.19 / 98.50 | 212.1 / 174.6 |
| delayed | after | 0.5G | 0.460 / 0.457 | 6.98 / 7.42 | 90.8 / 86.1 |
| delayed | after | 5G | 0.521 / 0.453 | 89.39 / 90.79 | 212.9 / 241.7 |
| delayed | after | unlimited | 0.503 / 0.772 | 99.10 / 98.51 | 235.8 / 174.5 |
| lossy | before | 0.5G | 0.455 / 0.446 | 7.26 / 9.66 | 88.2 / 90.3 |
| lossy | before | 5G | 0.419 / 0.847 | 91.48 / 82.78 | 255.7 / 180.4 |
| lossy | before | unlimited | 0.452 / 0.811 | 99.22 / 98.61 | 199.7 / 175.8 |
| lossy | candidate | 0.5G | 0.423 / 0.432 | 14.43 / 12.67 | 87.6 / 85.3 |
| lossy | candidate | 5G | 0.588 / 0.674 | 88.04 / 86.27 | 168.9 / 178.1 |
| lossy | candidate | unlimited | 0.631 / 0.687 | 98.89 / 98.76 | 171.0 / 175.9 |
| lossy | after | 0.5G | 0.451 / 0.426 | 8.63 / 13.77 | 90.4 / 86.3 |
| lossy | after | 5G | 0.660 / 0.655 | 86.53 / 86.68 | 175.4 / 177.1 |
| lossy | after | unlimited | 0.743 / 0.588 | 98.72 / 98.96 | 179.9 / 174.5 |
| loopback | before | 4G | 2.542 / 2.301 | 35.38 / 41.55 | 262.0 / 244.5 |
| loopback | before | unlimited | 2.349 / 2.225 | 96.08 / 95.93 | 249.8 / 238.4 |
| loopback | candidate | 4G | 2.338 / 2.301 | 40.58 / 41.63 | 252.7 / 242.2 |
| loopback | candidate | unlimited | 2.547 / 2.124 | 95.47 / 96.25 | 252.1 / 239.0 |
| loopback | after | 4G | 2.179 / 2.310 | 44.73 / 41.36 | 249.6 / 237.5 |
| loopback | after | unlimited | 2.589 / 2.233 | 95.46 / 95.77 | 260.3 / 242.8 |

**Rolling commits alone are not accepted.** Routed gains are inconsistent,
forward delay-only light-load delivery falls below both controls, and
loopback unlimited reverse delivery falls to 2.124 Gbit/s from 2.225–2.233.
The report-order barrier is real, but removing this part does not establish a
throughput gain. Shared burst credit, real ACK transactions and worker queues
still impose waits; these measurements do not apportion their costs.

The combined candidate passes 363 ordinary release-musl all-feature tests,
strict Clippy, and 82 library plus three runtime kernel tests on both
Linux 6.8 and 7.0. A 4374-case chronological oracle covers report permutations,
actual send times and successful prefixes. The next per-grant quantum
experiment must be measured separately and would change the documented
aggregate burst contract.

## Exact ACK pruning on delayed and lossy paths (November 8)

[Twenty-seven release observations](../../benches/tap-ack-pruning-exact.json) compare
production, [exact three-success pruning](../../benches/ack-pruning-exact.patch), then production again. Each phase
retains its daemons across twenty-second rates. The workload remains eight
workers/lanes, sixteen QinQ flows and 44-segment source buffers; it is separate
from the bridged individual-frame calibration below. The routed paths add
4.5 ms RTT, with zero or 0.1% independent datagram loss. Loopback has neither.

The candidate counts the exact ranges in each successfully submitted ACK.
After three reports it omits those packet numbers, retaining the highest
accepted packet as an anchor. Failed sends, late arrivals and recycled window
positions cannot acquire false report counts. The duplicate window is unchanged.
Two bounded bitmap planes and a search floor add 16408 bytes per receive lane;
steady-state processing adds no allocation, lock or syscall.

| Path | Build | Requested each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- | --- |
| delayed | before | 0.5G | 0.447 / 0.429 | 9.47 / 13.13 | 89.6 / 87.4 |
| delayed | before | 5G | 0.413 / 0.537 | 91.59 / 89.12 | 232.2 / 225.0 |
| delayed | before | unlimited | 0.366 / 0.674 | 99.36 / 98.68 | 205.5 / 214.4 |
| delayed | candidate | 0.5G | 0.424 / 0.442 | 14.25 / 10.67 | 87.5 / 84.9 |
| delayed | candidate | 5G | 0.589 / 0.650 | 87.96 / 86.73 | 167.2 / 169.9 |
| delayed | candidate | unlimited | 0.523 / 0.757 | 99.09 / 98.60 | 165.3 / 182.0 |
| delayed | after | 0.5G | 0.471 / 0.462 | 4.61 / 6.44 | 92.7 / 88.1 |
| delayed | after | 5G | 0.450 / 0.528 | 90.85 / 89.30 | 256.3 / 240.6 |
| delayed | after | unlimited | 0.504 / 0.561 | 99.14 / 98.96 | 241.3 / 242.7 |
| lossy | before | 0.5G | 0.436 / 0.456 | 11.80 / 7.73 | 92.7 / 89.3 |
| lossy | before | 5G | 0.624 / 0.791 | 87.32 / 83.91 | 193.6 / 186.5 |
| lossy | before | unlimited | 0.485 / 0.847 | 99.18 / 98.37 | 232.1 / 191.2 |
| lossy | candidate | 0.5G | 0.443 / 0.435 | 10.43 / 11.89 | 87.4 / 85.5 |
| lossy | candidate | 5G | 0.708 / 0.658 | 85.55 / 86.61 | 185.0 / 185.8 |
| lossy | candidate | unlimited | 0.497 / 0.760 | 99.14 / 98.60 | 203.6 / 174.2 |
| lossy | after | 0.5G | 0.459 / 0.451 | 7.09 / 8.69 | 93.6 / 88.9 |
| lossy | after | 5G | 0.709 / 0.671 | 85.55 / 86.39 | 185.1 / 188.0 |
| lossy | after | unlimited | 0.559 / 0.724 | 99.02 / 98.80 | 218.1 / 189.9 |
| loopback | before | 4G | 1.771 / 1.518 | 55.00 / 61.43 | 219.3 / 211.7 |
| loopback | before | unlimited | 1.743 / 1.559 | 97.16 / 97.18 | 219.4 / 208.7 |
| loopback | candidate | 4G | 2.273 / 2.313 | 42.23 / 41.29 | 254.7 / 241.2 |
| loopback | candidate | unlimited | 2.540 / 2.195 | 95.57 / 95.93 | 255.6 / 240.4 |
| loopback | after | 4G | 1.809 / 1.528 | 54.02 / 61.22 | 226.5 / 213.1 |
| loopback | after | unlimited | 1.731 / 1.575 | 96.92 / 97.12 | 216.1 / 208.0 |

Loopback unlimited improves to 2.540 / 2.195 Gbit/s from controls of
1.731–1.743 / 1.559–1.575. Admission-pressure events fall to 3028 / 0 from
14429–16029 / 4232–4746. Candidate CPU rises to 255.6 / 240.4%, but delivered
bytes per CPU improve. Routed 5G delay-only delivery also beats both controls,
using less CPU. Lossy-path results overlap the controls, and delay-only 0.5G
forward delivery falls below both. A sixty-second repeat confirms the light-load regression:

| Build | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- |
| before | 0.471 / 0.467 | 5.46 / 6.28 | 92.5 / 90.3 |
| candidate | 0.454 / 0.463 | 8.75 / 7.00 | 90.1 / 89.0 |
| after | 0.466 / 0.473 | 6.44 / 5.05 | 91.8 / 90.1 |

**Pruning alone is not accepted yet.** The candidate remains available for
separate sender and ACK-packing comparisons. Forward never-submitted expiry
in the repeat is 218879 frames, versus 136314–160852 in the controls.
The repeat has no qdisc drops, admission pressure or socket overflow.

Candidate ACKs average 1.24–1.82 ranges across these points. These success-only
record/range counters are new; the controls do not provide a matched old mean.
The earlier 22–25-range diagnostic is a different measurement.
All routed points have zero admission pressure. The delay-only points have
zero qdisc drops; the opening production unlimited point has twelve socket
overflow SKBs, and every other point has zero. Never-submitted expiry still
dominates light-load missing frames. This is a measured loss category, not
proof of which sender wait caused it.

Release all-feature tests and strict Clippy pass. Both Linux 6.8 and 7.0 pass
82 library kernel checks and three runtime checks, including allocation-free
forwarding and recovery. Regressions cover exact sent snapshots, failed sends,
late arrivals, full/partial window eviction, reset and packet-number exhaustion.
No result here establishes a CPU ceiling, the 20G local gate, or the 5G
real-access gate.

## November 8 audit: ingress calibration and sender accounting

[The new audit](20261108-perf-audit.md) is preserved as a read-only review of
`926c664`. Its recommendations require separate correctness and performance
checks. The harness now includes routed delay/loss, bridged input, two-worker runs,
and per-thread context-switch snapshots.

[Ten functional observations](../../benches/tap-bridge-validation.json) test the
new modes with the unchanged production daemon. Simply adding a veth and bridge
does **not** spread QinQ UDP input: on Linux 7.0, all sixteen individual-frame
flows still enter worker 3. Default veth carries partial-checksum metadata.
For `INNER_BRIDGE=1`, `UDP_LOAD` and `SEGMENTS=1`, the harness now disables
source checksum/segmentation offloads and receiving bridge-port GRO. Checksums
are completed before ingress, and all four TAP readers receive traffic.

| Kernel / input | Left reader frame counts, workers 0–3 | Right reader frame counts, workers 0–3 |
| --- | --- | --- |
| 7.0 / direct TAP, individual UDP | 1 / 1 / 8 / 424564 | 4 / 6 / 2 / 424214 |
| 7.0 / bridge, default veth metadata | 4 / 1 / 17 / 424576 | 5 / 7 / 1 / 424486 |
| 7.0 / bridge, completed checksums | 54654 / 27026 / 210342 / 132542 | 80643 / 132179 / 183400 / 28057 |
| 6.8 / direct TAP, individual UDP | 1 / 9 / 0 / 423990 | 6 / 6 / 0 / 423780 |
| 6.8 / bridge, completed checksums | 53956 / 27935 / 211235 / 130910 | 79508 / 132053 / 185603 / 27130 |

Both kernels retain concentration for bridged 44-segment UDP sources. TCP
offload rows remain separate; a bridge does not guarantee flow distribution
for every checksum/GRO state. The two-worker individual-frame control also
uses both readers. This validates a needed ingress control, not a transport
throughput fix.

Four Linux 6.8 captures inspect 200 TAP packets each with zero capture
overflow. The bridged individual-frame capture has 200 QinQ frames of 1522
bytes and 200 valid UDP checksums, checked using the generator's known payload.
The two-worker capture has 198 such UDP frames, all checksum-valid. The
super-frame capture reaches 64818 bytes, confirming that it is a different
input workload. Linux 7.0 smoke checks cover individual/GSO UDP and one/four
paced TCP streams. These ten-second checks use different CPU layouts across
kernels and include capture overhead locally; their rates are not acceptance
or matched performance results.

The audit's A1 reservation-time sampling proposal is not exact. The existing
reversed-send test reserves A before B but sends B first; partial and unused
grants make reservation-time inflight differ from actual send-time inflight.
Holding only the named packet's ACK does not repair that error. A bounded
ordered-commit candidate instead uses outstanding grants' earliest possible
send times, retaining actual timestamps and closing issuance for feedback.
It remains under test. No approximate delivery snapshots are adopted.

Three-success ACK pruning is also under comparison, with exact transmitted
ranges, late-arrival handling and unchanged duplicate history. Scaling control
credit, sharing retention, lossy single-flow capacity and the final performance
gates remain open. None of the audit's arithmetic estimates is a measured
throughput guarantee.

## More incoming ACK storage under delay (November 8)

The earlier four-versus-sixteen ACK-buffer experiment removed drops on
loopback without a convincing delivery gain. [This new comparison](../../benches/tap-ack-pool-delayed.json)
repeats that [one-constant change](../../benches/ack-pool-delayed.patch) on the routed
4.5 ms delay-only setup above. It uses production/candidate/production phases,
twenty-second points, eight workers/lanes and sixteen QinQ flows. There is
no injected loss, overlapping local build or kernel test.

| Build | Requested each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| before | 0.5G | 0.442 / 0.458 | 10.83 / 7.47 | 92.1 / 86.7 |
| before | 5G | 0.356 / 0.500 | 92.67 / 89.77 | 218.2 / 225.2 |
| before | unlimited | 0.361 / 0.835 | 99.37 / 98.37 | 177.1 / 196.5 |
| candidate | 0.5G | 0.424 / 0.472 | 14.29 / 4.80 | 92.2 / 87.5 |
| candidate | 5G | 0.654 / 0.849 | 86.72 / 82.77 | 184.6 / 188.0 |
| candidate | unlimited | 0.533 / 0.888 | 99.05 / 98.25 | 171.0 / 191.3 |
| after | 0.5G | 0.448 / 0.465 | 9.39 / 6.08 | 91.8 / 87.7 |
| after | 5G | 0.521 / 0.564 | 89.41 / 88.56 | 166.5 / 246.0 |
| after | unlimited | 0.581 / 0.715 | 98.96 / 98.73 | 164.7 / 216.9 |

Sixteen buffers reduce incoming ACK drops at 0.5G to 7 / 15 from
1466–1762 / 772–778. At 5G, both directions deliver more than both controls.
That does not establish a general gain: forward 0.5G delivery falls 3.9–5.3%
below the controls, and forward unlimited lies between them. Candidate
never-submitted expiry at 0.5G rises to 119315 frames forward, versus
78447–90267 in the controls; reverse expiry improves to 40093 from
50745–62443. **The larger pool is not adopted.** Delay exposes a different
tradeoff from the earlier loopback trial; more repetitions would be needed
before changing the default.

All nine points have zero qdisc drops, admission pressure, inner receive
errors, corrupt/duplicate/wrong-run/out-of-window frames and outer
fragmentation. The opening production unlimited point has twenty outer
socket-overflow SKBs; the others have zero. Reordering and expiry remain
substantial. Full per-worker counters and CPU are in the JSON.
Ordinary all-feature release-musl tests pass. The candidate changes only the
existing accounted pool bound and is retained as an experiment.

## Routed delay and independent-loss baseline (November 8)

The harness now supports a private IPv6 router with separate endpoint
namespaces. Source GSO and router GRO are disabled before netem, so its loss
acts on individual outer datagrams. Loopback impairment remains a separate,
correlated-aggregate mode. All routes, neighbors, forwarding and qdiscs live
inside disposable namespaces. This fixes a measurement gap identified by the
November 6 review; it does not improve the daemon.

[This twelve-point release sweep](../../benches/tap-routed-baseline.json) holds the
production build fixed. Each phase runs 0.5G twice, 5G and unlimited for twenty
seconds each, with two seconds to drain. Eight workers/lanes carry sixteen
QinQ flows per direction, inner MTU 1500, 44-segment sources and 500-entry TAP
queues. Active discovery has a 1452-byte UDP ceiling. CPU placement is
disjoint; no local build or kernel test overlaps load.

“Zero” adds neither delay nor loss. “Delayed” adds 2250 µs per direction
without loss. “Lossy” adds the same delay and 0.1% random datagram loss per
direction. Observed delayed-path RTT gauges are approximately 4.6–4.9 ms.
These are routed local-container results, not real access-line measurements.

| Phase | Requested each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| zero | 0.5G | 0.494 / 0.490 | 0.21 / 1.05 | 101.4 / 95.9 |
| zero | 0.5G repeat | 0.486 / 0.490 | 1.86 / 0.99 | 99.4 / 92.8 |
| zero | 5G | 0.675 / 0.639 | 86.26 / 87.02 | 208.0 / 204.3 |
| zero | unlimited | 0.676 / 0.637 | 98.81 / 98.83 | 206.0 / 199.8 |
| delayed | 0.5G | 0.461 / 0.454 | 6.81 / 8.26 | 92.0 / 88.5 |
| delayed | 0.5G repeat | 0.450 / 0.476 | 9.22 / 3.83 | 92.4 / 88.7 |
| delayed | 5G | 0.619 / 0.879 | 87.40 / 82.17 | 205.6 / 190.7 |
| delayed | unlimited | 0.428 / 0.678 | 99.24 / 98.72 | 255.9 / 230.6 |
| lossy | 0.5G | 0.432 / 0.451 | 12.77 / 8.96 | 90.2 / 88.6 |
| lossy | 0.5G repeat | 0.483 / 0.461 | 2.41 / 6.98 | 92.3 / 90.5 |
| lossy | 5G | 0.625 / 0.537 | 87.25 / 89.11 | 190.9 / 220.1 |
| lossy | unlimited | 0.521 / 0.796 | 99.08 / 98.52 | 200.0 / 180.6 |

Delay alone exposes loss well below the target rate. At the repeated 0.5G
point, 849024 frames are offered in each direction; 78250 / 32490 are missing.
Never-submitted expiry accounts for 76931 / 31908 frames, or 98.31 / 98.21%
of those missing counts. Qdisc drops, socket overflow and admission pressure
are all zero at that point. The sender's waiting time is the next attribution
target; extending deadlines would conceal it.

The same delayed point sends 2186 / 2889 repairs, exactly matching duplicate
pieces at the opposite endpoints. Both copies arrive, but these counters do
not establish their order. Incoming ACK-buffer drops are 937 / 1031, all on
worker 7, versus 97 / 16 in the zero-delay repeat. Queued feedback and bounded
loss-sweep ordering are candidate causes of avoidable repairs, not proven
causes of the dominant pre-submission expiry.

All delay-only qdiscs report zero drops, overlimits, requeues and final backlog.
Lossy-phase qdisc drops are close to the configured 0.1% of datagrams.
All twelve points have zero corruption, duplicate frame delivery, wrong-run
or out-of-window records, inner UDP receive errors and outer fragmentation.
Delayed/lossy overload points have some outer socket overflow: 8 and 481 SKBs
in the delayed 5G/unlimited observations, and 4 in lossy unlimited. Other
points have zero. The JSON retains reordering, per-worker CPU, TAP ingress
drops, each expiry class, admission pressure, queue drops and qdisc counters.
Fully-sent expiry can include frames already delivered while feedback waits;
it must not be added to receiver loss.

Shell syntax and seven invalid-input checks pass. Separate Linux 6.8 and 7.0
captures each inspect 200 outer packets, including 136 / 134 DATA packets:
none exceeds 1500 IPv6 bytes, and capture overflow is zero. Source offload
flags are checked at startup. These bounded captures validate the test setup,
not every packet in the sweep. No production Rust code changes here.
The 20G plateau and 5G lossy-path targets remain unmet.

## Gauge accumulation alone also loses paced goodput (November 8)

Removing only the two retained-gauge summation passes is a smaller version of
the experiment below. This [candidate](../../benches/rx-totals.patch) accumulates
frame and byte counts during the existing TAP flush. It adds no bitmap and
changes neither session layout nor deadline or barrier scans.

[The release comparison](../../benches/tap-rx-totals.json) uses the same
thirty-second QinQ setup as the bitmap experiment, with fresh production/
candidate/production phases and no overlapping local build or kernel test.

| Build | Requested each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| Production before | 4G | 1.738 / 1.574 | 56.07 / 60.27 | 222.73 / 210.74 |
| Production before | 21G | 1.738 / 1.562 | 91.62 / 92.47 | 218.52 / 209.15 |
| Production before | unlimited | 1.734 / 1.568 | 96.93 / 97.00 | 217.03 / 207.79 |
| Gauge fusion | 4G | 1.745 / 1.493 | 55.88 / 62.31 | 216.04 / 209.74 |
| Gauge fusion | 21G | 1.699 / 1.557 | 91.81 / 92.48 | 214.05 / 207.46 |
| Gauge fusion | unlimited | 1.770 / 1.576 | 96.81 / 97.03 | 216.80 / 207.85 |
| Production after | 4G | 1.647 / 1.604 | 58.47 / 59.58 | 218.69 / 208.45 |
| Production after | 21G | 1.712 / 1.570 | 91.76 / 92.44 | 215.90 / 205.83 |
| Production after | unlimited | 1.696 / 1.554 | 96.92 / 96.89 | 212.76 / 201.52 |

Reverse 4G goodput falls 5.1–6.9% below both controls. Unlimited delivery rises
2.1–4.4 / 0.5–1.4%, but CPU falls against one control and rises against the
other. At 21G both directions trail both controls. **This candidate is also
rejected.** The recurring paced regression is not specific to the bitmap;
its scheduling cause remains unverified. These small fixed-cost changes do
not resolve the sender ceiling.

All nine points have zero corruption, duplicate delivery, reordering, outer
socket overflow and outer fragmentation. The closing production unlimited
point reports eight forward inner socket-overflow SKBs and eight matching
inner UDP receive errors; all other points report zero. Candidate unlimited
admission pressure is 24390 / 6654, queue drops 2241 / 36356, expiry
1940765 / 2904397 frames and TAP ingress drops 3097597 / 2913980 SKBs.
Full counter classes and per-worker CPU remain in the JSON.

Validation passes 354 ordinary release-musl tests, strict Clippy and formatting,
plus 82 library kernel tests and three runtime tests on both Linux 6.8 and 7.0.
No production code from either receive-scan experiment is retained.

## Occupied receive-slot scans do not establish a throughput gain (November 8)

The November 6 review identifies fixed per-turn receive scans as a smaller
CPU cost. An [isolated candidate](../../benches/rx-scan.patch) adds one occupied-slot
bitmap per session. TAP flushing and deadline selection visit set bits,
connection barriers test the mask, and reassembly gauges accumulate during
flushing. Admission, ACK rules, budgets, deadlines and queue sizes are unchanged.

[Two release comparisons](../../benches/tap-rx-scan.json) use production/candidate/
production order, thirty-second points, eight workers/lanes and sixteen QinQ
flows. Each phase retains its daemons across the rates. Inner MTU is 1500,
TAP queues hold 500 entries, and active PMTU has a 1452-byte UDP ceiling.
Local builds, kernel tests and Git packing do not overlap load.

| Sweep | Build | Requested each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- | --- |
| 1 | Production before | 4G | 1.575 / 1.592 | 60.23 / 59.82 | 219.95 / 208.08 |
| 1 | Production before | 21G | 1.728 / 1.575 | 91.66 / 92.42 | 219.68 / 208.55 |
| 1 | Production before | unlimited | 1.736 / 1.585 | 96.95 / 97.05 | 218.36 / 209.34 |
| 1 | Bitmap | 4G | 1.743 / 1.470 | 55.96 / 62.89 | 211.96 / 207.22 |
| 1 | Bitmap | 21G | 1.720 / 1.570 | 91.71 / 92.44 | 215.87 / 206.10 |
| 1 | Bitmap | unlimited | 1.770 / 1.570 | 96.80 / 97.02 | 214.78 / 206.00 |
| 1 | Production after | 4G | 1.551 / 1.593 | 60.82 / 59.80 | 220.24 / 210.30 |
| 1 | Production after | 21G | 1.732 / 1.562 | 91.66 / 92.49 | 218.49 / 211.23 |
| 1 | Production after | unlimited | 1.746 / 1.561 | 97.00 / 97.21 | 221.86 / 208.48 |
| 2 | Production before | 4G | 1.733 / 1.581 | 56.19 / 60.06 | 219.42 / 211.63 |
| 2 | Production before | unlimited | 1.709 / 1.555 | 97.11 / 97.13 | 212.16 / 206.49 |
| 2 | Bitmap | 4G | 1.702 / 1.515 | 57.00 / 61.75 | 212.29 / 206.83 |
| 2 | Bitmap | unlimited | 1.720 / 1.589 | 96.98 / 96.93 | 214.21 / 204.44 |
| 2 | Production after | 4G | 1.641 / 1.595 | 58.43 / 59.64 | 222.39 / 211.39 |
| 2 | Production after | unlimited | 1.777 / 1.593 | 96.82 / 96.92 | 220.71 / 210.67 |

The bitmap's reverse 4G goodput is below both controls in both comparisons:
7.7% in the first and 4.2–5.0% in the repeat. Unlimited forward goodput improves
1.4–2.0% in the first comparison but falls between controls in the repeat.
High-load CPU reductions therefore do not establish a consistent bidirectional
gain. **The bitmap candidate is rejected.** Its scheduling effect remains
unattributed; these measurements do not prove that fixed scans are free.
The separate gauge-only comparison above also loses reverse paced goodput.

All fifteen points have zero corrupt, duplicate, reordered, out-of-window or
wrong-run application records, outer socket overflow, inner UDP errors and
outer fragmentation. Bitmap admission pressure remains 24820 / 6968 at the
first unlimited point and 23197 / 5606 in the repeat. Queue drops are
2169 / 36235 and 2229 / 36305; frame expiry is 1948371 / 2917874 and
2054260 / 2883578. The JSON retains each expiry class, per-worker CPU,
TAP ingress drops and offered rates. These counters have different units;
they cannot be summed into an exact frame-loss total.

Validation passes 354 ordinary release-musl tests, strict Clippy and formatting,
plus 82 library kernel tests and all three runtime tests on Linux 6.8 and 7.0.
New coverage checks sparse slots 0 and 63, gauge totals, ACK/expiry deadlines,
blocked lane returns into earlier slots and eventual connection-barrier
completion. Runtime allocation checks pass. The full routed PMTU test and
real-path throughput were not repeated.

## Remaining-lifetime admission removes pressure but costs more CPU (November 8)

The [candidate](../../benches/fresh-lifetime.patch) rejects a new source when an
unfinished original in its lane approaches its deadline. It checks the current
fresh batch and pending queue against half the owner's current retention
lifetime. This is a remaining-lifetime heuristic, not exact oldest-frame age:
accepted deadlines were frozen using potentially different RTT estimates.
The existing 2 MiB byte limit, memory quotas, accepted frames, repairs and
deadlines remain unchanged. No clock, allocation or lock is added.

Unlike dividing the byte cap by lane count, this preserves a synchronized
sixteen-source, 44-child burst even when every source hashes to one lane.
[The release comparison](../../benches/tap-fresh-lifetime.json) runs production,
candidate, then production, retaining daemons through four thirty-second
rates. It uses eight workers/lanes, sixteen QinQ flows, inner MTU 1500,
500-entry TAP queues and active PMTU capped at 1452 UDP bytes. No local build,
kernel test or Git packing overlaps load.

| Build | Requested each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| Production before | 1G | 0.982 / 0.979 | 0.66 / 0.63 | 102.29 / 95.59 |
| Production before | 4G | 1.728 / 1.533 | 56.34 / 61.29 | 221.47 / 207.75 |
| Production before | 21G | 1.771 / 1.581 | 91.47 / 92.38 | 216.17 / 210.57 |
| Production before | unlimited | 1.693 / 1.543 | 97.06 / 97.20 | 217.96 / 203.57 |
| Candidate | 1G | 0.987 / 0.985 | 0.69 / 0.82 | 102.42 / 94.37 |
| Candidate | 4G | 1.762 / 1.694 | 55.69 / 57.40 | 211.30 / 200.00 |
| Candidate | 21G | 1.748 / 1.611 | 91.61 / 92.25 | 278.76 / 278.53 |
| Candidate | unlimited | 1.805 / 1.628 | 95.75 / 95.76 | 278.44 / 289.19 |
| Production after | 1G | 0.988 / 0.982 | 0.57 / 1.18 | 100.89 / 95.33 |
| Production after | 4G | 1.770 / 1.545 | 55.32 / 61.02 | 219.22 / 210.67 |
| Production after | 21G | 1.719 / 1.559 | 91.72 / 92.50 | 219.52 / 206.89 |
| Production after | unlimited | 1.746 / 1.569 | 96.93 / 97.14 | 214.18 / 205.13 |

At unlimited load, the candidate improves goodput by 3.4–6.6 / 3.8–5.5%
against the controls, but CPU rises 27.7–30.0 / 41.0–42.1%. Never-submitted
expiry rises to 3.24 / 4.76 million frames from 1.60–1.73 / 2.50–2.57 million.
The fixed 21G point also has sharply higher CPU and expiry, so differing
unlimited generator rates do not explain the cost. **The candidate is rejected.**

Receive admission pressure is zero at every candidate rate. The guard therefore
removes that measured symptom without resolving the throughput ceiling.
At unlimited load it checks 699390 / 801113 sources and rejects
526089 / 604760. Only 1291 / 752 checks lack a materialized fresh head.
Combined queue drops reach 851762 / 1081201 sources or control records,
including the guard rejections; those counters are not independent losses.

The candidate reads 1.03 / 1.28 million GSO sources, versus about
0.142 / 0.186 million in either unlimited control. TAP read calls rise from
about 75.7k / 88.7k to 294.4k / 359.3k. Expanded children rise much less:
7.90 / 8.96 million versus 6.14 / 6.60 million. These counters support
repeated read/reject work under excess load, rather than attributing the CPU
increase to the bounded head scan alone. At 4G, the candidate instead expands
fewer children, expires fewer unsent frames and improves reverse goodput at
lower CPU. Its useful operating range does not justify the overload cost.

All twelve points have zero socket overflow, inner UDP errors, corrupt or
duplicate application records, reordering and outer fragmentation. Candidate
unlimited TAP ingress drops are 1449091 / 954752 SKBs; total expiry is
3521287 / 5101791 frames. The JSON preserves each expiry class, queue category,
worker CPU and actual offered rate. Different counter units prevent an exact
loss sum. Neither original performance target nor a universal plateau is met.

Validation passes 355 ordinary release-musl tests, strict Clippy and formatting.
All 84 library kernel tests and the forwarding/restart allocation test pass on
Linux 6.8 and 7.0. Regressions cover the concentrated burst, threshold boundary,
partially submitted originals, independent lanes, repair-only work, consumed
batch prefixes and resumed admission after submission. The other two runtime
tests and full routed PMTU test were not repeated for this rejected candidate.

## Credit available at first send completion (November 8)

The [isolated diagnostic](../../benches/completion-opportunity.patch) samples one in
64 send completions that encounter an open issuance cycle. It checks pending
ordinary DATA requests before and after the unchanged completion accounting.
Only sampled completions take a fresh clock reading and scan the bounded
request array. No grant, feedback, packet ordering or deadline changes.

[Six release observations](../../benches/tap-completion-opportunity.json) use
thirty-second QinQ points, eight workers/lanes, sixteen 44-segment flows per
direction, inner MTU 1500, 500-entry TAP queues and active PMTU discovery capped
at 1452 outer UDP bytes. Daemons persist through paced and unlimited points.
No build, local kernel test or Git packing overlaps load.

| Build | Requested each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| Production before | 21G | 1.749 / 1.539 | 91.53 / 92.53 | 218.42 / 209.41 |
| Production before | unlimited | 1.741 / 1.596 | 96.98 / 97.04 | 214.35 / 205.60 |
| Instrumented | 21G | 1.788 / 1.521 | 91.39 / 92.68 | 219.22 / 211.73 |
| Instrumented | unlimited | 1.690 / 1.572 | 97.09 / 97.23 | 213.62 / 207.12 |
| Production after | 21G | 1.791 / 1.600 | 91.36 / 92.29 | 220.08 / 211.63 |
| Production after | unlimited | 1.757 / 1.589 | 96.94 / 97.11 | 219.75 / 209.71 |

The instrumented unlimited forward rate is 3.0–3.8% below the two controls.
This comparison does not rule out measurement overhead; it is not a throughput
improvement. Production remains far below both original performance targets.

| Sampled completion observation, L / R | 21G | Unlimited |
| --- | ---: | ---: |
| Samples | 1946 / 2028 | 1845 / 1981 |
| Mean valid pending DATA requests | 3.83 / 5.26 | 3.87 / 4.93 |
| Pacing deadline passed (%) | 35.10 / 35.26 | 35.12 / 29.58 |
| At least one request fits before reporting (%) | 4.06 / 3.75 | 4.28 / 5.20 |
| At least one request fits after reporting, hypothetically (%) | 6.58 / 4.98 | 6.72 / 5.96 |
| Mean remaining window before reporting (bytes) | 5688 / 4167 | 5636 / 5138 |

A fit requires the first packet to meet current pacing, sampling-slot,
window and quantum limits. Differing-MTU requests are excluded: 2573 such
request observations occur on the right at 21G, none in the other three
cases. These are completion-event samples including drain, not time-weighted
occupancy. They neither invoke the next controller transition nor predict a
full grant.

The small pre-report opportunity does not support a large gain from simply
serving queued requests before first-completion closure. Post-report credit
cannot be reused blindly: completion has already closed issuance, and ordered
sample installation and aggregate burst accounting still apply. The diagnostic
remains outside production.

At instrumented unlimited load, L/R counters record 22779 / 6896 admission
pressure events, 2286 / 36300 queue drops, and 2117045 / 2904045 expired
frames. Never-submitted expiry accounts for 1732058 / 2490582 of those frames.
TAP ingress drops are 3252762 / 3128752 SKBs; units differ and cannot be summed
into an exact loss total. All six points have zero socket overflow, inner UDP
errors, corruption, duplicates and outer fragmentation. The closing production
21G point reports seventeen reordered frames forward; its cause is unverified.

The patch passes 356 ordinary release-musl tests, strict Clippy and formatting.
Focused regressions cover full, partial and unused completions, returned credit,
pacing, stale generations, MTU differences and exclusion of every probe kind.
Kernel tests were not repeated for this observational candidate.

## Address-replacement test deadline (November 8)

The existing cancellation regression now proves that local cancellation does
not revoke a responder's pending pair. A new HELLO at t=12 remains ignored
through t=20; after the old attempt expires at t=21, the replacement completes
and both endpoints install the same new pair. The active connection survives
throughout. This follows section 5.2's ten-second pending lifetime and
one-second retry interval.

The runtime fixture's two five-second generation waits were shorter than that
valid sequence. They now allow twelve seconds for old-attempt expiry, a retry
and scheduling. Production timing is unchanged, and the separate two-second
post-migration frame-delivery checks remain intact. All 31 handshake tests and
the forwarding/restart allocation test pass on Linux 6.8 and 7.0.

This fixes an invalid fixture deadline. The earlier intermittent generation
timeout did not capture pending state, so it is not attributed to this sequence.
It also does not explain the separately recorded post-generation delivery failure.

## TCP output coalescing from the November 6 review (November 8)

Compatible TCP frames now share a bounded TSO write using borrowed reassembly
payloads. No payload copy, allocation, lock, waiting period or larger queue is
added. Sequence numbers, ACK/window/options, VLAN stacks and checksums are
checked before grouping; PSH closes the group. IPv4 options and supported IPv6
extensions remain byte-exact after kernel segmentation. Unsupported frames
retain single writes. UDP and TCP capability fallbacks are independent.

The [matched release observations](../../benches/tap-tcp-output.json) compare the
input-offload build with input plus output offloads. They use the same twenty-second
QinQ setup as the input comparison: inner MTU 1500, eight workers/lanes, 500-entry
TAP queues, a 1452-byte outer UDP cap with active discovery, and concurrent
iperf3 forward/reverse TCP connections. Application writes are 64 KiB.
Each point starts fresh daemons; the baseline runs before and after the
candidate. No build, local kernel test or Git packing overlaps load.

| Build | Streams each way | Delivered Gbit/s L→R / R→L | CPU % L / R | TCP retransmissions L→R / R→L |
| --- | --- | --- | --- | --- |
| before | 1 | 1.619 / 1.483 | 286.76 / 342.14 | 874 / 2442 |
| before | 4 | 1.313 / 1.068 | 303.12 / 281.67 | 4833 / 4129 |
| before | 16 | 0.845 / 0.886 | 262.11 / 262.36 | 12447 / 12662 |
| candidate | 1 | 2.014 / 2.264 | 276.14 / 281.70 | 2326 / 1357 |
| candidate | 4 | 1.847 / 1.922 | 303.02 / 282.80 | 6089 / 6389 |
| candidate | 16 | 1.372 / 1.198 | 253.71 / 247.48 | 12681 / 11503 |
| after | 1 | 1.595 / 1.389 | 266.72 / 327.53 | 3103 / 2331 |
| after | 4 | 1.250 / 1.077 | 300.05 / 276.23 | 5009 / 3589 |
| after | 16 | 0.831 / 0.881 | 258.22 / 258.02 | 14677 / 13696 |

Against the better control in each direction, delivery improves by
24.4 / 52.7% with one stream, 40.7 / 78.5% with four, and 62.4 / 35.2%
with sixteen. At one stream, TAP writes fall from 3.81 / 3.99 million in
the opening control to 0.626 / 0.627 million while delivering more bytes.
The candidate combines 3.88 / 3.45 million TCP frames into
312,686 / 286,407 writes, averaging 12.42 / 12.06 frames per group.
The two iperf receiver CPU totals fall from 50.78 / 47.76% to 13.88 / 13.95%;
the busiest candidate daemon thread uses 80.65% of one core.

All nine points have zero admission pressure, socket overflow, TAP ingress
drops, TAP errors, inner TCP checksum/errors and outer IPv6 fragmentation.
The candidate also reports zero TSO fallbacks. Expiry still loses retained
frames: the one-stream candidate expires 2029 / 953 frames, including
1742 / 675 never submitted and 22 / 30 incomplete receive frames.
At sixteen streams it expires 13,974 / 11,124 frames and reports 94 / 406
queue drops, all attributed to ACK buffering. The JSON retains each expiry
class, worker counters and process/thread CPU. TCP retransmissions are not
an exact frame-loss ratio.

The gain verifies that per-frame TAP delivery was a material TCP cost.
It does not establish a CPU ceiling: sixteen-stream delivery is still below
single-stream delivery, and the local 20G and routed 5G gates remain unmet.
This is one observation per build/stream count with no injected delay or loss.
TCP's adaptive sending rate does not test the unlimited UDP overload plateau.

Validation passes 354 ordinary release-musl tests, strict Clippy, formatting
and Rust 1.89 checks. All 81 library kernel tests and three runtime tests
pass on Linux 6.8 and 7.0. Byte comparisons cover IPv4/IPv6, VLAN stacks,
options/extensions, zero checksums, sequence/ID wrap, short tails and control
flags. Backpressure and independent capability fallback are tested. A subsequent
allocator exercise delivers 512 TCP segments through input and output
offloads with zero hot allocations/deallocations on both kernels. One Linux
6.8 run then times out in the existing five-second migration-generation wait;
a repeat passes. That failure remains unattributed and separate from the
TCP delivery checks.

The same JSON includes UDP controls to check the shared coalescing path:

| Run | Requested each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| 20s before | 4G | 1.564 / 1.571 | 60.30 / 60.18 | 215.06 / 207.09 |
| 20s before | unlimited | 1.740 / 1.559 | 96.82 / 96.87 | 203.57 / 204.21 |
| 20s candidate | 4G | 1.615 / 1.621 | 58.98 / 58.94 | 214.32 / 207.04 |
| 20s candidate | unlimited | 1.648 / 1.535 | 97.13 / 96.89 | 203.47 / 199.60 |
| 20s after | 4G | 1.652 / 1.604 | 58.13 / 59.36 | 217.88 / 208.96 |
| 20s after | unlimited | 1.719 / 1.585 | 96.87 / 97.04 | 216.40 / 206.54 |
| 30s before | 21G | 1.780 / 1.441 | 91.26 / 92.92 | 216.41 / 211.96 |
| 30s before | unlimited | 1.738 / 1.579 | 97.17 / 97.05 | 216.17 / 207.92 |
| 30s candidate | 21G | 1.631 / 1.620 | 92.15 / 92.19 | 216.17 / 209.34 |
| 30s candidate | unlimited | 1.759 / 1.572 | 96.91 / 96.91 | 217.06 / 209.11 |
| 30s after | 21G | 1.718 / 1.504 | 91.70 / 92.72 | 215.14 / 208.68 |
| 30s after | unlimited | 1.742 / 1.592 | 96.84 / 96.88 | 215.73 / 207.78 |

The first candidate unlimited point trails both controls; the thirty-second
repeat does not reproduce that forward decline. The 21G candidate is slower
forward and faster in reverse than both controls. These observations establish
neither a consistent UDP gain nor a general plateau. All twelve UDP points
have zero corruption, duplicate delivery, reordering, socket overflow,
inner UDP errors and outer fragmentation. The thirty-second unlimited candidate
reports admission pressure 18,679 / 5,335, queue drops 2344 / 36,235,
and expiry 1,961,244 / 2,913,519. TAP ingress drops are
3,188,470 / 2,779,936 source SKBs. The differing units must not be summed
into a frame-loss count. High loss and low utilization remain open problems.

The review's proposed shared receive pool remains an experiment to evaluate,
not an established fix for this ceiling. The existing 64 lane tables belong
to the entire session: 4096 frame slots in total. Sharing within a worker
would redistribute those slots and change capacity under uneven lane placement.
The current 64-record and 64-KiB receive budgets also limit normally split
MTU-1500 traffic to about 32 completions per turn; a pool change alone cannot
produce the review's predicted 44-frame writes. Keep admission, drain cadence
and turn-budget changes separate when measuring them.

## TCP input offload from the November 6 review (November 8)

TCPv4/v6 super-frames now use the existing bounded gather path. The reader
hands off one source; its owner borrows payload and rewrites each segment's
header. TCP options and routing checksum seeds are preserved, sequence numbers
wrap correctly, FIN/PSH appear only on the final segment, and CWR only on the
first. Longer headers use the existing slab fallback. Source deadlines,
per-turn budgets, lane selection, admission and recovery accounting stay
unchanged. Older kernels without USO retain TCP and checksum offloads.

The [matched release TCP observations](../../benches/tap-tcp-input.json) use QinQ,
inner MTU 1500, eight workers/lanes, twenty seconds per point, and concurrent
forward/reverse iperf3 connections. Each point starts fresh daemons. Application
writes are 64 KiB; TCP chooses its segment sizes and sending rate.
Outer discovery remains active with a 1452-byte UDP cap. The CPU is Xeon Gold
6138; the local kernel is Linux 6.8.0-149-generic and iperf3 is 3.20.

| Build | Streams each way | Delivered Gbit/s L→R / R→L | CPU % L / R | TCP retransmissions L→R / R→L |
| --- | --- | --- | --- | --- |
| before | 1 | 1.152 / 1.278 | 253.03 / 293.20 | 3849 / 3374 |
| before | 4 | 1.092 / 0.870 | 291.37 / 271.79 | 4327 / 4180 |
| before | 16 | 0.727 / 0.803 | 257.90 / 261.02 | 11565 / 11647 |
| candidate | 1 | 1.585 / 1.385 | 267.16 / 326.98 | 6458 / 3961 |
| candidate | 4 | 1.294 / 1.098 | 301.04 / 277.11 | 4134 / 6084 |
| candidate | 16 | 0.801 / 0.917 | 258.56 / 258.56 | 11070 / 10230 |
| after | 1 | 1.196 / 1.351 | 263.08 / 305.30 | 3620 / 2737 |
| after | 4 | 1.052 / 0.971 | 291.53 / 275.57 | 7308 / 6248 |
| after | 16 | 0.733 / 0.822 | 260.27 / 263.83 | 11140 / 13450 |

The candidate exceeds both controls in all six direction/stream-count
comparisons. Against the better control in each direction, gains are
32.5 / 2.5% with one stream, 18.5 / 13.1% with four, and 9.2 / 11.6% with
sixteen. These are single observations, not repeatability or acceptance
results. One-stream ring completions fall from 3.07 / 3.10 million in the
opening control to 1.19 / 1.26 million despite higher delivery. The candidate
expands 2.74 / 2.39 million children from 67,138 / 60,564 TCP source reads.
Read syscalls do not fall consistently: ACK traffic, placement and bounded
read turns still matter. TCP output remains one TAP write per frame.

| Build / streams | Worker queue drops L / R | Expired frames L / R | TAP ingress drops L / R |
| --- | --- | --- | --- |
| before / 1 | 977 / 11 | 4326 / 4712 | 0 / 209 |
| before / 4 | 512 / 801 | 6711 / 6150 | 0 / 0 |
| before / 16 | 227 / 1863 | 23501 / 15309 | 0 / 0 |
| candidate / 1 | 597 / 288 | 3773 / 3550 | 48 / 0 |
| candidate / 4 | 390 / 799 | 4426 / 6830 | 0 / 0 |
| candidate / 16 | 168 / 1201 | 22617 / 12073 | 0 / 0 |
| after / 1 | 1162 / 104 | 3053 / 3543 | 160 / 0 |
| after / 4 | 427 / 951 | 10920 / 7718 | 0 / 0 |
| after / 16 | 197 / 1916 | 21283 / 17372 | 0 / 0 |

All nine points have zero reassembly admission pressure, outer socket
overflow, TCP input/checksum errors, TAP errors and outer fragments.
The outer sockets have 425984-byte receive buffers. TCP retransmissions are
not an exact packet-loss ratio; these counters use different units and cannot
be added into one. No injected delay or loss was used.

The release checks include byte-exact comparison with Linux segmentation on
6.8 and 7.0: IPv4/IPv6, VLAN/QinQ, TCP options, short final segments, sequence
and IPv4-ID wrap, ECN flags, and a deliberately zero TCP checksum. Pure tests
also cover long IPv4 options, IPv6 routing/destination headers, malformed
metadata and truncation. The worker handoff regression covers 44-child and
10000-child TCP sources, bounded turns, borrowed lifetime and quota cleanup.
Both kernels pass the 81 kernel tests and three runtime tests; the latter
retain recovery, restart and allocation assertions. Ordinary release tests,
strict Clippy, formatting and Rust 1.89 all-target musl checks pass.
No builds, kernel tests or Git packing
overlapped the load measurements.

A separate UDP A/B/A uses the same binaries and sixteen QinQ flows each way,
with 44-segment sends and the same twenty-second duration:

| Build | Requested Gbit/s each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| before | 4 | 1.738 / 1.512 | 55.17 / 61.01 | 208.42 / 202.97 |
| before | Unlimited | 1.779 / 1.549 | 96.93 / 96.89 | 208.47 / 202.63 |
| candidate | 4 | 1.789 / 1.520 | 54.54 / 61.43 | 216.36 / 209.67 |
| candidate | Unlimited | 1.740 / 1.581 | 96.94 / 96.97 | 216.20 / 207.68 |
| after | 4 | 1.774 / 1.463 | 55.00 / 62.91 | 219.73 / 212.74 |
| after | Unlimited | 1.685 / 1.562 | 97.04 / 97.06 | 212.98 / 204.46 |

The candidate's unlimited forward result lies between the controls; reverse
delivery exceeds both slightly. This establishes no consistent throughput
regression in this comparison. It does not establish a UDP gain or fix
admission pressure and expiry. Candidate unlimited pressure is 16,006 / 3,919;
expiry is 1.34 / 1.93 million frames. All six UDP points report zero invalid,
duplicate, reordered, too-old or wrong-run records, socket overflow and outer
fragments. Full counter and per-worker CPU data are in the same JSON.

TCP coalescing, low sender utilization, strict-flow placement costs and the
original throughput gates remain open. More streams still reduce goodput
on this recovery build. This change does not establish an overload plateau
or the real lossy-path target.

## Larger retention quota worsens overload (November 8)

The review's proposed frame-limit increase does not fix the current bottleneck.
A [12288-credit candidate](../../benches/retention-12k.patch) raises the eight-owner
quota from 1024 to 1536. The 2 MiB fresh-work cap, source buffers, byte limits,
deadlines and receive limits stay unchanged. It passes 349 ordinary release
tests, strict Clippy, and 81 kernel plus three runtime tests on Linux 6.8 and
7.0. A 16384-credit predecessor fails the existing default-memory regression:
the normal eight-worker fixture needs 274,655,641 bytes, exceeding 256 MiB.

[Matched release observations](../../benches/tap-retention-12k.json) use the existing
twenty-second QinQ workload with sixteen flows each way and active PMTU
discovery capped at 1500 outer bytes. CPU percentages are per daemon; 100%
is one core.

| Build | Requested Gbit/s each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| before | 1 | 0.990 / 0.982 | 0.07 / 0.93 | 101.14 / 95.00 |
| before | 4 | 1.774 / 1.528 | 55.01 / 61.27 | 212.83 / 208.07 |
| before | 21 | 1.774 / 1.574 | 91.40 / 92.34 | 214.27 / 207.88 |
| before | Unlimited | 1.720 / 1.558 | 96.98 / 97.09 | 211.52 / 205.39 |
| candidate | 1 | 0.981 / 0.981 | 0.93 / 0.97 | 99.90 / 96.63 |
| candidate | 4 | 1.761 / 1.670 | 55.57 / 57.85 | 244.90 / 222.50 |
| candidate | 21 | 1.185 / 1.299 | 94.30 / 93.74 | 311.50 / 319.43 |
| candidate | Unlimited | 1.200 / 1.264 | 96.99 / 96.38 | 314.47 / 341.98 |
| after | 1 | 0.981 / 0.982 | 0.99 / 0.89 | 106.59 / 98.76 |
| after | 4 | 1.661 / 1.506 | 57.46 / 61.33 | 210.51 / 203.87 |
| after | 21 | 1.745 / 1.574 | 91.56 / 92.40 | 218.09 / 208.47 |
| after | Unlimited | 1.726 / 1.536 | 96.99 / 97.26 | 212.90 / 205.34 |

The candidate falls 31.9 / 24.3% from its 4G point to unlimited, while CPU
rises above three cores per daemon. Unlimited expiry grows to 6.78 / 8.16
million frames, versus 1.36 / 1.95 million in the opening control and
1.36 / 1.98 million in the closing control. Most are never submitted:
5.99 / 7.26 million candidate frames expire unsent. Admission pressure rises
to 34,606 / 61,234, and fresh-backlog rejections reach 681,839 / 836,237.
The fixed 21G point also regresses, so different unlimited generator rates
do not explain the result. Resident memory grows by 17.5 / 18.1 MiB.

All twelve observations have zero inner corruption, duplicates, reordering,
wrong-run or too-old records, socket overflow, inner UDP receive errors,
outer UDP errors and outer fragments. Counter units remain distinct; source
drops cannot be summed with expired child frames as a loss total.

Production retains 8192 credits. More capacity admits more work that expires;
it does not relieve the measured scheduling failure. The review's full-deadline
retention estimate is a stress bound: normally ACKed data can be released
earlier. Loaded-RTT and lossy-path measurements must guide any later increase.

## TAP gating mostly reflects exhausted retention credits (November 8)

A [temporary diagnostic](../../benches/tap-input-gate.patch) observes registered TAPs
once per worker/session turn, reusing the existing clock value. It records
pending-input gates, spare physical credits, blocked expansion, sampled
durations and successful read-readiness changes. The original scheduling,
deadlines, quotas and 2 MiB fresh-work cap remain unchanged. The
[release-musl A/B/A observations](../../benches/tap-input-gate.json) use eight lanes
and the same QinQ workload:

| Build | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| before | 4 Gbit/s | 1.770 / 1.594 | 55.07 / 59.57 | 217.54 / 210.31 |
| before | Unlimited | 1.739 / 1.576 | 96.98 / 97.11 | 213.88 / 208.13 |
| candidate | 4 Gbit/s | 1.713 / 1.545 | 56.55 / 61.02 | 217.79 / 210.90 |
| candidate | Unlimited | 1.740 / 1.526 | 96.94 / 96.94 | 216.79 / 206.44 |
| after | 4 Gbit/s | 1.726 / 1.459 | 56.24 / 63.03 | 215.16 / 228.89 |
| after | Unlimited | 1.692 / 1.564 | 96.96 / 97.02 | 216.20 / 205.75 |

Worker 3 reads essentially all GSO input on each endpoint. At unlimited load,
its pending-input gate lasts 17.00 / 17.06 seconds of the 21.84-second counter
interval; expansion is blocked for 15.65 / 15.93 seconds. Only 1.32 / 1.11
seconds have spare physical read credits. The reader disables read interest
for pending input 20,280 / 21,693 times and for credit-only pressure
1,056 / 1,152 times. These durations are sampled states, include scheduling
delays, and cannot be added together: spare-credit and stalled intervals are
independent subsets of gated time.

Source inspection narrows the cause further. Compact QinQ GSO children borrow
payload and need neither a new slab nor copy-byte credit. Expansion stops only
when session frame credit or view slots run out. In this single-session setup,
each worker has 1024 credits and 1024 view slots; live views, retained sources,
slabs and outstanding reader reservations all consume session credits. A pending
owned source therefore exhausts session credit before all view slots can be
occupied. This deduction follows from the source's accounting invariant;
the diagnostic did not separately count those two failure reasons.

Simply allowing another read while the logical gate is closed cannot address
most of the measured interval under unchanged physical credits. A bounded
retention-quota increase is worth testing with the fresh-work cap kept intact:
the current 1024-credit quota can bind before 2 MiB of fresh frame data.
The subsequent 12288-credit experiment above rejects this hypothesis for the
current workload: throughput falls and expiry rises. No larger bound is adopted.

The diagnostic passes 349 ordinary release tests, strict Clippy/formatting,
82 Linux 6.8 kernel tests and all three unchanged runtime tests, including
allocation assertions. All six load points report zero invalid, duplicate,
wrong-run or too-old inner datagrams, reordering, socket overflow, inner UDP
errors and outer fragments. Instrumented reverse unlimited goodput is below
both controls; the added observation cost is a possible contributor.
No production gate or quota change is included.

## Bounding fresh work preserves single-lane overload delivery (November 8)

The selected change bounds fresh logical bytes at 2 MiB per TX lane. It
counts unexpanded GSO children with their repeated headers, then transfers
that charge to materialized original ranges. Successful original submissions
and unsent cleanup release exact bytes; repairs and ACK retirement do not
change the balance. Excess sources are rejected before ownership exchange.
One larger legal source requires an empty balance. Physical storage, deadlines,
receive admission and shared congestion accounting are unchanged.

The earlier 128 KiB candidate rejected most of a legitimate synchronized
sixteen-flow burst. Its 44-child QinQ sources represent 1,071,488 logical bytes
per burst. The new bound admits that burst and rejects excess without enlarging
any payload buffer. Seven kernel regressions cover this shape, ordinary and
oversized sources, partial expansion, successful submission, repairs, foreign
credits, cleanup and generation replacement.

The twenty-second single-lane sequence uses ordinary release-musl builds,
eight workers/TAP queues, 1522-byte double-tagged frames, sixteen simultaneous
flows each way and the unchanged 1452-byte outer UDP cap with active discovery.
[Raw observations](../../benches/tap-fresh-admission.json) include offered load,
generator/receiver CPU, daemon/thread CPU, expiry classes and kernel counters.

| Build | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| single lane before | 1 Gbit/s | 0.990 / 0.991 | 0.09 / 0.05 | 69.91 / 69.96 |
| single lane before | 4 Gbit/s | 1.896 / 1.890 | 51.98 / 52.12 | 150.12 / 146.50 |
| single lane before | Unlimited | 0.515 / 0.454 | 98.52 / 98.63 | 198.07 / 202.43 |
| single lane candidate | 1 Gbit/s | 0.990 / 0.989 | 0.18 / 0.21 | 69.23 / 68.88 |
| single lane candidate | 4 Gbit/s | 1.893 / 1.894 | 52.25 / 52.21 | 148.19 / 146.75 |
| single lane candidate | Unlimited | 1.887 / 1.851 | 94.59 / 94.30 | 246.50 / 238.32 |
| single lane after | 1 Gbit/s | 0.960 / 0.962 | 1.58 / 1.50 | 68.77 / 68.67 |
| single lane after | 4 Gbit/s | 1.975 / 1.965 | 50.17 / 50.41 | 148.46 / 147.18 |
| single lane after | Unlimited | 0.488 / 0.446 | 98.57 / 98.67 | 195.29 / 202.23 |

The selected build falls only 0.3 / 2.3% from its 4 Gbit/s point to unlimited,
versus roughly 73–77% in the controls. It has zero receive admission pressure
at every rate. Unlimited `tx_backlog_drops` are 555,188 / 530,945, within
1,284,966 / 1,191,303 total queue drops; these count sources, not frames.
Expiry falls to 5,620 / 17,504: 3,820 / 15,565 unsent, 33 / 111 partially
submitted, 1,656 / 1,795 fully submitted, and 111 / 33 incomplete received
frames. A fully submitted expiry is not proof of lost inner traffic.
Excess offered load is still dropped; preserving goodput does not make the
94% unlimited missing fraction acceptable at the requested capacity.

A separate [instrumented build](../../benches/fresh-admission-timing.patch) confirms
the expected deadline effect. Under unlimited load, 91.34 / 91.34% of final
original submissions retain more than 10 ms before expiry; only 0.042 / 0.063%
have at most 250 µs. The earlier timing baseline had 58.87 / 50.63% in that
last category. Instrumented goodput is 1.920 / 1.885 Gbit/s with zero admission
pressure. These are separate diagnostic sequences, not matched per-frame
latency records; ACK staging samples still exclude kernel receive backlog.

All ordinary twenty-second admission observations have zero invalid,
duplicate, wrong-run or too-old inner datagrams, outer overflow/UDP errors,
inner UDP errors and outer fragments. Candidate reordering is zero;
control reordering reaches 0.00393%. The source passes 349 ordinary release
tests, strict all-target Clippy and formatting, plus 81 kernel tests and all
three unchanged runtime tests on Linux 6.8 and 7.0, including allocation
assertions. The timing variant passes 350 ordinary tests and 81 Linux 6.8
kernel tests. No production timing instrumentation is added.

### Sixty-second confirmation

A second single-lane **baseline, candidate, baseline** sequence repeats the
4 Gbit/s and unlimited points for sixty seconds each:

| Build | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| before | 4 Gbit/s | 1.943 / 1.922 | 51.17 / 51.72 | 149.13 / 148.10 |
| before | Unlimited | 0.499 / 0.483 | 98.54 / 98.53 | 199.87 / 201.41 |
| candidate | 4 Gbit/s | 1.924 / 1.902 | 51.71 / 52.27 | 149.92 / 148.69 |
| candidate | Unlimited | 1.868 / 1.872 | 94.60 / 94.22 | 244.38 / 238.43 |
| after | 4 Gbit/s | 1.909 / 1.909 | 52.09 / 52.08 | 148.75 / 149.04 |
| after | Unlimited | 0.510 / 0.370 | 98.51 / 98.91 | 195.01 / 205.60 |

The candidate declines 2.9 / 1.6% from its paced point; controls decline about
73–81%. Its unlimited admission pressure is zero, versus 572,114 / 617,086
and 579,262 / 610,416 in the controls. All six points have zero corruption,
duplicate delivery, socket overflow, inner UDP errors and outer fragmentation;
candidate reordering is zero. These sustained observations support landing
the admission fix. They still do not prove a universal plateau.

### Eight-lane ceiling and two smaller candidates

The eight-lane sequence is **baseline, fresh admission, read8, retirement,
baseline**. The candidates share those controls; these are not three adjacent
A/B/A runs. All four offered rates are in the JSON. Unlimited results:

| Build | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R | Recovery reports L / R |
| --- | --- | --- | --- | --- |
| eight lane before | 1.720 / 1.600 | 97.01 / 97.00 | 219.14 / 207.54 | 215,786 / 220,452 |
| eight lane fresh admission | 1.773 / 1.549 | 96.91 / 97.19 | 216.66 / 207.64 | 218,572 / 219,750 |
| eight lane read8 | 1.767 / 1.635 | 97.14 / 97.04 | 220.67 / 208.63 | 219,845 / 221,617 |
| eight lane retirement | 1.747 / 1.606 | 96.98 / 96.75 | 204.36 / 199.21 | 126,275 / 128,507 |
| eight lane after | 1.782 / 1.560 | 96.77 / 96.87 | 208.08 / 204.07 | 213,887 / 217,192 |

Fresh admission barely binds with eight lanes: only 7 / 14 source rejections
at unlimited load. Admission pressure remains 16,204 / 2,904; it does not fix
this separate ceiling. The measured rates overlap the controls closely,
including a reverse result below both controls.

The [read8 experiment](../../benches/gso-read8.patch) increases recognized-GSO read
batches from four sources to eight, retaining local-input and expansion
budgets. Its gains are modest and need repetition. The
[sample-free retirement experiment](../../benches/sample-free-retirement.patch)
omits owner reports with no sampler handles while preserving per-number
retirement budgets, pinned histories, quiescence and continuation across
more than 64 lanes. It reduces report traffic and CPU, with no substantial
goodput gain. Neither experiment is enabled in production.

Both isolated sources pass 349 ordinary release tests and strict Clippy;
read8 passes 74 kernel tests, retirement 76, and each passes all three
unchanged runtime tests on Linux 6.8 and 7.0. The retirement 1 Gbit/s point
lacks a complete right pre-load worker snapshot, so its right daemon counter
deltas are recorded as unavailable. Its goodput, CPU and namespace counters
remain usable. The harness now waits, with a finite timeout, for a complete
worker printout before copying counters.

These results isolate excessive fresh work as one single-lane collapse
mechanism. They do not establish the theoretical CPU ceiling, a universal
plateau, or either original throughput target. Eight-lane scheduling,
local-input gates and retained recovery work remain under investigation.

## Fresh-backlog admission helps overload but rejects legitimate bursts (November 8)

Two isolated candidates address different parts of the single-lane collapse.
Priority abandonment lets an advisory for a partially submitted original
replace metadata for a fully submitted frame when the fixed pool is full.
It retains the existing coalescing, deadlines and retry limits.
The [incremental patch](../../benches/source-abandon-priority.patch) follows the
three abandonment patches below.

A separate [128 KiB admission candidate](../../benches/fresh-admission-128k.patch)
bounds fresh logical bytes per lane, including unexpanded GSO children and
their repeated headers. Successful original submissions release that budget;
repairs do not consume it. One oversized legal source is permitted only when
the lane is empty. Physical quotas, deadlines and grant accounting are unchanged.
The new `tx_backlog_drops` counter is a subset of source queue drops.

The twenty-second release-musl sequence is **baseline, priority abandonment,
128 KiB admission, baseline**. Both candidates share these controls; these
are not two separate adjacent A/B/A comparisons. There is one TX lane, with
eight workers and TAP queues. [All sixteen observations](../../benches/tap-admission-priority.json)
include the 21 Gbit/s points, binary identities, actual offered load and counters.

| Build | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| Baseline before | 1 Gbit/s | 0.981 / 0.981 | 1.01 / 1.02 | 68.43 / 67.79 |
| Baseline before | 4 Gbit/s | 1.935 / 1.873 | 51.19 / 52.75 | 148.81 / 147.22 |
| Baseline before | Unlimited | 0.465 / 0.427 | 98.64 / 98.75 | 197.37 / 199.11 |
| Priority abandonment | 1 Gbit/s | 0.982 / 0.991 | 0.94 / 0.01 | 70.05 / 70.15 |
| Priority abandonment | 4 Gbit/s | 1.882 / 1.838 | 52.52 / 53.64 | 146.06 / 148.93 |
| Priority abandonment | Unlimited | 1.666 / 1.524 | 94.98 / 95.48 | 237.51 / 232.46 |
| 128 KiB admission | 1 Gbit/s | 0.174 / 0.132 | 82.50 / 86.65 | 16.06 / 15.22 |
| 128 KiB admission | 4 Gbit/s | 0.693 / 0.562 | 82.52 / 85.83 | 56.14 / 54.66 |
| 128 KiB admission | Unlimited | 1.981 / 1.922 | 94.11 / 93.90 | 245.02 / 235.25 |
| Baseline after | 1 Gbit/s | 0.982 / 0.981 | 0.96 / 0.97 | 68.62 / 69.61 |
| Baseline after | 4 Gbit/s | 1.991 / 1.931 | 49.75 / 51.25 | 147.32 / 147.92 |
| Baseline after | Unlimited | 0.520 / 0.496 | 98.47 / 98.46 | 198.17 / 200.99 |

Priority abandonment has zero admission pressure and zero incomplete receive
expiry at every point. Unlimited delivery still falls 11.5 / 17.1% from its
4 Gbit/s point, while daemon CPU rises above both controls. Unlimited source
partial expiries are 31,509 / 34,448; metadata evictions are 24,801 / 26,456.
The sender transmits 356,740 / 365,753 advisory records in 5,919 / 6,049
datagrams, and drops 1,192,901 / 1,096,416 advisory entries. The remaining
decline therefore cannot be attributed to measured receive admission pressure.
Eight-lane performance of this candidate remains unmeasured.

The 128 KiB cap also has zero admission pressure throughout, with only
168 / 563 total expiries at unlimited load. Its unlimited goodput stays close
to its 21 Gbit/s result, 1.943 / 1.958. But the cap rejects legitimate
low-rate bursts: the generator sends sixteen synchronized sources of 44
datagrams, about 1 MiB per burst, roughly every 8.3 ms at the 1 Gbit/s point.
The cap cannot retain even two complete sources. A handoff drain can process
many source events before sender service, so this is a verified burst-admission
failure, not insufficient average bandwidth. At that point, all
31,837 / 33,440 worker queue drops come from the new backlog check.
**The 128 KiB candidate is rejected.** A replacement must retain ordinary
bursts while bounding overload work; the measured workload does not establish
a universally suitable fixed byte cap.

All sixteen points have zero outer socket overflow, corruption, duplicates
and outer fragmentation. The admission candidate has one left-side inner UDP
receive error at 21 Gbit/s; all other inner-error counts are zero.
Both candidates have zero reordering; baseline reordering reaches 0.00894%.
Counter units differ: source drops, frame expiries and advisory drops must
not be summed into a frame-loss total.

Priority abandonment passes 351 ordinary release tests, strict Clippy,
formatting, 90 kernel tests on Linux 6.8 and 7.0, and the three original
runtime tests. Fresh admission passes 349 ordinary tests, strict Clippy,
formatting, and all 80 kernel plus three original runtime tests on both
kernels, including unchanged allocation assertions. These correctness results
do not override the measured low-rate regression. Neither candidate is
production code, and neither proves the requested performance targets.

## Deferring recovery initialization leaves the collapse intact (November 8)

A small isolated candidate makes recovery-slot reset constant work. Instead
of clearing the new frame's coverage words on admission, it initializes each
original byte range when successfully submitted. Readers already exclude
bytes beyond the contiguous submission cursor. Recycled slots, partial-word
boundaries, mixed repair generations and continued original submissions have
targeted tests. Unsent frames avoid the coverage clear; this alone does not
establish a transport speedup.

Two twenty-second release-musl A/B/A sequences repeat the same QinQ workload,
with eight TX lanes and then one. Both retain eight workers/TAP queues.
[All 24 observations](../../benches/tap-lazy-coverage.json) include the 1 and
21 Gbit/s points omitted here. The [patch](../../benches/lazy-coverage.patch)
applies to the ordinary baseline, without abandonment or timing instrumentation.

| TX lanes | Build | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- | --- |
| 8 | Baseline before | 4 Gbit/s | 1.647 / 1.521 | 58.06 / 61.36 | 209.07 / 199.41 |
| 8 | Baseline before | Unlimited | 1.727 / 1.562 | 96.86 / 96.95 | 216.11 / 203.32 |
| 8 | Lazy coverage | 4 Gbit/s | 1.770 / 1.535 | 55.12 / 61.11 | 211.35 / 203.62 |
| 8 | Lazy coverage | Unlimited | 1.744 / 1.571 | 96.97 / 97.01 | 206.35 / 199.80 |
| 8 | Baseline after | 4 Gbit/s | 1.700 / 1.556 | 56.89 / 60.58 | 216.36 / 204.51 |
| 8 | Baseline after | Unlimited | 1.701 / 1.570 | 97.24 / 97.12 | 204.96 / 200.35 |
| 1 | Baseline before | 4 Gbit/s | 1.944 / 1.862 | 50.89 / 53.00 | 146.65 / 147.10 |
| 1 | Baseline before | Unlimited | 0.497 / 0.423 | 98.51 / 98.68 | 196.09 / 201.14 |
| 1 | Lazy coverage | 4 Gbit/s | 1.899 / 1.923 | 52.01 / 51.42 | 148.69 / 145.22 |
| 1 | Lazy coverage | Unlimited | 0.548 / 0.439 | 98.40 / 98.74 | 196.23 / 201.93 |
| 1 | Baseline after | 4 Gbit/s | 1.985 / 1.907 | 49.89 / 51.84 | 147.69 / 148.09 |
| 1 | Baseline after | Unlimited | 0.490 / 0.518 | 98.54 / 98.39 | 200.10 / 195.74 |

Eight-lane unlimited goodput is slightly above both baseline repeats. Left
CPU lies between them; right CPU is 0.3–1.7% lower. Single-lane unlimited forward delivery improves,
but reverse delivery remains within baseline variation and the candidate
still falls 71.1 / 77.1% from its 4 Gbit/s point. These runs establish neither
a broad throughput gain nor a stable overload plateau.

Candidate eight-lane unlimited admission pressure is 9,737 / 1,697;
worker queue drops are 1,927 / 24,260; total frame expiries are
1,317,904 / 1,955,243. With one lane, pressure is 196,830 / 200,756,
queue drops 1,216,280 / 1,233,537, and expiries 4,729,188 / 4,875,499.
These counters have different units and cannot be summed into frame loss.

Every point has zero outer socket overflow, corruption, duplicates and outer
fragmentation. The single-lane candidate has three left-side inner UDP errors
at 21 Gbit/s; all other inner-error counts are zero. Eight-lane reordering
is zero. Single-lane reordering reaches 0.00868% across controls; the candidate
reorders 0.00228 / 0.00658% at 21 Gbit/s and 0.00213 / 0.00465% unlimited.

The candidate passes 350 ordinary release tests, strict Clippy, formatting
and all 74 library kernel tests on Linux 7. The original runtime suite
**fails one of three tests** at the unchanged two-second delivery wait after
address migration, `tests/linux_runtime.rs:637`. That phase has failed in
earlier baseline runs, so attribution to this candidate remains unresolved.
Failure artifacts and exact binary identities are retained. Production stays
unchanged; the next diagnostic captures public runtime state only after
that original wait fails.

## Overload leaves little time after final original submission (November 8)

An isolated diagnostic measures the remaining lifetime when a frame's final
original piece is successfully submitted, using the existing actual-send time.
A second histogram measures each ACK-report chunk's age at staging start,
using its original userspace receive timestamp and a fresh clock read.
There is no per-frame timing storage or scheduling change. The fourteen extra
counters and clock reads add measurement overhead.

A twenty-second release-musl A/B/A sequence uses one TX lane, eight workers
and TAP queues, and the same QinQ workload and placement as the abandonment
experiments. [Raw results](../../benches/tap-expiry-timing.json) retain all twelve
points and histograms. The [diagnostic patch](../../benches/expiry-timing.patch)
applies to the ordinary baseline; it is not production code.

| Build | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| Baseline before | 4 Gbit/s | 1.879 / 1.814 | 52.59 / 54.24 | 147.74 / 146.55 |
| Baseline before | Unlimited | 0.506 / 0.495 | 98.50 / 98.45 | 199.26 / 198.12 |
| Timing diagnostic | 4 Gbit/s | 1.917 / 1.864 | 51.59 / 52.99 | 148.02 / 147.92 |
| Timing diagnostic | Unlimited | 0.496 / 0.587 | 98.62 / 98.07 | 202.38 / 195.44 |
| Baseline after | 4 Gbit/s | 1.921 / 1.863 | 51.55 / 53.01 | 146.63 / 147.87 |
| Baseline after | Unlimited | 0.516 / 0.454 | 98.50 / 98.58 | 196.68 / 200.84 |

| Candidate offered each way | Final fresh submissions with ≤250 µs left, % L / R | With ≤1 ms left, % L / R | ACK chunks staged within 250 µs, % L / R |
| --- | --- | --- | --- |
| 4 Gbit/s | 0.16 / 0.80 | 0.92 / 4.15 | 96.94 / 92.36 |
| 21 Gbit/s | 33.14 / 37.51 | 81.68 / 85.11 | 96.84 / 96.43 |
| Unlimited | 58.87 / 50.63 | 97.25 / 90.21 | 98.86 / 96.88 |

At unlimited load, 605,173 / 590,208 final original submissions have at most
250 µs left. Fully submitted frame expiries are 597,228 / 584,528.
These close totals are not a per-frame join: they do not prove that the same
frames expired or that an expired frame failed to reach TAP. Only 1 / 17 ACK
chunks take more than 1 ms from userspace receipt to staging, out of
41,273 / 48,471 chunks. Routine multi-millisecond delay in that measured part
of the ACK path is therefore not supported. Remote ACK generation, pre-read
socket queueing and missing ACK coverage remain outside this measurement.

Candidate unlimited admission pressure is 180,665 / 201,695. Late original
completion is verified; time in source queues, materialized queues, pacing
and unfinished-tail service remains unseparated. A blanket early-deadline
rejection could discard tails of already-started frames and cycle the same
grant request. The next candidate instead limits fresh unsent backlog when
admitting new sources, preserving admitted tails, repairs and original deadlines.

All twelve points have zero outer socket overflow, inner UDP errors,
corruption, duplicates and outer fragmentation. Reordering is nonzero at
21 Gbit/s, at most 0.00424%; the final baseline also reorders
0.00260 / 0.00141% unlimited. The diagnostic passes 350 ordinary release tests,
formatting, strict Clippy, four affected kernel tests and all 74 library kernel
tests on Linux 6.8. It establishes no throughput improvement; the original
runtime integration suite was not rerun for this instrumentation.

## Delaying abandonment requests does not remove collapse (November 8)

A second candidate waits up to 5 ms before requesting the first transmission
of an origin-0 advisory. An already-needed packet can include younger eligible
records. The fixed 100 ms lifetime, three-copy limit, ordinary grant accounting
and 128-entry metadata pool are unchanged. Failed requests retain their backoff.

Matched twenty-second release-musl A/B/A sweeps repeat the packed experiment
below, separately with eight transmit lanes and one. Both use eight workers
and TAP queues. The single-lane harness changes only `tx_lanes = $workers` to
`tx_lanes = 1` in `benches/tap_transport.sh`.
[All 24 observations](../../benches/tap-source-abandon-coalesced.json) include the
1 Gbit/s points, actual offered rates, CPU, drop counters and binary identities.
The [incremental patch](../../benches/source-abandon-coalesced.patch) applies after
the two abandonment patches below; production remains unchanged.

| TX lanes | Build | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- | --- |
| 8 | Baseline before | 4 Gbit/s | 1.726 / 1.542 | 56.19 / 60.89 | 213.39 / 206.20 |
| 8 | Baseline before | 21 Gbit/s | 1.744 / 1.582 | 91.53 / 92.26 | 213.73 / 205.21 |
| 8 | Baseline before | Unlimited | 1.626 / 1.565 | 97.14 / 96.96 | 201.39 / 196.88 |
| 8 | Coalesced | 4 Gbit/s | 1.640 / 1.509 | 58.42 / 61.76 | 212.30 / 205.85 |
| 8 | Coalesced | 21 Gbit/s | 1.638 / 1.526 | 92.06 / 92.57 | 209.76 / 204.31 |
| 8 | Coalesced | Unlimited | 1.639 / 1.497 | 97.09 / 97.12 | 211.90 / 201.78 |
| 8 | Baseline after | 4 Gbit/s | 1.791 / 1.571 | 54.54 / 60.16 | 222.36 / 210.61 |
| 8 | Baseline after | 21 Gbit/s | 1.754 / 1.582 | 91.50 / 92.35 | 215.62 / 207.88 |
| 8 | Baseline after | Unlimited | 1.740 / 1.595 | 96.92 / 97.07 | 215.47 / 206.94 |
| 1 | Baseline before | 4 Gbit/s | 1.961 / 2.043 | 50.52 / 48.46 | 145.17 / 143.83 |
| 1 | Baseline before | 21 Gbit/s | 1.200 / 0.988 | 94.22 / 95.23 | 184.33 / 186.07 |
| 1 | Baseline before | Unlimited | 0.465 / 0.421 | 98.65 / 98.76 | 198.51 / 202.53 |
| 1 | Coalesced | 4 Gbit/s | 1.900 / 1.842 | 52.10 / 53.55 | 147.69 / 148.49 |
| 1 | Coalesced | 21 Gbit/s | 1.324 / 1.169 | 93.62 / 94.37 | 195.44 / 191.32 |
| 1 | Coalesced | Unlimited | 0.759 / 0.738 | 97.75 / 97.80 | 206.64 / 210.41 |
| 1 | Baseline after | 4 Gbit/s | 1.909 / 1.878 | 51.75 / 52.58 | 146.26 / 147.20 |
| 1 | Baseline after | 21 Gbit/s | 1.191 / 0.941 | 94.26 / 95.46 | 182.20 / 186.76 |
| 1 | Baseline after | Unlimited | 0.535 / 0.438 | 98.44 / 98.67 | 194.60 / 203.57 |

With eight lanes, unlimited reverse goodput is 4.3–6.1% below the baseline
repeats. Forward goodput lies between them. Admission pressure is zero, but
incomplete receive-frame expiry remains 108 / 51. The candidate sends
229,284 / 225,965 records in 8,506 / 7,705 datagrams: 27.0 / 29.3 records
per grant. Metadata drops are 848 / 2,041. Worker queue drops remain
1,697 / 24,315 and total frame expiries 1,470,456 / 2,024,929.
Removing admission pressure still does not establish the CPU ceiling.

With one lane, unlimited delivery improves over both baseline repeats, but
falls 60.1 / 59.9% from the candidate's 4 Gbit/s point. Admission pressure is
102,036 / 104,959; incomplete receive-frame expiry is 10,841 / 10,966.
Fully submitted source-frame expiries are 729,407 / 721,285, versus
20,307 / 20,198 partial expiries. Metadata drops reach 535,554 / 524,643.
The candidate sends 214,182 / 216,819 records in 3,961 / 3,963 datagrams;
0 / 23 queued notices expire. Worker queue drops are 1,193,627 / 1,175,885;
total frame expiries are 4,552,969 / 4,584,496. These differently scoped
counters cannot be summed into an exact missing-frame count.

Every point has zero outer socket overflow, inner UDP errors, corruption,
duplicates and outer fragmentation. Eight-lane reordering is zero.
Single-lane reordering reaches 0.00799%; the candidate records
0.00494 / 0.00230% at 21 Gbit/s and 0 / 0.00245% unlimited.
Thus this candidate does not establish lossless ordering either.

Validation passes 351 ordinary release tests, formatting, strict Clippy,
87 library kernel tests on each of Linux 6.8 and 7, and the three original
runtime tests with unchanged deadlines and allocation assertions. Despite
this coverage, the candidate remains experimental. The next isolated changes
prioritize advisories for known unsent tails when metadata is full and measure
final-send deadline margin alongside ACK staging age. Neither hypothesis is
yet a verified explanation for the remaining throughput collapse.

## Packed abandonment reduces cost but leaves overload collapse (November 8)

Packing same-lane origin-0 advisories improves the rejected prototype, but
does not restore throughput. Each ordinary grant now carries up to 64 records
in one datagram, at most 1072 UDP bytes. Every record keeps its own fixed
100 ms lifetime and three-copy limit. A stale, acknowledged or expired member
cancels the unsent packet and releases its reservation; subsequent service
rebuilds the packet from eligible members.

Two separate twenty-second bidirectional release-musl A/B/A sequences compare
the ordinary baseline with this candidate: eight transmit lanes, then one.
Both retain eight workers and TAP queues, sixteen QinQ flows, 1522-byte frames,
fixed CPU placement, 500-entry TAP queues and active PMTU capped at a
1452-byte UDP payload. Builds, kernel tests and Git packing were stopped
during load. [Raw observations](../../benches/tap-source-abandon-batched.json)
contain all 24 points, counter units and binary/source identities.
The [incremental patch](../../benches/source-abandon-batched.patch) applies after
the unbatched patch below; neither is applied to production.

| TX lanes | Build | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- | --- |
| 8 | Baseline before | 1 Gbit/s | 0.972 / 0.962 | 0.13 / 1.02 | 103.52 / 93.55 |
| 8 | Baseline before | 4 Gbit/s | 1.694 / 1.561 | 56.99 / 60.41 | 220.62 / 207.44 |
| 8 | Baseline before | 21 Gbit/s | 1.752 / 1.595 | 91.54 / 92.30 | 220.81 / 208.37 |
| 8 | Baseline before | Unlimited | 1.734 / 1.571 | 97.06 / 97.07 | 219.09 / 207.24 |
| 8 | Batched | 1 Gbit/s | 0.981 / 0.982 | 0.97 / 0.91 | 104.46 / 98.61 |
| 8 | Batched | 4 Gbit/s | 1.459 / 1.335 | 62.16 / 65.76 | 212.05 / 199.45 |
| 8 | Batched | 21 Gbit/s | 1.504 / 1.400 | 92.68 / 93.22 | 216.61 / 203.32 |
| 8 | Batched | Unlimited | 1.503 / 1.391 | 97.41 / 97.47 | 212.00 / 202.97 |
| 8 | Baseline after | 1 Gbit/s | 0.991 / 0.982 | 0.03 / 0.90 | 103.57 / 94.85 |
| 8 | Baseline after | 4 Gbit/s | 1.688 / 1.537 | 57.16 / 60.97 | 218.39 / 206.45 |
| 8 | Baseline after | 21 Gbit/s | 1.757 / 1.578 | 91.46 / 92.38 | 222.36 / 207.88 |
| 8 | Baseline after | Unlimited | 1.764 / 1.561 | 97.01 / 97.12 | 217.15 / 206.54 |
| 1 | Baseline before | 1 Gbit/s | 0.980 / 0.980 | 1.03 / 0.95 | 71.88 / 74.06 |
| 1 | Baseline before | 4 Gbit/s | 1.962 / 1.837 | 50.52 / 53.67 | 146.95 / 147.84 |
| 1 | Baseline before | 21 Gbit/s | 1.002 / 0.851 | 95.18 / 95.86 | 183.59 / 182.60 |
| 1 | Baseline before | Unlimited | 0.494 / 0.451 | 98.59 / 98.63 | 198.76 / 200.69 |
| 1 | Batched | 1 Gbit/s | 0.967 / 0.976 | 1.04 / 0.25 | 69.76 / 70.75 |
| 1 | Batched | 4 Gbit/s | 1.959 / 1.881 | 50.60 / 52.55 | 146.31 / 148.54 |
| 1 | Batched | 21 Gbit/s | 1.534 / 1.357 | 92.59 / 93.39 | 203.02 / 197.97 |
| 1 | Batched | Unlimited | 0.946 / 0.993 | 97.20 / 96.89 | 223.72 / 215.80 |
| 1 | Baseline after | 1 Gbit/s | 0.961 / 0.961 | 1.35 / 1.68 | 68.62 / 69.41 |
| 1 | Baseline after | 4 Gbit/s | 1.963 / 1.883 | 50.47 / 52.47 | 150.74 / 148.71 |
| 1 | Baseline after | 21 Gbit/s | 1.100 / 0.916 | 94.70 / 95.55 | 183.59 / 184.09 |
| 1 | Baseline after | Unlimited | 0.520 / 0.502 | 98.44 / 98.40 | 197.37 / 200.20 |

With eight lanes, unlimited goodput remains 13.3–14.8% / 10.9–11.4% below the
baseline repeats. Admission pressure falls from 15,634–16,360 / 4,286–4,442
to zero; incomplete receive-frame expiry falls from 26,657–26,802 /
22,195–22,678 to 5 / 0. The candidate sends 244,990 / 208,525 records in
20,782 / 18,122 datagrams, averaging 11.8 / 11.5 records per grant.
Worker queue drops remain 1,578 / 24,252 and total frame expiries
1,699,582 / 2,172,853. Removing orphan pressure does not remove this
configuration's throughput limit.

With one lane, unlimited goodput improves from 0.494–0.520 / 0.451–0.502
to 0.946 / 0.993 Gbit/s, but still falls 51.7 / 47.2% from the candidate's
4 Gbit/s offered point. Admission pressure remains 71,048 / 84,258;
incomplete receive-frame expiry remains 10,251 / 10,721. Fully submitted
source-frame expiries reach 1,010,664 / 984,332, compared with 28,793 / 28,637
partial expiries. They overwhelm the shared 128-entry advisory pool:
422,311 / 380,969 notices are dropped. The candidate sends 617,330 / 632,043
records in 25,547 / 25,227 datagrams. Worker queue drops are
1,195,015 / 1,126,834; total frame expiries are 4,556,668 / 4,451,588.
These counters have different units and are not an exact missing-frame sum.

Fully submitted expiry means ACK coverage was unresolved at the original
source deadline. Fully acknowledged frames enter cleanup immediately and are
excluded from expiry. Late fresh submission, delayed ACK application and
missing ACK coverage remain distinct hypotheses; the counters do not prove
which expired frames reached TAP.

All points have zero outer socket overflow, corruption, duplicates and outer
fragmentation. The first single-lane baseline has six left-side inner UDP
errors at unlimited load; every other inner-error count is zero. Single-lane
baseline reordering at 21 Gbit/s is 0.00583 / 0.00219% before and
0.00350 / 0.00427% after. At unlimited load only the reverse direction
reorders, by 0.00116% before and 0.00186% after. Candidate reordering is zero.

The candidate passes 350 ordinary release tests, formatting, Clippy, all 85
library kernel tests on Linux 6.8 and 7, and all three original runtime tests
with unchanged deadlines and allocation assertions. Tests include releasing
a full 64-slot receive lane with one control packet, shared ACK cancellation,
mixed stale members and expiry immediately before submission. Correctness
coverage does not establish the requested throughput plateau. The next
experiment delays initial requests by at most 5 ms to collect larger batches;
prioritizing notices for known unsent tails under metadata pressure remains
a separate candidate.

## Source expiry leaves receive slots occupied (November 8)

A real-socket regression verifies another source of reassembly pressure.
An ordinary sender grant can end after a frame prefix. If the unsent tail
then reaches its original source deadline, the source releases it while the
receiver retains the prefix until its own 100 ms deadline. In the baseline
regression, 64 such frames fill a receive lane on a lossless socket. Unrelated
DATA then encounters admission pressure and remains unacknowledged.
This proves the mechanism; it does not attribute all measured loss to it.

A candidate queues origin-0 FRAME_ABANDON when an expired frame has submitted
pieces. It uses 128 bounded metadata slots per worker, ordinary transmission
credit, fresh packet numbers, at most three successful copies and a fixed
100 ms advisory lifetime. Payload release and packet-charge settlement remain
independent. The regression verifies prompt receive-slot release, terminal
suppression of a delayed tail and admission of unrelated DATA. Retained ACK
proof cancels retries; retired proof can permit a redundant bounded copy.

Sending each advisory in its own grant regresses throughput and is rejected
for production. The twenty-second release-musl A/B/A sweeps below compare
uninstrumented binaries at normal controller settings. They use eight workers
and lanes, sixteen QinQ flows, 1522-byte frames, 500-entry TAP queues, fixed CPU
placement, and active PMTU capped at a 1452-byte UDP payload. Builds, kernel
tests and Git packing were stopped during load.
[Raw observations](../../benches/tap-source-abandon-unbatched.json) retain binaries,
source revision, all counters and distinct CPU/counter observation intervals.
The [candidate patch](../../benches/source-abandon-unbatched.patch) preserves the
rejected implementation and its regression tests.

| Build | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| Baseline before | 1 Gbit/s | 0.990 / 0.982 | 0.13 / 0.90 | 102.28 / 95.14 |
| Baseline before | 4 Gbit/s | 1.706 / 1.575 | 56.68 / 60.07 | 214.92 / 205.90 |
| Baseline before | 21 Gbit/s | 1.728 / 1.585 | 91.64 / 92.26 | 212.99 / 204.46 |
| Baseline before | Unlimited | 1.607 / 1.558 | 97.30 / 96.74 | 201.54 / 195.24 |
| One advisory/grant | 1 Gbit/s | 0.964 / 0.964 | 1.53 / 1.41 | 103.42 / 97.32 |
| One advisory/grant | 4 Gbit/s | 1.015 / 0.973 | 73.96 / 75.21 | 213.68 / 199.55 |
| One advisory/grant | 21 Gbit/s | 1.140 / 1.036 | 94.47 / 94.98 | 219.98 / 204.71 |
| One advisory/grant | Unlimited | 1.112 / 1.049 | 98.02 / 97.99 | 222.91 / 207.44 |
| Baseline after | 1 Gbit/s | 0.983 / 0.982 | 0.82 / 0.91 | 101.98 / 96.33 |
| Baseline after | 4 Gbit/s | 1.764 / 1.556 | 55.23 / 60.54 | 221.31 / 209.91 |
| Baseline after | 21 Gbit/s | 1.740 / 1.579 | 91.57 / 92.36 | 215.86 / 207.78 |
| Baseline after | Unlimited | 1.740 / 1.592 | 97.01 / 96.96 | 215.62 / 207.09 |

At unlimited load, admission pressure falls from 10,132–16,033 / 479–3,090
events in the baseline repeats to zero. Incomplete receive-frame expiries fall
from 25,774–26,484 / 21,318–22,446 to 10,450 / 11,945. Throughput nevertheless
falls below both baseline repeats, while CPU rises to 222.91 / 207.44%.
The candidate sends 95,969 / 74,756 advisory records, drops 100,245 / 65,788
at its bounded pending pool, and expires 36,956 / 40,331 metadata entries
without retained ACK proof.
Fully submitted source-frame expiries (201,199 / 154,998) outnumber partial
expiries (31,678 / 25,540); both can create advisories. Remaining worker queue
drops are 1,868 / 24,134 and total frame expiries 2,317,258 / 2,699,862.
All twelve points have zero socket overflow, inner UDP errors, corruption,
duplicates, reordering and outer fragmentation. Counter units differ and
cannot be summed into an exact loss total.

The candidate passes 350 ordinary release tests, formatting, Clippy, all 82
library kernel tests on Linux 7 and all three original runtime tests with
unchanged deadlines and allocation checks. One runtime pass does not close
the earlier intermittent migration failure. Origin-1 and lane-retirement
transmission remain unfinished. The next experiment batches same-lane
advisories to test the cost of one grant per record; it must establish a gain
before adoption.

## Shorter transmit-handoff batches (November 8)

Reducing each producer's handoff quota from 64 to 8 events yields no goodput
gain in this matched A/B/A comparison. Production keeps the 64-event quota.
Every producer still receives a turn, FIFO order is unchanged, and a full
quota requests another immediate worker turn. With eight workers, the maximum
foreign events per pass falls from 448 to 56; the expansion budget remains
64 frames / 64 KiB. Control messages behind DATA require more turns to reach.

These twenty-second bidirectional release-musl sweeps use the same timer-fixed,
instrumented baseline and placement as the colocation comparison below.
They retain eight distributed transmit lanes, normal controller settings,
sixteen QinQ flows, 1522-byte frames, active PMTU capped at 1452-byte UDP
payloads, and 500-entry TAP queues. No local builds, kernel tests or Git
packing overlap load. [Raw observations](../../benches/tap-sender-handoff-budget.json)
record binaries, source chain, CPU, counter intervals and all twelve points.

| Build | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| Baseline before | 1 Gbit/s | 0.982 / 0.983 | 0.88 / 0.80 | 103.07 / 95.59 |
| Baseline before | 4 Gbit/s | 1.697 / 1.507 | 56.92 / 61.76 | 213.33 / 205.85 |
| Baseline before | 21 Gbit/s | 1.753 / 1.564 | 91.50 / 92.41 | 217.55 / 208.87 |
| Baseline before | Unlimited | 1.749 / 1.583 | 97.04 / 96.92 | 215.37 / 206.45 |
| Quota 8 | 1 Gbit/s | 0.981 / 0.988 | 1.02 / 0.25 | 103.67 / 96.09 |
| Quota 8 | 4 Gbit/s | 1.702 / 1.559 | 56.84 / 60.53 | 218.59 / 207.73 |
| Quota 8 | 21 Gbit/s | 1.753 / 1.569 | 91.51 / 92.40 | 218.79 / 209.02 |
| Quota 8 | Unlimited | 1.737 / 1.558 | 96.95 / 96.91 | 217.75 / 206.74 |
| Baseline after | 1 Gbit/s | 0.981 / 0.990 | 1.02 / 0.18 | 101.39 / 95.93 |
| Baseline after | 4 Gbit/s | 1.698 / 1.530 | 56.94 / 61.20 | 218.10 / 207.24 |
| Baseline after | 21 Gbit/s | 1.731 / 1.594 | 91.63 / 92.28 | 220.81 / 209.42 |
| Baseline after | Unlimited | 1.738 / 1.595 | 96.95 / 96.83 | 218.54 / 208.08 |

At unlimited load, quota 8 records 15,525 / 4,458 admission-pressure events,
1,344,250 / 1,962,693 expired frames and 1,472 / 24,205 worker queue drops.
The baseline repeats bracket these at 14,737–17,336 / 3,338–4,388 pressure
events, 1,318,186–1,344,204 / 1,904,412–1,927,996 expiries and
1,436–1,495 / 24,228–24,252 queue drops. These counts have different units
and cannot be summed into an exact missing-frame total. All twelve points
have zero socket overflow, inner UDP errors, corruption, duplicates,
reordering and outer fragmentation.

The candidate passes 351 ordinary release tests, Clippy, formatting, the
focused coalesced-wakeup/control-order regression and all three original runtime
tests with unchanged deadlines and allocation assertions. The original kernel
suite has 71 passes and three failures: those fixtures allow 32 drain turns for
a 1024-event backlog, insufficient with quota 8. This is not a passing full
kernel suite. The [candidate patch](../../benches/sender-handoff-budget.patch)
preserves the experiment; it is not applied to production.

## Eight-lane transmit-owner colocation (November 8)

Moving every transmit lane to the congestion owner does not fix the throughput
limit and worsens overload behavior in this matched comparison. Production keeps
distributed transmit ownership.

The diagnostic retains eight wire lanes, receive owners, workers and TAP queues.
Transmit packing, socket I/O, histories, ACK processing and congestion ownership
all run on worker zero. The frame and byte bounds stay unchanged; all eight
transmit lanes consequently share that worker's existing 1024-frame quota.
Serial preparation and concentrated retention are confounders. This experiment
does not rule out parallel preparation followed by owner-executed submission.

Both builds include the empty-MTU-schedule fix and normal controller settings.
The twenty-second bidirectional release-musl A/B/A sweeps use sixteen QinQ
flows, 1522-byte frames, active PMTU capped at 1452-byte UDP payloads, fixed CPU
placement and 500-entry TAP queues. Local builds, kernel tests and Git packing
were stopped throughout load. [Raw observations](../../benches/tap-sender-colocated.json)
include exact binaries, source chain, counters and separate CPU/counter intervals.

| Build | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| Baseline before | 1 Gbit/s | 0.990 / 0.981 | 0.09 / 0.97 | 101.88 / 97.22 |
| Baseline before | 4 Gbit/s | 1.664 / 1.537 | 57.71 / 61.00 | 217.15 / 207.53 |
| Baseline before | 21 Gbit/s | 1.756 / 1.560 | 91.51 / 92.46 | 220.18 / 208.53 |
| Baseline before | Unlimited | 1.732 / 1.563 | 97.08 / 97.03 | 216.31 / 206.94 |
| Colocated | 1 Gbit/s | 0.980 / 0.979 | 1.02 / 1.11 | 78.84 / 80.28 |
| Colocated | 4 Gbit/s | 1.934 / 1.619 | 51.17 / 59.13 | 157.56 / 155.28 |
| Colocated | 21 Gbit/s | 1.668 / 1.471 | 91.98 / 92.92 | 212.39 / 207.68 |
| Colocated | Unlimited | 1.523 / 1.250 | 95.38 / 95.83 | 225.63 / 221.91 |
| Baseline repeat | 1 Gbit/s | 0.982 / 0.983 | 0.92 / 0.83 | 102.48 / 98.61 |
| Baseline repeat | 4 Gbit/s | 1.696 / 1.558 | 56.91 / 60.47 | 215.57 / 207.54 |
| Baseline repeat | 21 Gbit/s | 1.748 / 1.586 | 91.54 / 92.32 | 222.70 / 208.87 |
| Baseline repeat | Unlimited | 1.744 / 1.585 | 96.96 / 96.91 | 216.41 / 207.88 |

Colocation improves the 4 Gbit/s point, then loses 21.25 / 22.78% of its peak
under unlimited load. Its unlimited goodput is below both baseline runs.
Actual unlimited offered rates are 60.24 / 53.34, 33.26 / 30.26 and
58.11 / 52.02 Gbit/s respectively; the candidate collapses despite receiving
less offered traffic. This is not a verified CPU ceiling.

| Unlimited build | Admission pressure L / R | Expired frames L / R | Queue drops L / R | TAP TX drops L / R |
| --- | --- | --- | --- | --- |
| Baseline before | 14648 / 3950 | 1351859 / 1957073 | 1526 / 24229 | 2230697 / 1934668 |
| Colocated | 0 / 0 | 2932501 / 3287297 | 1149868 / 1042676 | 13198 / 7934 |
| Baseline repeat | 13709 / 3785 | 1334166 / 1920727 | 1587 / 24287 | 2148268 / 1883554 |

The candidate has no admission pressure at any point. Every run has zero outer
socket overflow, outer fragmentation, invalid frames, duplicate delivery and
reordering. Candidate reverse inner UDP receive errors are four at 21 Gbit/s
and six at unlimited; all other inner error counts are zero. Drop counters use
different units and cannot be summed into an exact frame-loss total.

Under unlimited load, the candidate's transmit owner consumes 91 / 93% CPU and
its busiest TAP reader 96 / 86%. Sampled reservation-to-report time changes to
61 / 74 µs from the baselines' 83–92 / 71–73 µs; this neither removes the
dependency between grant completion and the next grant nor measures the full
critical path. Source expiry and queue drops rise sharply. A separate bounded
handoff-work experiment is needed to distinguish offered-load processing from
the remaining sender scheduling limit.

The candidate's partial transmit expiries, 10348 / 11944, exactly match the
opposite receivers' incomplete expiries, 10348 / 11944. This supports the
sender-created orphan mechanism below, but matching totals do not prove frame
identity. With zero admission pressure in this candidate, orphan-slot exhaustion
alone cannot explain its overload decline.

Validation preserves the unchanged runtime suite: three tests pass in 85.20 s,
including restart, repair, foreign TAP rename/netns movement and allocation
checks. Two focused kernel tests cover all eight transmit lanes, byte-exact
delivery, per-lane history and shared inflight-credit retirement, distinct
receive ownership and empty-worker scheduling. The ordinary release suite
passed 351 tests before a final test-only move; afterward, all 163 ordinary
library tests, formatting and Clippy pass. The unadapted full kernel suite
records 50 passes and 24 failures in fixtures assuming distributed transmit
ownership. This is a diagnostic, not a fully validated production alternative.

Reproduce from `9747161`, applying the
[service instrumentation](../../benches/sender-service-diagnostic.patch) and
[empty-MTU guard](../../benches/sender-empty-mtu-schedule.patch) to both builds, then
the [colocation patch](../../benches/sender-colocated-experiment.patch) to the candidate.
Build release-musl with all features and `UNQUIC_CONTROLLER_DIAGNOSTIC` unset.

## Receive-only worker timer spin (November 8)

A one-wire-lane diagnostic retained eight TAP queues and eight workers per
daemon. At only 1 Gbit/s offered each way, the daemons consumed 715 / 729% CPU.
Several workers recorded no outer traffic and at most six TAP reads over
twenty seconds, yet consumed 88–99% of a core each. Unlimited goodput fell to
0.661 / 0.565 Gbit/s. This exposed an idle-loop bug before it could establish
whether colocating transmission with congestion ownership improves throughput.

Workers without transmit lanes have an empty, immutable MTU job list.
The MTU timer pass skips that list, leaving its initial zero deadline intact.
The event-loop deadline calculation still included that timestamp and clamped
it to the current observation time, repeatedly arming an already-due timer.

The deadline calculation now excludes an empty MTU schedule. No probe rate,
packet budget, queue size or congestion rule changes. A real one-lane/two-worker
regression fails before the fix and passes afterward, covering startup,
reinstallation, idle epoll and preserved setup, feedback and active-MTU
deadlines. Validation passes 349 all-feature and 340 default ordinary release
tests, Clippy, formatting and all 74 library kernel tests on Linux 6.8.
The matched twenty-second release-musl sweeps confirm the CPU fix. They use the
same diagnostic binary source, eight workers and TAP queues, sixteen QinQ flows
per direction, 1522-byte frames and active PMTU capped at 1452-byte UDP payloads.
Only the empty-schedule deadline guard differs between binaries. The original
binary is measured again after the fixed build; no local builds, kernel tests
or Git packing overlap load. [Raw observations](../../benches/tap-receive-only-timer.json)
include exact hashes and the source delta.

| One wire lane | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| Original before | 1 Gbit/s | 0.937 / 0.949 | 5.33 / 4.17 | 714.87 / 728.54 |
| Original before | 4 Gbit/s | 1.906 / 1.772 | 51.85 / 55.27 | 765.92 / 775.98 |
| Original before | 21 Gbit/s | 1.068 / 0.983 | 94.84 / 95.26 | 766.53 / 769.06 |
| Original before | Unlimited | 0.661 / 0.565 | 97.98 / 98.25 | 756.47 / 766.09 |
| Fixed | 1 Gbit/s | 0.981 / 0.981 | 0.99 / 1.06 | 68.22 / 69.16 |
| Fixed | 4 Gbit/s | 2.017 / 1.971 | 49.14 / 50.29 | 148.64 / 147.89 |
| Fixed | 21 Gbit/s | 1.102 / 0.906 | 94.69 / 95.64 | 185.67 / 184.33 |
| Fixed | Unlimited | 0.483 / 0.380 | 98.60 / 98.89 | 194.70 / 204.16 |
| Original repeat | 1 Gbit/s | 0.981 / 0.980 | 0.98 / 1.10 | 727.62 / 735.85 |
| Original repeat | 4 Gbit/s | 1.892 / 1.891 | 52.16 / 52.27 | 752.50 / 773.57 |
| Original repeat | 21 Gbit/s | 1.211 / 0.866 | 93.97 / 95.80 | 755.08 / 761.97 |
| Original repeat | Unlimited | 0.712 / 0.602 | 97.96 / 98.12 | 759.59 / 769.51 |

At 1 Gbit/s, the fix removes roughly 6.5–6.7 cores of idle work per daemon.
At 4 Gbit/s, delivery improves modestly while CPU use falls by about 80%.
This does not establish an overload improvement: fixed unlimited goodput is
lower than both original runs, falling 76.1 / 80.7% from its own 4 Gbit/s peak.
Actual unlimited offered load is 32.95 / 32.52, 34.68 / 34.38 and
35.19 / 32.33 Gbit/s respectively. Different offered rates do not by themselves
explain the decline.

Unlimited drop attribution, by daemon:

| One wire lane | Admission pressure L / R | Expired frames L / R | Queue drops L / R | TAP TX drops L / R |
| --- | --- | --- | --- | --- |
| Original before | 160847 / 164388 | 4541052 / 4665398 | 1141679 / 1122426 | 11600 / 14527 |
| Fixed | 187411 / 202879 | 4814013 / 4973349 | 1219566 / 1208006 | 0 / 0 |
| Original repeat | 168946 / 172050 | 4465839 / 4621583 | 1203335 / 1126604 | 36117 / 2966 |

Every point has zero outer socket overflow, outer fragmentation, invalid frames
and duplicate delivery. The fixed sweep has no inner UDP receive errors;
the first original sweep has ten at 21 Gbit/s and four at unlimited, while
the original repeat has none. Reordering remains below 0.008%. Counter units
differ and must not be summed into an exact frame-loss count.

With the fix, the busiest TAP reader reaches about 97–98% CPU under unlimited
load; the transmit owner uses 75–82%, and the receive owner uses 20–22%.
These are thread CPU measurements, not a profile of the remaining delay.
The fix removes a proven idle spin. It does not attribute or resolve the
single-lane collapse. The one-lane configuration also concentrates receive
processing and reassembly capacity, so it cannot isolate congestion-owner
colocation. An eight-wire-lane control after the first run still delivers
1.683 / 1.553 Gbit/s unlimited at 232 / 222% CPU. Keep eight receive lanes
in the next ownership experiment.

## Stalled PTO target fairness (November 8)

A deterministic regression reproduces target starvation: once a group stalls,
new unanswered probes keep one lane at the head of its outstanding-send heap.
Every subsequent PTO selects that lane, while a healthy installed session has
neither an ordinary grant nor a PTO probe.

Stalled PTO now rotates across installed sessions, then each session's lanes.
Selection reuses the installed-session links in constant time, with one bounded
cursor per group and session. Backoff, the aggregate two-probe allowance,
loss-settlement barriers and fresh-feedback requirements are unchanged.
A handshake replacement still cannot reset congestion state.

The regression fails before the fix and passes afterward. The candidate passes
349 ordinary all-feature release tests, Clippy, formatting and all 73 library
kernel checks on Linux 7.0.0-43-generic. The original runtime suite passes twice
(84.30 and 84.40 seconds), then fails at its unchanged two-second post-migration
frame deadline on the third run. This is a target-fairness fix, not closure of
the migration failure.

An earlier failure capture found a stalled group at backoff nine, with 17,920
bytes outstanding outside the migrating session and no reservation or feedback
barrier. The migrated lane had no grant or transmission and one unsent expiry.
Equal session transmit/receive byte totals establish receive accounting, not
protocol admission. The cause of the unrelated missing feedback remains unknown;
rotation also cannot guarantee a new frame's deadline at an already long backoff.

A separate failure-triggered diagnostic preserves the original deadlines and
captures owner, history and receive-rejection state only after failure. Five
full Linux 7 sequences pass without producing a capture. Those passes do not
supersede the original uninstrumented failure; instrumentation may perturb
scheduling or layout. Missing-feedback attribution remains open.

## Owner accounting budget experiment (November 8)

Doubling the owner work budget does not establish a reliable bidirectional gain,
so production retains 64 work items per turn. The candidate allows 128
commit/feedback/request items while retaining the 64 group visits, 64 request
visits, per-grant packet limit, quantum, windows and queue capacities. A focused
regression verifies that 62 send commits and 62 terminal ACKs finish in one
turn; a larger fixture still yields at its bound. The isolated candidate passes
352 ordinary release tests, Clippy, formatting, 73 library kernel checks and
the original forwarding/restart/allocation runtime test.

These are matched baseline/candidate/baseline twenty-second release-musl sweeps:
eight workers per daemon, sixteen flows each way, QinQ, 1522-byte frames,
1472-byte UDP payloads, 44 segments per send and 500-entry TAP queues. Active
PMTU discovery retains a 1452-byte UDP ceiling. CPU placement matches the
preceding service experiment. All six sweeps use the same fresh Ubuntu 24.04
image and the corrected snapshot harness. Actual socket receive buffers are
425,984 bytes; the older larger-buffer runs are not causal controls. No local
builds, kernel tests or Git packing overlap load.

[Raw observations](../../benches/tap-sender-owner-budget.json) include binary hashes,
offered load, flow/thread data, service counters and separate drop sources.
The [candidate patch](../../benches/sender-owner-budget-experiment.patch) applies
after the existing [service diagnostic](../../benches/sender-service-diagnostic.patch)
on `9747161`. The later PTO target-fairness change is absent from every measured
binary.

With normal controller limits:

| Build | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| 64 items before | 1 Gbit/s | 0.980 / 0.982 | 0.96 / 0.90 | 124.86 / 114.66 |
| 64 items before | 4 Gbit/s | 1.688 / 1.482 | 57.11 / 62.40 | 237.12 / 229.09 |
| 64 items before | 21 Gbit/s | 1.776 / 1.513 | 91.40 / 92.68 | 238.60 / 228.54 |
| 64 items before | Unlimited | 1.747 / 1.532 | 96.89 / 96.77 | 236.49 / 228.61 |
| 128 items | 1 Gbit/s | 0.978 / 0.987 | 1.29 / 0.42 | 128.26 / 118.05 |
| 128 items | 4 Gbit/s | 1.694 / 1.522 | 56.92 / 61.34 | 238.34 / 230.36 |
| 128 items | 21 Gbit/s | 1.805 / 0.930 | 91.22 / 95.48 | 217.20 / 271.95 |
| 128 items | Unlimited | 1.782 / 1.618 | 96.73 / 96.56 | 241.21 / 229.77 |
| 64 items after | 1 Gbit/s | 0.981 / 0.982 | 0.95 / 0.96 | 121.91 / 112.00 |
| 64 items after | 4 Gbit/s | 1.577 / 1.517 | 60.01 / 61.57 | 232.11 / 226.16 |
| 64 items after | 21 Gbit/s | 1.678 / 1.561 | 91.87 / 92.45 | 233.45 / 225.67 |
| 64 items after | Unlimited | 1.799 / 1.526 | 96.75 / 97.02 | 235.33 / 227.60 |

Unlimited forward delivery falls within the baseline range. Reverse delivery is
about 6% higher, but the candidate's reverse 21 Gbit/s point falls to 0.930 Gbit/s,
below both baselines. That point also has uneven worker CPU use; scheduling,
placement and controller state are hypotheses, not established causes.
The normal-limit runs have zero outer socket overflow, outer fragmentation,
duplicates, invalid frames and reordering. Inner UDP reports 30 receive errors
in baseline-before unlimited and 44 in baseline-after at 4 Gbit/s; other points
have none.

The second bracket fixes diagnostic pacing at 4 GB/s and the ordinary window
at 8 MiB. ProbeRTT and stalled-PTO restrictions still apply. The controller's
quantum and actual congestion accounting remain intact; these overrides are
not a proposed production configuration.

| Build with both overrides | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| 64 items before | 1 Gbit/s | 0.912 / 0.979 | 7.45 / 0.80 | 135.51 / 100.30 |
| 64 items before | 4 Gbit/s | 2.240 / 2.858 | 43.11 / 27.55 | 329.68 / 269.87 |
| 64 items before | 21 Gbit/s | 1.861 / 2.896 | 91.01 / 85.99 | 327.59 / 261.86 |
| 64 items before | Unlimited | 2.455 / 2.862 | 95.55 / 94.52 | 299.45 / 271.90 |
| 128 items | 1 Gbit/s | 0.981 / 0.981 | 0.83 / 0.90 | 95.79 / 90.48 |
| 128 items | 4 Gbit/s | 2.481 / 2.567 | 37.00 / 34.98 | 331.47 / 324.73 |
| 128 items | 21 Gbit/s | 2.171 / 2.972 | 89.50 / 85.63 | 314.72 / 287.71 |
| 128 items | Unlimited | 2.606 / 2.564 | 95.21 / 95.11 | 290.33 / 319.53 |
| 64 items after | 1 Gbit/s | 0.981 / 0.982 | 1.01 / 0.89 | 113.68 / 106.00 |
| 64 items after | 4 Gbit/s | 2.452 / 2.708 | 37.83 / 31.41 | 286.83 / 277.27 |
| 64 items after | 21 Gbit/s | 2.051 / 2.719 | 90.06 / 86.86 | 330.96 / 265.13 |
| 64 items after | Unlimited | 1.905 / 2.124 | 96.42 / 95.24 | 323.74 / 309.71 |

Baseline unlimited goodput varies substantially, and the candidate does not
beat both baselines in both directions. Its reverse delivery falls 13.7% from
the 21 Gbit/s point to unlimited. Reassembly admission pressure is zero
throughout this bracket, so pressure cannot account for this decline.
Kernel-reported outer receive overflows range from 8 to 406 per point; inner UDP
errors, duplicates, invalid frames and outer fragments remain zero. Reordering
reaches 0.0549%, with bounded recovery active.

Unlimited-load drop attribution, by daemon (these counters have different units
and cannot be added into an exact inner-frame loss count):

| Build | Admission pressure L / R | Expired frames L / R | Queue drops L / R | Outer overflow L / R |
| --- | --- | --- | --- | --- |
| Normal before | 9465 / 2059 | 1313433 / 2015649 | 1551 / 24120 | 0 / 0 |
| Normal candidate | 17108 / 2556 | 1263941 / 1895389 | 1534 / 24152 | 0 / 0 |
| Normal after | 9519 / 2397 | 1231237 / 2009939 | 1514 / 24095 | 0 / 0 |
| Overrides before | 0 / 0 | 498324 / 417935 | 3600 / 26181 | 209 / 56 |
| Overrides candidate | 0 / 0 | 431662 / 806500 | 2518 / 27836 | 154 / 0 |
| Overrides after | 0 / 0 | 1253204 / 1197513 | 2295 / 29948 | 19 / 0 |

The service measurements retain the same constraint. With both overrides,
unlimited grants average roughly 47–50 KB and 1.19–1.24 grants per epoch.
Sampled reservation-to-report wall time is 87–107 µs; sampled owner calls are
1.27–1.85 µs. A larger per-turn budget leaves the cross-worker completion
dependency intact.

Code inspection verifies that all outstanding reservations in a path group
share one quantum, capped at 64 KiB. The first completion closes issuance;
commit waits for all issued reports, then feedback must finish before reopening.
For illustration, a full 64 KiB cycle lasting 80 µs permits only 6.55 Gbit/s of
outer traffic. Twenty Gbit/s requires a cycle below 26.2 µs before protocol
overhead. This is conditional arithmetic, not a measured CPU ceiling; the
timing samples do not capture the entire cycle. The next experiment tests
colocation of transmission and congestion ownership before attempting a payload
ownership refactor. Overlapping current epochs without preserving send/ACK
ordering would invalidate delivery sampling.

## Snapshot startup delay (November 8)

A fresh release pilot failed before completing its first point: a receiver
reached its 22-second lifetime while its sender was still active. Timing the
harness isolated a 3.6-second snapshot delay to copying the daemon log;
another snapshot took 6.75 seconds. The underlying copy-path cause is not
established. Neither attempt supplies a valid goodput measurement.

The harness now reads the two logs with `cat` into their snapshot files.
Two consecutive two-second points complete, with snapshot durations around
0.15 seconds. Receiver lifetimes, signal sampling, CPU collection and transport
settings are unchanged. All subsequent comparisons use this harness on both
sides of the change.

## Current sender service measurements (November 7)

The current production build includes sent-history PTB validation and the
liveness scheduling fix. A separate diagnostic counts exact grant and
completion bytes, epoch occupancy and window constraints. Existing timestamps
measure owner/grant intervals; one extra clock per 64 owner calls and per
64 grants per worker samples call and handoff wall time. Counters publish at
the existing cadence, without per-packet logging or allocation.

The diagnostic passes 351 ordinary release tests, Clippy and all 73 kernel
library checks. Production and diagnostic sweeps use the same twenty-second
QinQ profile, with production measured before and after instrumentation.
No local builds, kernel tests, live snapshots or Git packing overlap the
measurement. Migration tests run on a separate machine.

| Build | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | Daemon CPU % L / R |
| --- | --- | --- | --- | --- |
| Production before | 1 Gbit/s | 0.980 / 0.980 | 0.874 / 0.867 | 89.99 / 83.00 |
| Production before | 4 Gbit/s | 1.696 / 1.528 | 56.927 / 61.227 | 213.86 / 204.44 |
| Production before | 21 Gbit/s | 1.692 / 1.544 | 91.709 / 92.432 | 207.92 / 198.41 |
| Production before | Unlimited | 1.679 / 1.547 | 97.111 / 97.379 | 208.06 / 201.67 |
| Instrumented | 1 Gbit/s | 0.986 / 0.977 | 0.049 / 0.933 | 99.60 / 93.91 |
| Instrumented | 4 Gbit/s | 1.774 / 1.530 | 54.644 / 60.920 | 212.07 / 204.10 |
| Instrumented | 21 Gbit/s | 1.770 / 1.539 | 91.437 / 92.550 | 215.11 / 206.79 |
| Instrumented | Unlimited | 1.748 / 1.517 | 96.930 / 97.143 | 208.32 / 201.43 |
| Production after | 1 Gbit/s | 0.977 / 0.975 | 0.846 / 0.980 | 101.58 / 93.67 |
| Production after | 4 Gbit/s | 1.701 / 1.560 | 56.808 / 60.411 | 213.71 / 207.38 |
| Production after | 21 Gbit/s | 1.741 / 1.550 | 91.546 / 92.478 | 215.29 / 208.56 |
| Production after | Unlimited | 1.758 / 1.594 | 96.949 / 97.108 | 219.14 / 207.33 |

Current production remains at roughly 1.5–1.8 Gbit/s per direction using about
two cores per daemon. These four-point observations show no large overload
decline in the production build, but establish neither a general plateau nor
a CPU ceiling. The original 20 Gbit/s and real-path targets remain unmet.

| Unlimited diagnostic | Left | Right |
| --- | ---: | ---: |
| Accepted grants | 134,156 | 127,314 |
| Mean reserved outer bytes per grant | 39,118 | 35,520 |
| Mean physical packets per grant | 26.40 | 23.98 |
| Reserved bytes successfully submitted (%) | 97.06 | 98.11 |
| Zero-success completions (%) | 2.67 | 1.67 |
| Grants filling the shared burst (%) | 15.02 | 10.40 |
| Mean grants per completed epoch | 1.021 | 1.031 |
| Accepted grants shortened by window credit | 105,703 | 98,530 |
| Request visits without first-packet window credit | 2,088,846 | 2,681,531 |
| Mean interval between consecutive busy owner entries (µs) | 24.52 | 25.36 |
| Mean interval between grants, including gaps/drain (µs) | 163.04 | 170.50 |
| Sampled owner-call wall duration (µs) | 1.14 | 1.38 |
| Sampled reservation→send (µs) | 22.94 | 22.59 |
| Sampled send→owner completion (µs) | 56.05 | 45.44 |

Window credit shortens 78.79 / 77.39% of accepted grants. Insufficient credit
can coexist with burst, pacing or accounting barriers, so blocked visits are
not an exclusive cause count. Epochs average about one grant, but most grants
do not fill the burst. This rejects full-quantum reservations as a sufficient
description of the bottleneck. Window constraints and delayed feedback need
further isolation.

Owner-call wall time includes preemption and is not CPU usage. Successful-send
timing partitions use 2,042 / 1,948 samples; reservation-to-report time also
includes zero-success completions and averages 83.53 / 74.47 µs from
2,098 / 1,988 samples. There are no clock anomalies or nonzero partial
completions. The lifetime peak of reserved plus inflight credit is
277,760 / 249,178 outer bytes; it is not an average window. Lifetime peak
epoch size is four. Peaks include earlier points and cannot be subtracted.

Instrumented unlimited admission pressure is 12,029 / 3,040. Raw results
retain queue drops, each expiry class, TAP ingress drops and thread CPU.
All instrumented points have zero outer socket overflow, outer/inner UDP
errors, outer fragments, invalid or duplicate application records and
reordered records. The diagnostic remains unapplied; instrumentation and
scheduling variation prevent treating it as a speed comparison.

[Raw measurements](../../benches/tap-sender-service.json) include both production
brackets. The [diagnostic patch](../../benches/sender-service-diagnostic.patch)
reproduces the counters and sampled timing.

### Service timing after rate/window relief

The same instrumented build also ran with both diagnostic overrides: 4 GB/s
outer pacing and an 8 MiB window, preserving ProbeRTT's drain and the stalled
PTO window. The controller-derived quantum, packet limits, storage and grant
accounting stay unchanged. An instrumented mode-0 repeat follows it. These
runs use the same twenty-second profile and isolation as above.

| Diagnostic | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | Daemon CPU % L / R |
| --- | --- | --- | --- | --- |
| Both overrides | 1 Gbit/s | 0.988 / 0.987 | 0.033 / 0.042 | 95.65 / 93.92 |
| Both overrides | 4 Gbit/s | 1.920 / 3.398 | 51.293 / 14.147 | 309.44 / 249.78 |
| Both overrides | 21 Gbit/s | 2.782 / 3.108 | 86.572 / 84.997 | 314.42 / 265.94 |
| Both overrides | Unlimited | 2.084 / 3.433 | 96.378 / 93.853 | 310.69 / 259.62 |
| Mode 0 repeat | 1 Gbit/s | 0.975 / 0.975 | 1.047 / 0.978 | 99.46 / 96.49 |
| Mode 0 repeat | 4 Gbit/s | 1.704 / 1.546 | 56.653 / 60.718 | 211.31 / 204.92 |
| Mode 0 repeat | 21 Gbit/s | 1.710 / 1.572 | 91.697 / 92.370 | 213.90 / 204.65 |
| Mode 0 repeat | Unlimited | 1.744 / 1.574 | 96.947 / 97.078 | 215.09 / 206.98 |

The repeat remains near the original instrumented baseline. With both overrides,
forward goodput falls 25.1% from the 21G point to unlimited; reverse goodput
rises. Window relief therefore does not remove the overload decline or establish
a CPU ceiling.

At unlimited load, grants average 49,951 / 48,801 outer bytes and
33.74 / 32.97 packets. They fill their burst allowance 83.11 / 83.39% of the
time, compared with 15.02 / 10.40% in the initial mode-0 run. Only
0.31 / 0% of accepted grants are shortened by window credit. Epochs average
1.199 / 1.228 grants. Successfully submitted bytes are 98.74 / 99.18% of
reservations; zero-success completions are 1.17 / 0.72%, with no nonzero
partial completions.

Sampled reservation-to-report time remains 85.41 / 77.44 µs, including
zero-success completions. Successful samples spend 26.79 / 24.70 µs from
reservation to send and another 55.77 / 51.07 µs before owner reporting.
Mean busy-owner entry intervals are 15.68 / 22.14 µs, while sampled owner
calls take 0.97 / 1.67 µs of wall time. Grant intervals, including gaps and
drain, average 179.07 / 108.79 µs. These observations expose substantial
service delay after window relief; they do not isolate its cause or prove
that removing the epoch barrier is safe.

Unlimited admission pressure is zero, queue drops are 1,128 / 28,118
(including 937 / 777 ACK-buffer drops), and TAP ingress drops are
2,152,132 / 2,017,996 source SKBs. Expiry totals are 827,352 / 163,452,
including 821,960 / 131,985 never-submitted transmit frames and
1,127 / 399 incomplete receive frames. No completed receive frame expires.
Outer socket overflow is 33 / 11 SKBs. Across all four override points,
outer UDP error totals match reported overflow; inner UDP errors, invalid
or duplicate application records and outer fragmentation remain zero.
Maximum reordering is 0.02359%. Every mode-0 repeat point has zero socket
overflow, UDP errors, fragmentation and application reordering.

The raw service report includes both added sweeps and the override binary hash.
The existing diagnostic patch contains the compile-time selector. Neither
override is adopted. The next isolated experiment tests the owner's shared
commit/feedback work budget without changing its burst or congestion bounds.

## Controller rate/window isolation (November 7)

Five sequential release sweeps compare unchanged controller outputs, a fixed
4 GB/s outer pacing rate, a fixed 8 MiB window, both overrides, then unchanged
outputs again. Each point lasts twenty seconds. The window override preserves
ProbeRTT's drain window; stalled PTO still closes ordinary grants. Quantum,
packet size, outstanding accounting, grant lifetime and storage capacities stay
unchanged. BBR continues observing feedback. These are diagnostic builds based
on the recovery-counter revision, before the later PTB and liveness fixes.
None is a production candidate.

The diagnostic baseline passes 347 ordinary release tests and Clippy. Tests
cover all four combinations, ProbeRTT drain, grant expiry, accepted completion
accounting and stalled PTO. No local builds, kernel tests, live snapshots or
Git packing overlapped throughput measurement.

| Override | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | Daemon CPU % L / R |
| --- | --- | --- | --- | --- |
| Baseline before | 1 Gbit/s | 0.966 / 0.965 | 0.028 / 0.083 | 101.24 / 95.05 |
| Baseline before | 4 Gbit/s | 1.645 / 1.523 | 58.209 / 61.379 | 204.35 / 199.85 |
| Baseline before | 21 Gbit/s | 1.745 / 1.588 | 91.547 / 92.200 | 207.32 / 199.60 |
| Baseline before | Unlimited | 1.695 / 1.593 | 97.272 / 96.865 | 198.37 / 195.25 |
| Rate only | 1 Gbit/s | 0.990 / 0.990 | 0.000 / 0.018 | 97.59 / 94.85 |
| Rate only | 4 Gbit/s | 1.791 / 1.616 | 54.512 / 59.026 | 214.24 / 209.59 |
| Rate only | 21 Gbit/s | 1.847 / 1.584 | 91.055 / 92.322 | 219.92 / 208.55 |
| Rate only | Unlimited | 1.915 / 1.690 | 96.781 / 96.847 | 220.64 / 211.39 |
| Window only | 1 Gbit/s | 0.979 / 0.988 | 0.895 / 0.056 | 92.93 / 88.82 |
| Window only | 4 Gbit/s | 3.052 / 2.893 | 22.590 / 26.656 | 275.75 / 259.65 |
| Window only | 21 Gbit/s | 2.876 / 2.924 | 86.046 / 85.801 | 275.01 / 259.13 |
| Window only | Unlimited | 2.350 / 3.021 | 96.170 / 94.036 | 286.70 / 249.04 |
| Both | 1 Gbit/s | 0.943 / 0.981 | 4.594 / 0.772 | 110.59 / 89.31 |
| Both | 4 Gbit/s | 2.594 / 3.165 | 34.461 / 20.069 | 311.44 / 276.34 |
| Both | 21 Gbit/s | 2.674 / 3.206 | 87.071 / 84.488 | 325.73 / 265.03 |
| Both | Unlimited | 2.328 / 3.317 | 95.988 / 93.705 | 320.10 / 262.37 |
| Baseline after | 1 Gbit/s | 0.978 / 0.978 | 0.931 / 0.895 | 96.44 / 96.83 |
| Baseline after | 4 Gbit/s | 1.926 / 1.730 | 51.046 / 56.080 | 223.02 / 213.47 |
| Baseline after | 21 Gbit/s | 2.158 / 1.854 | 89.584 / 91.041 | 232.23 / 220.10 |
| Baseline after | Unlimited | 2.198 / 1.757 | 96.164 / 96.856 | 228.58 / 216.04 |

The repeated baseline varies substantially: unlimited goodput rises
29.6 / 10.3% between its two observations. The rate-only result falls within
that range, so this run cannot establish a rate-only gain. The window override
exceeds both baselines at the 4G and 21G points and nearly eliminates receive
admission pressure. This implicates the window and its interaction with
scheduling/recovery; it does not justify bypassing congestion control.

Forward goodput still falls under unlimited load: 23.0% below the window-only
4G peak and 13.0% below the combined override's 21G peak. Reverse goodput rises.
Even the combined override reaches only 2.33 / 3.32 Gbit/s unlimited. No
CPU ceiling or overload plateau is established.

| Unlimited build | Admission pressure L / R | Queue drops L / R | Expiry L / R | Socket overflow L / R | Repairs L / R |
| --- | --- | --- | --- | --- | --- |
| mode0 | 9950 / 433 | 2239 / 24355 | 1366205 / 1937595 | 0 / 0 | 126 / 0 |
| rate | 24756 / 5719 | 1618 / 24021 | 1120774 / 1787293 | 0 / 0 | 229 / 109 |
| window | 0 / 215 | 2767 / 31785 | 808346 / 317347 | 144 / 14 | 0 / 11627 |
| both | 0 / 0 | 4213 / 28434 | 785360 / 259454 | 142 / 27 | 8880 / 11683 |
| repeat | 14718 / 1277 | 1577 / 24058 | 728853 / 1618418 | 0 / 0 | 209 / 199 |

At unlimited load, unsent transmit expiry is 734,600 / 226,486 with the window
override and 769,315 / 220,271 with both. Incomplete receive expiry falls to
2,233 / 5,200 and 1,711 / 596 respectively; completed receive expiry remains
zero. TAP ingress drops are still millions of source SKBs. These counters have
different units and cannot provide an exact frame-loss sum.

Window and combined overrides introduce outer socket overflow, including
144 / 14 and 142 / 27 events under unlimited load. Every point has zero
corrupt, duplicate, wrong-run or too-old application records, inner UDP errors
and outer fragments. The largest reordered fraction is 0.086731%.
Boundary snapshots do not show whether the 8 MiB window was reached during
load; ProbeRTT and PTO remain possible constraints.

Code review also confirms at most one grant per path group per owner pass:
all requests use the same timestamp, and a successful grant advances the next
eligible send time. That fact does not establish its performance cost. Exact
grant sizes, epoch occupancy and sampled handoff/service delays are the next
measurements.

[Raw results](../../benches/tap-controller-limits.json) retain actual offered load,
thread CPU and all drop counters. The
[diagnostic patch](../../benches/controller-limits-diagnostic.patch) reproduces each
compile-time override. Both original performance targets remain open.

## Liveness probes under DATA pressure (November 7)

A deterministic kernel regression reproduced a scheduling defect: the timer
advanced a due liveness probe by one second even when a busy DATA flight
prevented creating the probe request. Repeated visits also favored the first
session. The fix preserves due work while the flight is busy and rotates
sessions when it returns, before fresh DATA. History pressure retries after
1 ms; unavailable flights do not force a busy timer loop. PTO probes retain
priority and all congestion accounting remains active.

The regression fails on the preceding implementation and passes with the fix.
Two additional cases cover pinned history, barriers, missing sockets and delayed
flight return. The combined tree passes 346 all-feature and 337 default release
tests, Clippy, formatting and all 73 kernel library checks on Linux 6.8.
The combined Linux 6.8 runtime sequence also passes all three tests. The isolated
liveness candidate passes all 30 sender kernel checks on Linux 7.0.

The Linux 7.0 full runtime sequence passed twice, then failed again at the
original single-frame post-address-migration assertion. Its two-second frame
deadline and five-second generation wait were unchanged. The liveness defect
is independently verified; it does not fully explain the migration failure.
No throughput gain is claimed for this fix. Further diagnostics must distinguish
unsent frames from successfully submitted frames missing before receive admission.

A later test-only capture keeps the production library byte-for-byte unchanged
and samples existing counters only after the original timeout. It fails on its
first Linux 7.0 sequence: the target lane has zero submitted outer bytes, zero
send grants and one never-submitted transmit expiry, while both sessions report
carrier up and generation 2. There are no grant cancellations, expired grants
or partially/fully submitted expiries on that lane. This occurrence stalls
before physical DATA transmission. Nine earlier runs with added diagnostic
gauges passed; those passes do not clear the uninstrumented failure.
The remaining investigation concerns request/grant, feedback and migration state.

## Bounded pacing-credit experiment (November 7)

A diagnostic candidate retains elapsed pacing credit up to one existing send
quantum. The current pacer instead starts the next interval at grant issuance,
so a late owner turn loses elapsed credit. The candidate changes no congestion
window, outstanding reservation limit, grant lifetime or PTO rule, and never
refunds unused reservations. Its unit tests demonstrate recovery of late
partial-quantum opportunities and bounded bursts. It passes 351 release tests,
Clippy and 68 kernel library checks.

Three sequential release sweeps compare the baseline, candidate and baseline
again, using the same twenty-second QinQ profile. No live snapshots, local
builds, local kernel tests or Git packing overlapped measurement. Kernel checks
ran on a separate machine.

| Build | Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | Daemon CPU % L / R |
| --- | --- | --- | --- | --- |
| baseline-before | 1 Gbit/s | 0.956 / 0.957 | 0.981 / 0.928 | 101.24 / 95.55 |
| baseline-before | 4 Gbit/s | 1.781 / 1.610 | 54.784 / 59.162 | 211.24 / 205.30 |
| baseline-before | 21 Gbit/s | 1.786 / 1.652 | 91.354 / 91.892 | 209.55 / 201.44 |
| baseline-before | Unlimited | 1.759 / 1.609 | 96.956 / 96.775 | 199.41 / 198.37 |
| candidate | 1 Gbit/s | 0.979 / 0.980 | 0.987 / 0.888 | 100.64 / 92.88 |
| candidate | 4 Gbit/s | 1.827 / 1.607 | 53.615 / 59.244 | 214.89 / 206.28 |
| candidate | 21 Gbit/s | 1.731 / 1.559 | 91.624 / 92.373 | 206.98 / 200.79 |
| candidate | Unlimited | 1.683 / 1.495 | 96.961 / 96.972 | 197.67 / 192.23 |
| baseline-after | 1 Gbit/s | 0.979 / 0.979 | 0.941 / 0.903 | 99.75 / 94.95 |
| baseline-after | 4 Gbit/s | 1.811 / 1.569 | 53.966 / 60.188 | 208.66 / 206.68 |
| baseline-after | 21 Gbit/s | 1.805 / 1.631 | 91.258 / 92.054 | 213.26 / 207.03 |
| baseline-after | Unlimited | 1.823 / 1.638 | 96.825 / 96.591 | 208.66 / 203.02 |

The candidate's unlimited goodput is below both baseline observations:
4.3–7.6% lower forward and 7.1–8.7% lower reverse. Admission pressure is
16,593 / 1,469, compared with 6,843 / 391 before and 13,830 / 2,464 after.
Candidate queue drops are 2,481 / 24,455 and expiry totals
1,409,521 / 2,101,558; unsent transmit frames account for
1,175,411 / 1,780,018 of those expiries. TAP ingress drops number
2,077,129 / 1,809,408 source SKBs. No completed receive frame expires.

All twelve points have zero outer socket overflow, outer UDP errors, outer
fragments, inner UDP errors and invalid or duplicate application records.
The largest reordered fraction is 0.005361%. These twenty-second runs do not
establish confidence intervals, but provide no reason to adopt the candidate.
It remains an unapplied diagnostic patch. Full-quantum requests exhaust its
credit, so this result does not rule out recurring owner scheduling delay as
a bottleneck. Controller rate/window limits and service delay still need
separate measurements.

Raw results, hashes and CPU/drop attribution are in
[benches/tap-pacing-credit.json](../../benches/tap-pacing-credit.json); the exact
candidate is [benches/pacing-credit-diagnostic.patch](../../benches/pacing-credit-diagnostic.patch).
Both performance targets remain unmet.

## DATA-quoted Packet Too Big validation (November 7)

Remote ICMPv6 size reports now use retained successful transmission history
when no live probe matches. The lookup checks the receiving transmit socket's
destination, current session/path/generation and all 48 quoted header bytes,
including actual submitted length. It uses the existing cookie index and
packet-history lookup without allocation or a history scan. An accepted
error-queue entry samples the clock after I/O, since a successful send can
postdate the worker turn's original timestamp. Unsent reservations are rejected. A per-path timestamp rejects retained quotes
older than a later confirmation, reduction or black-hole reset.

The release kernel suite passes 70 checks, including real DATA transmission
followed by forged and valid ICMPv6 quotes, every quoted-byte mutation,
truncation, wrong ownership/path/generation, unsent and canceled reservations.
Pure tests cover replay after reduction and reconfirmation, future timestamps,
and sub-baseline hints. The existing short routed/GSO PMTU test also passes. The two sent-history
kernel tests and the live-probe quote test pass on Linux 7.0 as well.
This change has no throughput measurement and does not clear the migration
failure or either performance gate.
A later Linux 7.0 run with the liveness fix also passes the full routed
9000→1500→1280→9000 sequence in 649.92 seconds, including the real upward
retry and all outer-fragmentation assertions.

## Recovery pressure diagnostics and kernel recheck (November 7)

Counters now partition `expired_frames` into unmaterialized source children,
materialized unsent/partial/full transmit frames, incomplete receive frames,
and completed frames awaiting TAP. The six subsets retain the existing total
and publish at worker, session and lane scope. Worker-only counters also report
cleanup budget exhaustion and peak queue depth, report-staging continuations,
and mapping-capacity versus changed-selection rejection. Updates add no clocks,
allocations, syscalls or scans. Tests verify exact classification, publication,
reset and repeated-cleanup behavior. The diagnostic build passes 345 all-feature
and 336 default release tests, Clippy, 30 targeted kernel checks and the
two-loss relay. Three sixty-second QinQ points with five live daemon snapshots
per point still deliver only 1.57–1.89 Gbit/s. These are diagnostic observations;
snapshot formatting may affect scheduling. No local compilation, kernel tests
or Git packing overlapped measurement. Separate-machine migration tests did.

| Offered each way | Delivered Gbit/s L→R / R→L | Missing % L→R / R→L | Daemon CPU % L / R |
| --- | --- | --- | --- |
| 21 Gbit/s | 1.785 / 1.571 | 91.426 / 92.363 | 210.24 / 204.41 |
| Unlimited | 1.775 / 1.612 | 96.967 / 96.974 | 207.04 / 202.38 |
| 21 Gbit/s return | 1.888 / 1.670 | 90.948 / 91.895 | 215.37 / 209.50 |

The unlimited point attributes expiry as follows. These are daemon-side counts,
not direction-specific application loss totals; a daemon both transmits and
receives.

| Expiry class | Left | Right |
| --- | ---: | ---: |
| Unmaterialized source children | 312 | 176 |
| Materialized, never submitted | 3,137,519 | 4,822,323 |
| Partially submitted | 58,979 | 78,272 |
| Fully submitted, ACK incomplete | 553,012 | 738,639 |
| Incomplete receive frame | 76,855 | 58,647 |
| Complete frame awaiting TAP | 0 | 0 |
| Total | 3,826,677 | 5,698,057 |

All six subsets sum exactly to the total in all three runs. Unsent transmit
frames dominate expiry. Fully submitted expiry can occur after successful TAP
delivery; partial expiry is only an upper bound on orphaned receive frames.
This establishes where retention ends, not why the sender fails to drain it.

Cleanup yields 837 / 833 times in the unlimited run, with lifetime peak depths
186 / 183. Across all three runs the largest worker peak is 186. Mapping-capacity
and changed-selection rejections remain zero. Those observations do not support
an unbounded cleanup backlog or exhausted recovery mappings as the bottleneck.
Staging yields 69,527 / 36,937 times for 635,174 / 659,458 reports. Its scheduling
cost remains a candidate, not a measured cause.

Unlimited admission pressure is 37,605 / 4,427, queue drops 6,004 / 72,632
(including 1,298 / 488 ACK-buffer drops), and TAP ingress drops
6,525,183 / 5,821,140 source SKBs. Repairs number 219 / 0. Live samples show
persistent receive occupancy on some workers, including up to 64 retained
frames, while others remain nearly empty. No completed receive frame expires.
Receiver pressure remains relevant, but cannot explain the millions of unsent
transmit expiries on its own.

All three runs have zero outer socket overflow, outer UDP errors, inner UDP
errors, outer fragments, corrupt records and duplicate inner delivery. Complete
frame reordering reaches 0.00202%. The container cgroup reports no CPU quota
and zero throttling; ancestor restrictions were not inspected.
[Raw measurements](../../benches/tap-recovery-counters.json) retain worker deltas,
live gauges and cgroup readings; [the diagnostic patch](../../benches/recovery-live-snapshots.patch)
reproduces the sampling. An excluded pilot signaled receivers during load and
exhausted their two-sample storage, truncating its goodput interval to ten
seconds. The corrected runs signal receivers only at the interval boundaries.

The broader recheck found a post-address-migration forwarding timeout at
`tests/linux_runtime.rs:637` on both Linux 6.8 and Linux 7.0. The affected test
sends one frame after both peers publish newer generations; that frame did not
arrive within two seconds. A focused Linux 7.0 repeat passes, so the cause is
not yet established. Do not treat the full runtime matrix as passed. A quiet
failure snapshot shows the target on lane 2: its 176-byte DATA datagram and
21 baseline probes were submitted, but their bytes did not appear in receiver
worker totals. A separate lane's unsent expiry was unrelated background traffic.
The target therefore was not held behind the shared path group's backed-off
PTO. Receiver totals increment before protocol admission, so tag checks alone
cannot explain the missing bytes. Destination/socket selection, kernel drops
and unread socket queues remain under investigation. Two runs with early
transport tracing passed; that tracing may perturb the race.

The corrected Linux 7.0 fixture passes 66 library checks, foundation, short
PMTU, external rename/move, two-loss recovery, CLI and generator tests. The
first fixture attempt omitted loopback setup inside its private namespace;
its address-binding failures were harness errors. The diagnostic Linux 6.8
build passes 68 library checks, foundation, short PMTU, rename/move and two-loss
recovery before the same migration timeout. Both long routed PMTU checks pass: 649.92 seconds on Linux 7.0 and 653.57
seconds on Linux 6.8. Each confirms 9000→1500→1280→9000 with returned PTB,
filtered PTB and the real upward-retry interval, without outer fragments or
capture drops. This does not clear the separate migration failure.

## ACK admission and ordinary loss fairness (November 7)

Continuous duplicate ACK input could indefinitely postpone ordinary loss
detection, even after an accepted ACK proved a packet eligible for repair.
A deterministic worker regression reproduces this on `2765533`. ACK admission
now waits for the accepted batch and its resulting finite loss passes. A scan
already in progress finishes before a fresh pass applies newer ACK evidence.
The fix adds a per-lane pass count and an aggregate count, with no allocation
or new full-table scan. Accepted ACK transactions still finish before loss.

The regression covers multi-report ACKs, accepted ACKs on another lane, delayed
report returns, ordinary/explicit loss-scan crossover, resumption of waiting ACKs,
and generation replacement after an empty-history scan. All 25 sender kernel
checks and the two-loss/late-original runtime relay pass, along with 344
all-feature and 335 default release tests, Clippy and formatting.

[Twelve release observations](../../benches/tap-loss-fence.json) retain the preceding
QinQ profile, generator and placement. The ascending twenty-second sweep is:

| Requested Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| 0.50 | 0.49 / 0.49 | 0.94 / 0.78 | 53.27 / 48.84 |
| 1.00 | 0.98 / 0.96 | 0.06 / 1.75 | 100.10 / 94.42 |
| 2.00 | 1.79 / 1.95 | 9.62 / 1.61 | 194.50 / 178.97 |
| 3.00 | 1.82 / 1.71 | 38.09 / 42.18 | 211.94 / 201.08 |
| 4.00 | 2.04 / 1.65 | 47.99 / 58.00 | 223.38 / 211.49 |
| 8.00 | 1.79 / 1.62 | 77.33 / 79.47 | 212.04 / 203.60 |
| 16.00 | 1.77 / 1.57 | 88.77 / 89.96 | 208.67 / 200.00 |
| 21.00 | 1.72 / 1.53 | 91.48 / 92.22 | 203.97 / 194.82 |
| Unlimited | 1.80 / 1.64 | 96.85 / 97.01 | 209.10 / 203.12 |

Unlimited delivery is 11.73 / 15.58% below each direction's observed peak.
Only the 0.5G point keeps both missing fractions below 1%. The sixty-second
sequence retains the same daemon processes across all three points:

| Requested Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| 21.00 | 1.82 / 1.58 | 91.26 / 92.28 | 212.34 / 205.66 |
| Unlimited | 1.82 / 1.64 | 96.85 / 97.11 | 209.62 / 202.64 |
| 21.00 | 2.23 / 1.80 | 89.26 / 91.34 | 230.64 / 218.50 |

The unlimited point is 12.08 / 3.88% slower than the preceding batch-fairness
build's 2.07 / 1.70 Gbit/s. The return point improves, showing substantial
within-sequence variation. This correctness fix establishes neither a general
throughput gain nor an overload plateau.

At sixty-second unlimited load, endpoint L/R reports 6,424,733 / 6,202,688
TAP ingress SKB drops, 5,123 / 71,885 worker queue drops (including 717 / 481
ACK-buffer drops), 3,597,801 / 5,475,889 expired frames, 38,679 / 7,047
admission-pressure events and 362 / 238 submitted repair records. All twelve
observations have zero outer socket overflow, inner UDP receive errors,
corrupt or duplicate inner records and outer fragmentation. Complete-frame
reordering peaks at 0.00424%.

Expiry currently merges unmaterialized source children, materialized transmit
frames and receive frames. It cannot establish how many incomplete receive
slots resulted from sender abandonment. Bounded cleanup and coverage staging
can also span turns before buffers or shared inflight charges are released;
their contribution remains unmeasured. The next diagnostic separates expiry
classes and counts actual cleanup, staging and mapping-pressure events.
Missing FRAME_ABANDON is a verified orphan-slot mechanism, but its measured
contribution is still unknown.

## Bounded payload recovery integration (November 7)

The release runtime now retains submitted payloads and selectively repairs
missing byte ranges, with at most two repairs per byte. It reuses the existing
coverage state, piece journal and shared grant/accounting path. Packet mappings
are reserved before I/O; partial sends commit only their successful prefix.
ACK and retirement coverage changes finish before sampling handles can be reused.
Loss keeps mappings available for late original ACKs. Frame cleanup and report
processing have fixed work budgets, and repairs retain the original frame ID,
lane and deadline.

The new bidirectional runtime regression drops each target frame's original
prefix and first repair, then requires delivery through the second repair.
Replaying the original afterward must not duplicate TAP delivery. The same
fixture on `91c28ac` completes handshake and warmup but times out waiting for the
lost frames; the recovery build passes with zero hot-path allocations or
deallocations. Separate worker tests cover packed mapping budgets, late ACK
cancellation, partial sends, fresh-data FIFO order under mapping pressure,
reserved repair capacity and connection cleanup.

The build passes 344 all-feature and 335 default-feature release tests, both
Clippy configurations, formatting, and 69 short Linux 6.8 kernel/runtime checks.
These include external TAP renames and namespace moves, peer restart, a
bidirectional frame storm, the CLI and load generator. The three-session stress
fixture now explicitly permits 512 MiB because its recovery storage exceeds the
unchanged 256 MiB default. A separate accounting regression verifies that the
normal eight-worker/eight-lane configuration fits the default and that larger
configurations require an explicit ceiling.

The release daemon SHA-256 is
`d142c0b4d699c0c1f0d13e8cd99e4057c972c631ac5e68bd888d7f289a058f2b`.
The rate sweeps below expose a regression. Sustained independent/burst-loss
tests, the long routed-PMTU test and the Linux 7.0 matrix remain to be rerun on
this build. Fresh-data journal pressure can still request an unusable grant
before yielding it; profiling must determine its cost.
The `repairs` counter now counts successfully submitted repair DATA records.
Sender expiry can occur after peer TAP delivery if feedback is lost, so expiry
counts cannot be treated as an exact count of missing inner frames.

## Recovery-build overload regression (November 7)

[Fifteen release observations](../../benches/tap-runtime-recovery.json) compare
`d9867fa` with the preceding production binary. The profile remains eight
workers, sixteen flows each way, QinQ, 1522-byte frames, 44-segment input batches,
500-entry TAP queues and active discovery capped at 1452-byte outer UDP payloads.
No compilation or other tests overlapped measurement. CPU 100% means one core;
goodput excludes drain, while missing fractions and counter deltas include it.

| Requested Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| 0.5 | 0.49 / 0.49 | 0.01 / 0.08 | 50.89 / 47.77 |
| 1 | 0.99 / 0.97 | 0.04 / 1.81 | 97.48 / 94.06 |
| 2 | 1.91 / 1.88 | 3.05 / 4.26 | 195.10 / 181.63 |
| 3 | 1.81 / 1.71 | 38.91 / 42.59 | 213.86 / 199.02 |
| 4 | 1.85 / 1.71 | 52.84 / 56.56 | 219.59 / 211.15 |
| 8 | 2.13 / 1.72 | 72.48 / 77.82 | 220.54 / 212.09 |
| 16 | 1.89 / 1.74 | 87.65 / 88.63 | 214.88 / 206.51 |
| 21 | 2.33 / 1.93 | 88.72 / 90.69 | 232.44 / 222.52 |
| Unlimited | 1.82 / 1.65 | 96.81 / 96.91 | 213.99 / 208.85 |

Unlimited goodput falls 21.9% forward and 14.4% reverse from the 21G point.
Only the 0.5G point keeps both missing fractions below 1%.

The matched sixty-second sequences use the same generator and harness, with
baseline first and recovery second. Each sequence keeps its daemons and sockets
through 21G, unlimited, then 21G again.

| Build / requested Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % | Admission pressure L/R |
| --- | ---: | ---: | ---: | ---: |
| Baseline / 21 | 2.40 / 2.61 | 88.40 / 87.41 | 229.45 / 220.63 | 0 / 0 |
| Baseline / Unlimited | 2.38 / 2.50 | 95.76 / 95.41 | 220.81 / 214.47 | 0 / 0 |
| Baseline / 21 return | 2.38 / 2.65 | 88.60 / 87.31 | 228.32 / 220.83 | 0 / 0 |
| Recovery / 21 | 1.96 / 1.75 | 90.50 / 91.55 | 223.67 / 214.07 | 43,608 / 12,128 |
| Recovery / Unlimited | 2.16 / 1.79 | 96.18 / 96.79 | 229.63 / 218.57 | 42,265 / 9,850 |
| Recovery / 21 return | 2.13 / 1.82 | 89.77 / 91.28 | 232.66 / 220.00 | 44,909 / 10,695 |

The longer recovery sequence does not fall under unlimited load, but its
unlimited goodput is 9.1 / 28.6% below the matched baseline. This does not
establish an overload plateau.

At the recovery sixty-second unlimited point, endpoint L/R reports
6,255,453 / 6,062,004 TAP ingress SKB drops, 4,100 / 72,212 worker queue drops
(including 79 / 55 ACK-buffer drops), 2,368,700 / 4,811,904 expired frames and
42,265 / 9,850 admission-pressure events. Only 472 / 162 repair DATA records
were submitted. All fifteen observations have zero outer socket overflow,
inner UDP receive errors, corrupt or duplicate inner frames and outer IPv6
fragmentation. Some recovery observations reorder complete frames; the JSON
retains these counts.

Two mechanisms are verified from code. The sender shortens each materialized
frame's deadline using RTT, while its queued source still lives for 100 ms.
It can therefore expand and checksum GSO children already past their shorter
deadline. Also, sender expiry frees local payloads without emitting
FRAME_ABANDON; a partially transmitted frame can retain a receiver slot until
the receiver's independent 100 ms deadline. The amount each mechanism contributes
to measured loss and pressure is not yet isolated. Duplicate-piece counts
include local retries of packed datagrams after pressure relief, so they cannot
be attributed wholesale to network repair.

The first ascending attempt exited with ConnectionRefused before producing a
complete dataset. Its failure logs were not retained, leaving the cause
unconfirmed. The table reports the complete retry; subsequent wrappers retain
artifacts on failure before deleting their containers.

## Reject expired sources before expansion (November 7)

The transmit owner now applies the RTT lifetime once before admitting a source.
All expanded children inherit it. Previously, the source could remain queued
for 100 ms while each materialized child received a shorter deadline and was
discarded after header/checksum work. Regressions fail on `d9867fa` and pass
with the fix, covering plain/GSO input, local/foreign ownership, queued children,
RTT changes and exact buffer-credit return. The change passes 344 all-feature
and 335 default-feature release tests, both Clippy configurations, formatting
and four targeted kernel checks.

[Twelve release observations](../../benches/tap-source-deadline.json) use the same
profile as the recovery-build comparison. They establish no general throughput
gain. The source fix does not resolve admission pressure or the overload decline.

| Requested Gbit/s each way, 20 seconds | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| 0.5 | 0.49 / 0.49 | 0.82 / 0.01 | 50.07 / 46.91 |
| 1 | 0.97 / 0.98 | 1.61 / 0.85 | 100.39 / 93.15 |
| 2 | 1.95 / 1.95 | 1.79 / 1.55 | 196.29 / 175.80 |
| 3 | 2.26 / 1.81 | 23.35 / 38.99 | 230.76 / 212.86 |
| 4 | 1.98 / 1.68 | 49.70 / 57.33 | 222.59 / 211.84 |
| 8 | 2.16 / 1.84 | 72.57 / 76.65 | 231.58 / 220.45 |
| 16 | 2.31 / 1.83 | 85.31 / 88.37 | 235.63 / 221.47 |
| 21 | 1.87 / 1.73 | 90.94 / 91.62 | 219.99 / 208.71 |
| Unlimited | 2.02 / 1.72 | 96.49 / 96.78 | 221.17 / 212.61 |

| Requested Gbit/s each way, 60 seconds | Delivered Gbit/s | Missing after drain % | Daemon CPU % | Admission pressure L/R |
| --- | ---: | ---: | ---: | ---: |
| 21 | 1.90 / 1.81 | 90.91 / 91.31 | 222.69 / 213.07 | 36,958 / 14,038 |
| Unlimited | 1.78 / 1.68 | 96.85 / 96.86 | 220.28 / 203.99 | 41,966 / 7,010 |
| 21 return | 2.04 / 1.72 | 90.21 / 91.76 | 224.10 / 213.37 | 42,143 / 9,043 |

The sixty-second unlimited point has thirteen inner UDP receive-buffer errors
at the right receiver; all other inner error deltas are zero. All twelve points
have zero outer socket overflow, outer fragmentation, corrupt or duplicate
inner frames. Reordering and all drop counters remain in the JSON. The daemon
SHA-256 is
`95a130265740033ec8e6cd906f2f429abc5f81c3b9cd86c628b02edde5957ac4`.

Further source inspection identifies a separate starvation path: class selection
runs only when a transmit batch becomes empty. Continuous refill can keep a
fresh batch nonempty while repairs wait, or vice versa. This needs its own
regression and controlled measurement; the deadline results do not isolate it.

## Bound fresh/repair batch service (November 7)

Continuous refill could keep a fresh batch nonempty forever, preventing queued
repairs from being selected. The same problem affected fresh frames behind
continuous repairs. A worker regression reproduces the fresh-data case on
`34c43c4`: after 129 actual UDP transmissions, the waiting repair has not
been submitted. The fix stops refilling a nonempty batch while the opposite
class waits. Existing frames, live plans and partial-grant suffixes drain before
the normal class switch.

The regression now passes in both directions, with zero expiry or grant
cancellation. The change passes 344 all-feature and 335 default release tests,
Clippy, formatting, 23 sender kernel tests and the end-to-end two-loss/late-original
recovery test. No buffer, deadline or grant limit was enlarged.

[Twelve release observations](../../benches/tap-repair-fairness.json) retain the same
QinQ profile. The defect is reproduced and fixed, but throughput remains far
below target and the measurements establish no general performance gain.

| Requested Gbit/s each way, 20 seconds | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| 0.5 | 0.49 / 0.49 | 0.95 / 0.87 | 51.43 / 48.18 |
| 1 | 0.97 / 0.98 | 1.79 / 0.92 | 101.04 / 93.42 |
| 2 | 1.93 / 1.94 | 2.65 / 1.83 | 200.15 / 180.69 |
| 3 | 1.83 / 1.78 | 37.89 / 40.02 | 218.89 / 203.21 |
| 4 | 2.18 / 1.83 | 44.54 / 53.57 | 229.99 / 219.89 |
| 8 | 2.09 / 1.66 | 73.40 / 79.00 | 224.85 / 213.86 |
| 16 | 2.22 / 1.85 | 85.89 / 88.21 | 229.75 / 221.83 |
| 21 | 2.31 / 1.68 | 88.84 / 91.86 | 230.05 / 218.07 |
| Unlimited | 2.08 / 1.79 | 96.39 / 96.84 | 223.96 / 213.91 |

| Requested Gbit/s each way, 60 seconds | Delivered Gbit/s | Missing after drain % | Daemon CPU % | Admission pressure L/R |
| --- | ---: | ---: | ---: | ---: |
| 21 | 2.04 / 1.73 | 90.20 / 91.69 | 223.43 / 217.39 | 34,645 / 10,745 |
| Unlimited | 2.07 / 1.70 | 96.44 / 96.98 | 222.66 / 214.68 | 43,811 / 8,259 |
| 21 return | 2.14 / 1.74 | 89.75 / 91.68 | 228.39 / 217.55 | 50,609 / 10,386 |

Unlimited goodput in the ascending sweep is 10.0 / 8.0% below each direction's
peak. The sixty-second unlimited point submits 979 / 126 repair DATA records,
versus 136 / 81 in the preceding source-deadline run, but admission pressure
remains high. All twelve points have zero socket overflow, inner UDP receive
errors, corrupt or duplicate inner frames and outer fragmentation. Complete-frame
reordering and per-worker drop counters are retained in the JSON.

The daemon SHA-256 is
`1b647b8e47a5ed3b363cfd40a1fd39bf748607f7b93d0392df259bb09d8d012b`.
A separate review found that continuous ACK admission can defer ordinary loss
scans. That hypothesis needs a distinct regression and measurement.

## Sender integration verification (November 7)

DATA, PMTU and liveness probes now request shared pacing/window grants.
The earlier throughput tables measured the runtime before this integration;
they do not measure its cost. The first post-integration sweep below records
a severe regression.

Initial release integration tests exposed small-burst stalls: one run delivered
18 of 32 frames before the remaining sender frames expired. Admission pressure,
socket overflow and worker queue drops were zero in that observation.
Code inspection and targeted regressions found that blocked PMTU requests could
retain a worker's sole flight buffer, and held ordinary requests could prevent
PTO probes from running. The owner now returns blocked PMTU requests and preempts
ungranted ordinary work when dispatching a PTO probe. Tests also cover partial
commit continuation, bounded ACK processing, control packets overtaking deferred
DATA, and connection-generation changes. These fixes close specific scheduling
defects; they do not establish an overload plateau.

The release runtime test now passes its 512-frame burst/USO allocation checks,
a ten-second mixed-frame storm and reconnection. One storm observation injected
1,294,336 frames each way and received 475,906 / 522,958, with no payload
corruption or duplicate delivery. Worker queue-drop counters were
181,796 / 176,203. This is a correctness stress test with mixed frame lengths,
not a controlled goodput or CPU measurement; its losses remain substantial.
No throughput or CPU improvement follows from this stress test.

The foreign-rename/namespace-move test also passes after waiting for new-generation
ACK progress. In one release run that took 5.35 seconds after carrier returned:
the unchanged path group retains PTO backoff after the remote daemon's outage.
The test bounds this wait and then checks both frame sizes in both directions.
A new handshake does not itself reset congestion or PTO state.

Routed discovery also exposed a probe-sizing deadlock after silent MTU reduction:
a 5140-byte candidate fit the pacing burst but exceeded the 5120-byte congestion
window. It could never receive permission to send. Candidates now fit both the
burst and the total window, without raising the confirmed DATA limit. A regression
reproduces this exact mismatch and verifies that the resized probe receives a grant.
The release routed test then passed 9000 → 1500 → 1280 → 9000, including
returned and filtered PTB, the normal upward retry and no outer fragmentation.
Default-feature tests, the all-feature release suite, kernel regressions,
Clippy and the Rust 1.89 compatibility check pass. These checks establish correctness for the
tested cases, not a throughput improvement.

Further controlled release rate sweeps, unlimited-load profiling, general
application-limited detection and runtime payload repair remain required.
Grant issuance, expiry and cancellation counters now distinguish send
permission failures from admission pressure, queue drops and socket overflow.

The loss-before-PTO barrier now waits for send commits, every worker's bounded
loss scan and the final report return. Third-expiry forced loss settlement also
finishes before probes. Saturated handoffs retain per-destination message order.
The combined barrier and rejected-grant fix pass 322 release tests, 51 short
kernel tests and the routed 9000 → 1500 → 1280 → 9000 test (651.69 seconds),
plus Clippy and Rust 1.89 checks. The routed test verifies no outer fragments.
One reconnect needed 28.90 seconds after carrier returned before new-generation
ACK progress; that service delay remains a gap despite the regression test passing.

## First paced sender sweep (November 7)

[Four release observations](../../benches/tap-sender-integration.json) measure
`c999431` with eight workers per daemon, sixteen flows each way, QinQ,
1522-byte frames, 44-segment generator batches, 500-entry TAP queues and a
1452-byte outer UDP ceiling. Each point lasts twenty seconds; the same daemons
and sockets persist through the sweep. Builds and other tests were stopped
during measurement.

| Requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| 16 | 15.95 / 15.94 | 0.69 / 0.67 | 95.46 / 95.59 | 164.59 / 156.73 |
| 21 | 20.95 / 20.84 | 0.76 / 0.70 | 96.29 / 96.56 | 169.40 / 163.17 |
| Unlimited | 59.51 / 53.62 | 0.75 / 0.71 | 98.71 / 98.65 | 170.55 / 167.50 |
| 16 return | 15.98 / 15.93 | 0.73 / 0.73 | 95.29 / 95.35 | 167.57 / 171.58 |

This is a severe integration regression, not a CPU-limited plateau. Earlier
sixty-second expiry runs reached 7.76 / 16.70 Gbit/s at 21G requested, but other
sender changes and duration differ, so that comparison does not isolate a cause.

All four points have zero admission pressure, outer socket overflow, inner UDP
receive errors, invalid records, duplicates, reordering and outer fragmentation.
At 21G, endpoint L/R counters report 770,589 / 757,044 TAP TX drops,
111,842 / 228,251 expired frames, and 5,890 / 14,609 worker queue drops.
Of 164,797 / 167,474 received send grants, 1,047 / 865 expired and
14,533 / 19,015 were canceled. These units differ; they cannot be summed into
an exact frame-loss total. Final pacing gauges were sampled after draining and
must not be used as steady-load controller rates.

## Refresh overtaken sender identities (November 7)

[The matched release sweep](../../benches/tap-sender-refresh.json) uses the fairness
build plus local refresh of unsent packet numbers. Feedback keeps its scheduling
priority. DATA headers, History reservations and sampler identities move together
under the original grant; payloads, byte limits and deadlines stay unchanged.
History pressure returns the unused grant and retains the frame for retry.

Three regressions fail with the previous send path and pass with refresh:
steady feedback, a pacing-held request, and a permit behind a full bounded
message turn. Further tests cover trimmed grants with actual ACK accounting,
probe reply identity, pressure retry, validation before mutation and packet-number
exhaustion. The build passes 332 release tests, default-feature tests, Clippy,
Rust 1.89 and 58 container tests. Routed PMTU confirms every lane through
9000→1500→1280→9000 in 650.77 seconds, including returned and filtered PTB,
the normal 600-second upward retry and zero outer fragmentation.
Foreign-move reconnect ACK readiness takes 22.59 seconds; this delay remains open.

| Requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| 16 | 16.00 / 15.96 | 0.73 / 0.80 | 95.22 / 94.74 | 174.72 / 152.70 |
| 21 | 20.98 / 20.97 | 0.83 / 0.80 | 95.93 / 96.11 | 160.05 / 150.62 |
| Unlimited | 60.51 / 57.34 | 0.84 / 0.81 | 98.58 / 98.55 | 161.42 / 151.68 |
| 16 return | 15.99 / 15.98 | 0.83 / 0.79 | 94.70 / 94.91 | 158.98 / 152.15 |

At 21G, coordinator cancellations fall from 33,305 / 30,204 to 1 / 1.
Total grants are 142,549 / 139,904, with 1,147 / 650 expired and 10 / 9 canceled.
This verifies the cancellation fix, but goodput does not improve: the previous
fairness build delivered 0.86 / 0.83 Gbit/s. Cancellation alone therefore does
not explain the remaining sender regression.

TAP TX drops are 769,134 / 762,668, frame expiries 8,482 / 16,742, and worker
queue drops 234 / 7,151 at 21G. All four points have zero admission pressure,
outer socket overflow, inner UDP errors, invalid records, duplicates, reordering,
out-of-window/wrong-run records and outer fragments. Counts have different units
and cannot be added into an exact loss total. Placement, duration, load-generator
binary and release options match the fairness sweep; no builds or tests overlap
measurement. Grant scheduling and controller limitation still need attribution.

## Larger burst after identity refresh: still an experiment (November 7)

[The normal-release cap64 candidate](../../benches/tap-sender-refresh-cap64.json)
changes only the three DATA burst limits from 16 to 64 maximum datagrams.
BBR's runtime quantum still caps the combined outstanding allowance at 64 KiB.
Packet MTUs, congestion windows, grant lifetimes and buffer sizes are unchanged.
The candidate passes 332 release tests, Clippy and 57 short container/probe tests.

| Requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| 16 | 15.99 / 15.90 | 1.60 / 1.49 | 89.81 / 90.46 | 184.17 / 173.08 |
| 21 | 20.99 / 20.73 | 1.37 / 1.56 | 93.34 / 92.32 | 195.89 / 162.43 |
| Unlimited | 59.42 / 52.31 | 1.09 / 1.58 | 98.14 / 96.93 | 201.68 / 162.67 |
| 16 return | 15.97 / 15.90 | 1.55 / 1.52 | 90.14 / 90.30 | 191.00 / 174.63 |

At 21G, goodput rises from the cap16 build's 0.83 / 0.80 Gbit/s to
1.37 / 1.56. Forward unlimited goodput then falls 20.7% to 1.09 Gbit/s,
while reverse remains 1.58; the return point recovers. This does not satisfy
the overload requirement. The larger cap was not adopted at this point;
the later indexed-loss-scan comparisons below support adopting it.

At 21G, TAP TX drops are 748,870 / 722,772, frame expiries 58,425 / 14,648,
and worker queue drops 3,174 / 14,541. Unlimited frame expiries rise to
119,500 / 30,647. All points have zero admission pressure, outer socket overflow,
inner UDP errors, invalid/duplicate/out-of-window/wrong-run records, reordering
and outer fragments. Left worker 2 rises from 39.6% to 65.5% CPU under unlimited
load while its successful outer bytes fall from 826 MB to 426 MB. Its expired
grants rise from 1,670 of 23,090 to 1,764 of 11,187. This motivates checking
deadline and loss-scan work; it does not establish their contribution.

## Controller timing diagnostic (November 7)

[Two instrumented 60-second 21G points](../../benches/tap-sender-controller-diagnostic.json)
deliver 1.60 / 1.54 and 1.53 / 1.48 Gbit/s, using 188 / 180 and 189 / 180%
daemon CPU. They use cap64 and temporary fixed counters, clock reads and 1Hz
monitor snapshots. The [reproduction patch](../../benches/sender-controller-diagnostic.patch)
applies to `13cdebd`; these are not normal-release acceptance results.

Across the load intervals, issuance is open 81–86% of the time, closing takes
10–15%, committing takes under 0.5%, and feedback takes 3–4%. Open time includes
pacing and congestion-window waits. Attempt counters identify both, with no
sampling-pool blockage; they are not duration measurements. Successful grants
take 17–18 microseconds to reach the pre-send timestamp, then 36–42 microseconds
to reach owner completion observation, including the send syscall. ACK arrival
to owner application averages 68–92 microseconds. Raw sample send/ACK intervals
average 445–457 / 476–492 microseconds; these intervals are not RTT.
Sampled model bandwidth ranges from 1.29 to 8.60 Gbit/s of outer IPv6 traffic, and
median sampled congestion windows are about 100–114 KiB. Neither the controller
rate nor these timings identify a CPU ceiling.

The diagnostic exposes a separate startup bug: `Owner::new` initialized BBR
at time zero, so the first real-clock ACK could enter ProbeRTT immediately.
The first transition occurs after only 3,840 / 2,560 delivered outer bytes.
Both controllers return to Startup before DATA begins, with the full-bandwidth
flag clear. This contradicts the proposed pre-load plateau explanation for
these runs. The constructor now uses the runtime's monotonic clock; a regression
at zero and one-day uptime fails before that fix and passes after it. No
throughput gain is attributed to the clock correction. The fix passes 333
release tests, Clippy and 56 short container tests.

## Sparse loss-scan diagnostic (November 7)

A completed ACK schedules a fresh loss pass from the retained history floor.
Even one outstanding tail packet can require walking roughly 1,024 bitmap words
over 16 worker turns. [A separate instrumented sweep](../../benches/tap-sender-loss-scan-diagnostic.json)
counts that work using the controller diagnostic plus
[fixed scan counters](../../benches/sender-loss-scan-diagnostic.patch).

| Requested Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % | Bitmap reads, millions | Empty reads % | Scan continuations |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 | 1.61 / 1.50 | 89.54 / 90.17 | 191.83 / 178.96 | 40.35 / 33.48 | 98.58 / 98.64 | 608,624 / 503,589 |
| 21 | 1.24 / 1.27 | 93.97 / 93.84 | 162.48 / 164.99 | 31.20 / 28.26 | 98.57 / 98.34 | 470,298 / 423,124 |
| Unlimited | 1.20 / 1.43 | 97.98 / 97.48 | 196.73 / 168.02 | 45.01 / 38.58 | 98.49 / 98.62 | 682,577 / 581,146 |
| 16 return | 1.58 / 1.49 | 89.91 / 90.48 | 193.07 / 179.60 | 38.67 / 38.68 | 98.60 / 98.68 | 583,677 / 583,396 |

These twenty-second points confirm redundant scan work. They do not isolate its
throughput cost. Left worker 2 alone reads 15.01 million words under unlimited
load, of which 14.84 million are empty, and yields 229,560 times mid-scan.
The next experiment skips empty ranges without retiring late-ACK history.
At 21G, TAP TX drops are 754,258 / 744,165, frame expiries 170,482 / 58,296,
and queue drops 736 / 10,653. Admission pressure, socket overflow, inner UDP
errors, invalid/duplicate/out-of-window/wrong-run records, reordering and outer
fragmentation remain zero at every point. These are diagnostic results, not a
normal-release acceptance sweep.

The [matched summary-index treatment](../../benches/tap-sender-loss-summary-diagnostic.json)
adds 128 bytes per history and charges both index and primary-word reads to the
existing work budget. It preserves late-ACK metadata, fixed scan endpoints and
one read per packet in dense histories. The
[treatment patch](../../benches/sender-loss-summary-diagnostic.patch) applies after the
two diagnostic patches above.

| Requested Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % | Bitmap reads, millions | Scan continuations |
| --- | ---: | ---: | ---: | ---: | ---: |
| 16 | 1.55 / 1.17 | 90.06 / 92.53 | 165.76 / 160.66 | 0.93 / 1.22 | 44 / 161 |
| 21 | 1.53 / 1.43 | 92.59 / 93.06 | 168.99 / 160.39 | 0.88 / 0.85 | 21 / 9 |
| Unlimited | 1.65 / 1.45 | 97.20 / 97.39 | 167.98 / 158.92 | 0.89 / 0.84 | 30 / 24 |
| 16 return | 1.53 / 1.46 | 90.26 / 90.71 | 171.22 / 162.76 | 0.84 / 0.94 | 20 / 21 |

At 21G, bitmap reads fall by about 97% and mid-scan continuations nearly
disappear. Unlimited forward goodput rises from 1.20 to 1.65 Gbit/s while its
daemon CPU falls from 197% to 168%. Other points vary, including a slower first
reverse point; this is not evidence of a general throughput gain or a CPU
ceiling. At 21G, TAP TX drops are 749,070 / 740,528, frame expiries 4,423 / 10,842,
and queue drops 599 / 11,826. All four points retain zero admission pressure,
socket overflow, inner UDP errors, record errors, duplicates, reordering and
outer fragments. The isolated scan cost is reduced; the large sender regression
remains. Ordinary release measurements follow separately.

## Empty-history index: normal release comparison (November 7)

The [clock-corrected baseline](../../benches/tap-sender-clock.json) and
[summary-index build](../../benches/tap-sender-loss-summary.json) retain the normal
sixteen-datagram cap. Each runs the same four twenty-second points with retained
daemons and no diagnostic instrumentation or concurrent builds/tests.

| Requested Gbit/s each way | Baseline delivered Gbit/s | Indexed delivered Gbit/s | Baseline CPU % | Indexed CPU % | Indexed missing after drain % |
| --- | ---: | ---: | ---: | ---: | ---: |
| 16 | 0.72 / 0.81 | 0.85 / 0.72 | 169.15 / 152.50 | 147.75 / 141.57 | 94.54 / 95.38 |
| 21 | 0.84 / 0.80 | 0.85 / 0.83 | 163.43 / 152.65 | 152.89 / 143.01 | 95.86 / 95.95 |
| Unlimited | 0.83 / 0.81 | 0.84 / 0.81 | 157.67 / 152.37 | 151.76 / 140.18 | 98.55 / 98.56 |
| 16 return | 0.85 / 0.82 | 0.84 / 0.81 | 158.54 / 152.10 | 150.84 / 142.53 | 94.59 / 94.79 |

At 21G, CPU falls about 6% per daemon with similar goodput. The sparse scan is
a verified source of avoidable work, but removing it does not resolve the sender
regression. No general throughput gain or overload acceptance follows from this
single pair. Indexed TAP TX drops at 21G are 775,698 / 769,348, frame expiries
4,600 / 760, and queue drops 369 / 7,168. Unlimited frame expiries are
13,231 / 11,591. All points have zero admission pressure, socket overflow,
inner UDP errors, invalid/duplicate/out-of-window/wrong-run records, reordering
and outer fragmentation.

The indexed build passes 335 release tests, Clippy, formatting and 56 short
container tests, including allocation checks, retained late ACKs, sparse/dense
scans, ring wrap, maximum packet numbers and mutations between scan steps.
Foreign-move reconnect takes 18.62 seconds in this run; the service-delay gap
remains. The last full routed PMTU test precedes this index change.

## Packet-round window evidence (November 7)

A separate controller-integration defect cleared congestion-window-use evidence
after every delivering ACK. In ProbeBW_UP with a finite long-term inflight cap,
later ACKs from the same full flight could therefore stop contributing to cap
growth. A first-flight regression reproduces that loss of evidence.

The owner now records successful window use, excluding unused grant reservations.
The controller retains it through the packet-round boundary ACK and carries fresh
boundary evidence into the new round. A proven application-limited idle restart
clears both layers; zero inflight with queued work does not. Regressions cover
first-flight and boundary ACKs, unused/full-window grants, and idle versus queued
restarts. The precise tracking interpretation is documented with the
[draft-07 vectors](../../tests/vectors/bbr-07/README.md). No throughput gain is attributed
to this correctness fix before measurement. The fix passes 338 release tests,
Clippy and 56 short container tests; foreign-move reconnect takes 1.00 second
in this observation.

## Larger burst with indexed loss scans (November 7)

[Two independent ordinary-release sweeps](../../benches/tap-sender-summary-cap64.json)
repeat the cap64 candidate on `0894c5d`, after the clock and sparse-scan fixes
but before the packet-round correction. Each retains its own daemon pair across
four twenty-second points. The candidate changes only the three DATA burst caps;
BBR's 64 KiB quantum still bounds combined outstanding permission. It passes
335 release tests, Clippy and 56 short container tests.

| Run / requested Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| 1 / 16 | 1.19 / 1.56 | 92.40 / 89.99 | 158.46 / 152.87 |
| 1 / 21 | 1.62 / 1.56 | 92.09 / 92.28 | 165.09 / 157.33 |
| 1 / unlimited | 1.77 / 1.65 | 96.90 / 96.78 | 161.85 / 158.29 |
| 1 / 16 return | 1.65 / 1.56 | 89.49 / 90.02 | 163.55 / 160.34 |
| 2 / 16 | 1.64 / 1.33 | 89.52 / 91.47 | 161.16 / 156.74 |
| 2 / 21 | 1.65 / 1.57 | 92.01 / 92.30 | 165.93 / 161.63 |
| 2 / unlimited | 1.76 / 1.62 | 96.97 / 96.84 | 164.30 / 161.15 |
| 2 / 16 return | 1.59 / 1.54 | 89.82 / 90.08 | 162.50 / 161.91 |

Both 21G points improve substantially over the indexed cap16 build's
0.85 / 0.83 Gbit/s, and neither shows an unlimited-load decline. First-point
variation remains. Both builds remain far below the CPU and goodput targets.
At 21G, frame expiries are 8,339 / 9,765 in run 1 and 3,432 / 9,233 in run 2;
queue drops are 2,418 / 14,193 and 2,687 / 14,277. The JSON preserves TAP TX
drops separately. Admission pressure, socket overflow, inner UDP errors, invalid
records, duplicates, reordering and outer fragmentation remain zero.

## Adopted bounded DATA burst (November 7)

The [combined normal-release sweep](../../benches/tap-sender-window-cap64.json)
adds the packet-round window-use correction to the indexed cap64 build.
The production DATA cap is now 64 maximum datagrams, still bounded by the
controller's 64 KiB quantum across all workers. Control traffic keeps its
separate sixteen-datagram cap. No queue, buffer, MTU or deadline changes.

| Requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| 16 | 15.98 / 15.94 | 1.49 / 1.45 | 90.28 / 90.53 | 167.71 / 158.70 |
| 21 | 20.98 / 20.93 | 1.59 / 1.49 | 92.30 / 92.75 | 170.84 / 161.58 |
| Unlimited | 58.82 / 57.48 | 1.62 / 1.50 | 97.20 / 97.35 | 168.94 / 159.48 |
| 16 return | 15.98 / 15.97 | 1.54 / 1.43 | 90.21 / 90.85 | 163.14 / 158.83 |

Unlimited goodput rises by 2.0 / 0.4% from the 21G point. These results support
the larger burst; they do not establish a CPU ceiling or isolate the effect of
the packet-round correction. Goodput remains below both original targets.
At 21G, endpoint counters report 745,518 / 733,256 TAP TX drops,
7,280 / 5,526 frame expiries and 760 / 12,255 worker queue drops.
All four points have zero admission pressure, socket overflow, inner UDP errors,
invalid/duplicate/out-of-window/wrong-run records, reordering and outer fragments.
The combined build passes 338 release tests, Clippy and 56 short container
tests. Both additional PMTU tests pass; routed discovery takes 651.15 seconds
and confirms every lane at 9000 → 1500 → 1280 → 9000, including returned
and filtered PTB, the normal upward retry and zero outer fragmentation.

## Grant-wait attribution (November 7)

The [Open-phase diagnostic](../../benches/tap-sender-open-diagnostic.json) separates
pacing, window, burst, sampling-pool and ready waits from absence of queued
requests and work inside owner operations. Its
[patch](../../benches/sender-open-diagnostic.patch) builds on the earlier diagnostic
patches; the clock and packet-round corrections remain absent for comparison.
It adds counters, clocks and bounded request scans, so it is not an acceptance
build. The load-only timing summaries use before/sent monitor snapshots;
the seven categories account for about 99.8% of the existing Open timer.

At 21G, delivered goodput is 1.59 / 1.51 Gbit/s using 174.95 / 165.54% CPU.
Issuance is Open for 81.85 / 84.46% of the load interval. Within that time:

| Open-state category | Left % | Right % |
| --- | ---: | ---: |
| Pacing deadline pending | 44.57 | 43.45 |
| Window blocks after pacing is eligible | 45.41 | 45.42 |
| No queued owner request | 1.63 | 1.95 |
| Burst/reservation limit | 0.65 | 0.09 |
| Sampling pool | 0 | 0 |
| Ready for service or cleanup | 3.40 | 4.13 |
| Inside owner operations, including instrumentation | 4.15 | 4.74 |

Average grant budgets are 33.75 / 32.61 KB, with about 1.3% unused.
Requests wait 530 / 602 microseconds for permission. Issuance follows the later
of request arrival and the previous pacing deadline by 71 / 72 microseconds;
that includes epoch/window/host waits and is not timer-only latency. Sampled
median pacing rates are 3.18 / 4.27 Gbit/s, windows 108.7 / 113.5 KB and minimum
RTTs about 32 microseconds. These measurements direct the next investigation
toward feedback timing and window use; they do not prove that ACK batching is
the cause. A per-lane sixteen-packet/1-ms ACK threshold can delay a shared
window, but packet-number gaps can trigger earlier ACKs. Their actual frequency
and ACK queue residence need measurement.

## ACK range overhead and control-budget pressure (November 7)

The [fresh-clock ACK diagnostic](../../benches/tap-sender-ack-timing-diagnostic.json)
measures actual socket-receive, snapshot-construction, coordinator-enqueue and
successful pre-syscall times. The
[reason patch](../../benches/sender-ack-reason-diagnostic.patch) and
[timing patch](../../benches/sender-ack-timing-diagnostic.patch) extend the Open
diagnostic above. An earlier counter used the cached worker-turn timestamp as
construction time; its apparent queue delay included work before construction.
The corrected counters separate that offset and reconcile queue time exactly
as handoff plus coordinator residence.

At 21G, 99.80 / 99.84% of successfully emitted ACKs contain all 32 ranges.
Each such ACK occupies 620 outer bytes. ACK traffic uses
4.00 / 3.95 MB/s, about 95 / 94% of the 4 MiB/s control ceiling.
Timer expiry is the earliest eligibility cause for only 5.44 / 4.51% of ACKs;
threshold and packet-gap causes can overlap on equal deadlines.

| Mean ACK interval at 21G | Left µs | Right µs |
| --- | ---: | ---: |
| Cached turn start to actual construction | 37.79 | 35.42 |
| Actual construction to coordinator enqueue | 17.01 | 9.52 |
| Coordinator enqueue to successful syscall | 204.01 | 179.67 |
| Required control-pacing wait within that residence | 170.79 | 149.49 |
| Actual construction to successful syscall | 221.02 | 189.19 |
| Highest acknowledged packet's socket receive to construction | 92.94 | 78.18 |

The [matched control-rate experiment](../../benches/tap-sender-ack-rate-diagnostic.json)
changes only the control byte ceiling from 4 to 16 MiB/s; its
[patch](../../benches/sender-ack-rate-diagnostic.patch) retains the sixteen-packet
burst and all other scheduling rules. Both are instrumented release builds
from the same diagnostic lineage, without the later startup-clock and
packet-round corrections. Each uses a fresh container and four retained-daemon
twenty-second points; no builds or other tests overlap load.

| Control MiB/s / requested Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| 4 / 16 | 1.66 / 1.38 | 89.39 / 91.11 | 169.05 / 161.40 |
| 4 / 21 | 1.60 / 1.56 | 92.24 / 92.37 | 172.93 / 165.07 |
| 4 / Unlimited | 1.62 / 1.53 | 97.27 / 97.07 | 174.09 / 164.84 |
| 4 / 16 return | 1.53 / 1.45 | 90.24 / 90.74 | 169.50 / 163.87 |
| 16 / 16 | 3.30 / 2.75 | 78.88 / 82.36 | 250.02 / 240.18 |
| 16 / 21 | 3.16 / 2.90 | 84.70 / 85.91 | 252.67 / 238.25 |
| 16 / Unlimited | 3.23 / 3.12 | 94.34 / 94.40 | 257.15 / 247.70 |
| 16 / 16 return | 3.33 / 3.18 | 78.89 / 79.81 | 266.24 / 250.37 |

At 21G the higher ceiling raises goodput by 98 / 86% and eliminates explicit
control-pacing deferrals. Actual ACK queue time falls to 17.40 / 16.42 µs;
ACK traffic rises to 5.74 / 6.01 MB/s. This isolates the control ceiling as a
substantial bottleneck in this workload. It does not explain all remaining
cost: Closing and Feedback together occupy roughly 40 / 34% of sender time
in that treatment, and neither performance gate is close.

With the 4 MiB/s build, 21G counters report 742,018 / 724,012 TAP TX drops,
13,972 / 5,662 frame expiries and 1,838 / 13,751 worker queue drops.
With 16 MiB/s they report 680,446 / 663,332, 3,889 / 4,878 and
1,846 / 25,993 respectively. All eight points report zero admission pressure,
socket overflow, inner UDP errors, invalid/duplicate/out-of-window/wrong-run
records, reordering and outer fragmentation.

The production ceiling remains 4 MiB/s. Before the change below, a grant that sent
only part of a prepared batch discarded its never-attempted suffix, leaving
packet-number holes. Receive history retains those holes and emits its newest
32 ranges; sender-side ACK pruning cannot reduce those wire bytes.
Reducing the ACK timer is not supported by these
measurements, and dropping older ACK ranges without delivery evidence would
change recovery behavior.

## Retain never-attempted DATA plans (November 7)

A fully successful granted prefix now advances the batch head while preserving
the never-attempted suffix's packet numbers, metadata and history reservations.
Its source slots stay fixed, so retention adds neither payload copies nor
allocations. Partial socket sends still discard the remaining plan and retry
unsent frame ranges with fresh numbers. A shared discard path cancels retained
reservations on expiry, MTU reduction, rejected grants and connection retirement.
Overtaking controls refresh the plan without reusing canceled identities.

The regression adds a contiguous-number assertion to the existing split-frame
fixture. Unchanged production code sends packet 44 where 11 is expected; the
new path passes and produces one ACK range when no controls intervene.
Other regressions cover reservation survival through grant recycling, physical
partial sends, canceled higher reservations, expiry, MTU shrink and quiescence.
Controls and discarded plans can still create gaps in production.

The [normal release sweep](../../benches/tap-sender-retained-suffix.json) uses the same
controller, control ceiling, memory limits, PMTU discovery and harness as the
cap64 baseline. Four twenty-second points share retained daemons; builds and
other tests do not overlap load. L→R / R→L pairs are simultaneous, and 100% CPU
means one core.

| Requested Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| 16 | 2.59 / 2.03 | 83.49 / 87.04 | 224.84 / 210.89 |
| 21 | 2.41 / 2.09 | 88.36 / 89.88 | 218.09 / 207.07 |
| Unlimited | 2.53 / 2.23 | 95.63 / 96.10 | 222.53 / 213.71 |
| 16 return | 2.74 / 2.03 | 82.63 / 87.10 | 230.00 / 211.22 |

At 21G, goodput improves 52 / 40% over the baseline's 1.59 / 1.49 Gbit/s.
Unlimited load improves 57 / 49% over its 1.62 / 1.50 result and does not decline
from this treatment's 21G point. CPU use rises with delivered work. These results
remain far below both the target and the earlier runtime; they do not establish
a CPU ceiling or a universal overload plateau.

At 21G, counters report 711,854 / 700,220 TAP TX drops, 18,445 / 13,072 frame
expiries and 1,030 / 19,060 worker queue drops. Unlimited load reports
2,169,877 / 2,130,616, 5,140 / 6,347 and 912 / 20,730 respectively. All four
points report zero admission pressure, socket overflow, inner UDP errors,
invalid/duplicate/out-of-window/wrong-run records, reordering and outer
fragmentation. TAP drops count source SKBs, so these counters cannot be summed
as exact frame loss. ACK-range and control-wait measurements are still needed
to attribute the remaining limit after retention.

The change passes 339 ordinary release tests, 60 kernel/integration tests,
Clippy and formatting. The kernel checks include allocation instrumentation,
TAP rename/namespace movement, daemon restart and short MTU tests. The full
routed test also passes 9000 → 1500 → 1280 → 9000 with returned and filtered
ICMPv6 PTB, the normal upward retry and zero outer fragmentation.

## ACK timing after suffix retention (November 7)

The [matched current-source diagnostic](../../benches/tap-sender-retained-ack-diagnostic.json)
applies identical [instrumentation](../../benches/sender-current-ack-diagnostic.patch)
to the cap64 baseline and retained-suffix build. Both include the startup-clock
and packet-round corrections. Each runs four twenty-second points with the
same placement and active PMTU discovery, without concurrent builds or tests.
These instrumented observations supplement the normal release sweep above.

| At 21G offered each way | Baseline L / R | Retained suffix L / R |
| --- | ---: | ---: |
| Delivered Gbit/s | 1.60 / 1.55 | 2.34 / 1.99 |
| Daemon CPU % | 170.21 / 165.61 | 225.27 / 209.10 |
| Mean ranges per ACK | 31.97 / 31.97 | 24.53 / 22.04 |
| ACKs carrying all 32 ranges % | 99.80 / 99.83 | 58.27 / 39.98 |
| Packet gap among earliest ACK causes % | 81.02 / 83.52 | 1.41 / 1.32 |
| Timer among earliest ACK causes % | 5.43 / 4.53 | 15.32 / 8.86 |
| ACK traffic MB/s | 4.01 / 3.99 | 3.80 / 3.77 |
| Mean actual ACK queue µs | 215.17 / 192.85 | 35.65 / 34.85 |
| Mean required control-pacing wait µs | 165.04 / 152.78 | 15.69 / 15.41 |

Reason categories can overlap on tied deadlines. Actual queue time excludes
the cached-turn timestamp offset; the control-wait counter excludes wakeup
lateness. Retention substantially reduces artificial packet gaps and control
waiting, but ACK range history remains costly. All eight points have zero
admission pressure, socket overflow, inner UDP errors, invalid/duplicate/
out-of-window/wrong-run records, reordering and outer fragmentation.

After retention, Open occupies 74.73 / 78.07% of sender time. Within Open,
pacing blocks 46.43 / 43.59% and the congestion window blocks 35.76 / 39.59%;
ready work waiting for service occupies 8.91 / 9.43%. Closing occupies
20.30 / 17.16% of total sender time. These separate remaining scheduling and
window constraints from the reduced ACK-control delay; they do not establish
the CPU ceiling.

A [normal-release control-rate experiment](../../benches/tap-sender-retained-control16.json)
then raises only the control ceiling from 4 to 16 MiB/s, retaining the literal
sixteen-datagram burst and all other limits.

| Requested Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| 16 | 2.55 / 2.26 | 83.76 / 85.66 | 235.72 / 217.96 |
| 21 | 2.61 / 2.26 | 87.38 / 89.04 | 234.67 / 219.39 |
| Unlimited | 2.61 / 2.16 | 95.38 / 96.00 | 235.97 / 218.21 |
| 16 return | 2.74 / 2.43 | 82.62 / 84.61 | 244.15 / 230.07 |

The paced point improves about 8% each way over the normal retained-suffix
baseline, but reverse goodput falls 4.5% under unlimited load. At 21G, counters
report 704,430 / 693,896 TAP TX drops, 9,488 / 13,113 frame expiries and
575 / 20,792 queue drops. All four points pass the same zero-error checks above.
The three control-pacing tests and Clippy pass. This ceiling change remains
an experiment: the gain is modest, it does not fix the plateau, and it has not
passed the complete runtime acceptance suite. Production stays at 4 MiB/s.

## ACK packing and offload-window experiments (November 7)

Three normal release experiments use `aa1ca3d`, the same generator and
twenty-second retained-daemon sweep. None is adopted. Reproduction patches
and full four-point results are retained for
[ACK packing](../../benches/tap-sender-ack-pack-experiment.json),
[a three-quanta offload floor](../../benches/tap-sender-offload-budget-experiment.json)
and [that floor with 16 MiB/s control](../../benches/tap-sender-offload-control-experiment.json).

ACK packing combines up to four already eligible same-session ACK records
within the base packet ceiling. It preserves the 64-record control turn
budget, charges physical packet bytes and finalizes every ACK delay at send
time. The experiment passes 339 ordinary release tests and 65 short kernel
tests, including multi-record dispatch, duplicate suppression, queue bounds,
session boundaries and failed-send cleanup. Its reverse unlimited goodput
falls 5.2% from the retained-suffix baseline. There is no clear overall gain;
the experiment does not measure how often records actually combine.

The offload experiment raises the congestion-window floor from one to three
send quanta. The one-quantum DATA burst, 64-datagram cap and loss/recovery
bounds stay unchanged. Draft-07 permits a
[transport-specific offload budget](https://www.ietf.org/archive/id/draft-ietf-ccwg-bbr-07.html#section-5.5.8);
this tests a policy choice, not a verified defect in the existing floor.
It improves paced goodput by 12% / 28% and unlimited goodput by 13% / 20%.
Both offload builds pass ordinary release tests and Clippy, but full kernel
and routed PMTU acceptance remain pending.

| Variant / requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| Retained suffix / 21 | 20.99 / 20.96 | 2.41 / 2.09 | 88.36 / 89.88 | 218.09 / 207.07 |
| Retained suffix / unlimited | 58.84 / 58.06 | 2.53 / 2.23 | 95.63 / 96.10 | 222.53 / 213.71 |
| ACK packing / 21 | 20.98 / 20.96 | 2.40 / 2.22 | 88.39 / 89.26 | 226.02 / 212.08 |
| ACK packing / unlimited | 57.33 / 54.61 | 2.46 / 2.10 | 95.63 / 96.08 | 222.38 / 206.88 |
| Three-quanta floor / 21 | 20.99 / 20.96 | 2.71 / 2.68 | 86.92 / 87.03 | 249.73 / 236.96 |
| Three-quanta floor / unlimited | 57.08 / 55.49 | 2.85 / 2.68 | 94.93 / 95.09 | 249.61 / 235.70 |
| Floor + 16 MiB/s control / 21 | 20.98 / 20.97 | 3.13 / 2.93 | 84.84 / 85.84 | 271.22 / 253.71 |
| Floor + 16 MiB/s control / unlimited | 57.52 / 47.12 | 2.93 / 2.67 | 94.83 / 94.26 | 249.61 / 233.94 |

The combined floor/control experiment declines 6.5% / 8.8% from paced to
unlimited load. Its right inner receiver reports 350 UDP receive-buffer
errors, also visible through socket overflow reporting; these count SKBs,
not exact missing frames. The reverse receiver has zero such errors yet
also declines. A repeat and further attribution are needed before changing
production policy. No experiment establishes a CPU ceiling or either target.

| Variant, unlimited | TAP TX drops (SKBs) | Expired frames | Worker queue drops |
| --- | ---: | ---: | ---: |
| Retained suffix | 2169877 / 2130616 | 5140 / 6347 | 912 / 20730 |
| ACK packing | 2111869 / 2001600 | 5186 / 13191 | 490 / 19491 |
| Three-quanta floor | 2083941 / 2003580 | 8468 / 10542 | 669 / 25425 |
| Floor + 16 MiB/s control | 2104290 / 1686535 | 10309 / 4204 | 1563 / 29439 |

All other inner UDP error counts are zero. Every observation has zero outer
socket overflow, outer fragmentation, admission pressure, malformed packets,
and invalid, duplicate, reordered or out-of-window receiver records.
Worker queue drops remain substantial and are not yet attributed by cause.
The JSON files retain every point's per-worker counters and CPU use.
No builds or other tests ran during the load intervals.

## Incoming ACK storage pressure (November 7)

The new `ack_buffer_drops` counter isolates ACK records rejected when all
reserved incoming ACK buffers are busy. It remains included in `queue_drops`.
The [matched four-versus-sixteen-buffer sweep](../../benches/tap-sender-ack-pool.json)
uses `aa1ca3d` plus that counter, with retained DATA suffixes and the production
window/control policy. Existing dependent queue capacities and memory accounting
follow the buffer constant; the treatment changes no processing budget.

| Buffers / requested Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % | ACK-buffer drops | Other queue drops |
| --- | ---: | ---: | ---: | ---: | ---: |
| 4 / 16 | 2.28 / 2.16 | 85.45 / 86.17 | 219.21 / 211.86 | 67 / 90 | 942 / 22571 |
| 4 / 21 | 2.15 / 1.96 | 89.57 / 90.50 | 213.51 / 200.74 | 65 / 68 | 880 / 18146 |
| 4 / unlimited | 2.24 / 1.99 | 96.10 / 96.33 | 216.02 / 202.51 | 54 / 56 | 655 / 18566 |
| 4 / 16 return | 2.26 / 1.95 | 85.58 / 87.55 | 217.92 / 202.87 | 39 / 43 | 738 / 17885 |
| 16 / 16 | 2.32 / 2.17 | 85.25 / 86.21 | 220.99 / 211.72 | 0 / 0 | 784 / 20287 |
| 16 / 21 | 2.35 / 2.01 | 88.58 / 90.19 | 220.36 / 206.51 | 0 / 0 | 466 / 18859 |
| 16 / unlimited | 2.29 / 2.06 | 95.98 / 96.15 | 219.35 / 207.47 | 0 / 0 | 667 / 19059 |
| 16 / 16 return | 2.22 / 1.92 | 85.79 / 87.71 | 209.17 / 193.10 | 0 / 0 | 794 / 18050 |

Incoming ACK exhaustion explains only 0.37% of the right endpoint's queue
drops at 21G with four buffers. Sixteen removes that loss, but its return
point is slower and the paced gain is within the spread of preceding normal
release sweeps. Production keeps four buffers. The new counter and pressure
regression are retained.

Code inspection attributes the right transmit-only worker's remaining drops
to foreign source admission, which checks its free buffers, source queue and
frame/byte quotas before exchanging ownership. These drops are consistent
with ingress far exceeding paced output; their presence does not establish
a cause of the low sender ceiling. Enlarging those queues has not been justified.

Both builds pass 339 ordinary release tests, all sixteen sender kernel tests,
Clippy and formatting. The regression fills the exact ACK capacity, rejects
and counts two excess records, completes real ACK/report handoffs, then
verifies returned buffers accept another ACK and sampled inflight bytes settle.
All eight observations have zero admission pressure, outer socket overflow,
inner UDP errors, outer fragments and receiver corruption, duplicates or
reordering. The full JSON includes expiry, TAP drops and per-worker CPU.
No build or other test overlapped a load interval.

## Retained-tail request sizes (November 7)

A [release diagnostic](../../benches/tap-sender-request-size-diagnostic.json) counts
fresh and retained requests, received DATA grants and successful small-tail
submissions with waiting same-lane frames. It uses the production four-buffer,
one-quantum and 4 MiB/s policies. Histograms count grants, not packets; their
byte totals include outer headers.

| Request each way | Mean grant datagrams, L/R | Grants ≤16 datagrams % | Short retained-tail grants with backlog % | Their share of granted bytes % |
| --- | ---: | ---: | ---: | ---: |
| 16 Gbit/s | 18.12 / 17.80 | 51.14 / 52.51 | 18.86 / 18.65 | 7.43 / 7.21 |
| 21 Gbit/s | 18.26 / 17.75 | 50.57 / 52.18 | 19.57 / 18.38 | 7.50 / 7.28 |
| Unlimited | 18.69 / 17.73 | 49.60 / 52.14 | 21.03 / 18.52 | 7.55 / 7.37 |
| 16 Gbit/s return | 18.25 / 17.74 | 50.57 / 52.31 | 19.33 / 18.40 | 7.37 / 7.36 |

At 21G, 51% of requests use a retained plan. Fresh requests average
37.9 / 36.6 datagrams, retained requests 16.1 / 16.5, and grants 18.3 / 17.7.
The small retained tails above pay a separate request/permission/completion
exchange while the lane has more queued work. At that revision, the flush path refuses
to add frames until the retained plan empties. This verifies the mechanism and
its frequency; the following refill experiment measures the goodput effect.
Window-trimmed prefixes also contribute to small grants, so filling tails
cannot remove all their overhead.

The diagnostic delivers 2.18 / 2.04 Gbit/s at 21G and 2.39 / 2.07 unlimited,
using 214.3 / 202.8% and 222.7 / 206.1% daemon CPU. Missing fractions are
89.43 / 90.08% and 96.02 / 96.21%. The added counters and bounded packet-size
sums have a cost; these observations are not an exact production baseline.
All four points have zero admission pressure, socket overflow, inner UDP errors,
outer fragments and receiver corruption, duplicates or reordering.
The JSON retains all loss counters and per-worker CPU.

The diagnostic passes 340 ordinary release tests, fifteen sender kernel
regressions, Clippy and formatting. A separate broader check of the production
ACK-counter build passes 54 library kernel tests, foundation, load-tool and CLI
checks, plus foreign rename/namespace move. Its runtime forwarding test times
out on a single additional-session frame after the ten-second storm while a
diagnostic build is running. The identical binary passes alone in 43.60 seconds.
Build contention is a hypothesis; the failure is not attributed or fixed.
Keep builds separate from timing-sensitive runtime tests as well as throughput
measurements. No build or other test overlaps the diagnostic load intervals.

## Refilling retained DATA plans (November 7)

The worker now adds waiting frames before requesting another grant for a retained
tail. It compacts consumed packet/piece metadata and frame handles, then uses
the existing packer to append new datagrams. Payloads stay in their source
buffers. Retained packet numbers, bytes and lengths stay unchanged, including
the final short datagram. The existing frame, packet, byte and turn limits apply;
no persistent storage or syscall is added.

[Two matched release sweeps per build](../../benches/tap-sender-retained-refill.json)
compare the production four-ACK-buffer build with refill, in baseline/refill/
refill/baseline order. Each sweep retains its daemons through twenty-second
16G, 21G, unlimited and 16G-return points. Workload, CPU placement, active PMTU
discovery and the 1452-byte outer UDP ceiling are unchanged. Builds and other
tests do not overlap measurement.

| Build / sweep / requested Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| Baseline / first / 21 | 1.95 / 1.83 | 90.53 / 91.01 | 196.49 / 184.72 |
| Baseline / first / unlimited | 1.90 / 1.85 | 96.69 / 96.51 | 188.32 / 181.99 |
| Refill / first / 21 | 2.85 / 2.54 | 86.20 / 87.73 | 237.88 / 225.17 |
| Refill / first / unlimited | 2.34 / 2.88 | 95.88 / 95.05 | 230.83 / 227.56 |
| Refill / repeat / 21 | 2.25 / 2.35 | 89.10 / 88.59 | 218.79 / 208.90 |
| Refill / repeat / unlimited | 2.56 / 2.69 | 95.52 / 94.87 | 233.83 / 222.60 |
| Baseline / repeat / 21 | 2.17 / 2.02 | 89.48 / 90.18 | 212.96 / 201.09 |
| Baseline / repeat / unlimited | 2.26 / 1.88 | 96.10 / 96.68 | 210.93 / 197.23 |

The two-sweep means improve 23.9 / 26.9% at 21G and 17.7 / 49.5% unlimited.
This supports refilling tails as a useful batching change, but does not establish
a plateau: the first refill sweep falls 18.1% forward under unlimited load,
while the repeat rises 13.9%. Directional variation and the low throughput
ceiling remain unresolved. The 20 Gbit/s and under-1% loss gates remain open.

| Build / sweep, unlimited | TAP TX drops (SKBs) | Expired frames | Queue drops | ACK-buffer drops (included in queue drops) |
| --- | ---: | ---: | ---: | ---: |
| Baseline / first | 2176472 / 1988384 | 4942 / 46 | 2735 / 18032 | 653 / 440 |
| Refill / first | 2127025 / 2133866 | 18854 / 6363 | 850 / 23912 | 64 / 64 |
| Refill / repeat | 2130329 / 1918907 | 9548 / 12496 | 1629 / 22795 | 60 / 86 |
| Baseline / repeat | 2182134 / 2132660 | 4898 / 13294 | 782 / 17298 | 84 / 114 |

All sixteen points have zero admission pressure, outer socket overflow,
inner UDP errors, malformed/invalid/duplicate/out-of-window/wrong-run records
and outer IPv6 fragmentation. The first refill sweep has thirteen reordered
frames in one flow at 16G, or 0.0003125% of that direction's delivered frames.
All other points have zero reordering. Its cause is unverified; source review
alone does not attribute it to either refill or the kernel.

The initial candidate failed the runtime storm with a missing send reservation.
A focused regression reproduced retained packet numbers 11–22 followed by 24
after probe 23 was canceled. Completion accounting expects consecutive numbers.
Refill now defers across that gap, drains the valid suffix, then prepares fresh
packets. The regression verifies actual submission and ACK settlement to zero
inflight. Canceled identities are never reused.

The final tree, including the registration fix below, passes 341 ordinary
release tests, 332 default-feature tests, 64 short kernel/integration tests,
Clippy and formatting. Tests cover unchanged retained wire bytes, split offsets,
bounded metadata, MTU changes, packet-number exhaustion, partial sends, expiry,
retirement and progress across two workers/lanes. Both runtime tests pass without
concurrent compilation. The full routed test passes in 650.20 seconds:
9000 → 1500 → 1280 → 9000, with returned and filtered PTB, the normal upward
retry interval and no outer fragmentation.

## Receive registration ordering (November 7)

A separate regression reproduces an initial lane-registration inversion on the
pre-refill code. The destination worker can queue a newer direct receive while
the older packet is still traveling through registration. Installing the lane
then appended that older buffer behind the newer one, delivering frame 2 before
frame 1.

Registration now places its first retained buffer at the front of the receive
queue. The usual GRO, datagram, record and byte budgets still apply. The test
uses both worker handoffs, verifies frame IDs and all bytes in order, and fails
on the former enqueue path. This fixes the demonstrated initial-buffer race;
it does not add a general reorder queue for packets arriving through different
routes. It is not established attribution for the thirteen reordered frames
in the refill sweep.

## Sixty-second refill follow-up (November 7)

[Three sixty-second points](../../benches/tap-sender-refill-register-long.json)
measure the final tree with both refill and registration ordering. The daemons
remain running through paced, unlimited and paced-return points, with the same
QinQ workload and CPU placement as the shorter sweeps. No builds, other tests
or Git packing overlap load.

| Requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| 21 | 20.97 / 20.94 | 2.41 / 2.44 | 88.41 / 88.27 | 223.86 / 215.96 |
| Unlimited | 61.37 / 56.08 | 2.47 / 2.35 | 95.95 / 95.78 | 222.99 / 213.47 |
| 21 return | 20.97 / 20.94 | 2.51 / 2.37 | 87.95 / 88.61 | 225.96 / 216.40 |

Unlimited goodput rises 2.4% forward and falls 3.4% reverse. The larger
forward decline from the first short sweep does not recur, but these three
points do not prove a repeatable plateau or a CPU ceiling. Delivery remains
far below 20 Gbit/s each way, with severe loss.

At unlimited load, endpoint L/R counters report 6806774 / 6157168 TAP TX
drops, 12803 / 26991 expired frames and 6486 / 59713 queue drops.
The queue totals include 376 / 145 ACK-buffer drops. All three points have
zero admission pressure, outer socket overflow, inner UDP errors, malformed
or invalid records, duplicates, reordering and outer fragmentation.
The earlier thirteen reordered frames remain unattributed. This follow-up
does not isolate the registration fix's performance effect.

## Coordinator-local feedback scheduling (November 7)

A focused regression reproduces another avoidable sender delay: local history
has applied an ACK, but the shared controller still counts 176 bytes in flight
after the worker's service turn. The coordinator produced its report after its
first outgoing handoff and called the shared owner before handing off that report.

An additional bounded handoff before the owner advances removes that extra turn
when the outgoing queue has room. It preserves destination FIFO, blocked-queue
behavior and the 64-entry handoff budget. The regression now settles the shared
charge and still hands off the next foreign worker's permit. Long or blocked
queues may defer reports; this is not an unbounded drain.

[Matched normal release sweeps](../../benches/tap-sender-local-feedback.json) compare
the previous combined build with this change. Each keeps its daemons through
sixty-second 21G, unlimited and 21G-return points. QinQ frames, CPU placement,
active discovery and the 1452-byte outer UDP ceiling are unchanged. No builds,
other tests or Git packing overlap load.

| Build / requested Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| Baseline / 21 | 2.42 / 2.37 | 88.38 / 88.56 | 218.82 / 211.46 |
| Baseline / unlimited | 2.31 / 2.39 | 95.94 / 95.52 | 214.57 / 209.23 |
| Baseline / 21 return | 2.81 / 2.33 | 86.47 / 88.74 | 235.10 / 221.44 |
| Earlier feedback / 21 | 2.63 / 2.55 | 87.32 / 87.69 | 233.14 / 222.41 |
| Earlier feedback / unlimited | 2.56 / 2.61 | 95.50 / 95.30 | 230.03 / 221.56 |
| Earlier feedback / 21 return | 2.91 / 2.41 | 86.02 / 88.39 | 238.81 / 222.72 |

The first paced point improves 8.8 / 7.5%, unlimited improves 10.6 / 9.0%,
and the return point improves 3.5 / 3.2%. This is one matched pair. The
candidate still falls 2.8% forward under unlimited load; reverse rises 2.3%.
It does not establish a repeatable plateau, a CPU ceiling or either throughput
gate. The zero-loss forwarding limit and notification delays still need profiling.

| Build, unlimited | TAP TX drops (SKBs) | Expired frames | Queue drops | ACK-buffer drops (included in queue drops) |
| --- | ---: | ---: | ---: | ---: |
| Baseline | 6336366 / 5859332 | 22994 / 32228 | 7003 / 61260 | 625 / 495 |
| Earlier feedback | 6299603 / 6073092 | 19800 / 30796 | 6538 / 66606 | 371 / 228 |

All six points have zero admission pressure, outer socket overflow, inner UDP
errors, malformed/invalid/duplicate/out-of-window/wrong-run/reordered records
and outer IPv6 fragmentation. These counters distinguish observed loss locations;
their different units do not permit an exact frame-loss sum.

The change passes 341 ordinary release tests, 332 default-feature tests,
65 short kernel/integration tests, Clippy and formatting. Runtime tests pass
in 83.96 seconds without concurrent compilation, including foreign rename/move,
restart, control pressure and the frame storm. The sender change adds no
allocation, lock, payload copy or syscall. The full routed PMTU test passes
in 653.11 seconds: 9000 → 1500 → 1280 → 9000 on every lane, returned and
filtered PTB, the normal upward retry interval and no outer fragments.

## Offered-rate range after local feedback fix (November 7)

[Nine twenty-second release points](../../benches/tap-sender-local-feedback-low-rate.json)
start at 0.5 Gbit/s each way, rise to 21 Gbit/s, then run unlimited. They retain
the same daemons and controller state, testing load adaptation as well as
forwarding. The binary is the normal release build of `db69631`; placement,
QinQ traffic and active PMTU discovery match the sixty-second comparison.
No builds, other tests or Git packing overlap load.

| Requested Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| 0.5 | 0.49 / 0.49 | 0 / 0.42 | 44.12 / 41.45 |
| 1 | 0.99 / 0.99 | 0 / 0.43 | 88.38 / 83.93 |
| 2 | 1.96 / 1.97 | 0.84 / 0.63 | 166.88 / 156.14 |
| 3 | 2.33 / 2.42 | 21.03 / 18.07 | 220.63 / 208.66 |
| 4 | 2.68 / 2.70 | 32.04 / 31.65 | 237.80 / 229.44 |
| 8 | 2.64 / 2.71 | 66.44 / 65.54 | 224.38 / 217.03 |
| 16 | 2.42 / 2.66 | 84.35 / 82.83 | 230.13 / 222.56 |
| 21 | 2.42 / 2.67 | 88.30 / 87.07 | 228.75 / 219.45 |
| Unlimited | 2.22 / 2.57 | 96.10 / 95.20 | 219.44 / 210.85 |

Actual unlimited offered load is 57.76 / 54.23 Gbit/s. Forward delivery falls
17.2% from the 4G point; reverse falls 5.4% from its 8G peak. Even comparing
only the last paced point, unlimited falls 8.2 / 3.7%. The earlier narrow
sixty-second comparison therefore does not establish an overload plateau.

Both directions stay below 1% missing through 2G offered, then lose
21.0 / 18.1% at 3G. This is one ascending sweep, not a repeated acceptance
test or a zero-loss ceiling. At 0.5G and 1G, TAP TX drops are zero but reverse
loss is already 0.42 / 0.43%; expiry and non-ACK queue drops are nonzero.
Their individual causal contribution needs finer attribution.

| Requested Gbit/s each way | TAP TX drops (SKBs) | Expired frames | Queue drops | ACK-buffer drops (included in queue drops) |
| --- | ---: | ---: | ---: | ---: |
| 0.5 | 0 / 0 | 31 / 2732 | 126 / 151 | 126 / 132 |
| 1 | 0 / 0 | 50 / 3519 | 96 / 236 | 96 / 149 |
| 2 | 233 / 40 | 7372 / 4241 | 361 / 499 | 113 / 146 |
| 3 | 22514 / 5304 | 5433 / 11615 | 1788 / 15388 | 90 / 60 |
| 4 | 44888 / 25680 | 13661 / 6429 | 2646 / 21242 | 68 / 106 |
| Unlimited | 2140824 / 1970264 | 5259 / 6673 | 1924 / 22538 | 141 / 81 |

All nine points have zero admission pressure, outer socket overflow,
inner UDP errors, malformed/invalid/duplicate/out-of-window/wrong-run/reordered
records and outer IPv6 fragmentation. Runtime selective repair remains open;
that does not explain away the sender's overload decline.

## Foreign sender handoff timing (November 7)

A [temporary diagnostic](../../benches/sender-handoff-diagnostic-v1.patch) measures
foreign Permit, Complete and Report handoffs without changing notification
placement, pacing or transport timestamps.
[The release sweep](../../benches/tap-sender-handoff-diagnostic-v1.json) repeats the
same nine offered rates as the normal build above. It uses pooled timestamp
fields and fixed worker-local counters; no hot allocation or lock is added.
The compiled musl timing test makes no `clock_gettime` syscall on the tested
host. Other deployment kernels may use a different clock path.

Each timing starts immediately before the successful SPSC push, then ends
either immediately before the existing eventfd notification call or at the
consumer handler. The start can include producer preemption before publication.
Local synchronous messages and failed pushes are excluded. These are load-only
before/sent snapshots, separate from post-drain throughput counters.

| Requested Gbit/s each way / message | Pre-push → notification, mean µs (L / R) | Pre-push → consumer observation, mean µs (L / R) |
| --- | ---: | ---: |
| 21 / Permit | 4.30 / 6.56 | 17.40 / 14.26 |
| 21 / Complete | 0.147 / 0.104 | 9.76 / 11.69 |
| 21 / Report | 7.08 / 3.31 | 11.40 / 12.75 |
| Unlimited / Permit | 4.41 / 6.87 | 18.84 / 14.93 |
| Unlimited / Complete | 0.146 / 0.104 | 11.03 / 12.02 |
| Unlimited / Report | 6.86 / 3.20 | 13.74 / 13.01 |

Notification delays are measurable, but these intervals do not establish the
throughput bottleneck. In particular, Complete's short notification interval
starts after it leaves the producer's outgoing queue. Its earlier wait until
the end-of-turn handoff is unmeasured here. The next diagnostic includes that
boundary.

All failed-push, censored-timestamp and pending-notification counts are zero;
each producer's enqueued and notified totals agree. Consumer counts differ
by up to 442 messages, or 0.181%, because snapshots and in-flight messages
cross interval boundaries. Raw counts and signed residuals are retained.
Observation minus notification is not direct wakeup latency: a running
consumer can handle a message before notification.

Instrumented delivery is 2.58 / 2.72 Gbit/s at 3G offered, 2.79 / 2.36 at
4G and 2.20 / 2.48 unlimited. The normal build gave 2.33 / 2.42,
2.68 / 2.70 and 2.22 / 2.57 respectively. Instrumentation and run variation
prevent treating these differences as gains. The overload decline remains.
All nine points have zero admission pressure, outer socket overflow,
inner UDP errors, malformed/invalid/duplicate/out-of-window/wrong-run/reordered
records and outer fragmentation.

The diagnostic passes 176 pure tests, 59 ignored kernel library regressions,
Clippy and formatting. Tests cover timing sums, failed pushes, local-message
exclusion and a consumer observing before notification. The production source
is unchanged.

## Outgoing sender queue timing (November 7)

The [second diagnostic](../../benches/sender-handoff-diagnostic-v2.patch) adds the
missing outgoing-queue boundary. Its first timestamp survives failed pushes;
only successful foreign handoffs contribute to the queue mean. Local messages
are excluded. The existing notification and consumer timestamps are unchanged.
[All nine release observations](../../benches/tap-sender-handoff-diagnostic-v2.json)
retain the same ascending rates, twenty-second duration and placement as above.

| Requested Gbit/s each way / message | Queue insertion → pre-push, mean µs (L / R) | Pre-push → notification, mean µs (L / R) | Pre-push → consumer, mean µs (L / R) |
| --- | ---: | ---: | ---: |
| 21 / Permit | 0.46 / 0.54 | 4.42 / 6.18 | 18.29 / 15.62 |
| 21 / Complete | 11.87 / 9.41 | 0.162 / 0.116 | 11.52 / 11.02 |
| 21 / Report | 0.12 / 0.09 | 6.81 / 3.32 | 13.78 / 11.63 |
| Unlimited / Permit | 0.45 / 0.60 | 4.34 / 7.05 | 18.85 / 16.12 |
| Unlimited / Complete | 11.98 / 9.61 | 0.154 / 0.115 | 11.85 / 12.19 |
| Unlimited / Report | 0.12 / 0.09 | 6.70 / 3.37 | 13.87 / 12.87 |

Completions wait materially longer than permits and reports before publication.
The worker creates them during sender service and defers their handoff until
after receive/TAP work. This establishes a scheduling delay, not its causal
throughput cost. The earlier notification experiment on an older sender was
inconclusive; the current sender needs a matched comparison.

Instrumented delivery is 2.24 / 2.57 Gbit/s at 4G, 2.75 / 2.68 at 8G and
2.51 / 2.64 unlimited. Extra clock reads and run variation prevent treating
differences against v1 or normal release as gains. Unlimited loss is
95.56 / 94.79%, with 226.9 / 221.3% daemon CPU. TAP TX drops are
2,105,080 / 1,851,524 SKBs, expiries 4,031 / 6,672 frames and queue drops
2,539 / 23,362; ACK-buffer drops account for 128 / 130 of the queue drops.

All retry, censor and pending counts are zero, and enqueued equals notified.
Consumer-count skew reaches 329 messages (0.137%) across snapshot boundaries.
Queue and observation means use separate intervals; adding them does not
produce a per-message latency distribution. All nine observations have zero
admission pressure, socket overflow, inner UDP errors, invalid/duplicate/
out-of-window/wrong-run/reordered records and outer fragmentation.

The diagnostic passes 176 pure tests, 59 kernel library tests, Clippy and
formatting. Tests cover retention of the first timestamp across retry and
exclusion of failed pushes and local messages. The compiled musl timing test
again makes zero clock syscalls on this host. Production source is unchanged.

## Earlier completion handoff: normal release comparison (November 7)

A [two-line experiment](../../benches/sender-early-handoff.patch) flushes sender
messages and notifications at the end of sender service, before receive/TAP
work. The existing turn-tail flush, bounded message sweep, destination FIFO,
pacing and queue limits remain unchanged. It adds no hot allocation or lock,
but can cause more notification syscalls.

[Twenty-two normal-release observations](../../benches/tap-sender-early-handoff.json)
compare this with `0c4b5ac`, without diagnostic timestamps. Four fresh-daemon
sweeps run in baseline/candidate/candidate/baseline order, each at 4G, 8G, 21G
and unlimited for twenty seconds per point. The same daemons persist within
each sweep. No builds or other tests overlap load.

| Requested Gbit/s each way | Baseline mean delivered Gbit/s | Candidate mean delivered Gbit/s | Baseline mean CPU % | Candidate mean CPU % |
| --- | ---: | ---: | ---: | ---: |
| 4 | 2.67 / 2.64 | 2.75 / 2.92 | 236.3 / 228.7 | 245.1 / 236.7 |
| 8 | 2.64 / 2.54 | 2.67 / 2.90 | 231.4 / 223.3 | 242.3 / 234.0 |
| 21 | 2.72 / 2.38 | 2.79 / 2.96 | 231.9 / 219.0 | 247.0 / 238.4 |
| Unlimited | 2.58 / 2.47 | 2.61 / 2.82 | 224.7 / 216.8 | 239.4 / 229.6 |

Reverse means improve 10.4–24.4%; forward means improve only 1.0–3.1%.
Between-run variation remains large. A longer baseline/candidate pair uses
sixty-second points at 21G, unlimited and 21G again:

| Build / requested Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| Baseline / 21 | 2.752 / 2.575 | 86.81 / 87.64 | 235.6 / 223.9 |
| Candidate / 21 | 2.809 / 3.249 | 86.53 / 84.43 | 257.4 / 249.3 |
| Baseline / unlimited | 2.848 / 2.836 | 95.05 / 94.86 | 241.6 / 232.7 |
| Candidate / unlimited | 2.758 / 3.195 | 95.31 / 94.45 | 255.0 / 247.3 |
| Baseline / 21 return | 3.020 / 2.848 | 85.50 / 86.36 | 253.4 / 240.5 |
| Candidate / 21 return | 3.039 / 3.325 | 85.44 / 84.06 | 270.1 / 256.6 |

The longer pair confirms higher reverse delivery, but forward unlimited
goodput falls 3.2% and CPU rises. This does not establish a general
bidirectional win. The extra flush remains outside production. Its separate
notification-syscall cost is unmeasured. A shorter queue wait alone is not
enough to adopt the scheduling change.

Drop attribution for the sixty-second unlimited points:

| Build | TAP TX drops (SKBs) | Expired frames | Queue drops | ACK-buffer drops (subset) |
| --- | ---: | ---: | ---: | ---: |
| Baseline | 6337246 / 5997588 | 29101 / 28095 | 6461 / 69545 | 511 / 398 |
| Candidate | 6508178 / 6227400 | 23374 / 21895 | 4465 / 78435 | 660 / 315 |

All twenty-two points have zero admission pressure, socket overflow,
inner UDP errors, invalid/duplicate/out-of-window/wrong-run/reordered records
and outer fragmentation. Raw observations retain actual offered load,
per-worker CPU and every drop counter.

The experiment passes 341 ordinary release tests, Clippy, formatting and
66 short kernel/integration checks. Its regression fails on the baseline
because a completion remains queued when sender service returns; the candidate
publishes it and wakes its owner before other worker work. Reconnect ACK
readiness takes 20.813 seconds in the foreign-namespace test; the existing
service-delay gap remains. Full routed PMTU and default-feature checks were
not repeated for this unadopted experiment.

## Sharing a bounded grant pass: unadopted experiment (November 7)

The owner uses one timestamp for its request scan. The first successful grant
advances the pacing deadline, so later workers cannot fill the same available
quantum in that pass. A two-worker regression reproduces this: two 1280-byte
requests fit the current window and quantum, but only one receives permission.

The [isolated candidate](../../benches/sender-grant-pass.patch) lets one explicit
request pass share that burst. Its first grant meets the ordinary deadline;
additional grants append their service time. All existing window, quantum,
metadata, probe and work limits remain. A changed rate or burst cap, another
pass, or issuance closure ends continuation. Unused completions do not refund
pacing time. Public strict reservation APIs are unchanged.

[The release measurements](../../benches/tap-sender-grant-pass.json) contain nine
ascending twenty-second candidate points and a fresh baseline/candidate pair,
each with sixty-second 21G, unlimited and 21G-return points. Daemons persist
within each sweep. The usual eight-worker QinQ profile, active discovery,
1452-byte outer UDP ceiling and CPU placement apply. No builds, other tests
or Git packing overlap load.

| Candidate requested Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| 0.5 | 0.49 / 0.49 | 0.42 / 0.20 | 46.26 / 43.30 |
| 1 | 0.99 / 0.99 | 0.16 / 0.47 | 85.59 / 81.19 |
| 2 | 1.97 / 1.96 | 0.61 / 0.75 | 170.61 / 157.50 |
| 3 | 2.59 / 2.74 | 12.52 / 7.61 | 232.64 / 219.04 |
| 4 | 2.48 / 2.95 | 36.95 / 25.39 | 240.62 / 230.38 |
| 8 | 2.42 / 2.87 | 69.15 / 63.44 | 237.16 / 233.30 |
| 16 | 2.43 / 2.48 | 84.56 / 84.24 | 230.89 / 219.70 |
| 21 | 2.23 / 3.16 | 89.21 / 84.74 | 237.99 / 238.24 |
| Unlimited | 2.47 / 2.70 | 95.70 / 95.32 | 238.05 / 228.85 |

| Longer comparison | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| Baseline / 21G | 2.24 / 2.41 | 89.22 / 88.24 | 217.10 / 210.15 |
| Baseline / unlimited | 2.60 / 2.90 | 95.48 / 94.71 | 242.41 / 232.92 |
| Baseline / 21G return | 2.74 / 3.04 | 86.86 / 85.45 | 250.35 / 241.73 |
| Candidate / 21G | 2.82 / 2.60 | 86.48 / 87.54 | 243.92 / 235.39 |
| Candidate / unlimited | 2.77 / 2.88 | 95.08 / 94.99 | 246.31 / 237.53 |
| Candidate / 21G return | 2.95 / 2.85 | 85.84 / 86.30 | 254.31 / 243.03 |

The candidate changes goodput by +25.7 / +7.7% at the first 21G point,
+6.4 / −0.9% unlimited, and +7.5 / −6.1% on return. The ascending candidate
sweep still loses goodput under load: unlimited is 4.6% below its forward 3G
peak and 14.5% below its reverse 21G peak. Run-order and controller variation
remain substantial. These results establish neither a repeatable bidirectional
gain nor a CPU ceiling, so the change remains outside production.

At unlimited load, baseline/candidate TAP ingress drops are
6388534 / 5967724 versus 6217682 / 6243524 SKBs; expired frames are
23977 / 31843 versus 21831 / 38684; queue drops are 3120 / 73404 versus
861 / 86703. ACK-buffer drops, included in those queue totals, are
175 / 171 versus 357 / 364. Every point has zero admission pressure, socket
overflow, inner UDP errors, corruption, duplicates, reordering and outer
fragmentation. Counter units differ and cannot be summed into exact frame loss.

The candidate passes 349 all-feature and 340 default-feature release tests,
Clippy, formatting and 65 short kernel/integration tests. Regressions cover
reverse completion order and per-packet inflight accounting, stale passes,
changed limits, unused grants, PTO allowances, quantum limits, overflow and
worker/group fairness. Full routed PMTU and Linux 7.0 checks were not repeated
for this unadopted candidate.

After these inconclusive scheduling experiments, work returns to the remaining
stage-3 bounded recovery integration. Stage 5 must revisit profiling, the
overload plateau and the original performance gates. Missing recovery does not
explain away the current sender regression.

## Request fairness and burst-size experiments (November 7)

Two normal-release sweeps use the ACK-pruning baseline, twenty-second points,
retained daemons and the same placement as above. Neither uses temporary
instrumentation, and no builds or tests overlap measurement.

[Advancing priority after the first grant](../../benches/tap-sender-fairness.json)
fixes deterministic worker starvation. The single-group regression previously
selected worker 0 six times while worker 1 remained ready; it now alternates.
A second regression checks three ready workers across two path groups.

| Requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| 16 | 15.99 / 15.97 | 0.88 / 0.77 | 94.34 / 95.05 | 159.33 / 157.21 |
| 21 | 20.98 / 20.89 | 0.86 / 0.83 | 95.80 / 95.92 | 159.13 / 148.59 |
| Unlimited | 59.96 / 57.05 | 0.88 / 0.84 | 98.49 / 98.49 | 161.30 / 151.48 |
| 16 return | 15.98 / 15.97 | 0.87 / 0.83 | 94.40 / 94.64 | 162.23 / 149.11 |

This intermediate change reduces goodput. At 21G, worker 0 receives
34,439 / 31,060 grants and cancels 33,305 / 30,204, with zero grant expiry.
Other workers have almost no cancellations. Inspection identifies repeated
control overtaking: the loop prepares lane-0 DATA, then sends ACKs with larger
packet numbers before its grant arrives. The stale DATA grant is rejected.
Fairer access gives this path more grants, exposing more wasted pacing credit.

At 21G, total endpoint counters report 756,926 / 747,544 TAP TX drops,
103,783 / 137,480 frame expiries and 163 / 9,085 worker queue drops.
Every point has zero admission pressure, socket overflow, inner UDP errors,
invalid/duplicate/out-of-window/wrong-run records, reordering and outer fragments.
The fairness change passes 330 release tests, default-feature tests, Clippy
and 51 short kernel tests. One reconnect takes 19.19 seconds; the existing
service-delay gap remains. Full routed discovery subsequently passes with the
control-overtaking fix, as recorded above.

[Increasing only the DATA cap from 16 to 64 maximum datagrams](../../benches/tap-sender-current-cap64.json)
uses the original request priority. It includes the current loss-before-PTO
barrier, unlike the earlier instrumented cap experiment. BBR's quantum remains
at most 64 KiB; the larger cap does not change the congestion window or packet MTU.

| Requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| 16 | 15.98 / 15.99 | 1.81 / 1.90 | 88.50 / 87.90 | 182.25 / 178.19 |
| 21 | 20.94 / 20.92 | 1.78 / 1.90 | 91.34 / 90.77 | 180.56 / 182.68 |
| Unlimited | 61.51 / 55.08 | 1.88 / 1.84 | 96.90 / 96.60 | 186.05 / 183.87 |
| 16 return | 15.59 / 15.76 | 1.89 / 1.88 | 87.66 / 87.89 | 187.09 / 181.00 |

The larger burst raises 21G goodput from 1.18 / 1.20 to 1.78 / 1.90 Gbit/s
while using slightly less CPU. This is a measured gain, still far below target.
At 21G, endpoint counters report 715,178 / 677,696 TAP TX drops,
41,777 / 62,350 frame expiries, 15,968 / 45,415 worker queue drops and
23,036 / 23,000 canceled grants. There are eight inner UDP receive errors on
the right at that point; other points have none. All points have zero admission
pressure, outer socket overflow, invalid/duplicate/out-of-window/wrong-run records
and outer fragmentation. Reordering stays below 0.0013%.

## Exact sender timing and notification experiment (November 7)

[Two instrumented pairs](../../benches/tap-sender-notify-diagnostic.json) measure
phase transitions and successful-grant transit directly. The isolated build
includes the experimental 64-datagram cap and ACK pruning, but predates the
production loss-before-PTO barrier. Each point requests 21 Gbit/s each way
for ten seconds. No builds or tests overlap measurement.

Exact phase totals put 87–88% of baseline time in Open, 7–9% in Closing,
about 0.4% in Commit and 3–4% in Feedback. These totals include the drain
interval. Open includes pacing waits and flight/request transit; it does not
mean sending was unconstrained. Older sampled-state phase counters cannot
attribute the interval preceding a sample reliably.

| Build / point | Delivered Gbit/s | Daemon CPU % | Grant to pre-send µs | Pre-send to owner receipt µs |
| --- | ---: | ---: | ---: | ---: |
| Baseline / 1 | 1.89 / 1.76 | 185.31 / 181.23 | 17.68 / 18.41 | 39.79 / 39.30 |
| Baseline / 2 | 1.90 / 1.88 | 189.52 / 186.29 | 17.85 / 18.44 | 40.40 / 39.64 |
| Earlier notifications / 1 | 1.87 / 1.91 | 187.34 / 180.23 | 16.77 / 15.98 | 41.35 / 34.91 |
| Earlier notifications / 2 | 1.85 / 2.17 | 196.76 / 194.12 | 16.22 / 15.79 | 37.40 / 35.26 |

The treatment flushes sender messages and worker notifications before the
remaining receive/TAP work, retaining the turn-tail flush. Timing means count
successful-prefix completions; the second interval includes both the syscall
and completion handoff. There is no consistent bidirectional throughput gain,
and additional notification syscall cost was not isolated. The change remains
outside production. The JSON retains loss, per-worker CPU and drop attribution.

## ACK-pruning normal release sweep (November 7)

[Four normal release observations](../../benches/tap-ack-prune.json) measure the
ACK-boundary change on `2692895`, retaining the production 16-datagram burst
cap. The profile and twenty-second points match the preceding sweep.

| Requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| 16 | 15.96 / 15.95 | 1.17 / 1.14 | 92.41 / 92.60 | 191.58 / 187.77 |
| 21 | 20.96 / 20.94 | 1.18 / 1.20 | 94.27 / 94.20 | 194.74 / 190.37 |
| Unlimited | 58.69 / 55.17 | 1.16 / 1.22 | 97.99 / 97.76 | 195.89 / 193.02 |
| 16 return | 15.96 / 15.78 | 1.12 / 1.15 | 92.83 / 92.59 | 186.94 / 188.18 |

This confirms no large throughput gain from pruning: delivery remains
1.12–1.22 Gbit/s with roughly two CPUs per daemon. Unlimited load does not
collapse in this sweep, but the low plateau remains an integration regression.

All points have zero admission pressure, socket overflow, inner UDP receive
errors, invalid/duplicate/out-of-window/wrong-run records and outer fragments.
Maximum reordering is 0.00075%. At 21G, L/R counters report
721,802 / 684,420 TAP TX drops, 337,813 / 362,143 frame expiries and
22,101 / 54,549 worker queue drops. These units cannot be summed.
Of 186,192 / 193,691 grants, 927 / 443 expired and 4,130 / 8,706 were canceled.

The change passes 328 release tests, default-feature tests, Clippy, Rust 1.89
and 53 kernel tests, including foreign rename, namespace move and reconnect.
The routed test confirms 9000 → 1500 → 1280 → 9000 in 652.67 seconds with
returned/filtered PTB and no outer fragments. One reconnect took 19.99 seconds;
that service delay remains unresolved.

## Sender scheduling release sweep (November 7)

[Four normal release observations](../../benches/tap-sender-turn.json) measure
`f0ccac0` with the same profile, twenty-second duration and retained daemons
as the first paced sender sweep. Temporary diagnostics are absent. No builds
or other tests overlap the workload.

| Requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| 16 | 15.97 / 15.89 | 1.11 / 1.13 | 92.93 / 92.76 | 190.99 / 185.30 |
| 21 | 20.96 / 20.70 | 1.10 / 1.14 | 94.64 / 94.39 | 188.37 / 186.44 |
| Unlimited | 61.22 / 57.16 | 1.12 / 1.17 | 98.13 / 97.93 | 193.50 / 190.89 |
| 16 return | 15.98 / 15.97 | 1.16 / 1.18 | 92.60 / 92.45 | 197.57 / 195.50 |

Compared with `c999431`, this includes loss-before-PTO ordering, blocked-plan
preservation, bounded coordinator draining and same-turn handoff. The 21G point
improves from 0.76 / 0.70 to 1.10 / 1.14 Gbit/s. Their individual effects are
not isolated by this sweep. Unlimited load does not reduce goodput in this run;
the low CPU utilization still rules out treating this as the CPU ceiling.

All points have zero admission pressure, outer socket overflow, inner UDP receive
errors, malformed payloads, duplicate delivery and outer fragmentation.
Occasional reordering reaches 0.0021%. At 21G, endpoint L/R counters report
724,174 / 679,880 TAP TX drops, 341,490 / 406,065 expired frames and
17,742 / 51,627 worker queue drops. Of 168,905 / 178,758 send grants,
1,318 / 708 expired and 4,365 / 8,233 were canceled. Drop units differ.
The combined build passes 324 release tests and 51 short kernel tests.
One reconnect resumed ACK progress after 8.91 seconds; the earlier 28.90-second
observation still demonstrates an unresolved service-delay risk.

### Rejected grant shrinks later batches

A regression test reproduces a scheduling defect: a closed sender trims a
prepared sixteen-packet request to ten packets before rejecting the grant.
Even when later credit fits sixteen, the request retains only ten. Reserving
the prefix now restores the original plan on rejection; the same test then
receives all sixteen packets in its grant.

[Instrumented observations](../../benches/tap-sender-prefix-diagnostic.json) compare
`c999431` with this fix alone. Both builds contain identical temporary counters
and receive one statistics signal per second. Each pair uses two consecutive
ten-second points at 21 Gbit/s requested each way, with the same QinQ profile
as the release sweep above. Builds and other tests were stopped during measurement.

| Build / point | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| Instrumented baseline / 1 | 0.68 / 0.55 | 96.52 / 97.22 | 163.51 / 145.46 |
| Instrumented baseline / 2 | 0.71 / 0.65 | 96.41 / 96.72 | 165.14 / 152.15 |
| Preserve rejected batch / 1 | 0.98 / 0.95 | 95.10 / 95.31 | 166.44 / 164.00 |
| Preserve rejected batch / 2 | 0.97 / 0.95 | 95.18 / 95.31 | 174.71 / 172.16 |

The regression test proves the defect. The measured gain leaves throughput far
below the target. Sampled waiting time is concentrated in send-commit/feedback
serialization and pacing; sampling storage never fills. These timings are
approximate observations at coordinator visits, not exact phase-transition
measurements. The diagnostic builds' hashes were not captured, so these points
are exploratory evidence and do not replace the normal release acceptance sweep.

Adding bounded coordinator draining and end-of-turn message handoff to the
instrumented prefix fix delivered 1.07 / 1.13 and 1.11 / 1.06 Gbit/s in two
more matched points. Missing fractions were 94.67 / 94.36% and 94.51 / 94.68%;
daemon CPU was 186.17 / 181.79% and 186.19 / 183.06%.
The linked diagnostic file records these observations and this build's hash.
The coordinator previously processed only one completed flight and one report
per group per turn, even with work budget remaining. It now drains ready work
within the same 64-unit budget; reports that cannot fit wait for the next turn.
Requests and completions also reach handoff queues before the notification flush
in the turn that creates them. Two regressions verify draining and budget limits.
The measurements combine these scheduling changes and do not isolate their
individual gains. The throughput target remains unmet.

An additional diagnostic build raised the extra burst cap from sixteen to
sixty-four maximum-sized datagrams while retaining BBR's quantum (at most
65,536 bytes), window, pacing rate and 100-microsecond grant lifetime.
It delivered 1.81 / 1.87 and 1.95 / 1.93 Gbit/s, with 182.16 / 178.33%
and 191.28 / 187.37% daemon CPU. Missing fractions remained 90.39 to 91.03%.
Admission pressure and outer socket overflow stayed zero. Main retains the
sixteen-datagram policy: this experiment identifies batching sensitivity but
does not establish an acceptable burst policy or meet the performance target.
The linked diagnostic file includes its hash and counters.

### ACK application work

[ACK scan diagnostics](../../benches/tap-ack-scan-diagnostic.json) use the experimental
cap64 build with counters for admitted ACKs, bitmap reads, application calls and
new callbacks. Each ACK averaged 47.6 to 49.0 application bitmap reads and
31.6 to 33.6 newly acknowledged packets, requiring 2.04 to 2.11 bounded calls.
This workload does not establish that ACKs scan the entire retained window.

Pruning already-acknowledged range boundaries during full validation reduced
application reads to 2.01 to 2.10 and calls to 1.04 to 1.06 per ACK. New callbacks
remained near 32. Original range validation still visits about 47 words per ACK;
lost originals remain eligible for late delivery accounting, and the original
largest packet still determines RTT eligibility. Tests cover duplicate/new-tail
ACKs, late lost originals, invalid holes, ring wrap and maximum packet numbers.

Baseline diagnostic goodput was 2.00 / 1.96 and 1.80 / 1.81 Gbit/s; pruning
delivered 1.90 / 2.06 and 1.93 / 1.98. CPU stayed near 1.8 to 1.9 cores per
daemon. The reduction in repeated application work is verified; these short
runs do not establish a throughput gain beyond run variation.

The verified facts are low delivered throughput, low CPU utilization and heavy
upstream dropping/expiry. Grant and feedback serialization, congestion-window
behavior and worker wakeups need attribution. Missing repair alone does not
explain this result. No performance target is waived.

## Bounded transmit expiry (November 6)

[Twelve release observations](../../benches/tap-expiry.json) compare `edf2513`
with `ad17f54` (indexed transmit expiry) and include an intermediate heap prototype.
The final change bounds cleanup to 64 expired frame views per worker turn,
including prepared batches, and defers remaining expired data without sending
it. Exact deadlines replace repeated scans of all retained frames. Heap
updates visit at most 13 levels; pending-queue removal is constant-time.
The heap allocates only at startup. Its two compact indices and queue links
use the same per-frame metadata bytes as the old links on 64-bit builds.

All three builds use the same musl release profile, dependencies, generator,
kernel and 60-second QinQ workload as the ACK comparison below. Each sweep
retains its daemons and sockets across 16G, 21G, unlimited and 16G return.
No owned builds or other tests overlap load. These are single sweeps, not
the five successful repeats required for acceptance.

| Build / requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| Before / 16G | 15.96 / 15.97 | 7.80 / 14.73 | 50.98 / 7.45 | 448.13 / 419.44 |
| Before / 21G | 20.95 / 20.94 | 7.98 / 17.27 | 61.78 / 17.26 | 478.31 / 477.50 |
| Before / unlimited | 52.75 / 39.98 | 7.54 / 16.71 | 85.66 / 58.07 | 470.56 / 472.70 |
| Before / 16G return | 15.97 / 15.97 | 7.56 / 14.74 | 52.45 / 7.37 | 450.03 / 410.03 |
| Indexed expiry / 16G | 15.97 / 15.97 | 7.76 / 14.88 | 51.25 / 6.56 | 455.72 / 424.20 |
| Indexed expiry / 21G | 20.96 / 20.96 | 7.76 / 16.70 | 62.84 / 20.08 | 476.73 / 479.59 |
| Indexed expiry / unlimited | 52.25 / 42.08 | 7.55 / 17.21 | 85.49 / 58.96 | 477.36 / 488.67 |
| Indexed expiry / 16G return | 15.96 / 15.98 | 7.63 / 14.71 | 52.05 / 7.65 | 445.77 / 418.62 |

The final unlimited point declines 2.7% forward and rises 3.1% reverse from
21G. Compared with the matched baseline, its paced goodput is 2.7 / 3.3%
lower, while unlimited goodput is 0.2 / 3.0% higher. These mixed results
establish no general throughput gain. The cleanup bound is a correctness
and scheduling improvement; the overload plateau and CPU ceiling remain open.

The intermediate prototype ordered equal deadlines by frame slot. It delivered
7.67 / 16.77 Gbit/s paced and 7.45 / 16.44 unlimited. The final heap compares
only deadlines, avoiding unnecessary work on equal timestamps. All four
prototype observations remain in the JSON; one reports 0.000054% reverse
reordering. Baseline and final observations report no reordering.

At unlimited load, drop attribution is:

| Build | TAP ingress SKBs | Socket overflow SKBs | Worker queue-drop events | Expired frames | Inner UDP receive-buffer errors |
| --- | ---: | ---: | ---: | ---: | ---: |
| Before | 5230614 / 2343107 | 720624 / 3252 | 10 / 1196 | 0 / 0 | 2743 / 0 |
| Indexed expiry | 5170437 / 2520275 | 1383217 / 3143 | 0 / 2779 | 0 / 0 | 1976 / 124 |

Admission pressure, invalid/duplicate/out-of-window/wrong-run payloads and
outer fragmentation are zero in all twelve observations. TAP and socket
counters count SKBs, queue events may discard aggregates, and expiry counts
frames; they cannot be summed into an exact inner loss total. The final run's
higher socket overflow remains unresolved. The JSON includes every point's
counters, per-thread CPU, generator/receiver CPU and per-core softirq time.

All three builds concentrate QinQ super-frame reads on worker 3 at both
endpoints. That worker also receives substantial outer traffic on the left,
while the right worker receives only control traffic. This placement remains
a verified imbalance; the expiry change does not remove it. Neither missing
recovery nor congestion control explains away the remaining decline.

## ACK-enabled release comparison (November 6)

[Eight observations](../../benches/tap-ack-control.json) compare `623beb5`, immediately
before runtime ACK emission, with `8ac7608`. Both use musl release builds with
full LTO, one codegen unit and identical dependencies. Each sweep keeps the same
daemons, TAPs, sockets and private namespaces through four 60-second points;
PID/start-time checks confirm persistence. No owned build or other test overlaps
load.

Both run on Linux 6.8.0-149-generic, Intel Xeon Gold 6138, with eight workers
per daemon on CPUs 0–7 and 8–15. Separate generator/receiver CPUs are 16/17
and 18/19. Sixteen flows each way carry 1472-byte UDP payloads in 1522-byte
QinQ frames, using 44-segment sources, 500-entry TAP queues and active discovery
capped at 1452 outer UDP bytes. Goodput excludes drain; missing fractions include
it. A CPU value of 100% means one CPU.

| Build / requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| Before ACK / 16G | 15.94 / 15.96 | 8.16 / 14.82 | 48.63 / 6.81 | 363.47 / 356.32 |
| Before ACK / 21G | 20.87 / 20.86 | 8.67 / 17.07 | 58.28 / 17.85 | 408.39 / 428.52 |
| Before ACK / unlimited | 50.76 / 39.94 | 8.55 / 17.74 | 83.09 / 55.43 | 408.28 / 428.99 |
| Before ACK / 16G return | 15.97 / 15.97 | 8.15 / 15.06 | 48.77 / 5.43 | 366.25 / 355.56 |
| ACK enabled / 16G | 15.95 / 15.95 | 8.16 / 14.84 | 48.64 / 6.67 | 442.52 / 420.40 |
| ACK enabled / 21G | 20.95 / 20.95 | 8.04 / 17.65 | 61.49 / 15.47 | 468.42 / 474.64 |
| ACK enabled / unlimited | 49.67 / 40.42 | 7.83 / 16.89 | 84.18 / 58.05 | 461.91 / 477.47 |
| ACK enabled / 16G return | 15.93 / 15.93 | 7.77 / 14.81 | 51.06 / 6.75 | 450.64 / 429.14 |

The first 16G point delivers similar goodput with 21.7 / 18.0% more daemon CPU
in the ACK-enabled build. At unlimited load its CPU use is 13.1 / 11.3% higher,
while goodput is lower than the matched baseline. This build also includes
quota-sized frame stores; the comparison does not isolate every change.
Neither build reaches the target. The new ACK-enabled decline and its CPU cost
remain performance work, not an accepted tradeoff that closes the gate.

Drop counts below use endpoint L/R order; the goodput table uses direction
L→R / R→L. TAP and outer-socket drops count SKBs; worker queue-drop events may
discard aggregates, while expiry counts frames. They cannot be summed into
an exact frame-loss total.

| Build / load | TAP TX drops | Outer socket overflow | Worker queue drops | Expired frames | Inner UDP receive-buffer errors |
| --- | ---: | ---: | ---: | ---: | ---: |
| Before ACK / 21G | 1402494 / 134015 | 546743 / 7669 | 968 / 9914 | 5327 / 20523 | 95006 / 1311 |
| Before ACK / unlimited | 4880618 / 2306319 | 512173 / 4638 | 0 / 2826 | 0 / 0 | 6011 / 205 |
| ACK enabled / 21G | 1489314 / 66213 | 771023 / 4874 | 0 / 1619 | 0 / 0 | 1487 / 71 |
| ACK enabled / unlimited | 4837971 / 2404384 | 1000758 / 7041 | 764 / 3552 | 2340 / 10341 | 1453 / 33 |

All eight points have zero admission pressure, receiver corruption, duplicates,
out-of-window records, wrong-run records, reordering and outer fragmentation.
The JSON includes per-flow results, per-worker counters, thread CPU and per-core
softirq CPU. At unlimited load, summed softirq use on the assigned twenty CPUs
is 23.76% before ACKs and 30.88% with ACKs, separately from daemon CPU.

All super-frame reads concentrate on worker 3 at both endpoints. In the
ACK-enabled unlimited point, left worker 3 reads 914237 super-frames and receives
25.26 GB of outer traffic; right worker 3 reads 2276048 and receives only control
traffic. The left reader is near 99% CPU while worker 5 is nearly idle. These
counters verify concentration and shared read/receive work. The older flush32
sweep placed all left super-frame reads on worker 5, which received only control
traffic. That placement difference is verified; its full throughput cost is not.
These observations do not establish the CPU maximum. Scheduler
profiling and controlled redistribution remain necessary; missing recovery is
not sufficient attribution.

One sweep per build does not satisfy the repeatability gate. The older higher
rates used a different kernel build and TAP queue placement and are retained as
historical observations, not a matched control for ACK overhead.

## Compact transmit storage and source ownership (November 6)

The next experiment replaces one 64-KiB buffer per expanded frame with
bounded frame views. UDP segments borrow their source payload and retain
small rewritten headers; ordinary frames share compact slabs. The original
global pending queue was unsuitable for this layout: it let new arrivals
overtake an older deferred frame and repeatedly scanned queued frames.
A regression reproduces the inversion. Per-lane FIFOs fix it while keeping
64-frame admission/expiry budgets and round-robin lane service.

The storage-only prototype is rejected. Its QinQ delivery fell to about
3.6–3.9 Gbit/s in one direction above the 8-Gbit/s point. FIFO service
removes that severe collapse and measured QinQ reordering, but does not
by itself establish a throughput improvement over the previous layout.

A sampled FIFO profile then found 490–626 queued frame views on two owners
while those owners still averaged 121–122 free physical buffers. Their
shared TAP reader averaged only 12.7 free buffers: retained foreign sources
still consumed the reader's pool. The deadline/arming block consumed about
2.4–2.9% of CPU on those two owners; other corrected samples were within
clock-noise range. This supports fixing source ownership before adding a
deadline cache.

The ownership-exchange candidate swaps an empty owner buffer for the
reader's retained source, preserving the original payload address. Both
sides keep their fixed pool entitlement; delayed returns retain their
credits. Insufficient owner capacity rejects the source and increments
`queue_drops`. No buffer pool or deadline is enlarged.

All rows below are simultaneous 60-second release tests with eight workers
per daemon, 16 flows each way and 500-entry TAP queues. The outer UDP ceiling
is 1452 bytes; discovery remains enabled. QinQ and single-tag UDP use
44-segment sources. SRv6 uses tagged, separately encapsulated IPv6 packets.
Actual offered rate, CPU, per-worker counters and binary hashes are in
[tap-transmit-storage.json](../../benches/tap-transmit-storage.json).
Fresh process/socket placement can differ between observations; these
single observations are not sufficient to attribute every throughput change.

| Observation | Actual offered Gbit/s | Delivered Gbit/s | Missing % | Daemon CPU % | Reordered % |
| --- | ---: | ---: | ---: | ---: | ---: |
| storage-base-qinq-0 | 45.78 / 42.40 | 12.90 / 14.03 | 71.71 / 66.80 | 477.7 / 485.0 | 10.007 / 0.278 |
| storage-qinq-0 | 7.96 / 7.94 | 7.92 / 7.85 | 0.23 / 0.82 | 267.4 / 246.0 | 1.014 / 0.006 |
| storage-qinq-1 | 15.91 / 15.91 | 3.85 / 15.13 | 75.72 / 4.57 | 349.6 / 296.6 | 12.505 / 0.458 |
| storage-qinq-2 | 20.91 / 20.91 | 3.64 / 15.81 | 82.50 / 24.14 | 366.0 / 363.5 | 12.744 / 15.470 |
| storage-qinq-3 | 57.94 / 42.72 | 3.91 / 16.46 | 93.22 / 61.34 | 375.3 / 375.5 | 12.673 / 12.782 |
| fifo-storage-qinq-0 | 7.94 / 7.91 | 7.44 / 6.74 | 5.31 / 13.88 | 247.3 / 229.1 | 0.000 / 0.000 |
| fifo-storage-qinq-1 | 15.89 / 15.91 | 12.30 / 13.47 | 22.25 / 14.98 | 454.9 / 440.2 | 0.000 / 0.000 |
| fifo-storage-qinq-2 | 20.83 / 20.75 | 11.83 / 13.88 | 42.93 / 32.82 | 450.6 / 468.5 | 0.000 / 0.000 |
| fifo-storage-qinq-3 | 46.80 / 44.15 | 12.25 / 13.94 | 73.72 / 68.30 | 457.5 / 479.1 | 0.000 / 0.000 |
| exchange-qinq-0 | 7.99 / 7.98 | 7.95 / 7.89 | 0.11 / 0.83 | 258.0 / 246.3 | 0.000 / 0.000 |
| exchange-qinq-1 | 15.94 / 15.94 | 14.15 / 13.45 | 10.92 / 15.34 | 474.3 / 475.5 | 0.000 / 0.000 |
| exchange-qinq-2 | 20.79 / 20.82 | 16.30 / 13.33 | 21.32 / 35.75 | 519.5 / 521.7 | 0.000 / 0.000 |
| exchange-qinq-3 | 35.53 / 46.73 | 18.60 / 11.96 | 47.31 / 74.25 | 545.6 / 528.3 | 0.000 / 0.000 |
| storage-base-tag-0 | 20.79 / 20.80 | 16.29 / 14.70 | 21.34 / 29.12 | 638.6 / 639.6 | 56.468 / 45.115 |
| storage-base-tag-1 | 29.33 / 29.07 | 15.51 / 15.57 | 46.86 / 46.20 | 682.6 / 693.4 | 47.843 / 43.516 |
| fifo-storage-tag-0 | 20.79 / 20.83 | 16.35 / 15.37 | 21.04 / 25.96 | 593.2 / 596.1 | 46.473 / 41.123 |
| fifo-storage-tag-1 | 30.76 / 30.50 | 16.69 / 15.63 | 45.37 / 48.41 | 695.5 / 684.9 | 38.668 / 35.897 |
| exchange-tag-0 | 20.85 / 20.86 | 16.58 / 15.48 | 20.17 / 25.50 | 596.7 / 599.7 | 47.262 / 40.126 |
| exchange-tag-1 | 33.59 / 35.41 | 16.38 / 14.02 | 51.03 / 60.25 | 626.8 / 633.0 | 33.772 / 37.835 |
| storage-base-srv6-0 | 4.98 / 4.98 | 4.56 / 4.90 | 8.13 / 1.23 | 430.8 / 403.0 | 0.323 / 0.206 |
| storage-base-srv6-1 | 7.06 / 6.93 | 5.71 / 5.89 | 18.82 / 14.73 | 525.3 / 484.4 | 0.488 / 3.184 |
| fifo-storage-srv6-0 | 4.98 / 4.98 | 4.40 / 4.89 | 11.28 / 1.29 | 451.4 / 411.0 | 0.000 / 0.000 |
| fifo-storage-srv6-1 | 6.95 / 7.13 | 5.32 / 6.01 | 23.04 / 15.28 | 572.2 / 514.0 | 0.000 / 0.001 |

The first exchange sweep improves QinQ aggregate delivery but still loses
reverse-direction goodput under unlimited load: 13.33 → 11.96 Gbit/s.
Single-tag reordering remains substantial. Neither result meets the gate.

Drop attribution for the exchange QinQ points follows. Values are left /
right daemon counters, not direction-paired frame losses. TAP and socket
drops count SKBs; source queue drops can discard multiple frames. Do not
sum these counters as though their units matched.

| Point | TAP TX drops | Worker queue drops | Admission pressure | Expired frames | Socket overflow | Inner UDP receive errors |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| exchange-qinq-2 | 12530 / 510652 | 464953 / 995 | 0 / 0 | 0 / 0 | 677179 / 43382 | 5881 / 26349 |
| exchange-qinq-3 | 1190358 / 3806425 | 717107 / 6100 | 0 / 0 | 0 / 16820 | 455456 / 49930 | 10410 / 23769 |

The right QinQ reader reads only one GSO source per worker turn. As reverse
receive delivery rises from 9.94 to 12.15 GB between those points, its source
reads fall from 1.900 to 1.605 million. The left reader handles almost no
receive delivery and grows from 2.395 to 2.924 million reads. This is a
verified scheduling asymmetry; its contribution to the goodput decline
requires the bounded source-batching comparison below.

The same validation exposed an independent reconnect bug: a successful
new handshake reused a failed PMTU path whose next probe was still in the
future. Frames expired before baseline confirmation resumed. Changing the
selected probe connection now invalidates old proofs and makes a fresh probe
due, preserving a failed path's zero DATA limit until confirmation succeeds.
Unchanged shared-session probes retain their history. The global probe
budget still applies; reconnect does not guarantee immediate confirmation
of every lane.

A later Linux 7.0 reconnect repeat caught a separate test precondition error:
carrier was active while the transmit PMTU was still failed. One frame
expired; no queue, admission or socket-overflow drop occurred. PMTU recovered
on a later probe. The log does not identify why the first probe went unanswered.
The device-lifecycle test now waits for usable PMTU in the current generation
on all four transmit lanes before injecting its single frame. A deterministic
test loses the first reconnect probe and checks continued DATA blocking until
the scheduled retry succeeds. Carrier alone does not promise lossless DATA
during baseline recovery.

Correctness checks pass on Linux 6.8.0-147-generic and Ubuntu 26.04.1 /
Linux 7.0.0-43-generic: kernel unit tests, runtime forwarding/reconnect,
external TAP renames and namespace moves. Storm checks observe no hot-path
allocations/deallocations, corruption or duplicates. They report bounded
queue drops under overload instead of assuming the queues cannot fill.
Both kernels also pass the full 650-second routed MTU sequence, including
the real 600-second upward retry, without captured outer fragments or capture
drops. Release/default tests, Clippy with warnings denied, Rust 1.89 checks
and formatting pass. A short-write regression now tests the common result validator directly;
the prior eventfd fixture returned a different error on Linux 7.0.
No kernel or distribution is treated as the sole platform contract.
The range-packer build repeats the full routed sequence on both kernels
(650.59 / 650.41 seconds). After the PMTU readiness correction, both runtime
tests pass on each kernel and the external-move/reconnect test passes three
additional Linux 7.0 repeats. Cross-compilation also passes for aarch64,
riscv64gc and powerpc64le Linux musl; these are compile checks, not runtime
compatibility evidence.

### Bounded source batches and persistent overload

Allowing up to four GSO source reads per batch reduced the busy QinQ
reader's read syscalls from 1.605 million to 0.434 million in the unlimited
observations. Delivery reached 20.34 / 12.20 Gbit/s, still below the
bidirectional requirement. The narrower owner-batch variant restores a
one-source read limit whenever an input needs expansion on the reader;
foreign inputs can grow the next batch from one to two to four sources.
Expansion still stops after 64 frames or 64 KiB.

| Variant / workload / load | Actual offered Gbit/s | Delivered Gbit/s | Missing % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| four-source / QinQ / 21G | 20.85 / 20.84 | 16.31 / 13.83 | 21.47 / 33.40 | 532.5 / 556.7 |
| four-source / QinQ / unlimited | 31.47 / 43.78 | 20.34 / 12.20 | 35.14 / 72.03 | 579.3 / 567.2 |
| four-source / single tag / 21G | 20.69 / 20.72 | 14.95 / 14.19 | 27.47 / 31.29 | 570.8 / 586.7 |
| four-source / single tag / unlimited | 29.94 / 30.46 | 15.32 / 15.57 | 48.61 / 48.67 | 678.4 / 694.6 |
| owner-batch / QinQ / 21G | 20.85 / 20.87 | 16.27 / 13.64 | 21.70 / 34.39 | 526.8 / 550.1 |
| owner-batch / QinQ / unlimited | 32.53 / 43.40 | 20.05 / 12.07 | 38.14 / 72.09 | 563.3 / 558.0 |
| owner-batch / single tag / 21G | 20.88 / 20.92 | 14.21 / 12.72 | 31.68 / 38.98 | 508.6 / 492.7 |
| owner-batch / single tag / unlimited | 32.04 / 30.88 | 17.52 / 15.41 | 45.08 / 49.91 | 684.0 / 706.1 |
| owner-batch / SRv6 / 5G | 4.98 / 4.98 | 4.35 / 4.85 | 12.19 / 2.25 | 442.5 / 412.8 |
| owner-batch / SRv6 / unlimited | 6.74 / 6.69 | 5.06 / 5.96 | 24.69 / 10.68 | 572.4 / 510.3 |

The single-tag results are mixed, with substantial reordering; SRv6 shows
no general throughput improvement from compact storage. Two additional
four-source SRv6 observations used one generator segment per send. They
saturated the generators at 1.86–1.96 Gbit/s offered and delivered
1.85–1.95 Gbit/s. They are retained in the JSON as generator-limited controls,
not compared with the 44-segment transport ceilings.

The earlier multi-rate wrapper restarted the daemons at every point.
The harness now uses its existing inner rate loop, retaining the same TAPs,
sockets, daemons and namespaces. PID/start-time checks confirm this across
points. Separate generator run IDs reject late traffic from earlier points.
This removes transport restart as a confounder in overload/recovery sweeps.

The owner-batch persistent QinQ sweep is:

| Requested load | Actual offered Gbit/s | Delivered Gbit/s | Missing % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| 16G | 15.94 / 15.95 | 14.17 / 13.34 | 10.78 / 16.10 | 477.2 / 469.2 |
| 21G | 20.90 / 20.91 | 16.61 / 13.78 | 20.27 / 33.90 | 532.9 / 555.9 |
| unlimited | 31.49 / 42.02 | 20.51 / 12.75 | 34.64 / 69.55 | 573.9 / 570.6 |
| 16G recovery | 15.93 / 15.95 | 14.09 / 13.36 | 11.25 / 15.98 | 466.4 / 466.3 |

Every point reports zero reordering. The reverse direction still declines
7.5% between 21G and unlimited load while forward delivery rises. Returning
to 16G restores the earlier goodput: this sweep shows recovery, not an
accumulating poisoned state. Shared reader/receive work remains a measured
asymmetry; its full contribution to the decline and the CPU ceiling are
not yet isolated.

### Receive delivery batching

The 16-completion intermediate drain fragmented receive-side USO groups.
Raising it to 32, while retaining the same 64-record/64-datagram/64-KiB
receive budgets and pressure drain/retry, increased the mean unlimited
QinQ group from 12.13 / 11.90 to 18.52 / 17.63 frames. TAP write calls fell
from 5.49 / 8.97 million to 3.78 / 6.04 million. These are separate
persistent sweeps, so socket placement can still affect their comparison.

| Workload / requested load | Actual offered Gbit/s | Delivered Gbit/s | Missing % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| qinq / 16G | 15.96 / 15.96 | 14.43 / 13.88 | 9.25 / 12.70 | 472.5 / 463.0 |
| qinq / 21G | 20.83 / 20.89 | 16.68 / 14.43 | 19.65 / 30.70 | 529.2 / 548.3 |
| qinq / unlimited | 33.57 / 41.67 | 20.63 / 13.46 | 38.36 / 67.58 | 575.0 / 577.2 |
| qinq / 16G recovery | 15.95 / 15.96 | 14.39 / 13.73 | 9.36 / 13.61 | 463.4 / 460.8 |
| tag / 21G | 20.93 / 20.94 | 17.10 / 15.27 | 18.02 / 26.83 | 573.2 / 570.6 |
| tag / unlimited | 34.45 / 34.38 | 18.26 / 16.49 | 46.75 / 51.83 | 706.2 / 720.1 |
| srv6 / 5G | 4.98 / 4.99 | 4.56 / 4.93 | 8.21 / 0.74 | 457.1 / 419.9 |
| srv6 / unlimited | 6.87 / 6.71 | 5.24 / 5.98 | 23.46 / 10.67 | 587.6 / 516.1 |

The reverse QinQ direction still loses 6.7% between 21G and unlimited,
then recovers at 16G. Single-tag traffic improves at unlimited load but
reports 32–36% reordering. SRv6 remains about 5.24 / 5.98 Gbit/s unlimited.
Reducing writes helps this workload; it does not establish a CPU ceiling
or satisfy the throughput, loss or overload-stability gates.

Removing the intermediate drain entirely was also tested and reverted.
It kept the same receive budgets, pressure drain/retry and final TAP-interest
refresh after transmit work, and passed all 28 kernel tests. Its persistent
QinQ sweep was worse:

| Requested load | Actual offered Gbit/s | Delivered Gbit/s | Missing % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| 16G | 15.97 / 15.95 | 14.07 / 13.51 | 11.52 / 14.99 | 467.9 / 459.8 |
| 21G | 20.87 / 20.92 | 16.07 / 13.17 | 22.76 / 36.80 | 525.9 / 523.7 |
| unlimited | 28.26 / 39.73 | 19.14 / 12.25 | 32.01 / 69.05 | 560.4 / 550.4 |
| 16G recovery | 15.89 / 15.90 | 14.25 / 13.44 | 10.00 / 15.21 | 473.3 / 468.9 |

The retained implementation uses the 32-frame intermediate threshold.
Final TAP delivery and readability updates remain after transmit processing:
transmission can release credits after an earlier update disabled TAP reads.
Moving that update before transmit could leave readable input disabled while
the worker sleeps.

### Per-worker evidence in the retained build

In the persistent 32-completion QinQ sweep, the right TAP reader (worker 5)
is already at 98% CPU under paced load. Unlimited load increases its receive
work while its source intake falls:

| Right reader, 60 seconds | 21G requested | Unlimited |
| --- | ---: | ---: |
| Total CPU % | 98.01 | 98.19 |
| User / system CPU % | 25.19 / 72.82 | 26.76 / 71.43 |
| GSO sources read | 2,178,214 | 1,957,130 |
| TAP read calls | 722,755 | 640,356 |
| Outer receive GB | 11.06 | 16.18 |
| TAP write calls | 302,459 | 445,019 |

The left reader receives almost no DATA and grows from 2,410,112 to
3,543,328 sources. This is a measured imbalance within the same running
processes. It supports the shared reader/receive CPU bottleneck hypothesis;
it does not isolate every kernel cost or prove that this alone accounts for
the 6.7% reverse-goodput decline.

The busiest left receive worker reaches 97% CPU, while another worker uses
20%. Left workers 2 and 3 record 536,455 and 541,448 queue drops under
unlimited load; their socket-overflow counts are 273,367 and 920,559.
Total daemon CPU remains 575% / 577% despite individual saturated cores.
Aggregate idle CPU therefore does not establish forwarding headroom.
Stage 5 must revisit work placement and shared-reader service with per-worker
measurements, alongside kernel I/O cost. Counter deltas include the drain
interval; CPU samples cover offered load.

### Tagged small-frame follow-up

These ten release observations use the same baseline and retained storage
binaries as the larger-frame comparison. Each run starts fresh processes
and sockets, then keeps them for a paced and unlimited point, 60 seconds
each. Eight workers per daemon, 16 flows per direction, 44 segments per
source, 500-entry TAP queues and a 1452-byte outer UDP ceiling are fixed.
The paced request is eight million frames/s per direction. A 64-byte frame
has one VLAN and 18 UDP payload bytes; a 128-byte frame has QinQ and
78 payload bytes. Gbit/s below counts UDP payload, not Ethernet overhead.
Full counters, per-flow counts, CPU samples and binary hashes are in
[tap-small-frame-storage.json](../../benches/tap-small-frame-storage.json).

| Observation | Actual offered Gbit/s | Delivered Gbit/s | Million frames/s | Missing % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: | ---: |
| small-base-tag-0 | 1.134 / 1.114 | 0.683 / 0.737 | 4.75 / 5.12 | 39.49 / 33.58 | 721.5 / 717.1 |
| small-base-tag-1 | 1.583 / 1.644 | 0.762 / 0.726 | 5.29 / 5.04 | 51.71 / 55.66 | 728.9 / 720.6 |
| small-storage-tag-0 | 1.141 / 1.143 | 0.381 / 0.513 | 2.65 / 3.56 | 65.99 / 54.34 | 466.9 / 467.8 |
| small-storage-tag-1 | 1.769 / 1.651 | 0.437 / 0.531 | 3.03 / 3.69 | 75.20 / 67.72 | 499.4 / 498.9 |
| small-storage-tag-repeat-0 | 1.132 / 1.137 | 0.683 / 0.738 | 4.74 / 5.12 | 39.46 / 34.86 | 710.0 / 707.0 |
| small-storage-tag-repeat-1 | 1.584 / 1.617 | 0.731 / 0.760 | 5.07 / 5.28 | 53.72 / 52.83 | 756.5 / 745.0 |
| small-base-qinq-0 | 4.954 / 4.961 | 2.112 / 0.630 | 3.38 / 1.01 | 57.21 / 87.26 | 350.8 / 385.1 |
| small-base-qinq-1 | 7.274 / 7.482 | 2.050 / 0.687 | 3.29 / 1.10 | 71.72 / 90.79 | 355.2 / 384.7 |
| small-storage-qinq-0 | 4.931 / 4.943 | 2.188 / 1.550 | 3.51 / 2.48 | 55.45 / 68.53 | 452.1 / 476.6 |
| small-storage-qinq-1 | 7.245 / 7.524 | 2.181 / 1.365 | 3.50 / 2.19 | 69.79 / 81.80 | 441.2 / 458.0 |

The first retained 64-byte run is much slower than the baseline. Four
workers per daemon approach saturation while the other four use only
27–31% CPU. A fresh run of the same binary restores roughly baseline
delivery and spreads work across all eight workers. This demonstrates
placement sensitivity; it does not isolate compact storage as the cause
of the first regression. Single-tag traffic still reorders: the repeated
unlimited run reports 25.1% / 25.5%.

The retained QinQ run improves reverse delivery over this baseline
placement, but its reverse rate falls 11.9% from paced to unlimited load.
This is another unresolved overload decline. Neither these single
comparisons nor the fresh-placement repeat establish a CPU ceiling.

| Retained unlimited run | TAP TX drops | Worker queue drops | Socket overflow | Inner UDP receive errors |
| --- | ---: | ---: | ---: | ---: |
| small-storage-tag-1 | 12539491 / 10265753 | 0 / 0 | 667951 / 112470 | 1066 / 0 |
| small-storage-tag-repeat-1 | 7783246 / 7754017 | 0 / 0 | 607422 / 554973 | 298 / 10095 |
| small-storage-qinq-1 | 10676868 / 13283654 | 252950 / 3561 | 144095 / 93945 | 0 / 165 |

Admission pressure and expired frames are zero in all ten observations.
All report zero corrupted, duplicate, too-old and wrong-run application
packets, and zero outer IPv6 fragment creations. Source/SKB drop counters
can each represent many frames and cannot be summed into frame loss.
Mixed traffic and non-coalescible small frames still need validation.

## Local acceptance gate

The local gate uses five 60-second bidirectional release runs at inner MTU
1500, with 16 flows per direction and 21 Gbit/s paced offered load per
direction. Every run must deliver at least 20 Gbit/s of UDP payload each way
with fewer than 1% missing frames. Unlimited-load delivery must be no lower
than paced delivery. Report actual offered load: a generator that cannot
reach the requested rate cannot establish the gate.

Record daemon and generator CPU, per-core IRQ/softirq time, and all transport,
socket, TAP and receiver drop counters. Keep the four-worker results as a
comparison; also test eight workers, queues and lanes per daemon with explicit
CPU placement. These criteria are not yet met.

## Profile and method

| Field | Value |
| --- | --- |
| Date | 2026-11-05 |
| Before | `a27d8e9` plus counter/snapshot observability; original receive/packing behavior |
| After | `a69f88d`, including `a4c6a7d` and `9db630c` |
| Build | Rust 1.99.1, all features, x86_64-unknown-linux-musl, release: opt-level 3, full LTO, strip, one codegen unit |
| Kernel / CPU | Linux 6.8.0-147-generic; Intel Xeon Gold 6138, nominal 2.00 GHz |
| Transport | Two daemons, one session each; four workers, four TAP queues and four TX lanes per daemon |
| Outer path | IPv6 UDP loopback inside a disposable container namespace; 1232-byte UDP ceiling; GSO/GRO |
| Inner path | IPv4 UDP through two TAPs in separate namespaces, MTU 1500, DF, fixed neighbors; no direct inner path |
| Traffic | iperf3 3.20; two simultaneous unidirectional client/server pairs; 1 or 16 flows each way |
| Sampling | Ten seconds per point, no warmup; both daemons stay running throughout each rate sweep |
| CPU placement | Daemons: left 0–3, right 4–7. Senders: left 8–11, right 16–19. Receivers: left 12–15, right 20–23 |
| Topology | CPUs 0–19 are on socket 0; receiver CPUs 20–23 are on socket 1. Shared local machine; no exclusive CPU reservation |
| Impairment | No injected delay or loss; overload still drops traffic |

Each sweep retains its source ports and daemons, so a later unlimited point
cannot hide poisoned reassembly state by restarting the transport. Source
ports start at 51000 and increment per stream. Independent sweeps create new
outer sockets: reuseport placement can differ. They are not paired trials
with identical kernel hash placement.

Goodput is received **UDP payload**, excluding all headers. Frame sizes exclude
FCS; payload length is frame length minus 42 bytes. Offered rate uses actual
sender packet counts and durations, rather than assuming iperf reached its
requested rate. Missing percentage is `100 * (1 - received / sent)`, including
missing tails. The receiver duration determines goodput. CPU snapshots also
include connection setup/teardown, which can extend the interval after overload.

The old `--bidir` generator shared sending and receiving CPU sets. Diagnostics
found hundreds of thousands of inner UDP receive-buffer errors under unlimited
load. The current four-process setup uses separate CPU sets and records those
errors. It does not assume that every remaining loss belongs to the transport.

## Verified causes and changes

- The 64 receive slots were shared by incomplete and completed frames. A large
  GRO batch could fill them before TAP delivery. Receive work now yields after
  64 expanded datagrams, 64 records or 64 KiB, with TAP delivery interleaved.
  The last datagram is indivisible and may exceed the record/byte target.
- Whole-datagram reservation rejected useful tails when a new head could not
  obtain a slot. Fully validated tails now progress in existing slots. The
  packet remains unacknowledged until all nonterminal DATA is retained; a
  drain that frees slots permits one retry.
- A GSO aggregate could end in the middle of a frame. Dropping that aggregate
  left incomplete frames occupying slots until expiry. Packing now ends a
  planned GSO batch at a frame boundary. The regression drops alternate
  aggregates and verifies that retained batches leave no orphan frames.
  Individual on-wire packet loss still requires bounded repair.
- Receive backlog could consume the shared buffer pool and starve transmit
  batching. Eight of the existing 128 buffers per worker are reserved for RX;
  RX cannot consume the TX share. No pool or reassembly limit was enlarged.
- A 128-record receive allowance competed with a 64-frame TAP-read allowance.
  Small-frame reverse delivery fell under load. The 64-record allowance removes
  that particular imbalance.
- Reuseport collisions could register several receive lanes on one worker.
  Lane ownership now distributes consecutive lane IDs independently of the
  socket that first receives them. The collision regression checks handoff,
  installation and complete buffer return.
- An idle worker could repeatedly poll a readable socket while all its RX
  buffers were held by other workers. Read interest is now suppressed in that
  state and restored after buffer return. Existing handoff notifications wake
  the worker; a regression checks that readiness resumes.

The 64-slot limit and 100 ms frame lifetime are unchanged. Tests cover
over-capacity bursts, expanded GRO budgets, packed tail/head pressure, TAP
backpressure, duplicate suppression and ACK exclusion. The release container
storm checks integrity and zero allocations/deallocations during forwarding.
The full release suite, container worker/runtime cases, Clippy and formatting
pass for the current fixes.

## MTU-1500 rate sweeps

All pairs are L→R / R→L except process CPU, which is left / right.
Requested rate is **per flow**, so 125M with 16 flows requests 2 Gbit/s each way.
CPU uses one core as 100%; each daemon can use four cores.

| Revision | Flows | Requested/flow | Actual offered Gbit/s | Delivered Gbit/s | Missing % | Daemon CPU % |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| before | 1 | 100M | 0.10 / 0.10 | 0.100 / 0.100 | 0.00 / 0.00 | 40.4 / 24.9 |
| after | 1 | 100M | 0.10 / 0.10 | 0.100 / 0.100 | 0.00 / 0.00 | 41.3 / 39.9 |
| before | 1 | 1G | 1.00 / 1.00 | 0.986 / 0.803 | 1.34 / 19.67 | 97.7 / 90.9 |
| after | 1 | 1G | 1.00 / 1.00 | 0.992 / 0.986 | 0.77 / 1.36 | 102.5 / 112.3 |
| before | 1 | 2G | 2.00 / 2.00 | 0.007 / 0.009 | 99.66 / 99.55 | 116.4 / 79.6 |
| after | 1 | 2G | 2.00 / 2.00 | 1.207 / 1.377 | 39.64 / 31.15 | 100.0 / 103.9 |
| before | 1 | 3G | 3.00 / 3.00 | 0.004 / 0.005 | 99.88 / 99.84 | 133.4 / 92.9 |
| after | 1 | 3G | 3.00 / 3.00 | 1.191 / 1.388 | 59.50 / 53.72 | 96.6 / 102.0 |
| before | 1 | unlimited | 4.12 / 3.74 | 0.005 / 0.012 | 99.88 / 99.67 | 134.6 / 96.5 |
| after | 1 | unlimited | 3.93 / 3.96 | 1.249 / 1.315 | 68.18 / 66.09 | 96.1 / 102.3 |
| before | 16 | 125M | 2.00 / 2.00 | 1.234 / 1.985 | 37.03 / 0.74 | 309.0 / 297.4 |
| after | 16 | 125M | 2.00 / 2.00 | 1.958 / 1.906 | 2.07 / 4.71 | 322.5 / 341.6 |
| before | 16 | 250M | 4.00 / 4.00 | 1.008 / 1.889 | 74.79 / 52.78 | 330.4 / 301.9 |
| after | 16 | 250M | 4.00 / 4.00 | 2.197 / 3.209 | 43.95 / 19.77 | 344.8 / 333.4 |
| before | 16 | 500M | 8.00 / 8.00 | 0.805 / 0.071 | 89.73 / 99.09 | 348.6 / 319.6 |
| after | 16 | 500M | 8.00 / 8.00 | 2.398 / 3.383 | 69.41 / 57.70 | 359.4 / 349.2 |
| before | 16 | unlimited | 12.68 / 12.72 | 0.143 / 0.117 | 98.85 / 99.06 | 319.7 / 294.2 |
| after | 16 | unlimited | 13.21 / 12.90 | 2.569 / 3.081 | 80.55 / 76.10 | 286.1 / 289.3 |

Repeated unlimited points after another paced overload point delivered
1.260 / 1.434 Gbit/s for one flow and 2.441 / 3.000 Gbit/s for 16 flows.
The 16-flow paced 500M points delivered 2.398 / 3.383 and 2.512 / 3.441 Gbit/s.
The reverse-direction decline is still material; these results do not establish
the theoretical CPU maximum or a load-independent plateau.

## Small frames

These are unlimited-load points from `a69f88d`. The data file also
contains the preceding paced points and repeated 60-byte overload points.

| Frame bytes | Flows | Delivered frames/s | Delivered Gbit/s | Missing % | Daemon CPU % |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 60 | 1 | 176101 / 176240 | 0.0254 / 0.0254 | 50.77 / 51.06 | 93.3 / 102.3 |
| 60 | 16 | 321847 / 511860 | 0.0463 / 0.0737 | 73.47 / 57.46 | 369.0 / 346.9 |
| 64 | 1 | 168814 / 169334 | 0.0297 / 0.0298 | 57.27 / 54.44 | 93.4 / 102.6 |
| 64 | 16 | 297062 / 390617 | 0.0523 / 0.0687 | 74.87 / 66.02 | 357.6 / 348.8 |
| 128 | 1 | 166793 / 167195 | 0.1148 / 0.1150 | 50.88 / 56.77 | 97.1 / 102.6 |
| 128 | 16 | 339887 / 301506 | 0.2338 / 0.2074 | 72.19 / 75.17 | 347.5 / 354.3 |

Single-flow runs plateau near 160–178 thousand frames/s. With 60-byte frames
and 16 flows, paced and unlimited saturation points stay around 313–327 thousand
frames/s forward and 508–515 thousand reverse. With 64-byte frames, reverse
delivery falls from 448,939 frames/s at 10M per flow to 390,617 unlimited.
Inner UDP receive-buffer drops are too few to explain that decline. Further
worker/kernel profiling is required.

## Single-socket follow-up

A separate 15-second-per-point sweep uses the same `a69f88d` binary and
transport settings, with all 20 test CPUs on socket 0. Daemons remain on 0–3
and 4–7; left sender/receiver use 8–11 / 12–13, right sender/receiver 14–17 /
18–19. Receiver sets shrink from four CPUs to two, and outer sockets are new.
This is a different measurement profile, not an isolated NUMA A/B comparison.

Both cases have 16 flows each way. Rows retain sweep order; goodput and
frames/s pairs are L→R / R→L, process CPU is left / right.

| Frame bytes | Requested/flow | Delivered Gbit/s | Delivered frames/s | Daemon CPU % |
| ---: | --- | ---: | ---: | ---: |
| 64 | 3M | 0.047 / 0.047 | 269840 / 269875 | 329.1 / 323.1 |
| 64 | 10M | 0.072 / 0.086 | 407914 / 488792 | 360.8 / 327.3 |
| 64 | unlimited | 0.073 / 0.078 | 414808 / 443111 | 354.2 / 337.7 |
| 64 | 10M | 0.070 / 0.085 | 396069 / 485555 | 359.3 / 314.1 |
| 64 | unlimited | 0.078 / 0.083 | 443767 / 469521 | 359.8 / 335.2 |
| 1514 | 125M | 1.972 / 1.912 | 167432 / 162329 | 328.2 / 351.1 |
| 1514 | 250M | 2.738 / 2.279 | 232547 / 193570 | 315.8 / 327.9 |
| 1514 | 500M | 2.613 / 2.099 | 221920 / 178208 | 344.5 / 344.7 |
| 1514 | unlimited | 2.878 / 2.706 | 244354 / 229766 | 291.9 / 279.6 |
| 1514 | 500M | 2.727 / 2.215 | 231554 / 188060 | 351.6 / 348.4 |
| 1514 | unlimited | 2.850 / 2.602 | 241988 / 221000 | 361.7 / 352.2 |

The 64-byte reverse direction falls from 488,792 to 443,111 frames/s on the
first paced/unlimited pair (9.3%), and from 485,555 to 469,521 on the second
(3.3%). Moving all work onto one socket therefore does not eliminate the
observed decline. This does not identify its cause.

MTU-1500 unlimited points deliver 2.878 / 2.706 and 2.850 / 2.602 Gbit/s,
above their preceding 500M-per-flow points. There is no unlimited-load decline
in this particular sweep, but the 24-CPU profile's decline remains unexplained.
Neither profile establishes a universal CPU ceiling or meets the throughput
gate. All follow-up points have zero admission-pressure and worker queue-drop
counts; isolated expiry events and socket overflow remain in the data.

## Drop attribution

The following unlimited MTU-1500 points use **left / right endpoint** order.
Admission pressure, queue drops, expiry and socket overflow are separate
counters. TAP TX drops occur before the daemon reads the inner frame; inner UDP
receive errors occur after TAP delivery.

| Revision / flows | Admission pressure | Worker queue drops | Expired frames | Socket overflow SKBs | TAP TX drops | Inner UDP receive-buffer errors |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| before / 1 | 3763223 / 4342629 | 0 / 0 | 6359 / 6389 | 25258 / 17635 | 60911 / 1282 | 0 / 0 |
| after / 1 | 0 / 0 | 0 / 0 | 0 / 0 | 10641 / 13982 | 1708952 / 1796171 | 82 / 2434 |
| before / 16 | 5010166 / 5246750 | 0 / 0 | 24328 / 23546 | 177214 / 250215 | 2348042 / 4458183 | 0 / 29 |
| after / 16 | 0 / 0 | 0 / 0 | 0 / 1 | 146074 / 139986 | 6266662 / 6044300 | 671 / 1640 |

Socket overflow counts kernel SKBs, which may contain several GSO/GRO datagrams.
It cannot be added to frame expiry or queue counts to obtain missing inner
frames. Expiry combines sender and receiver events. TAP/link counters include
control traffic as well as the measured UDP streams. Counter snapshots can lag
the final overflow until the next successful receive.

The admission-pressure cascade disappears in these after runs. Remaining losses
are visible at TAP ingress and the outer receive sockets, with smaller losses
at the inner receiver. That locates drops; it does not yet explain the remaining
goodput decline. Outer IPv6 fragment creation and reassembly deltas are zero
throughout all 95 recorded points.

## CPU and profiling

The data preserves each core's eight tick deltas. Below, CPU-set entries are
mean **busy%/softirq%**; busy includes user, nice, system, IRQ and softirq.
Per-core data includes unrelated activity and must not be added to process
CPU percentages. Generator CPU is the sum of the local sender and receiver.

| Frame / flows | Generator left/right % | CPUs 0–3 | 4–7 | 8–11 | 12–15 | 16–19 | 20–23 |
| --- | ---: | --- | --- | --- | --- | --- | --- |
| 1514 / 1 | 126.7 / 140.0 | 27.0/0.5 | 26.0/0.4 | 25.0/0.0 | 7.3/0.0 | 25.5/0.0 | 9.8/0.0 |
| 1514 / 16 | 482.0 / 485.5 | 74.3/1.1 | 72.8/1.3 | 77.4/0.2 | 16.8/0.1 | 80.8/0.0 | 16.2/0.0 |
| 60 / 16 | 545.7 / 506.1 | 94.9/1.2 | 87.4/1.6 | 98.1/0.2 | 39.6/0.1 | 98.1/0.0 | 27.0/0.0 |
| 64 / 16 | 502.7 / 498.2 | 92.0/1.3 | 88.2/1.5 | 97.0/0.3 | 29.4/0.1 | 97.3/0.0 | 26.2/0.0 |
| 128 / 16 | 484.0 / 515.5 | 90.7/1.6 | 89.3/1.4 | 97.8/0.3 | 23.5/0.1 | 97.7/0.0 | 30.2/0.0 |

A separate 20-second, 1514-byte, 16-flow profile sampled thread CPU time every
256 worker turns on `9db630c`. TAP reads consumed about 24% of sampled CPU;
TAP writes about 22%; transmit flush about 14%; epoll about 7%. Receive processing
and final TAP flush together accounted for 37%, including those TAP writes.
The profile exposed the idle receive polling fixed in `a69f88d`. Its timings
include startup and sampling overhead and are excluded from throughput tables.
The data retains per-worker samples and turn counts; they are directional
evidence for further profiling, not a cycle-accurate cost model. These old
shares include uncalibrated clock-read costs; use the calibrated follow-up
below for CPU attribution.

The next comparisons must control CPU/socket placement and repeat the remaining
64-byte and MTU-1500 declines. Neither NUMA placement nor absent recovery is a
verified explanation for those declines. Bounded repair remains necessary to
prevent independent outer losses from multiplying inner-frame loss by the split
count. Frame-aligned local GSO batches do not satisfy that requirement.

## Reproduce and inspect

Build the release daemon:

```sh
cargo build --release --all-features --target x86_64-unknown-linux-musl
```

Copy it and [tap_transport.sh](../../benches/tap_transport.sh) into a disposable
container with no external network, tun, CAP_SYS_ADMIN, CAP_NET_ADMIN,
CAP_NET_RAW, iproute2, iperf3 3.20, taskset, unshare, nsenter and POSIX utilities.
The default CPU sets require CPUs 0–23. Generator/receiver CPU sets can be
overridden with the four environment variables used by the script.

```sh
BITRATE='100M 1G 2G 3G 0 3G 0' \
    sh /root/tap_transport.sh /root/unquic 1514 1 10 /root/one-flow
BITRATE='125M 250M 500M 0 500M 0' \
    sh /root/tap_transport.sh /root/unquic 1514 16 10 /root/many-flows
BITRATE='3M 10M 0' \
    sh /root/tap_transport.sh /root/unquic 64 16 10 /root/small-frames
```

Each output directory must be new. Numbered subdirectories are consecutive
points in one sweep. The script records both client/server JSON pairs, process
and thread ticks, per-core ticks, inner/outer network counters, TAP counters
and SIGUSR1 worker snapshots. It removes its namespaces and processes on exit.
Collect results and delete the disposable container when testing is finished,
including on failure.

[tap_transport-overload.json](../../benches/tap_transport-overload.json) contains
exact counts, durations, CPU ticks, counter deltas, revision/binary identities
and profile samples for this investigation.
[tap_transport-baseline.json](../../benches/tap_transport-baseline.json) preserves
the earlier `74adc30` unlimited-load baseline, which used the older
`--bidir` generator profile and is not directly comparable to these sweeps.

## Audit follow-up: contiguous reassembly copy and timer rearming

The common in-order reassembly path now copies each piece as one slice and
clears only the coverage words used by the frame. The overlap path retains
the first bytes received, including an out-of-order tail followed by an
overlapping prefix. Slot-reuse and coverage-boundary regressions cover both
paths.

A pinned release CPU benchmark, `cargo bench --bench reassembly --target
x86_64-unknown-linux-musl`, decodes and admits one million frames per size.
Packets are prepared before timing; completions drain every 16 frames.
Two runs before/after give the following ranges. These exclude socket and
TAP work and do not establish end-to-end throughput.

| Frame bytes | Before ns/frame | After ns/frame |
| ---: | ---: | ---: |
| 60 | 253–256 | 233–245 |
| 64 | 257–279 | 240–252 |
| 128 | 286–293 | 244–253 |
| 1514 | 1056–1194 | 437–446 |
| 9022 | 5517–6093 | 1587–1757 |

The 15-second, 16-flow TAP sweep uses the single-socket CPU placement above.
The binary contains only the reassembly change on top of `ec2939b`; timer
rearming changes are excluded. New sockets mean this is not an isolated
comparison with the previous sweep's reuseport placement.

| Requested/flow | Delivered Gbit/s | Missing % | Daemon CPU % | Socket overflow SKBs |
| --- | ---: | ---: | ---: | ---: |
| 250M | 2.675 / 3.618 | 33.13 / 9.54 | 356.5 / 337.1 | 75,614 / 240,952 |
| 500M | 3.081 / 3.767 | 61.46 / 52.90 | 366.6 / 364.1 | 256,820 / 191,784 |
| unlimited | 3.045 / 3.466 | 76.95 / 73.42 | 360.4 / 352.5 | 240,720 / 198,908 |

Admission-pressure and worker-queue drops are zero in all three points.
Expiry counts are 0 / 0, 2 / 0 and 0 / 1 respectively. Outer fragmentation
and reassembly counters remain zero. Unlimited reverse goodput falls 8.0%
from the paced saturation point: the plateau requirement remains open.
The JSON dataset includes all three points, CPU and drop counters.

Audit item A3 now retains an already armed timer when it will wake at or
before the requested deadline. Cancellation, earlier deadlines, firing and
rearming have kernel regression coverage. Deadlines remain exact: rounding
the shared timer to milliseconds would conflict with the planned
100-microsecond pacing grants. Its transport gain has not yet been measured.

A1 cannot safely assume permanent TAP queue pinning. Linux 6.8's
[`tun_flow_update` and `tun_automq_select_queue`](https://github.com/torvalds/linux/blob/v6.8/drivers/net/tun.c#L445-L509)
can change a flow's queue after receive-side learning. Selecting a lane
solely from the reading worker would change that flow's lane. Stable
steering must be established before replacing the current flow hash.
The audit's per-operation costs combine different runs and are estimates,
not a measured CPU ceiling.

Two record-cache prototypes were rejected after measurement with the same
CPU benchmark. A 64-element decoded-record array took 732 ns per 1514-byte
frame; compact 16-byte DATA descriptors took 532–540 ns. Both were slower
than the retained implementation's 437–446 ns. These experiments do not prove
every possible cache slower; they rule out adopting these two layouts
without further work. Neither prototype is in the runtime.

Counter publication now occurs after one millisecond or 256 turns, rather
than every turn; shutdown always publishes. A quiet worker publishes remaining
totals on its next wake, so these snapshots are not an immediate completion
barrier. The release forwarding/reconnect test still passes its allocation
and counter checks.

The timer/counter follow-up uses the same 15-second, 16-flow, single-socket
profile, with fresh sockets and alternating paced/unlimited points:

| Requested/flow | Delivered Gbit/s | Missing % | Daemon CPU % | Socket overflow SKBs |
| --- | ---: | ---: | ---: | ---: |
| 500M | 2.757 / 3.776 | 65.52 / 52.79 | 356.2 / 358.6 | 323,085 / 205,708 |
| unlimited | 3.054 / 3.486 | 76.88 / 72.82 | 296.6 / 294.2 | 247,826 / 147,674 |
| 500M | 2.809 / 3.635 | 64.87 / 53.94 | 359.6 / 355.0 | 310,715 / 188,256 |
| unlimited | 2.486 / 3.008 | 80.64 / 75.17 | 328.3 / 339.0 | 332,164 / 174,194 |

Admission pressure and worker queue drops remain zero. Expiry counts are
0 / 0, 0 / 5, 2 / 0 and 100 / 165. Fragmentation counters remain zero.
The second unlimited point declines in both directions. These results do
not establish a transport gain from timer/counter changes.

## Audit follow-up: kernel queues

Receive sockets request 8 MiB with `SO_RCVBUFFORCE`, fall back to
`SO_RCVBUF` on `EPERM`, and report the fallback count and actual kernel
accounting capacity. Other option failures fail socket setup and contribute
to socket-error counters. The benchmark sets only its own TAPs'
`txqueuelen` to 10,000 before bringing them up.

Every receive socket in this run used the fallback and reported 425,984
bytes. This verifies the capped fallback, **not** an 8 MiB queue. The
privileged success branch remains unverified here. No host sysctl was changed.
The same 15-second single-socket profile gives:

| Requested/flow | Delivered Gbit/s | Missing % | Daemon CPU % | Socket overflow SKBs |
| --- | ---: | ---: | ---: | ---: |
| 250M | 2.729 / 3.593 | 30.84 / 10.16 | 351.3 / 344.0 | 56,508 / 186,339 |
| 500M | 2.985 / 4.297 | 62.50 / 46.09 | 360.6 / 353.2 | 175,386 / 185,752 |
| unlimited | 3.069 / 4.200 | 76.01 / 67.00 | 365.8 / 366.1 | 189,733 / 176,080 |
| 500M | 3.069 / 4.347 | 61.12 / 45.65 | 364.0 / 358.8 | 160,108 / 174,041 |
| unlimited | 3.058 / 4.093 | 76.33 / 67.05 | 369.3 / 361.3 | 171,086 / 159,876 |

Admission pressure and worker queue drops remain zero. Expiry counts are
0 / 0, 0 / 1, 156 / 0, 0 / 0 and 297 / 358. No outer fragmentation or
reassembly is recorded. Unlimited reverse delivery still declines 2.3% and
5.8% from the preceding paced points. Larger queues have not established
the plateau or throughput gate; differences from earlier sweeps also include
fresh reuseport placement.

A small Rust kernel probe verified classic reuseport BPF payload offsets
36 (lane) and 16 (cookie low word), socket indexes in bind order, and
32-bit wrapping addition before modulo. The production owner calculation
must use the same wrapping arithmetic. This probe does not establish group
lifecycle correctness. Loading an eBPF socket-filter program returned
`EPERM`; `io_uring_setup` succeeded. TAP USO and io_uring read costs were subsequently measured in the B0 follow-up below.

### Audit work still open

A3 is implemented with exact deadlines; A4's counter publication and A8's
queue setup are implemented. A9's contiguous copy is implemented; the two
record-cache prototypes were slower and were discarded. C4's gate is specified
above. A1's immutable lane-association trial below was rejected; strict pinning
still needs stable steering for dependable locality. A2 now has ordered group
creation, kernel steering and lifecycle tests. The remaining A4 scheduling
changes, A6–A7, B1–B3 and the C1–C3 generator/CPU work remain unfinished.
B0's isolated TAP cost probes are recorded below. B4 remains deferred as requested.

## Audit follow-up: receive steering

The control worker binds all reuseport sockets in worker order and transfers
them through bounded queues. Failed binds discard the partial group. A full
handoff queue retains its socket; no connection starts before all members are
installed. Classic BPF uses cookie/lane fields with the same 32-bit wrapping
arithmetic as registration. Ordinary forwarding remains available when steering
fails, during initial registration, and when a session uses fewer workers.

Three- and four-member socket tests check bind-order selection and wrapping
arithmetic. Worker tests cover bind retry, full handoff queues, stable installed
descriptors and registration on the designated owner. Release/default tests,
Clippy and all container worker, runtime, foundation and CLI cases pass,
including the forwarding storm's allocation checks.

The 15-second, 16-flow single-socket sweep retains the queue settings from the
previous run:

| Requested/flow | Delivered Gbit/s | Missing % | Daemon CPU % | Socket overflow SKBs |
| --- | ---: | ---: | ---: | ---: |
| 125M | 1.996 / 1.985 | 0.19 / 0.75 | 319.0 / 334.8 | 8,594 / 1,088 |
| 250M | 3.360 / 3.875 | 15.90 / 3.11 | 353.4 / 357.3 | 31,212 / 50,669 |
| 500M | 3.087 / 4.823 | 61.25 / 39.71 | 367.0 / 369.2 | 81,553 / 42,064 |
| unlimited | 3.486 / 4.861 | 72.13 / 61.88 | 364.8 / 379.7 | 98,226 / 37,173 |
| 500M | 3.150 / 4.741 | 60.08 / 40.73 | 363.6 / 362.5 | 83,767 / 57,489 |
| unlimited | 2.756 / 3.527 | 77.90 / 71.89 | 363.2 / 370.9 | 86,533 / 51,684 |

Every worker received traffic at every point. Socket errors, worker queue drops
and admission-pressure rejections are zero throughout; the JSON includes
per-worker distribution checks. Expiry counts are 0 / 0, 0 / 0, 0 / 5,
0 / 0, 624 / 53 and 1 / 1. Outer fragmentation counters remain zero.

The last unlimited point falls 12.5% / 25.6% below the preceding paced point.
Inner UDP receive-buffer errors are only 6,655 / 2,456 frames, too few to
explain that decline. TAP ingress accepts more frames than at the previous
unlimited point (7.79 / 8.94 million versus 5.79 / 7.54 million), while
transport delivery falls. That observation warrants profiling the balance
between transmit intake and receive delivery. It does not establish that
balance as the cause. Fewer socket-overflow SKBs alone do not imply fewer
lost logical datagrams because aggregate sizes can differ.

## TAP readiness under transmit-buffer pressure

A readable TAP stayed in epoll's read set after its transmit buffer share was
exhausted. Under unlimited traffic, 89.8–90.2% / 92.0–92.3% of TAP-read
dispatches could not obtain a buffer. Returning immediately from `read_tap`
did not clear level-triggered readiness, so epoll repeatedly woke the worker.

Workers now suppress TAP read interest until a transmit buffer is available.
TAP write readiness remains active for backpressure; writable-only events no
longer call `read_tap`. Existing buffer-return notifications wake the owner.
The change adds no buffer storage, allocations, locks or shorter deadlines.

Kernel regressions verify read suppression, resumption after buffer return,
and `EPOLLOUT` delivery while reads are disabled. Release/default suites,
Clippy, the worker regressions and the forwarding/reconnect allocation test
pass.

[Calibrated profile data](../../benches/worker-turn-profile.json) records CPU stages
every 256 turns and counts all TAP dispatches in complete one-second bins.
The clock baseline is measured with consecutive thread-CPU clock reads and
subtracted after aggregation. Tiny negative dispatch residuals are retained
as measurement noise. Nested TAP-write timing is disabled. Uncalibrated
prototypes overestimated CPU and are excluded from quantitative attribution.

| Unlimited-load diagnostic | Before, left / right | After, left / right |
| --- | ---: | ---: |
| No-buffer TAP dispatches | 89.8–90.2% / 92.0–92.3% | 0% / 0% |
| Worker turns/second, summed per daemon | 147–155k / 233–246k | 21k / 29k |
| Estimated epoll share of thread CPU | about 5% / 7.4–7.5% | about 1.1% / 1.6% |

These instrumented runs establish the polling waste and its removal; they
are separate from production throughput measurements. A discarded after-fix
diagnostic run overlapped compilation and is not used in the comparison.

The following normal release runs used 16 flows, 20 seconds per point and the
same single-socket CPU and queue settings. No build/test work from this
investigation ran concurrently. Directions stay L→R / R→L; CPU and socket
overflow stay left / right.

| Frame bytes | Requested/flow | Delivered | Missing % | Daemon CPU % | Socket overflow SKBs |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1514 | 500M | 3.195 / 5.034 Gbit/s | 59.92 / 37.06 | 375.2 / 371.2 | 79,802 / 64,579 |
| 1514 | unlimited | 3.674 / 5.071 Gbit/s | 71.69 / 59.46 | 348.5 / 342.8 | 59,116 / 48,618 |
| 1514 | 500M | 3.123 / 4.944 Gbit/s | 60.56 / 38.03 | 370.7 / 368.5 | 88,037 / 74,714 |
| 1514 | unlimited | 3.766 / 4.977 Gbit/s | 70.72 / 60.28 | 352.0 / 337.3 | 60,824 / 44,396 |
| 64 | 10M | 459,018 / 515,432 frames/s | 49.36 / 43.10 | 366.5 / 361.6 | 45 / 67,460 |
| 64 | unlimited | 486,206 / 522,829 frames/s | 59.44 / 54.95 | 342.2 / 327.7 | 3,307 / 37,282 |
| 64 | 10M | 466,916 / 523,618 frames/s | 48.51 / 42.20 | 364.1 / 354.6 | 1,602 / 47,179 |
| 64 | unlimited | 482,957 / 537,309 frames/s | 59.57 / 54.02 | 343.7 / 330.3 | 2,080 / 32,250 |

Admission-pressure and worker-queue drops are zero in all eight points.
Expiry counts in row order are 3 / 2, 0 / 0, 0 / 0, 141 / 0,
0 / 0, 0 / 268, 0 / 0 and 0 / 0. Outer fragmentation counters stay zero.
Every unlimited point exceeds its preceding paced point in both directions.

The JSON also retains an earlier four-point, 15-second after-fix sweep whose
first point overlapped a Clippy check; its annotation excludes it from this
comparison. The clean repeats support the readiness fix. They do not establish
the theoretical CPU ceiling, the five-run acceptance gate, or loss recovery.

## Configured outer payload comparison (audit A5)

Each peer now accepts `outer_payload_limit = 1232..1452`, default 1232,
through configuration, packing and both send APIs. A larger value asserts
underlay capacity for every destination path; it is not discovered PMTU.
Counters distinguish configured state (5) from baseline (1) and confirmed
(3). Fragmentation stays disabled, and EMSGSIZE still drops the unsent batch
and counts a socket error.

Config tests reject 1231 and 1453 and cover omitted/default and explicit limits.
Existing pack round trips cover both endpoints of the range. The container
runtime test mixes baseline and 1452-byte peers, forwards split 1514-byte
frames and checks session/lane MTU states. The release suite, eight worker
kernel tests, 42-second runtime/reconnect test, Clippy and Rust 1.89 check pass.

The same normal release binary ran both sweeps below: `b5d233e` plus A5,
SHA-256
`3b12cdd5c92c71ffc7bc2e3e686afc7b98ae728f2f97d2635aeca7e47331bb02`.
Each point lasts 20 seconds with 16 flows per direction, inner MTU 1500,
the single-socket 20-CPU profile and the same queue settings. The only
configuration difference is `OUTER_PAYLOAD_LIMIT=1232` or `1452` in
`benches/tap_transport.sh`. No builds or tests ran concurrently. Both
sweeps retain their daemons between rates. The baseline sweep precedes
the 1452 sweep, so this is not a randomized estimate of a small speedup.

Goodput and missing fractions are L→R / R→L; CPU and socket overflow are
left / right. CPU 100% denotes one occupied core.

| UDP ceiling | Requested/flow | Delivered Gbit/s | Missing % | Daemon CPU % | Socket overflow SKBs |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1232 | 125M | 1.995 / 1.987 | 0.25 / 0.67 | 317.2 / 327.0 | 10,973 / 2,183 |
| 1232 | 250M | 3.415 / 3.946 | 14.63 / 1.34 | 360.1 / 355.8 | 19,727 / 96,840 |
| 1232 | 500M | 3.132 / 4.921 | 60.71 / 37.84 | 369.8 / 363.6 | 89,748 / 71,731 |
| 1232 | unlimited | 3.611 / 4.954 | 71.74 / 59.74 | 350.9 / 339.1 | 66,691 / 46,122 |
| 1232 | 500M | 3.254 / 5.060 | 59.33 / 36.57 | 375.5 / 372.7 | 51,392 / 111,501 |
| 1232 | unlimited | 3.853 / 4.952 | 69.70 / 61.02 | 352.7 / 341.2 | 58,416 / 58,017 |
| 1452 | 125M | 1.996 / 1.994 | 0.19 / 0.32 | 322.1 / 332.0 | 5,255 / 1,815 |
| 1452 | 250M | 3.469 / 3.951 | 13.27 / 1.21 | 361.6 / 360.0 | 18,048 / 95,299 |
| 1452 | 500M | 3.321 / 5.055 | 58.35 / 36.81 | 372.9 / 365.1 | 64,692 / 144,685 |
| 1452 | unlimited | 3.867 / 4.955 | 69.26 / 59.84 | 348.0 / 339.9 | 84,764 / 114,525 |
| 1452 | 500M | 3.294 / 5.026 | 58.66 / 37.17 | 365.5 / 367.2 | 62,819 / 133,579 |
| 1452 | unlimited | 3.829 / 5.031 | 69.58 / 59.34 | 350.8 / 342.3 | 77,427 / 122,061 |

Admission-pressure rejections, worker queue drops and socket errors are zero
throughout. Baseline expiry counts are 0 / 0, 0 / 0, 22 / 4, 2 / 0,
0 / 6 and 55 / 2; at 1452, only the second 500M point expires frames
(0 / 2). All outer fragmentation and reassembly counters remain zero.
Socket overflow counts aggregates, so their increase at 1452 cannot be
converted directly into lost inner frames.

| Ceiling, unlimited repeat | Actual offered Gbit/s, L→R / R→L | Generator CPU %, left / right | TAP ingress drops, left / right | Inner UDP buffer errors, left / right |
| --- | ---: | ---: | ---: | ---: |
| 1232, run 1 | 12.82 / 12.35 | 519.1 / 493.1 | 13,891,994 / 10,804,041 | 14,608 / 3,298 |
| 1232, run 2 | 12.75 / 12.75 | 517.1 / 495.8 | 12,908,766 / 11,608,035 | 36,889 / 15,180 |
| 1452, run 1 | 12.71 / 12.38 | 517.5 / 497.1 | 13,205,861 / 11,289,819 | 14,554 / 11,949 |
| 1452, run 2 | 12.64 / 12.42 | 518.1 / 496.5 | 13,065,089 / 11,343,942 | 8,662 / 8,173 |

The 1452-byte unlimited repeats average 3.85 / 4.99 Gbit/s, versus
3.73 / 4.95 at 1232: about 3.1% / 0.8% higher. Individual comparisons vary;
this is not evidence that a larger ceiling solves the throughput gap.
TAP ingress drops and outer socket overflows still dominate visible loss
locations. Their different units and sampling boundaries prevent an exact
loss decomposition. Raw records include receiver loss, process/per-core CPU,
transport counters and kernel counters in the overload JSON.

The strict plateau condition also remains unmet. At 1232, increasing the
paced rate from 250M to 500M per flow reduces L→R delivery by 8.3%;
the corresponding 1452 decrease is 4.3%. One baseline paced-to-unlimited
repeat falls 2.2% in reverse, and one 1452 repeat falls 2.0%.
Neither missing recovery nor absent congestion control is sufficient
attribution. Continue profiling and the remaining pool/scheduling work.

## Split-pool trial rejected (audit A6)

A trial separated each worker's shared pool into 1024 transmit buffers of
9023 bytes and 32 GRO receive buffers of 64 KiB. Startup accounting included
both payload stores and their ownership queues. Cross-worker buffer returns
kept their original pools; transmit reservations still obeyed the per-session
frame and byte limits. Receive work and TAP reads retained their 64-record/
64-read budgets. No deadline was shortened.

The release suite, eight worker kernel regressions and the runtime allocation/
reconnect test passed. Added assertions covered both pool sizes, payload
accounting, independent exhaustion and return through full handoff queues.
Clippy flagged the retained `Vec<Box<Buffer>>` ownership pools after their
inline payload became a boxed slice; that lint was not resolved because
the performance trial was rejected.

The following six 20-second points used the same 1452-byte configuration,
16 flows and CPU/queue placement as A5, with no concurrent builds or tests.
The experimental binary's SHA-256 is
`b89b8d055e17a078867a6bdd1a652944ace8b3bd70847dcc015bbe0dc506de5f`.
Its worker/runtime sources accompany the raw results; the JSON marks this
variant experimental. **The pool expansion was reverted and is not in the
current runtime.**

| Requested/flow | Delivered Gbit/s, L→R / R→L | Missing % | Daemon CPU %, left / right | Worker queue drops, left / right | Expiries, left / right | Socket overflow SKBs, left / right |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 125M | 1.999 / 1.994 | 0.02 / 0.28 | 321.4 / 330.6 | 0 / 0 | 0 / 0 | 4,371 / 190 |
| 250M | 3.474 / 3.950 | 13.16 / 1.26 | 359.9 / 353.2 | 0 / 0 | 76 / 0 | 18,685 / 94,243 |
| 500M | 3.248 / 5.071 | 58.98 / 36.45 | 371.7 / 361.9 | 52 / 4,699 | 1,591 / 849 | 104,261 / 108,317 |
| unlimited | 3.492 / 5.168 | 72.69 / 58.89 | 361.6 / 343.6 | 4,414 / 12,042 | 622 / 201 | 94,937 / 130,170 |
| 500M | 3.309 / 5.012 | 58.58 / 37.34 | 359.1 / 354.1 | 114 / 2,013 | 1,889 / 1,683 | 103,382 / 141,942 |
| unlimited | 3.472 / 5.065 | 73.24 / 59.87 | 349.5 / 333.9 | 7,912 / 21,693 | 958 / 1,391 | 117,637 / 105,407 |

Unlimited goodput averages 3.48 / 5.12 Gbit/s, compared with A5's
3.85 / 4.99: about 9.5% lower forward and 2.5% higher reverse.
Admission-pressure rejections, socket errors and outer fragmentation remain
zero, but worker queue drops and expiries increase. The drop counters alone
do not establish why forward CPU efficiency worsens.

A6 therefore remains open. More storage has not fixed the remaining decline.
Next, profile the pending-frame scans and work admitted versus drained per
turn, then repeat the pool trial after any verified scheduling fix. Preserve
the current bounded admission, ACK and TAP-backpressure behavior throughout.

## Backlog profiling and rejected deadline-cache trial (audit A4)

[Backlog profile data](../../benches/worker-backlog-profile.json) compares the
unchanged runtime, the rejected split-pool trial and transmit-deadline caching.
It samples thread CPU every 256 turns with a measured clock baseline, and
counts queue work on every turn. Results below aggregate four workers per
endpoint over complete one-second bins. Instrumented throughput is kept
separate from the normal release results.

| Diagnostic | Current-sized pools, before cache | Rejected split-pool trial | Current-sized pools, cached |
| --- | ---: | ---: | ---: |
| TX deadline frame entries examined/second | 0.37–1.11 million | 5.82–13.09 million | 1,329–2,886 |
| Approximate deadline CPU share | −0.02% to 0.14% | 0.70% to 1.73% | −0.15% to −0.03% |
| Largest pending queue on one worker | 353 frames | 3,048 frames | 336 frames |
| Pending examinations rotated past a full/prepared batch | 13–30% | 15–33% | 14–30% |

Negative corrected CPU shares are measurement noise, not negative work.
Caching demonstrably removes repeated scans; this timer cost was too small
to explain the whole pool regression. All diagnostic queue drops in the
split-pool trial came from transmit handoffs, with no receive-queue or
transmit-quota drops. Pending depth and expiry also rose. Those observations
narrow the investigation without establishing a complete causal explanation.

The trial cached an early transmit expiry, lowered it when a frame arrived
with an earlier deadline, and rescanned pending frames and batches when the
cached deadline arrived. A removed frame could leave one harmless early wake.
Handoffs and queue rotation make a front-only deadline incorrect. Frame
lifetimes, receive budgets and ACK admission are unchanged. A kernel regression
covers out-of-order arrival, movement into batches, expiry and early release.
The release suite, all nine worker kernel tests, runtime allocation/reconnect
test, Clippy and Rust 1.89 check pass.

Uninstrumented release measurements below use 1452-byte outer payload, 16 flows,
20 seconds per point and the same single-socket CPU/queue settings.
Rows are chronological: cached sweep, unchanged baseline repeat, cached
repeat. No builds or tests ran concurrently. The cached binary SHA-256 is
`1f53efbfa05f53e3a9b0483ee850aef3866df68de3a1e8ecd1eaa99fd5930a1d`.

| Runtime | Requested/flow | Delivered Gbit/s, L→R / R→L | Missing % | Daemon CPU %, left / right | Socket overflow SKBs, left / right |
| --- | --- | ---: | ---: | ---: | ---: |
| cached | 125M | 1.987 / 1.985 | 0.64 / 0.74 | 315.3 / 326.6 | 11,895 / 6,516 |
| cached | 250M | 3.380 / 3.932 | 15.50 / 1.69 | 350.8 / 349.6 | 23,696 / 107,541 |
| cached | 500M | 3.319 / 4.902 | 58.34 / 38.72 | 360.5 / 353.2 | 81,578 / 132,288 |
| cached | unlimited | 2.925 / 4.672 | 77.22 / 62.30 | 302.7 / 326.1 | 199,424 / 90,988 |
| cached | 500M | 3.402 / 5.007 | 57.31 / 37.40 | 363.7 / 357.9 | 77,410 / 136,070 |
| cached | unlimited | 4.001 / 4.837 | 68.02 / 61.96 | 343.7 / 335.5 | 81,931 / 106,813 |
| unchanged | 500M | 3.405 / 5.171 | 57.43 / 35.22 | 375.7 / 366.4 | 70,208 / 122,601 |
| unchanged | unlimited | 3.841 / 4.875 | 70.17 / 60.73 | 347.1 / 343.0 | 86,869 / 109,611 |
| unchanged | 500M | 3.388 / 5.058 | 57.48 / 36.60 | 367.8 / 362.1 | 80,943 / 135,387 |
| unchanged | unlimited | 3.789 / 5.092 | 69.96 / 59.09 | 355.0 / 341.0 | 82,250 / 118,378 |
| cached | 500M | 3.377 / 4.883 | 57.78 / 38.95 | 355.0 / 350.2 | 103,095 / 131,737 |
| cached | unlimited | 3.414 / 4.611 | 74.07 / 65.82 | 318.1 / 320.3 | 132,562 / 89,094 |
| cached | 500M | 3.379 / 5.022 | 57.60 / 37.05 | 363.6 / 364.3 | 79,951 / 128,507 |
| cached | unlimited | 3.936 / 4.920 | 69.07 / 61.98 | 349.5 / 339.6 | 88,503 / 113,341 |

Admission-pressure rejections, worker queue drops and socket errors are zero
in every point. Expiry ranges from 0 to 88 / 0 to 3 frames per point.
Outer fragmentation remains zero. Full process/per-core CPU, generator CPU,
TAP drops and inner UDP errors remain in the overload JSON.

The slower cached unlimited points coincide with more user/system CPU ticks
on the assigned cores than in the daemon process totals: about 35 and 14
percentage points on the left. Other points have small negative differences.
These counters have different sampling boundaries and accounting scopes;
they identify neither a competing process nor the cause of the decline.
Both points remain in the report.

No throughput gain is established for caching. The unchanged baseline also
has a reverse-direction decline, and the cached runs still fail the strict
plateau requirement. Continue the scheduling/ownership investigation; do not
attribute the unresolved decline to absent congestion control or recovery.

The cached variant also ran four 20-second points with 64-byte Ethernet frames,
16 flows and the default 1232-byte outer payload:

| Requested/flow | Delivered frames/s, L→R / R→L | Missing % | Daemon CPU %, left / right | Socket overflow SKBs, left / right |
| --- | ---: | ---: | ---: | ---: |
| 10M | 457256 / 509137 | 49.54 / 43.99 | 362.1 / 358.3 | 917 / 60,059 |
| unlimited | 459418 / 511070 | 61.96 / 56.49 | 339.3 / 322.3 | 2,209 / 51,239 |
| 10M | 455936 / 510052 | 49.80 / 43.66 | 357.3 / 355.7 | 1,978 / 50,203 |
| unlimited | 484720 / 499875 | 60.95 / 58.92 | 337.9 / 326.4 | 1,597 / 49,459 |

These points have zero admission pressure, worker queue drops, expiry and
outer fragmentation. The final reverse unlimited point declines 2.0%
from its paced predecessor. The trial does not establish a small-frame
throughput gain either.

**The deadline cache was reverted.** Its scan reduction is verified, but
current-pool scan cost is small and the throughput repeats do not justify
adding it now. The tested source remains with the raw results for a future
larger-queue comparison. A4's scheduling work remains open; the next
priority is reducing transmit ownership handoffs while preserving flow pinning.

## Rejected first-reader lane associations (audit A1)

A bounded trial chose a new flow's lane on its first TAP reader and kept that
association when later frames arrived on another queue. Each session used
4096 atomic entries (32 KiB), four probes at most, no eviction and the original
hash rule on probe exhaustion. Immutable entries and fallback preserved
pinning under concurrent insertion, collisions and saturation. Runtime startup
accounted for the storage; the hot path allocated nothing and took no lock.

The release suite, nine worker kernel cases, allocation/reconnect test,
Clippy and Rust 1.89 check passed. New cases moved a flow between simulated
TAP queues and checked buffer return; concurrent insertions and full tables
kept their original lanes. The storm now also asserts zero worker queue
drops. Correctness checks did not establish a performance gain.

Normal release sweeps used 16 flows, 20 seconds per point, four workers per
daemon and the same single-socket placement. The MTU-1500 trials used a
1452-byte outer payload ceiling. No builds or tests ran during measurements.
The trial binary SHA-256 is
`a631745537fab5ac2f85fd6b0c8ff30a570cc58d6fd7aaf18f723012cc76eec0`;
its source accompanies the raw results. The first sweep improved forward
unlimited goodput, but the repeat lost reverse throughput and ended with a
6.6% reverse decline from its preceding paced point.

| Runtime | Requested/flow | Delivered Gbit/s, L→R / R→L | Missing % | Daemon CPU %, left / right | Socket overflow SKBs, left / right |
| --- | --- | ---: | ---: | ---: | ---: |
| trial | 125M | 1.998 / 1.998 | 0.10 / 0.10 | 276.4 / 317.7 | 602 / 1,017 |
| trial | 250M | 3.195 / 3.233 | 20.13 / 19.16 | 329.7 / 360.2 | 65,298 / 56,524 |
| trial | 500M | 4.450 / 4.530 | 44.21 / 43.37 | 367.5 / 376.9 | 32,326 / 131,544 |
| trial | unlimited | 4.896 / 4.807 | 60.27 / 61.50 | 372.9 / 368.8 | 61,508 / 204,295 |
| trial | 500M | 4.622 / 4.643 | 42.01 / 41.76 | 373.2 / 378.2 | 35,701 / 107,159 |
| trial | unlimited | 4.924 / 4.846 | 61.07 / 61.22 | 373.2 / 363.6 | 75,393 / 198,315 |
| trial repeat | 250M | 3.771 / 3.188 | 5.71 / 20.31 | 325.8 / 359.2 | 74,161 / 37,640 |
| trial repeat | 500M | 4.202 / 4.177 | 46.93 / 47.60 | 358.6 / 359.5 | 34,414 / 128,321 |
| trial repeat | unlimited | 4.422 / 4.267 | 65.32 / 66.91 | 342.7 / 337.2 | 76,378 / 170,770 |
| trial repeat | 500M | 4.274 / 4.266 | 46.40 / 46.67 | 360.5 / 363.6 | 36,126 / 112,688 |
| trial repeat | unlimited | 4.459 / 3.986 | 62.50 / 69.12 | 339.8 / 338.3 | 69,358 / 182,260 |

The 64-byte comparison used the default 1232-byte outer ceiling. Forward
unlimited delivery declined 6.7% and 9.9% in the trial. Its forward rates were
also below both subsequent unchanged baseline unlimited points. Reverse
delivery improved, so the change redistributed throughput rather than
providing a dependable gain in both directions.

| Runtime | Requested/flow | Delivered frames/s, L→R / R→L | Missing % | Daemon CPU %, left / right | Socket overflow SKBs, left / right |
| --- | --- | ---: | ---: | ---: | ---: |
| trial | 10M | 383022 / 609213 | 57.77 / 32.98 | 354.8 / 346.8 | 42,414 / 9,178 |
| trial | unlimited | 357475 / 713413 | 70.07 / 41.00 | 362.6 / 326.9 | 68,836 / 46 |
| trial | 10M | 386589 / 611601 | 57.34 / 32.02 | 353.6 / 346.1 | 49,470 / 2,856 |
| trial | unlimited | 348299 / 701002 | 69.97 / 40.85 | 359.6 / 322.6 | 80,118 / 212 |
| unchanged | 10M | 453031 / 503777 | 49.66 / 44.58 | 350.2 / 353.7 | 5,441 / 73,003 |
| unchanged | unlimited | 479686 / 517970 | 58.73 / 57.50 | 335.4 / 326.4 | 1,589 / 35,796 |
| unchanged | 10M | 460797 / 479321 | 49.28 / 47.11 | 344.9 / 339.2 | 1,370 / 72,607 |
| unchanged | unlimited | 418902 / 454667 | 64.24 / 62.50 | 325.0 / 326.0 | 33,123 / 37,701 |

The unchanged baseline's final unlimited point declined 9.1% / 5.1% from
its paced predecessor. The plateau failure therefore persists without the
trial. All 19 normal points have zero admission-pressure rejections, worker
queue drops, socket errors and outer fragmentation. MTU-1500 expiry is at
most 3 / 5 frames per point; all eight small-frame points have zero expiry.
Process/per-core CPU, generator CPU, TAP drops and inner UDP errors are
retained in the overload JSON. These counters identify loss locations but
do not establish the cause of each rate-dependent decline.

A separate [handoff counter profile](../../benches/worker-handoff-profile.json)
counts every TAP frame over complete one-second bins. It adds no per-frame
clock calls. Instrumented goodput remains separate from normal results.

| Runtime | Requested/flow | TX handoffs as % of TAP frames, left / right | Diagnostic delivered Gbit/s, L→R / R→L |
| --- | --- | ---: | ---: |
| unchanged | 500M | 62.65 / 88.41 | 3.304 / 5.016 |
| unchanged | unlimited | 62.53 / 90.82 | 3.821 / 4.802 |
| trial | 500M | 20.30 / 100.00 | 4.039 / 4.415 |
| trial | unlimited | 17.67 / 100.00 | 4.393 / 4.373 |

There were no failed handoffs in these diagnostic bins. First-reader
associations reduced left-side crossings but nearly every right-side frame
still crossed workers. They do not establish stable TAP placement; the
unchanged tuple can outlive the queue on which its first frame arrived.
The bounded table would also fall back permanently after saturation.
The trial is reverted; the runtime retains deterministic hashing and handoffs.
The user's latest November 5 decision permits relaxing flow pinning where
measurements establish that it harms performance, and retaining it otherwise.
That permits a separate worker-local trial; it does not make this rejected
association table useful. eBPF is excluded from both implementation and future
performance assumptions.

## Direct TAP cost probes (audit B0)

[The probe](../../benches/tap_cost.rs) measures the four requested TAP operations
with prebuilt 1514-byte Ethernet/IPv4/UDP frames (1472-byte UDP payload).
It creates a private network namespace and fresh nonpersistent TAPs.
Three sequential release runs used CPU 0 on socket 0, with the kernel,
CPU model and build settings above; no builds or other tests ran concurrently.
[All results](../../benches/tap-cost.json) include CPU timing and whole-loop wall time.
The binary SHA-256 is
`07559fef8982913fa9d20b44b8338f81cd9043a0aab1bcedbaab48b5067047b5`.

Each case runs 8192 batches. Plain reads and writes use 64 frames per batch.
USO writes use one `writev` per aggregate: a 10-byte virtio header, a
42-byte Ethernet/IP/UDP header and borrowed payload slices. TAP checksum and
segmentation offloads for reads stay disabled. Each write is followed by UDP
receives that verify every payload and its position in the batch; the listener
does not enable UDP GRO.

| Operation | Frames per syscall | Thread CPU ns/frame, three runs |
| --- | ---: | ---: |
| Plain prequeued TAP read | 1 | 1184.89 / 1166.16 / 1219.68 |
| io_uring prequeued TAP read | 64 | 599.86 / 604.14 / 721.88 |
| Plain TAP write | 1 | 2409.99 / 2420.98 / 2553.64 |
| USO writev | 1 | 2348.32 / 2335.67 / 2484.66 |
| USO writev | 2 | 1837.19 / 1921.03 / 1844.82 |
| USO writev | 16 | 612.32 / 648.70 / 663.25 |
| USO writev | 43 | 524.11 / 570.38 / 547.17 |
| USO writev | 44 | 505.44 / 520.62 / 534.15 |

Timing uses `CLOCK_THREAD_CPUTIME_ID` around each I/O batch and subtracts
the mean of 10,000 back-to-back clock pairs (938–988 ns in these runs).
Packet construction, generator sends, receiver drains and payload checks
are outside the CPU interval. The wall interval includes those operations.
These are isolated costs with hot buffers, not end-to-end throughput or a
measured production CPU ceiling.

The ring submits 64 `IORING_OP_READ` operations with `RWF_NOWAIT` and
harvests 64 completions per enter. Every populated completion returned one
1514-byte frame with the expected payload. An empty batch returned 64
`EAGAIN` completions; there were no dropped SQEs or CQ overflows, and
the process had one task after both read cases.
Linux 6.8 explicitly marks
[TAP as supporting nonblocking I/O](https://github.com/torvalds/linux/blob/v6.8/drivers/net/tun.c#L3305-L3306).
This verifies useful batching on this kernel; availability on other kernels
and sandbox policies still requires a plain-read fallback.

Plain TAP costs alone would consume roughly 6.1–6.4 core-seconds per daemon
at 20 Gbit/s of UDP payload each way if these per-frame costs persisted:
the payload target requires about 1.70 million frames/s in each direction.
That extrapolation excludes outer transport work and scheduling. The probes
justify evaluating B1 and B2, but do not establish the target as achievable.

USO payload delivery is verified for groups of 1, 2, 16, 43 and 44.
At this probe revision, byte-exact Ethernet/IP reconstruction, short final
segments, IPv6 and mixed traffic had not been verified. Header construction and checksum/coalescibility
checks are excluded from the write timing. The B1 checks below cover those cases; B3 super-frame reads remain unmeasured.
The probe itself did not change the daemon's TAP path.

To reproduce, build the probe, then copy the printed executable path into a
disposable container with `/dev/net/tun`, `CAP_NET_ADMIN`, iproute2 and
taskset. Inside that container run the second command:

```sh
cargo bench --bench tap_cost --all-features --target x86_64-unknown-linux-musl --no-run
taskset -c 0 ./tap_cost --run-in-container
```

Without the explicit argument the probe exits before creating a namespace.
Clippy, formatting and Rust 1.89 compilation pass. The three container runs
completed all payload, completion-count, empty-ring and queue-overflow checks.

## Lossless local TAP USO (audit B1)

Complete compatible UDP frames now share a TAP `writev`. Payloads stay in
their reassembly slots; only the first Ethernet/IP/UDP header is copied.
Grouping preserves per-flow order, caps each write at 64 frames and 65,535
bytes, and never waits for more traffic. Plain writes remain the fallback.
Receive admission, ACK eligibility, frame deadlines and storage limits are
unchanged. Transient writes retain all selected frames; kernel capability
rejection disables USO on that queue.

The initial checksum loop cost 1.051–1.090 µs per 1472 bytes in a standalone
release probe. Exact two-byte chunks reduced it to 120–123 ns, with the same
sum at every length from 0 through 65,534. These are wall-time measurements
over two million calls per case, repeated three times on CPU 0, with hot
buffers. They isolate the loop cost, not end-to-end gain. The final code uses
the equivalent `as_chunks::<2>()` array-slice API; the regression also checks
odd lengths and unaligned input.

The first six-point USO trial retained the slow loop. Its unlimited points
delivered 3.08–3.78 / 4.80–4.94 Gbit/s; the first forward point declined 4.6%
from paced overload. Those results remain in the data file as
`uso_scalar_trial`. The following sweeps use exact-pair accumulation.
They retain the existing 20-second, four-worker, 16-flow, single-socket
profile. No builds or other own tests ran during measurements; CPUs were
not exclusively reserved.

| Frame bytes | Sweep | Requested/flow | Delivered Gbit/s | Missing % | Daemon CPU % |
| ---: | --- | --- | ---: | ---: | ---: |
| 1514 | MTU | 125M | 1.995 / 1.988 | 0.23 / 0.58 | 326.1 / 333.6 |
| 1514 | MTU | 250M | 3.611 / 3.938 | 9.72 / 1.56 | 352.2 / 355.9 |
| 1514 | MTU | 500M | 3.509 / 5.413 | 55.69 / 32.33 | 355.9 / 365.1 |
| 1514 | MTU | unlimited | 4.387 / 5.798 | 66.88 / 55.27 | 342.5 / 335.2 |
| 1514 | MTU | 500M | 3.621 / 5.047 | 54.58 / 36.90 | 343.5 / 346.8 |
| 1514 | MTU | unlimited | 4.311 / 5.686 | 67.29 / 55.50 | 337.1 / 330.1 |
| 1514 | MTU repeat | 500M | 3.123 / 5.015 | 60.68 / 37.01 | 315.6 / 357.7 |
| 1514 | MTU repeat | unlimited | 4.119 / 5.484 | 67.76 / 57.35 | 319.8 / 329.5 |
| 1514 | MTU repeat | 500M | 3.557 / 5.199 | 55.08 / 35.02 | 346.2 / 351.4 |
| 1514 | MTU repeat | unlimited | 4.680 / 5.640 | 64.30 / 56.57 | 343.9 / 332.4 |
| 64 | small | 5M | 0.078 / 0.079 | 2.48 / 1.65 | 354.3 / 362.5 |
| 64 | small | unlimited | 0.130 / 0.126 | 37.76 / 39.48 | 329.0 / 319.4 |
| 64 | small | 5M | 0.077 / 0.078 | 3.68 / 2.53 | 352.6 / 361.2 |
| 64 | small | unlimited | 0.133 / 0.127 | 34.52 / 39.31 | 330.9 / 320.6 |
| 64 | small, high | 10M | 0.107 / 0.113 | 33.07 / 29.24 | 346.2 / 355.9 |
| 64 | small, high | unlimited | 0.114 / 0.128 | 47.59 / 37.16 | 309.6 / 312.8 |
| 64 | small, high | 10M | 0.107 / 0.108 | 33.22 / 32.30 | 341.4 / 344.4 |
| 64 | small, high | unlimited | 0.127 / 0.131 | 40.18 / 38.85 | 324.3 / 319.5 |

The unchanged MTU-1500 baseline preceding this work delivered
3.79–3.84 / 4.87–5.09 Gbit/s under unlimited load. These are independently
started sweeps, so the difference also includes scheduling and kernel flow
placement variation. All normal-build points, actual offered rates, per-core
ticks and drop counters are in [the data file](../../benches/tap_transport-overload.json).

Under MTU-1500 unlimited load, 97.2–98.0% of delivered frames used USO,
averaging 6.65–7.31 frames per coalesced write. For 64-byte frames, about
99% used USO, averaging 10.2–11.5 frames per coalesced write. No offload
fallbacks or TAP errors occurred. These counters measure actual use of the
optimization, independently of throughput.

All 32 new normal-build points have zero admission-pressure rejections,
worker queue drops and outer IPv6 fragmentation. Loss is still substantial:
in the last exact-pair MTU repeat, TAP TX drops were 12.32 / 11.03 million,
socket overflow was 82,629 / 121,590 SKBs, and inner UDP receive-buffer errors
were 114,791 / 67,647. Expiry was 0 / 256 frames. Those left/right counters
name different stages and units; they cannot be added into a frame-loss total.


The final `as_chunks::<2>()` build repeats the overload comparison at both
frame sizes. Its binary SHA-256 is
`a47b8149bc80dd7c54e59ec1e80c9d5495851845006e3542f879a58b3bf7e638`.

| Frame bytes | Requested/flow | Delivered Gbit/s | Missing % | Daemon CPU % |
| ---: | --- | ---: | ---: | ---: |
| 1514 | 500M | 3.587 / 5.443 | 55.00 / 31.77 | 356.8 / 362.7 |
| 1514 | unlimited | 4.380 / 5.869 | 65.83 / 54.00 | 328.9 / 332.0 |
| 1514 | 500M | 3.564 / 5.442 | 55.31 / 31.97 | 356.2 / 361.8 |
| 1514 | unlimited | 4.561 / 5.904 | 64.42 / 56.07 | 341.2 / 341.1 |
| 64 | 10M | 0.110 / 0.114 | 30.95 / 28.84 | 353.8 / 360.4 |
| 64 | unlimited | 0.128 / 0.126 | 36.43 / 38.40 | 328.1 / 318.1 |
| 64 | 10M | 0.103 / 0.109 | 35.48 / 31.96 | 335.9 / 342.3 |
| 64 | unlimited | 0.130 / 0.129 | 39.59 / 39.80 | 326.0 / 321.8 |

Each final unlimited point exceeds its paced predecessor in both directions.
Small-frame unlimited delivery is 729–737k / 714–734k frames/s. Neither
the five-run 60-second gate nor the real-path target has been tested here.

### Remaining CPU cost

[A diagnostic profile](../../benches/worker-uso-profile.json) samples one turn in
256, subtracts a clock-pair calibration and retains only complete one-second
bins. It records 19 seconds per point. Its instrumented binary is separate
from all normal-build throughput results.

| Stage | Paced 500M/flow CPU share, left/right % | Unlimited CPU share, left/right % |
| --- | ---: | ---: |
| TAP reads and frame dispatch | 30.0 / 38.8 | 35.4 / 40.4 |
| Receive processing, including interleaved TAP delivery | 26.6 / 15.9 | 25.6 / 20.6 |
| Final TAP delivery | 18.1 / 13.2 | 14.3 / 12.6 |
| Transmit flush | 13.5 / 18.0 | 14.2 / 16.0 |
| epoll wait | 2.1 / 3.2 | 1.5 / 1.7 |

No TAP read call began without a transmit buffer. Estimated sampled CPU was
346% / 350% under unlimited load, against process measurements of 339% / 341%.
The read category includes frame hashing and handoff, so it is not a syscall-only
measurement. B0 independently measured lower cost for batched reads; B2 is the
next experiment. This profile does not establish a theoretical CPU maximum.

### Correctness checks

Kernel tests compare every byte after veth segmentation with ordinary writes
for IPv4 and IPv6, groups of 1, 2, 43 and 44, short final segments, IPv4 ID
wrap, zero-result UDP checksums, the 64-frame limit and the aggregate-byte
limit. They cover header mismatches, invalid checksums, same-flow barriers,
cross-flow grouping, backpressure, short writes, capability rejection and
unexpected virtio metadata. Reassembly tests verify exact slot release,
retained ordering and duplicate suppression.

The full release suite, all 11 ignored kernel unit tests, TAP/socket foundation
test and reconnect/runtime storm pass. The runtime test verifies coalesced UDP
delivery with zero allocations and deallocations while counting; the existing
storm also checks corruption, duplicates and zero worker queue drops.
Clippy, formatting and Rust 1.89 checks pass. Real old-kernel capability
fallback remains untested; descriptor fault tests cover its control flow.

## Bounded TAP read rings (audit B2)

Workers now submit nonblocking `READV` batches through one io_uring each.
Headers and frame buffers remain separate iovecs. The existing pool and
64-frame per-event ceiling remain unchanged; every accepted completion is
drained before forwarding or returning buffers. Unsupported rings or operations
fall back to ordinary reads. Ring mappings count toward startup's memory
reservation. [README](implementation-notes.md#tap-read-batching) describes the failure policy.

The first fixed-batch trial improved MTU-1500 unlimited delivery to
4.95–5.21 / 5.97–6.18 Gbit/s, but its second reverse point declined 1.6%
from paced overload. At 2 Gbit/s, batches averaged only 3.9 / 4.1 valid frames;
daemon CPU rose to 357% / 366%, against about 326% / 334% with USO alone.
The old decline is recorded; it is not attributed solely to empty reads.

Occupancy-based sizing reduced light-load CPU. Its first formula also shrank
the next batch when the pool supplied fewer buffers than requested, even if
every read succeeded. A regression now verifies that pool pressure preserves
the larger hint. Only a genuinely short batch reduces it; a full batch grows
it, up to 64. The two six-point exploratory sweeps remain in the data file
as `tap_ring_fixed_trial` and `tap_ring_adaptive_trial`.

The first corrected build's SHA-256 is
`51fcbeec140ab3ff4cfef6e90ab655de7f4174328620d4bc9f7c050a7b95dd95`.
These 14 normal-build points retain the four-worker, 16-flow, 20-second,
single-socket profile. No own builds or other tests ran during measurements.
Independent sweeps still differ in scheduling and kernel flow placement.

| Frame bytes | Sweep | Requested/flow | Delivered Gbit/s | Missing % | Daemon CPU % |
| ---: | --- | --- | ---: | ---: | ---: |
| 1514 | MTU | 125M | 1.999 / 1.989 | 0.06 / 0.54 | 335.1 / 336.6 |
| 1514 | MTU | 250M | 3.802 / 3.959 | 4.93 / 1.03 | 358.2 / 360.1 |
| 1514 | MTU | 500M | 4.090 / 6.015 | 48.74 / 24.81 | 353.5 / 356.7 |
| 1514 | MTU | unlimited | 5.077 / 6.313 | 60.54 / 50.35 | 330.6 / 325.5 |
| 1514 | MTU | 500M | 3.972 / 5.954 | 50.19 / 25.42 | 355.0 / 365.0 |
| 1514 | MTU | unlimited | 5.037 / 6.230 | 60.12 / 51.09 | 331.3 / 327.7 |
| 1514 | MTU repeat | 500M | 4.107 / 6.089 | 48.51 / 23.88 | 358.2 / 368.3 |
| 1514 | MTU repeat | unlimited | 4.936 / 6.244 | 61.83 / 50.70 | 323.4 / 322.1 |
| 1514 | MTU repeat | 500M | 4.084 / 5.980 | 48.80 / 25.12 | 354.8 / 360.3 |
| 1514 | MTU repeat | unlimited | 4.977 / 6.306 | 62.81 / 50.08 | 329.4 / 325.7 |
| 64 | small | 10M | 0.134 / 0.127 | 16.01 / 20.39 | 354.0 / 350.3 |
| 64 | small | unlimited | 0.153 / 0.149 | 28.36 / 31.02 | 314.8 / 316.0 |
| 64 | small | 10M | 0.129 / 0.127 | 19.11 / 20.89 | 348.0 / 360.2 |
| 64 | small | unlimited | 0.149 / 0.149 | 28.15 / 32.36 | 313.5 / 313.1 |

The final bounds-hardened build, SHA-256
`6d038d3c4705b90c4643e7c5a3f6118c26702def35ef3be28f86ed341e445a80`,
retains the same batching policy. Its four additional points are recorded as
`tap_ring_checked`:

| Frame bytes | Requested/flow | Delivered Gbit/s | Missing % | Daemon CPU % |
| ---: | --- | ---: | ---: | ---: |
| 1514 | 500M | 4.268 / 6.304 | 46.53 / 21.19 | 357.3 / 367.3 |
| 1514 | unlimited | 5.277 / 6.480 | 57.94 / 47.83 | 324.6 / 336.6 |
| 64 | 10M | 0.140 / 0.132 | 12.35 / 17.19 | 359.7 / 355.0 |
| 64 | unlimited | 0.158 / 0.153 | 23.10 / 27.11 | 320.9 / 318.2 |

The final MTU unlimited point reports 10.54 / 7.80 million TAP TX drops,
135,599 / 113,894 socket-overflow SKBs, 40,569 / 53,669 inner UDP
receive-buffer errors and 7 / 0 expired frames. The final small-frame point
delivers 899,068 / 868,229 frames/s.

All five corrected MTU-1500 unlimited points and three small-frame unlimited
points exceed their preceding paced points in both directions. USO alone
delivered 4.38–4.56 / 5.87–5.90 Gbit/s and 729–737k / 714–734k frames/s.
The read-ring small-frame points reach 847–899k / 844–868k frames/s.

Under MTU-1500 unlimited load, each read syscall returns an average of
24.8–26.9 valid frames. Empty requests account for 1.2–2.5% on the left and
6.0–6.9% on the right. At 2 Gbit/s, the sizing rule allows roughly one empty
request per valid frame and averages 2.1 / 2.5 valid frames per syscall.
Those requests share an enter syscall; they are not separate kernel entries.

All 30 new normal-build points have zero admission-pressure rejections,
worker queue drops, TAP errors and outer IPv6 fragmentation. No read ring
fell back at startup or during the sweeps. In the last point of the first corrected MTU-1500 repeat, TAP TX drops were 11.61 / 9.66 million, socket overflow was
66,622 / 164,297 SKBs, inner UDP receive-buffer errors were 49,175 / 23,265,
and frame expiry was zero. These counters name different stages and units.

Small-frame receiver pressure is more visible: unlimited points report
443–466k / 694–796k inner UDP receive-buffer errors. The iperf3 receiver
processes still have two CPUs each and do not use UDP GRO. This warrants the
planned GRO-aware generator/receiver, but does not account for every missing
frame or establish a CPU ceiling.

### Profile after read batching

[The sampled profile](../../benches/worker-read-ring-profile.json) uses the same
one-in-256-turn method and clock calibration as B1. It is a separate diagnostic
build and is excluded from normal throughput comparisons.

| Stage | Paced 500M/flow CPU share, left/right % | Unlimited CPU share, left/right % |
| --- | ---: | ---: |
| TAP reads and frame dispatch | 25.4 / 32.2 | 28.0 / 31.2 |
| Receive processing, including interleaved TAP delivery | 29.8 / 19.2 | 28.6 / 23.6 |
| Final TAP delivery | 17.7 / 14.1 | 15.6 / 14.0 |
| Transmit flush | 14.3 / 19.1 | 16.1 / 18.4 |
| epoll wait | 2.1 / 3.6 | 1.9 / 2.3 |

Estimated unlimited CPU was 332% / 325%, against process measurements of
330% / 326%. No TAP read handler began without an available transmit buffer.
The read category still includes frame dispatch. Receive processing and TAP
delivery together remain about 44% / 38% of sampled CPU.

The results remain below the audit's projections and the 20 Gbit/s gate.
The current generator offers only about 13 Gbit/s each way at MTU 1500.
C2's concurrent UDP_SEGMENT/UDP_GRO tool is the next measurement prerequisite;
production super-frame TAP reads, the eight-worker profile and the full
acceptance gate remain unfinished.

### Read-ring correctness checks

Tests cover batches of 1, 2, 63 and 64 real TAP frames at 60, 1514 and
9014 bytes, byte order, metadata validation and empty reads. Every full batch
uses one enter syscall; no extra kernel I/O worker threads appeared.
Fault injection submits a real prefix before reporting EINTR or EPERM,
verifying exact completion accounting, withdrawal of unsubmitted work and
ordinary-read delivery of the remainder. Another test exercises operation
rejection. The pool-pressure regression checks the next batch and the RX reserve.

The full release suite, all 16 ignored kernel unit tests, Clippy and Rust
1.89 checks pass. The reconnect/runtime storm read about 843,000 frames per
endpoint through rings with no fallback, corruption, duplicates, allocations
or deallocations during its counted interval. The USO capture test now ignores
unrelated bridge multicast reports by source MAC; fixture frames and duplicate
checks remain byte-exact. A real thread-local seccomp filter denies ring setup;
the worker then reads through the ordinary path and counts the fallback.
Older kernels remain untested.

## Concurrent UDP generator and GRO receiver (C2/C3)

The [Rust load tool](udp-load-notes.md) runs concurrent connected sockets
on one thread per process. It supports fixed ports, per-flow integer pacing,
UDP segmentation and GRO, with byte validation and bounded duplicate tracking.
No new dependency is required. Its measured send/receive loop allocates and
deallocates nothing in the kernel regression.

These capacity probes connect two disposable namespaces directly by veth,
with MTU 1500, 16 flows each way and 1472-byte UDP payloads. Four distinct
physical cores on one socket host the two senders and two receivers.
Each sender runs for 10 seconds; receivers include a two-second drain window.
No daemon participates. These figures do not count toward the tunnel gate.

[Raw per-flow results](../../benches/udp-load.json) retain all six points.
CPU below is process CPU time divided by the corresponding sender duration;
receiver values include drain work. No own builds or other tests ran alongside
the measurements.

| Build | Requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing % | Sender CPU % | Receiver CPU % |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Scalar validation trial | 21 | 20.969 / 20.969 | 12.679 / 12.621 | 39.54 / 39.81 | 51.8 / 51.2 | 100.4 / 100.7 |
| Scalar validation trial | unlimited | 51.255 / 51.554 | 12.798 / 12.704 | 75.03 / 75.36 | 99.7 / 98.9 | 100.7 / 100.3 |
| Vectorizable validation | 21 | 20.972 / 20.967 | 20.972 / 20.962 | 0.0010 / 0.0240 | 65.9 / 64.7 | 71.4 / 70.0 |
| Vectorizable validation | unlimited | 35.698 / 36.256 | 35.691 / 35.822 | 0.0194 / 1.1976 | 99.7 / 99.8 | 100.6 / 99.8 |
| Final example target | 21 | 20.926 / 20.940 | 20.924 / 20.939 | 0.0092 / 0.0022 | 64.9 / 64.2 | 69.8 / 70.3 |
| Final example target | unlimited | 37.820 / 36.900 | 37.820 / 36.897 | 0.0004 / 0.0080 | 99.7 / 99.3 | 100.5 / 100.5 |

The first receiver's early-exit byte comparison limited delivery to about
13 Gbit/s. Replacing that expression with a vectorizable bitwise reduction,
while still checking every byte, removed this measured bottleneck.
The final executable's SHA-256 is
`da57a37ab95c5db52287d577e95c81439d9c16c7ebf89097b7e6a2035f53ec3d`.

Every probe reports zero corruption, duplicates and packets outside the
duplicate window. In the final paced point, receive-socket overflow was
37 / 9 SKBs; unlimited overflow was 3 / 57 SKBs. Each held 44 datagrams,
and those counts account exactly for the final points' missing datagrams.
Actual paced offers were slightly below the requested 21 Gbit/s; report the
measured rates, not the request.

The first segmented TAP smoke test failed with EIO before producing a
throughput result. A focused kernel test reproduces the failure with
TUNSETOFFLOAD=0, then verifies successful sends with TUN_F_CSUM and a single
USO super-frame when both USO flags are enabled. Linux 6.8's
[UDP send path](https://github.com/torvalds/linux/blob/v6.8/net/ipv4/udp.c#L854-L873)
requires partial-checksum support for segmented sends, and its
[TUN setup](https://github.com/torvalds/linux/blob/v6.8/drivers/net/tun.c#L2752-L2755)
requires both USO flags together.
A later Linux 7.0 check accepts the initial no-offload send and delivers two
complete frames. The portability test now checks either that software delivery
or Linux 6.8's EIO with no output, then verifies byte-exact segmented and USO
delivery with offloads enabled. Both kernel versions pass. The earlier EIO
observation is specific to that kernel, not a universal prerequisite.

Production TAP read offloads remain disabled. B3 must validate, checksum
and segment their input before this generator can exercise segmented
TAP-to-TAP traffic. Plain-UDP smoke tests pass with both four and eight
workers, and the existing iperf3 mode remains available. Neither those
two-second checks nor the direct veth probes establish tunnel performance.
The full four-/eight-worker sweeps and five-run acceptance gate remain open.

Four ordinary unit tests and two ignored container tests cover pacing,
sequence windows, argument bounds, ancillary validation, IPv4/IPv6,
four concurrent sockets, 18/1472/8972-byte payloads and batches up to 64
datagrams. Corrupting every byte of the checked payload body is detected. The send/receive
test counts zero allocations and deallocations. Clippy and Rust 1.89 checks pass.

## Partial TAP checksum completion: segmented sender sweeps

The runtime now enables TUN_F_CSUM and completes bounded partial checksums
in place. GSO read offloads stay disabled; the kernel still segments before
TAP reads. This removes the generator's EIO prerequisite without changing
the wire format, frame quotas, receive deadlines or per-turn budgets.
`tap_checksums` counts completions before transmit admission.

[These 12 normal-build points](../../benches/tap-udp-load.json) use the Rust generator
with UDP_SEGMENT and a GRO-aware receiver. Each run has 16 flows per direction,
20 seconds of sending and a two-second receiver tail. Four-worker daemons use
eight cores plus four load-process cores; eight-worker daemons use sixteen plus
four. The CPU sets are disjoint physical cores on the same socket.
The daemon hash is
`4446515549d0217d6e95b48a6abf88830580fb8510cc4399d91504af3eabff47`.

These rows differ from iperf3 in burst shape, destination ports, receiver
offloads and load-process placement. Compare paced and unlimited points
within each sweep; they are not an isolated checksum-speed comparison.

| Workers each | Requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing % | Daemon CPU % |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 4 | 2 | 2.000 / 1.999 | 1.999 / 1.999 | 0.04 / 0.01 | 93.9 / 100.4 |
| 4 | 8 | 7.966 / 7.953 | 6.266 / 5.271 | 21.34 / 33.73 | 316.7 / 325.0 |
| 4 | 21 | 10.699 / 12.101 | 5.311 / 6.253 | 50.36 / 48.33 | 302.9 / 347.3 |
| 4 | unlimited | 10.421 / 12.500 | 6.816 / 5.706 | 34.60 / 54.35 | 336.7 / 355.4 |
| 4 | 21 | 10.589 / 12.648 | 6.698 / 5.554 | 36.75 / 56.09 | 336.4 / 357.2 |
| 4 | unlimited | 10.904 / 12.672 | 6.528 / 5.765 | 40.13 / 54.50 | 332.2 / 359.1 |
| 8 | 2 | 2.000 / 1.999 | 1.999 / 1.999 | 0.03 / 0.01 | 120.5 / 116.7 |
| 8 | 8 | 7.974 / 7.996 | 7.921 / 7.926 | 0.67 / 0.88 | 406.9 / 395.0 |
| 8 | 21 | 10.889 / 11.065 | 9.949 / 9.026 | 8.63 / 18.43 | 518.8 / 523.8 |
| 8 | unlimited | 10.575 / 10.690 | 9.421 / 8.421 | 10.91 / 21.23 | 504.5 / 513.4 |
| 8 | 21 | 11.156 / 11.012 | 9.589 / 8.497 | 14.05 / 22.84 | 522.5 / 527.1 |
| 8 | unlimited | 10.666 / 11.957 | 9.789 / 8.921 | 8.21 / 25.39 | 510.7 / 530.0 |

All points have zero corruption, duplicates, packets outside the duplicate
window, admission-pressure rejections, worker queue drops, TAP errors and
outer IPv6 fragmentation. Checksum completion counts track the accepted load frames; unrelated
control traffic can add ordinary reads. Socket overflow and TAP ingress drops remain.

The four-worker 8-to-21-requested transition is a verified decline:
L→R delivery falls 15.2% while actual offered load rises from 7.97 to
10.70 Gbit/s. The reverse direction gains throughput in the same transition.
Later paced/unlimited comparisons also vary. The eight-worker first
unlimited point is lower in both delivery and actual offered load than its
paced predecessor, so that comparison alone does not prove collapse from
greater input.

Per-thread measurements expose substantial imbalance. In the four-worker
declining point, left worker CPU is 96.8%, 94.2%, 44.8% and 67.2%.
The fixed 16-flow set maps to transmit-lane counts 4/2/7/3 on the left and
4/6/5/1 on the right. Receive ownership and learned TAP queue placement
create different work distributions. These observations establish unused
aggregate CPU alongside saturated workers; they do not yet explain every
change between points or justify changing flow pinning.

The unit tests cover TCP/UDP checksum offsets, IPv4/IPv6, VLANs, odd payload
lengths, zero-checksum encoding and invalid metadata without modifying rejected
frames. Ordinary and io_uring reads share the checked completion path.
All 16 kernel tests pass. The reconnect storm forwards about 1.07 million
frames per endpoint without corruption, duplicates or counted allocations.
Full super-frame input and a stable plateau remain unfinished.

### Profile and checksum arithmetic follow-up

[The five-point diagnostic repeat](../../benches/worker-checksum-profile.json)
uses the previous one-in-256-turn CPU-clock method. It does not reproduce
the full initial 15.2% decline: its requested-8-Gbit point delivers
6.43 / 5.76 Gbit/s, followed by 7.06 / 5.95 Gbit/s at requested 21 Gbit/s.
Smaller later declines remain. Independent sweeps differ in scheduling and
TAP queue placement; the initial failed point remains in the normal data.

The profile puts TAP reads, checksum completion and dispatch at 36–40%
of daemon CPU. Receive processing plus TAP delivery takes about 29–32%,
transmit flush 17–19%, and epoll 2–4%. No read handler starts without a
transmit buffer. The samples identify where CPU goes, but do not establish
a complete cause for the changing per-direction goodput.

A separate checksum probe found an avoidable byte swap per 16-bit input
word. Summing native-endian words, folding carries and then swapping the
result preserves the Internet checksum. At 1472 bytes, the hot calculation
falls from 116–120 ns to 68–72 ns; at 9022 bytes, from 711–732 ns to
359–380 ns. These are isolated calculation costs, not forwarding latency.
The probe checks both formulations across lengths through 65,534 bytes;
the production regression checks every aligned/unaligned length through
MAX_FRAME_LEN against an independent network-order reference.

The unchanged iperf3 workload retains its four-worker, 20-core profile.
Both before and after the arithmetic change, each unlimited point exceeds
its preceding paced point:

| Checksum arithmetic | Requested/flow | Delivered Gbit/s | Missing % | Daemon CPU % |
| --- | --- | ---: | ---: | ---: |
| Per-word swap | 500M | 3.920 / 5.636 | 50.86 / 29.40 | 350.1 / 359.5 |
| Per-word swap | unlimited | 5.049 / 6.013 | 58.50 / 50.89 | 327.9 / 327.1 |
| Per-word swap | 500M | 3.884 / 5.637 | 51.45 / 29.40 | 349.1 / 358.6 |
| Per-word swap | unlimited | 5.223 / 6.024 | 56.73 / 51.44 | 337.7 / 331.4 |
| Native-word sum | 500M | 4.171 / 6.177 | 47.86 / 22.79 | 364.0 / 366.7 |
| Native-word sum | unlimited | 5.264 / 6.407 | 57.44 / 48.02 | 337.2 / 329.9 |
| Native-word sum | 500M | 4.155 / 6.224 | 47.89 / 22.03 | 367.3 / 369.6 |
| Native-word sum | unlimited | 5.306 / 6.407 | 57.98 / 47.87 | 340.5 / 335.3 |

The native-word build restores the reverse direction to about 6.41 Gbit/s
in these two unlimited points, compared with about 6.02 Gbit/s before the
arithmetic change. The final hash is
`9645ae5a83b387ecc9437c2fce93c3c9f602a83b7871cb8997c92caf167bcb0d`.
A separate three-second bidirectional TCP smoke test also passes at about
1.98 / 1.95 Gbit/s. These checks do not resolve the segmented workload's
remaining overload variation.

### Native-checksum segmented-send repeat

The same 20-second, 16-flow profiles were repeated with the final native-word
checksum build above. Rates and loss use unique receiver sequences divided
by the sender's measured duration; daemon CPU uses the before/sent snapshots.
The JSON retains generator/receiver CPU, per-worker and per-core counters.
These runs and the diagnostic profile ran separately from builds and tests.

| Workers | Frame bytes | Requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing % | Daemon CPU % |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 4 | 1514 | 8 | 7.964 / 7.993 | 6.490 / 5.931 | 18.51 / 25.80 | 310.2 / 312.5 |
| 4 | 1514 | 21 | 10.574 / 12.394 | 6.860 / 5.645 | 35.12 / 54.45 | 334.2 / 353.1 |
| 4 | 1514 | unlimited | 10.552 / 12.455 | 6.914 / 5.658 | 34.48 / 54.57 | 333.7 / 352.9 |
| 4 | 1514 | 21 | 10.537 / 12.520 | 6.992 / 5.729 | 33.64 / 54.24 | 336.1 / 354.6 |
| 4 | 1514 | unlimited | 11.247 / 12.155 | 6.974 / 5.722 | 37.99 / 52.93 | 336.7 / 354.2 |
| 4 | 64 | 0.16 | 0.160 / 0.160 | 0.160 / 0.160 | 0.00 / 0.01 | 241.8 / 252.0 |
| 4 | 64 | unlimited | 0.261 / 0.266 | 0.215 / 0.186 | 17.43 / 29.98 | 318.0 / 321.0 |
| 8 | 1514 | 8 | 7.994 / 7.905 | 7.963 / 7.868 | 0.40 / 0.47 | 394.8 / 384.6 |
| 8 | 1514 | 21 | 10.711 / 11.682 | 9.908 / 9.194 | 7.50 / 21.30 | 503.6 / 519.6 |
| 8 | 1514 | unlimited | 10.515 / 11.371 | 9.752 / 9.454 | 7.26 / 16.86 | 500.0 / 520.8 |
| 8 | 1514 | 21 | 10.458 / 11.279 | 9.570 / 9.203 | 8.49 / 18.41 | 492.1 / 514.6 |
| 8 | 1514 | unlimited | 10.522 / 11.037 | 9.738 / 9.291 | 7.45 / 15.82 | 494.1 / 518.3 |
| 8 | 64 | 0.16 | 0.160 / 0.160 | 0.160 / 0.160 | 0.00 / 0.00 | 272.0 / 275.3 |
| 8 | 64 | unlimited | 0.273 / 0.280 | 0.273 / 0.277 | 0.13 / 0.87 | 454.5 / 472.4 |

The four-worker reverse direction falls from 5.931 to 5.645 Gbit/s (4.8%)
when actual offered load rises from 7.99 to 12.39 Gbit/s. Later points
remain below that first paced result. The decline is unresolved. Eight
workers reach about 9.74 / 9.29–9.45 Gbit/s unlimited, but actual offered
load varies and remains below the gate's 21 Gbit/s request.

For 64-byte frames, four workers deliver 907,752 / 908,202 frames/s paced
and 1,224,374 / 1,059,330 unlimited. Eight deliver 907,278 / 906,953 paced
and 1,549,763 / 1,576,089 unlimited. Both short sweeps improve under overload.
These packets carry only 22 payload bytes; frame rate is more useful than
payload goodput for this case.

Drop attribution below uses endpoint L / R order, including the receiver
drain. Socket overflow counts SKBs, which can contain multiple datagrams;
TAP TX drops count inner frames. Inner UDP errors count receive-buffer failures.
They cannot be added as if they had the same unit.

| Native run | TAP TX drops | Transport socket overflow | Inner UDP errors | Expired frames |
| --- | ---: | ---: | ---: | ---: |
| rx-csum-native-4-1452-1514-16/4 | 4897364 / 8138761 | 189518 / 141985 | 4052 / 15 | 0 / 0 |
| rx-csum-native-8-1452-1514-16/2 | 26576 / 2362663 | 63668 / 92435 | 3901 / 626 | 0 / 0 |
| rx-csum-native-8-1452-1514-16/4 | 0 / 2400244 | 41785 / 98299 | 1936 / 462 | 0 / 0 |
| rx-csum-native-4-1232-64-16/1 | 4315315 / 8499000 | 9687 / 20603 | 0 / 0 | 0 / 0 |
| rx-csum-native-8-1232-64-16/1 | 17281 / 238390 | 1013 / 519 | 0 / 0 | 0 / 0 |

All fourteen points have zero admission pressure, worker queue drops,
corruption, duplicate sequences, out-of-window sequences, TAP errors and
outer IPv6 fragmentation. The final reconnect test delivered about 1.10
million frames per endpoint without corruption, duplicates, hot allocations
or deallocations. All 16 kernel tests, the full release suite, Clippy and
Rust 1.89 checks pass. These checks establish the checksum prerequisite;
full TAP super-frame input, overload stability and both performance gates
remain unfinished.

## Bounded UDP super-frame input (audit B3, UDP portion)

The runtime now enables UDP L4 TAP input offloads. It retains a super-frame
in the existing pool and expands ordinary Ethernet frames before packing.
Expansion stops after 64 frames or 64 KiB in a worker turn, with one final
frame allowed to cross the byte target. Sessions rotate; input order within
each session stays intact. One spare output buffer and byte credit prevent
a queue of inputs from exhausting the resources needed for expansion.
Raw input and produced frames both count against transmit limits. Expiry
counts remaining logical frames and preserves the original 100 ms deadline.
TCP input remains segmented by the kernel.

The kernel comparison reproduces every output byte for IPv4/IPv6 USO inputs,
including short tails and IPv4 ID wrap. Additional tests cover VLANs, options,
IPv6 extensions, length/metadata rejection, flow pinning, maximum kernel UDP
sends, pool pressure, turn budgets, expiry and quiesce. The release runtime
test exercises actual super-frame reads and verifies zero steady-state
allocations/deallocations, corruption or duplicate delivery.

### Measurement correction: queued traffic and drain delivery

[All experiments are retained](../../benches/tap-uso-input.json), including the
initial shared-tunnel sweep. That sweep reached 36–42 Gbit/s actual offered
load but later points contained invalid records. A diagnostic repeat
classified all 75,550 invalid records as well-formed payloads carrying the
previous run's ID. There were no other invalid payloads in that repeat.
The original records lack this classification, so their exact causes cannot
be recovered retrospectively.

USO changes the unit held by the kernel TAP queue: one queued SKB can now
carry dozens of frames. The earlier two-second drain did not empty every
queue before the next run. Each rate point now starts fresh daemons and
private namespaces. The initial failed points remain excluded from acceptance.

Receiver SIGUSR1 snapshots at the before/sent boundaries now measure
unique delivery within a defined interval. Final counts still include the
drain and determine observed missing packets for that receiver lifetime.
Several overloaded four-worker points deliver another 1.1–1.3 million
frames during the drain. Dividing final delivery by sender duration, as
the historical tables do, overstates the forwarding rate in these cases.
New tables use the receiver sample interval and report drain-inclusive
delivery separately in JSON.

TAP TX drop counters now count super-frame SKBs where applicable; transport
socket overflow also counts SKBs. Neither can be added directly to logical
inner-frame loss. The 100 ms userspace deadline starts when the worker reads
a TAP input, and does not measure time already spent in the kernel TAP queue.

### Isolated, sampled release sweeps

The daemon hash is
`e228a51486c4eab44f3a5936dca84cd68721ebd996e2c2ccf5bcf8e80e7427fa`.
Four-worker runs use the same 12 physical cores as the preceding segmented
sweep; eight-worker runs use 20. Each point sends for 20 seconds, with
16 flows each way and 44 UDP segments per send. The receiver interval is
about 20.12 seconds. All points below have zero invalid records, duplicate
sequences, admission pressure, worker queue drops and outer IPv6 fragmentation.

| Workers | Requested Gbit/s each way | Actual offered Gbit/s | In-window delivered Gbit/s | Missing after drain % | Daemon CPU % |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 4 | 8 | 7.979 / 7.982 | 6.872 / 7.573 | 13.34 / 2.32 | 287.7 / 276.6 |
| 4 | 21 | 20.807 / 20.971 | 7.734 / 7.059 | 59.51 / 62.87 | 348.9 / 349.2 |
| 4 | unlimited | 36.092 / 43.012 | 7.824 / 7.377 | 76.39 / 81.22 | 359.8 / 347.0 |
| 4 | 21 | 20.696 / 20.893 | 7.735 / 7.212 | 59.25 / 61.64 | 344.0 / 344.0 |
| 4 | unlimited | 36.026 / 42.392 | 7.813 / 7.273 | 76.39 / 81.16 | 357.5 / 343.4 |
| 8 | 8 | 7.971 / 7.963 | 7.907 / 7.875 | 0.21 / 0.51 | 301.0 / 294.1 |
| 8 | 21 | 20.531 / 20.640 | 14.708 / 11.297 | 25.52 / 40.06 | 576.2 / 569.6 |
| 8 | unlimited | 24.293 / 30.118 | 14.443 / 11.002 | 37.27 / 59.92 | 592.8 / 598.8 |
| 8 | 21 | 20.647 / 20.702 | 14.762 / 11.264 | 25.62 / 40.54 | 579.6 / 571.6 |
| 8 | unlimited | 25.248 / 30.428 | 14.773 / 11.048 | 37.92 / 60.41 | 604.4 / 601.4 |

The last four-worker unlimited point has 34 packets outside the duplicate
window, so its missing percentage is not an exact loss claim. All other
isolated points above have zero out-of-window packets. Four-worker expiry
counts are 0 / 1 at the first unlimited point and 2 / 0 at the second;
the eight-worker points have no expiry.

The eight-worker first paced/unlimited pair falls from 14.708 / 11.297
to 14.443 / 11.002 Gbit/s as actual input increases. Its second pair holds
L→R delivery but R→L falls from 11.264 to 11.048 Gbit/s. Four workers also
lose reverse delivery between requested 8 and 21 Gbit/s. These are measured
declines; the 20 Gbit/s gate and a stable overload plateau remain unmet.

### Matched controls, small frames and CPU attribution

Checksum-only controls use the same fresh-namespace harness, receiver samples,
16 flows and 20-second intervals. Their actual offered rate remains lower
because the kernel segments each send before the TAP read. These are matched
requests and placement, not equal actual offered traffic.

| Workers | Requested Gbit/s each way | Actual offered Gbit/s | In-window delivered Gbit/s | Missing after drain % | Daemon CPU % |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 8 | 7.862 / 7.925 | 7.721 / 7.808 | 1.21 / 0.89 | 386.5 / 385.8 |
| 8 | 21 | 10.326 / 11.488 | 9.448 / 8.881 | 7.96 / 22.04 | 491.5 / 509.0 |
| 8 | unlimited | 10.339 / 11.244 | 9.450 / 8.810 | 8.06 / 21.03 | 496.5 / 514.6 |
| 4 | 21 | 10.456 / 11.928 | 5.319 / 6.098 | 48.67 / 48.49 | 292.7 / 329.6 |
| 4 | unlimited | 9.532 / 11.814 | 6.574 / 5.438 | 30.46 / 53.62 | 329.6 / 352.3 |

At the eight-worker 8 Gbit/s request, UDP input uses about 22–24% less daemon
CPU. At unlimited load it delivers about 53–56% more L→R and 25% more R→L
than the sampled checksum-only control, with about 20% more daemon CPU and
higher offered traffic. Four-worker control variability prevents an equally
clean speedup attribution.

The 64-byte runs use 22-byte UDP payloads and 64 segments per send. Goodput
below counts frames only within the receiver sample interval; missing rates
use final delivery after drain.

| Workers | Requested per-flow Mbit/s | Offered Mframes/s | Delivered Mframes/s | Missing after drain % | Daemon CPU % |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 4 | 10 | 0.909 / 0.909 | 0.903 / 0.903 | 0.00 / 0.02 | 148.9 / 146.1 |
| 4 | unlimited | 19.004 / 18.735 | 1.749 / 2.126 | 90.23 / 87.91 | 364.4 / 351.3 |
| 8 | 10 | 0.906 / 0.906 | 0.901 / 0.901 | 0.00 / 0.00 | 170.2 / 166.8 |
| 8 | unlimited | 16.877 / 17.999 | 3.621 / 3.083 | 77.46 / 81.76 | 686.9 / 681.6 |
| 8 | 40 | 3.601 / 3.609 | 3.228 / 2.567 | 8.06 / 24.92 | 556.8 / 544.1 |
| 8 | unlimited | 16.712 / 17.992 | 3.602 / 3.058 | 77.30 / 81.87 | 693.2 / 679.8 |

These small-frame points have no invalid, duplicate or out-of-window records,
worker queue drops, admission pressure, expiry or outer fragmentation.
Unlimited delivery exceeds the preceding paced point in both directions,
including the 40 Mbit/s-per-flow saturation comparison.

The unchanged iperf3 workload was also tested with fresh namespaces. With
the original wider generator placement, four workers deliver 3.958 / 5.527
Gbit/s at the 8 Gbit/s request and 4.778 / 5.914 Gbit/s unlimited, missing
50.37% / 30.79% and 61.11% / 53.35%, respectively. Daemon CPU is
338.5% / 346.8% and 320.4% / 319.6%. A separate single-core-per-generator
smoke test delivers 3.289 / 3.303 and 3.430 / 3.500 Gbit/s; its lower offered
rate cannot test the transport ceiling. Both placements have zero pressure
and worker queue drops. The wider unlimited point expires three left-side
frames. These ordinary-send runs do not establish an improvement over the
earlier checksum-only iperf3 results.

[The eight-worker CPU profile](../../benches/worker-uso-input-profile.json) samples
one turn in 256 with thread CPU time and subtracts measured clock overhead.
Complete one-second bins attribute roughly 24–29% of CPU to transmit flush,
22–26% to receive processing including interleaved TAP delivery, 10–12% to
final TAP delivery, 8–12% to TAP reads, and 8–11% to super-frame expansion.
UDP receive calls account for another 7–11%. No TAP handler ran without
available transmit capacity. Estimated total CPU is within about 3% of
the process snapshots; small negative dispatch residuals show sampling noise.

Worker load remains uneven: in the last uninstrumented eight-worker unlimited
point, some worker CPUs spend about half the interval idle while others
are almost fully busy. Both receiver process cores are busy for roughly
94–97% of the sampled interval. This supports further placement and receiver
profiling; it does not prove either is the remaining ceiling. The instrumented
pair itself improves under unlimited load, so it does not explain the
uninstrumented 1.8–2.6% declines.

| Sampled run | TAP TX drops (SKBs) | Transport socket overflow (SKBs) | Inner UDP errors | Expired logical frames |
| --- | ---: | ---: | ---: | ---: |
| rx-uso-isolated-4-1452-1514-16/4 | 908138 / 1260708 | 184517 / 383997 | 3159 / 96 | 2 / 0 |
| rx-uso-isolated-8-1452-1514-16/2 | 201073 / 565211 | 351179 / 406451 | 21142 / 11428 | 0 / 0 |
| rx-uso-isolated-8-1452-1514-16/4 | 232701 / 576463 | 358531 / 361391 | 17666 / 11633 | 0 / 0 |
| rx-uso-small-saturation-8-1452-64-16/1 | 3585681 / 4309183 | 589451 / 925899 | 13029 / 2002 | 0 / 0 |

The final release suite, all 18 kernel library tests, both load-tool kernel
tests, foundation and reconnect tests, Clippy and Rust 1.89 checks pass.
The reconnect test includes byte-checked UDP super-frame delivery and checks
for steady-state allocations and deallocations. TCP input, the overload
plateau and both throughput gates remain unfinished.

## Conditional UDP lane locality (audit A1 follow-up)

The user permitted relaxing pinning where measurements show a benefit, while
retaining it otherwise, and excluded eBPF. The runtime now hashes parseable,
unfragmented UDP among the TAP reader's owned lanes when every worker has a
queue for that session. A reader with no owned lane uses the original hash
and handoff. Sessions with fewer TAP queues than global workers also retain
strict hashing so their other workers can transmit. TCP, IP fragments and
other traffic keep strict flow pinning.

A UDP flow can move to a new lane when Linux changes its TAP queue. A frame's
pieces and future repairs keep its original lane. The change adds no flow
table, eviction policy, allocation, lock or wire-format field. Tests cover
all worker/lane counts through 64, fallback configurations, protocol gating,
VLANs, truncated headers and both IP fragment formats.

### Reordering and measurement validity

[All lane-selection experiments](../../benches/tap-local-lanes.json) are retained.
The first all-protocol trial exceeded the load tool's 8,192-sequence history:
millions of late records could not be classified as new or duplicate, so
those points are invalid. They are not evidence of data corruption or exact
loss. The tool now reserves a 16,777,216-position tagged bitmap per flow at
startup, with 4 MiB of storage per flow and no traffic-time allocations.
It still reports and rejects out-of-window observations.

Corrected runs have zero invalid, duplicate and out-of-window records.
Reordering is real: one 10,000-entry-queue local-lane unlimited point reordered
15.55M / 14.78M of 27.56M / 26.95M delivered frames; its strict-pinning control
reordered 2.09M / 1.75M of 26.85M / 20.21M. Extending the tracker measures this
traffic; it does not fix reordering or increase the transport's buffers.

The first TCP comparison also argues against applying locality universally.
With eight workers, 16 streams each way, 20 seconds, 500-entry TAP queues and
64-KiB writes, [strict pinning delivers](../../benches/tap-local-tcp.json)
5.565 / 5.845 Gbit/s at 646.9% / 660.6% daemon CPU, with
49,976 / 39,391 sender retransmissions. The all-protocol local-lane trial
delivers 7.178 / 5.691 Gbit/s at 664.8% / 682.8% CPU, with
89,689 / 97,356 retransmissions. Worker pressure, queue drops and expiry
are zero in both. This mixed result is why TCP keeps strict pinning.

### UDP controls and remaining declines

The following are simultaneous 16-flow, 20-second release runs with the wider
sequence tracker. Both daemons use eight workers. Delivery uses receiver
before/sent samples; missing rates include the final drain. The local-lane
prototype uses the same UDP selection as the final build, but also changed
TCP before the protocol guard was added.

| Selection / queue length | Requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: | ---: |
| local trial / 10000 | 21 | 20.885 / 20.854 | 17.564 / 15.657 | 14.82 / 24.28 | 630.1 / 621.1 |
| local trial / 10000 | unlimited | 20.708 / 21.863 | 16.099 / 15.578 | 20.41 / 27.28 | 595.5 / 599.4 |
| strict / 10000 | 21 | 20.664 / 20.832 | 14.790 / 11.054 | 24.98 / 41.72 | 580.8 / 564.9 |
| strict / 10000 | unlimited | 23.158 / 27.398 | 12.764 / 10.687 | 41.33 / 57.04 | 558.1 / 553.6 |
| strict / 500 | 21 | 20.838 / 20.817 | 15.254 / 11.539 | 26.11 / 43.93 | 571.3 / 564.5 |
| strict / 500 | unlimited | 31.902 / 37.569 | 15.164 / 11.738 | 52.00 / 68.39 | 628.2 / 636.8 |
| local trial / 500 | 21 | 20.906 / 20.927 | 17.544 / 15.953 | 15.40 / 23.18 | 588.0 / 584.2 |
| local trial / 500 | unlimited | 28.818 / 28.480 | 17.012 / 16.873 | 40.35 / 40.22 | 728.2 / 738.8 |
| local trial / 500 | 21 | 20.917 / 20.942 | 17.079 / 16.021 | 17.68 / 22.88 | 581.7 / 572.5 |
| local trial / 500 | unlimited | 26.937 / 28.275 | 16.753 / 16.907 | 37.15 / 39.61 | 719.5 / 710.1 |
| UDP-only local / 500 | 21 | 20.891 / 20.913 | 17.692 / 16.247 | 14.62 / 21.68 | 581.6 / 582.8 |
| UDP-only local / 500 | unlimited | 32.047 / 31.689 | 17.945 / 17.073 | 43.44 / 45.62 | 687.8 / 688.4 |

The initial 500-entry local-lane pair improved under overload, but two
subsequent pairs lost 3.0% and 1.9% L→R. The final UDP-only pair improves;
one pair cannot establish a plateau. Short queues reduce retained tails from
hundreds of thousands or millions of frames to tens of thousands in most
points. They also change offered load and loss. This is a useful kernel-queue
diagnostic, not a replacement for the transport investigation. The daemon
does not set administrative queue length; the harness exposes
`TAP_TXQUEUELEN` for reproducible comparisons.

Four-worker local-lane UDP trials deliver 7.859 / 7.722 Gbit/s at an 8 Gbit/s
request, 9.779 / 8.874 at 21 Gbit/s, and 9.843 / 8.803 unlimited.
Daemon CPU is 232.8% / 230.1%, 365.3% / 396.3%, and 367.7% / 396.1%.
The unlimited reverse direction still declines slightly. Ordinary iperf3
UDP reaches 5.173 / 4.975 paced and 6.063 / 6.152 unlimited with four workers,
versus 3.958 / 5.527 and 4.778 / 5.914 in the strict-pinning comparison.
The paced reverse regression remains visible.

For 64-byte frames, the eight-worker local-lane trial delivers 3.488 / 3.352
million frames/s at a 40 Mbit/s-per-flow request and 5.866 / 5.743 million
unlimited. Missing rates rise from 2.24% / 5.97% to 62.77% / 65.71%;
daemon CPU rises from 425.5% / 418.9% to 767.9% / 770.5%.
The final UDP-only build's unlimited check delivers
6.054 / 6.082 million frames/s,
missing 62.20 / 61.85% at
770.0 / 783.3% daemon CPU.

| Final UDP-only run | TAP TX drops (SKBs) | Socket overflow (SKBs) | Inner UDP errors | Expired frames |
| --- | ---: | ---: | ---: | ---: |
| rx-udp-local-final-8-1452-1514-16/0 | 45658 / 24920 | 420396 / 207342 | 3230 / 5380 | 0 / 0 |
| rx-udp-local-final-8-1452-1514-16/1 | 388601 / 345077 | 635117 / 463544 | 25435 / 27980 | 4 / 4 |
| rx-udp-local-final-8-1452-64-16 | 3108819 / 3023234 | 397226 / 289134 | 918 / 4688 | 0 / 0 |

All valid UDP points have zero worker admission pressure, queue drops and
outer fragmentation. SKB drop counts cannot be summed with logical frame
loss. The release suite, protocol-gating tests, all 18 kernel library tests,
load-tool kernel tests, reconnect/allocation test, Clippy and Rust 1.89
checks pass. The final UDP-only binary SHA-256 is
`83f262aa576b3f7ddf8ec5a324a9a490e4b58f8e238a7e84691ad27cbe932885`.
The local 20 Gbit/s gate, stable overload plateau and real-path gate remain open.

### Profile after UDP lane locality

A follow-up profile of `640adda` uses eight workers per daemon, 16 UDP flows
each way, 1514-byte frames, a 1452-byte outer payload ceiling and 500-entry
test TAP queues. These are two 20-second release runs with temporary timing
instrumentation, not acceptance runs. The
[stage measurements and counters](../../benches/worker-udp-local-profile.json)
retain the complete observations.

| Requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| 21 | 20.915 / 20.588 | 17.771 / 16.262 | 14.37 / 20.41 | 582.4 / 589.3 |
| unlimited | 34.137 / 33.579 | 17.856 / 16.959 | 47.18 / 49.02 | 645.0 / 651.1 |

Timing samples one turn in 256 with thread CPU time, subtracts a calibrated
clock-read baseline and includes only complete one-second bins: 19 seconds
per point. The estimated total CPU is within 2.3% of the process snapshots.
Small negative setup/dispatch residuals are retained; those stages are below
the calibration resolution.

Across the four daemon observations, receive processing including interleaved
TAP delivery takes 29.6–30.5% of sampled CPU, transmit flushing 23.5–25.3%,
final TAP delivery 12.7–13.7%, TAP reads and frame dispatch 11.6–13.1%,
UDP receive calls 10.5–10.8%, and super-frame expansion 8.1–8.3%.
No TAP-read handler ran without an available transmit buffer. The earlier
readiness busy loop has not returned in these observations.

| Request | TAP TX drops (SKBs) | Transport socket overflow (SKBs) | Inner UDP errors | Expired frames |
| --- | ---: | ---: | ---: | ---: |
| 21 Gbit/s | 34790 / 6652 | 428237 / 224821 | 5384 / 12221 | 2 / 0 |
| unlimited | 494771 / 454061 | 559087 / 409723 | 7189 / 3715 | 0 / 4 |

Worker admission pressure and queue drops remain zero. Receivers report no
invalid, duplicate, out-of-window or wrong-run records; outer fragmentation
counters remain zero. These counters separate where drops occur, but cannot
convert dropped GRO/GSO SKBs into exact logical-frame losses.

This instrumented pair improves under excess load. It neither reproduces nor
explains the earlier small declines, and remains below the 20 Gbit/s gate.
Receive/TAP delivery and transmit flushing warrant finer profiling; their
combined stage times do not identify an individual function or establish a
CPU ceiling. No speculative optimization or timing instrumentation is retained
in production.

### Sixty-second production follow-up

The tested production binary, without profiling instrumentation, ran one
60-second paced/unlimited pair with the same eight-worker placement,
16 flows each way and 500-entry test TAP queues.
[Full counters and receiver samples](../../benches/tap-local-lanes-60s.json)
retain both points. These frames are untagged; VLAN performance is still unmeasured.

| Requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: | ---: |
| 21 | 20.858 / 20.760 | 16.573 / 15.597 | 20.34 / 24.66 | 553.4 / 551.9 |
| unlimited | 28.388 / 27.707 | 16.497 / 16.453 | 41.71 / 40.45 | 722.5 / 715.2 |

L→R declines 0.45% while R→L improves 5.48%. This single pair does not
establish whether the small decline is repeatable or measurement variation.
It also does not establish the required plateau or throughput gate.

| Request | TAP TX drops (SKBs) | Transport socket overflow (SKBs) | Inner UDP errors | Expired frames |
| --- | ---: | ---: | ---: | ---: |
| 21 Gbit/s | 234894 / 173263 | 1135346 / 726146 | 35946 / 20926 | 65 / 2 |
| unlimited | 717894 / 600380 | 1998071 / 1751411 | 175616 / 451379 | 11 / 36 |

Admission pressure and worker queue drops remain zero. Invalid, duplicate,
out-of-window and wrong-run receiver records and outer fragmentation counters
are zero. Higher CPU and socket/TAP drops accompany overload; the counters
do not prove which cost causes the remaining decline.

## VLAN and QinQ output coalescing

The runtime now coalesces compatible UDP frames behind up to two
802.1Q/802.1ad tags. It checks IP/UDP offsets after the tag stack and preserves
every tag byte, including PCP/DEI. The existing checksum checks, same-flow
barriers, aggregate bounds and ordinary-write fallback remain. The change
adds eight stack bytes for headers and no allocation, lock or syscall.

The kernel test compares single writes and coalesced writes byte for byte
across a veth for IPv4/IPv6, zero/one/two tags, 1/2/43/44 frames, short final
segments and IPv4 ID wrap. Ancillary VLAN metadata is reconstructed during
capture. It also compares input expansion against Linux segmentation.
Pure tests reject every truncation, bad UDP checksums and excess tag depth.

The harness accepts `VLAN_DEPTH=0|1|2` and creates actual VLAN uppers inside
the test namespaces. Frame size includes tags: use 1518 or 1522 for a
1500-byte inner IP packet. The Rust generator requires at least 16 payload
bytes, so a 64-byte double-tagged test must use a larger frame or another
generator. The original untagged default remains available for controls.

### Controlled tagged release comparison

[All eight observations](../../benches/tap-vlan-coalescing.json) use eight workers
per daemon, 16 flows each way, 20 seconds per point, 44-segment sends,
500-entry TAP queues and the same 20-core placement as the preceding runs.
The 1452-byte outer payload is a controlled diagnostic setting, not evidence
of PMTU. The final runtime must probe available sizes rather than assume
that setting or a 1500-byte access path.

| Tags / build | Request Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 / before | 21 | 20.709 / 20.512 | 5.260 / 5.100 | 74.15 / 74.71 | 697.0 / 705.1 |
| 1 / before | unlimited | 29.979 / 31.594 | 5.036 / 4.962 | 82.92 / 84.05 | 766.2 / 774.7 |
| 1 / after | 21 | 20.796 / 20.730 | 16.003 / 15.530 | 22.15 / 24.20 | 620.2 / 621.0 |
| 1 / after | unlimited | 26.949 / 27.623 | 15.477 / 15.335 | 41.88 / 43.81 | 672.3 / 677.7 |
| 2 / before | 21 | 20.787 / 20.929 | 2.714 / 2.815 | 86.79 / 86.40 | 197.9 / 196.7 |
| 2 / before | unlimited | 51.875 / 52.143 | 2.684 / 2.641 | 94.77 / 94.88 | 197.8 / 197.3 |
| 2 / after | 21 | 20.952 / 20.905 | 6.193 / 6.030 | 70.12 / 70.85 | 196.4 / 195.7 |
| 2 / after | unlimited | 52.916 / 53.332 | 6.173 / 6.276 | 88.21 / 88.10 | 197.6 / 196.1 |

Single-tag paced TAP writes fall from 18.65M / 19.54M to 2.91M / 3.09M
over the observation windows. Delivery improves about threefold while
daemon CPU falls. The new unlimited point still declines 3.28% / 1.25%
from paced delivery; this is not a verified plateau.

QinQ gains roughly 2.2–2.4 times in delivery, but uses only about two cores
per daemon. Worker counters show virtually all TAP input on one queue, with
the corresponding traffic on one transmit lane. The current worker-local
selection therefore leaves most transmit workers unused in this workload.
Compare strict hashing before changing that policy; the profile does not
prove that it will remove the reader bottleneck.

| Tags / build / request | TAP TX drops (SKBs) | Transport socket overflow (SKBs) | Inner UDP errors | Expired frames |
| --- | ---: | ---: | ---: | ---: |
| 1 / before / 21 | 258039 / 238219 | 763077 / 574088 | 9834632 / 10446166 | 1 / 6 |
| 1 / before / unlimited | 571544 / 612037 | 958237 / 773411 | 11034315 / 11384284 | 10 / 7 |
| 1 / after / 21 | 66518 / 47819 | 823101 / 579611 | 18110 / 57234 | 0 / 0 |
| 1 / after / unlimited | 307190 / 316058 | 858952 / 745180 | 27425 / 14276 | 0 / 5 |
| 2 / before / 21 | 446475 / 434769 | 289525 / 274906 | 153 / 155 | 0 / 0 |
| 2 / before / unlimited | 1646926 / 1645772 | 290259 / 275767 | 131 / 0 | 0 / 0 |
| 2 / after / 21 | 468678 / 443076 | 141481 / 108227 | 0 / 70 | 0 / 0 |
| 2 / after / unlimited | 1697604 / 1699383 | 125753 / 114495 | 69 / 14 | 0 / 0 |

All eight points have zero worker admission pressure and queue drops, zero
invalid/duplicate/out-of-window/wrong-run receiver records, and zero outer
fragmentation. These drop counters use different units and cannot be summed
into an exact logical-frame loss attribution.

The release suite, all 18 serial kernel library tests, foundation,
reconnect/allocation, CLI and both load-tool kernel tests pass, as do
Clippy, formatting and Rust 1.89 checks. The first parallel kernel run
failed two process-wide thread-count assertions; the serial run passed.
The tagged coalescing test passed in both runs. No instrumentation remains
in the production binary.

### Keep strict hashing for stacked VLANs

The full-lane hashing comparison improves QinQ paced delivery from
6.193 / 6.030 to 10.491 / 9.914 Gbit/s, with CPU rising from roughly
196% per daemon to 369% / 360%. Unlimited delivery rises from
6.173 / 6.276 to 10.405 / 9.974. Outer socket drops fall from
141481 / 108227 to 8487 / 2941 in the paced pair. This is evidence that
concentrating all transmit work on the TAP reader wasted available capacity.

The runtime therefore retains strict hashing for stacked VLANs. Untagged
and single-tag unfragmented UDP keep reader-local selection when all workers
have TAP queues; the prior TCP and fragment rules remain. The policy reuses
the existing parsed Ethernet header length and adds no table or allocation.
Regression tests cover tag types, both IP versions and every worker/lane
count through 64. A frame and its repairs still retain one original lane.

The final executable is byte-identical to the trial:
`3a695dd915ff8749bed4ed0efaa1847b2ae88fe7607f6cd1c0d5fb8e8b13afb7`.
A fresh four-rate sweep gives:

| Requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| 8 | 7.987 / 7.966 | 7.834 / 7.842 | 0.89 / 0.58 | 277.5 / 270.4 |
| 16 | 15.950 / 15.890 | 10.283 / 9.634 | 34.80 / 38.68 | 372.2 / 368.4 |
| 21 | 20.809 / 20.831 | 10.218 / 9.587 | 50.39 / 53.49 | 366.2 / 361.3 |
| unlimited | 48.646 / 47.126 | 9.900 / 10.135 | 79.44 / 78.28 | 359.9 / 359.7 |

At 8 Gbit/s requested, missing frames stay below 1% in each direction.
The unlimited L→R result still declines 3.72% from its 16 Gbit/s point;
R→L improves. The one-reader bottleneck and overload stability remain open.
Full worker and CPU counters are in the same JSON artifact.

| Run | TAP TX drops (SKBs) | Transport socket overflow (SKBs) | Inner UDP errors | Expired frames |
| --- | ---: | ---: | ---: | ---: |
| rx-vlan2-strict/0 | 397184 / 411172 | 8487 / 2941 | 8403 / 334 | 0 / 0 |
| rx-vlan2-strict/1 | 1354398 / 1398194 | 9364 / 2578 | 657 / 0 | 0 / 0 |
| rx-vlan2-final-sweep/0 | 2397 / 0 | 3488 / 719 | 0 / 0 | 0 / 0 |
| rx-vlan2-final-sweep/1 | 213222 / 233085 | 7310 / 2014 | 774 / 3 | 0 / 0 |
| rx-vlan2-final-sweep/2 | 402870 / 426310 | 7018 / 3043 | 452 / 823 | 0 / 0 |
| rx-vlan2-final-sweep/3 | 1490571 / 1414188 | 18138 / 1342 | 273 / 1453 | 0 / 0 |

All six additional points have zero admission pressure, worker queue drops
and expiry, with no invalid, duplicate, out-of-window or wrong-run receiver
records and no outer fragmentation. The final policy passes the release
suite, all 18 serial kernel library tests, Clippy and Rust 1.89 checks.
These gains do not establish the 20 Gbit/s gate or replace active MTU probing.

## Outer packet ceiling and probe encoding, November 6

Socket I/O, DATA packing, configuration validation and worker admission now
support UDP payloads through 8952 bytes, corresponding to a 9000-byte outer
IPv6 packet without extension headers. The default remains 1232. Configured
larger limits are still assertions: active discovery is unfinished. The
production NTT NGN acceptance profile remains capped at 1500 outer bytes.

The padded-probe encoder uses a 56-byte prefix and shared read-only zero padding.
It allocates no packet buffer and copies no padding. Small control records keep
their baseline-sized scratch buffer. Production receive pools and socket-buffer
requests are unchanged. This is preparation for discovery, not a throughput
result or a claim of kernel zero-copy.

Validation: the release/all-features musl suite passes, including every probe
size from 1232 through 8952 bytes, packet-number exhaustion, invalid input
without output mutation, mixed-size GSO/GRO boundaries and reordered packed
frames at 1232, 1452, 4096 and 8952 bytes. All 18 isolated kernel library tests
pass serially. The kernel foundation test captures 1280-, 1500- and 9000-byte
IPv6 packets without Fragment headers. The full runtime test passes with
8952-byte payloads one way and 1452 the other, byte-exact 9014-byte Ethernet
frames, zero forwarding allocations/deallocations, and restart handling.
Rust 1.89 checking and Clippy also pass.

A first socket test sent 64 maximum-size datagrams without draining and lost
15 to the bounded receive queue. Its burst had grown from about 93 KB to
573 KB when the API ceiling increased. The corrected boundary test sends just
enough datagrams to cross the GSO aggregate limit. That fixture correction
does not establish an overload plateau. Larger production queues remain an
option when controlled measurements demonstrate a gain within the memory
budget; the performance gaps above remain open.


## MTU socket errors and GSO retention, November 6

EMSGSIZE previously disabled GSO for the socket before retrying the same
datagrams. An oversized discovery probe would therefore disable offloads for
later traffic. Size errors now return directly and preserve GSO; capability
errors retain the ordinary-send fallback. This is a verified failure mode for
MTU probing, not an attribution for the earlier throughput collapse.

Explicit socket discovery setup now enables nonfragmenting probes above a
learned PMTU and exposes bounded error-queue reads. A release-build kernel test
injects an ICMPv6 Packet Too Big message quoting an actual 9000-byte packet,
verifies the retained protocol header and 1500-byte cached PMTU, then sends
9000-byte probes after enabling discovery. It also verifies local reduction to
1400, recovery to 9000, retained GSO, and packet captures without Fragment
headers. All changes occur in a disposable network namespace.

The release/all-features suite, Rust 1.89 all-target check and Clippy pass.
Workers still need the probe state machine, feedback validation and error-queue
integration. No new throughput measurement or acceptance claim accompanies
these socket changes.


The pure per-lane discovery state machine is now implemented separately from
worker I/O. Release tests cover every supported payload size, silent probe
loss, bounded proof history, full identity/length checks, reductions, baseline
failure and the 600-second upward retry. This adds no runtime throughput
evidence: workers still use the configured payload assertion until discovery
is connected.



## Worker MTU discovery, November 6

Workers now start DATA at the baseline and discover each transmit socket's
limit. The daemon default is an 8952-byte discovery ceiling, replacing the
earlier 1232-byte default and operator assertions. Shared sessions use the
same socket state; lane limits remain independent. No queue or receive buffer
was enlarged.

Release kernel tests verify returned PTB messages, forged quotes, GSO retention
and a local MTU reduction while a frame is queued. A queued remote error can
surface as EMSGSIZE on the next send: the worker checks its origin and proof
before applying a reduction. Unsent ranges keep their frame IDs and offsets
and are repacked with new packet numbers.

A worker test with actual UDP sends and simulated time silently discards
oversized probes. It confirms independent payload limits of 1452 and 4096,
then detects a reduction to 1232 and an increase to 8952 after the upward retry
interval. This validates state and routing; it is not a routed-path throughput
measurement. The isolated socket test still captures nonfragmented 9000-byte
probes above a cached 1500-byte PMTU.

The runtime test now requires confirmed, rather than configured, MTU gauges.
Its first release runs exposed a five-second assertion timeout shorter than
the initial 16-second probe retry. Allowing that retry passed; the protocol
timeout was not shortened. Startup probe loss can delay confirmation, and
ordinary loss can also make the selected MTU conservative. Transport feedback
must eventually replace periodic size confirmation to distinguish that case
more effectively.

No new rate sweep, CPU ceiling or real-access acceptance result accompanies
this change. The previous performance gaps remain open. DATA-quoted PTB
validation, full control pacing and loss recovery still need the Stage 3
sender history and controller.


Validation passes in release mode: the complete all-features musl suite, all
21 isolated kernel library tests, socket/foundation checks, the CLI integration
test and the full runtime test. The latter confirms 9000/1500-byte outer limits
in opposite directions, forwards tagged and jumbo frames, handles restart,
and counts zero allocations/deallocations during forwarding and periodic MTU
confirmation. Rust 1.89 all-target checking and Clippy with warnings denied pass.

## Routed MTU reduction and recovery, November 6

The release `linux_pmtu` integration test passed in 650.45 seconds. Two runtimes
with two transmit lanes each communicated through a router in a third disposable
network namespace. Endpoint link MTUs stayed at 9000; router route limits supplied
the bottleneck. Every lane confirmed 9000 outer bytes, reduced to 1500 with real
router-generated ICMPv6 Packet Too Big, then reduced to 1280 while `tc` filtered
those errors. Filter counters showed drops in both directions and endpoint
captures saw no PTB during that phase. After restoring the route limits, every
lane reconfirmed 9000 through the normal 600-second upward retry.

Each phase delivered byte-exact 60-, 1518- and 9022-byte QinQ frames in both
directions. Outer captures contained no IPv6 Fragment headers and reported no
capture drops. The test uses the real worker runtime and real elapsed time;
it does not inject probe replies or advance a simulated clock.

This verifies routed discovery with delivered and silently dropped errors,
including recovery to a larger MTU. It does not measure goodput, loss under
load or CPU usage. The local and real-access performance gates remain open.

## Cookie placement and transmit FIFO investigation (2026-11-06)

The November 6 performance review proposed a feedback loop between reader-local
lane selection and Linux TAP's learned reverse-flow queue. Linux's
[tun flow updates](https://github.com/torvalds/linux/blob/v6.8/drivers/net/tun.c)
and [symmetric flow hashing](https://github.com/torvalds/linux/blob/master/net/core/flow_dissector.c)
support the mechanism: writing a reverse flow can change its next TAP reader.
With eight readers/lanes, the current receiver mapping shifts each direction
by the cookie's low word modulo eight. A low word ending in `ff` therefore
does not provide a stable reader; `f8` and `f4` provide fixed points for the
round trip. This predicts placement behavior, not throughput.

[Controlled release observations](../../benches/tap-cookie-placement.json) retain
the per-flow results, per-worker counters, thread CPU, socket overflow, TAP
drops and inner UDP errors. Each point runs for 60 seconds with 16 flows each
way, 44-segment sends, eight workers per daemon, 500-entry TAP queues and an
outer payload ceiling of 1452. The original CPU placement is unchanged.
These are untagged controls. Each point starts fresh processes and namespaces.
Use `SESSION_COOKIE` with `benches/tap_transport.sh` to reproduce the variants.

At `dce9054`, changing only the cookie gives:

| Cookie suffix / request Gbit/s each way | Delivered Gbit/s | Missing after drain % | Reordered / received % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| ff / 21 | 15.711 / 14.602 | 23.06 / 29.22 | 50.60 / 42.55 | 596.6 / 602.0 |
| ff / unlimited | 15.351 / 13.250 | 40.02 / 50.70 | 54.22 / 50.19 | 594.6 / 598.4 |
| f8 / 21 | 13.585 / 13.845 | 33.26 / 32.64 | 16.39 / 15.59 | 542.1 / 543.8 |
| f8 / unlimited | 16.873 / 14.535 | 41.48 / 51.40 | 18.25 / 17.05 | 626.2 / 634.3 |
| f4 / 21 | 15.136 / 13.142 | 26.86 / 36.62 | 16.02 / 13.90 | 548.8 / 547.6 |
| f4 / unlimited | 15.418 / 14.537 | 34.05 / 41.37 | 22.14 / 22.34 | 629.3 / 631.1 |

Alignment reduces reordering, but does not produce the predicted near-zero
reordering or a paced-throughput improvement. The busiest aligned workers
reach about 98% CPU while others remain below 50%. Original-cookie worker
loads are more even. These observations support a placement effect but do
not establish migration as the sole cause of overload decline. Receiver
processes exceed 90% CPU in these baseline points, further limiting attribution.
No production lane-number permutation is justified by these throughput results
alone.

A separate, reproduced bug explains some within-lane reordering. When a
transmit batch filled during a bounded pending-queue scan, deferred frames
rotated behind the unexamined tail. A release kernel regression sent frame
128 before frames 65–127 on the same lane. Each batch now remembers its
oldest deferred frame; newer frames wait for that frame to be admitted or
discarded. The scan still examines at most 64 entries, and other lanes can
progress. The marker adds eight bytes per batch and no allocation or syscall.
It is cleared on expiry and connection replacement.

The review's encapsulation concern is also present in the code: IPv6 next
headers 4, 41 and 143 stop flow-key parsing before the encapsulated flow.
Its throughput impact has not yet been measured. The proposed sender-retention
layout still needs implementation with recovery. At 5 Gbit/s and 7.5 ms RTT,
one RTT holds about 4.7 MB; retaining every frame for the full 30 ms deadline
would hold about 18.8 MB. The latter is a stress bound, not evidence that
normally acknowledged frames must remain buffered for that whole deadline.
No payload buffers or socket buffers were enlarged for this investigation.

The FIFO fix alone, with the same settings, gives:

| Cookie suffix / request Gbit/s each way | Delivered Gbit/s | Missing after drain % | Reordered / received % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| ff / 21 | 15.496 / 14.224 | 23.86 / 30.53 | 46.81 / 39.05 | 576.5 / 582.9 |
| ff / unlimited | 15.618 / 14.177 | 32.16 / 39.75 | 47.65 / 41.80 | 602.8 / 607.8 |
| f8 / 21 | 13.506 / 13.529 | 34.12 / 34.16 | 2.29 / 1.89 | 519.7 / 523.8 |
| f8 / unlimited | 15.052 / 14.804 | 41.22 / 46.00 | 2.99 / 3.32 | 584.4 / 588.5 |

This fixes demonstrated queue overtaking and substantially reduces reordering
with aligned placement. It does not establish a throughput improvement:
paced goodput falls slightly in both controls, and unlimited changes differ
by direction and cookie. These are single pairs, not repeatability results.
The original-cookie run still has substantial reordering after the FIFO fix.

Drop attribution for the FIFO build, ordered by left/right daemon or interface:

| Cookie / request | TAP TX drops (SKBs) | Socket overflow (SKBs) | Inner UDP receive errors | Expired frames |
| --- | ---: | ---: | ---: | ---: |
| ff / 21 | 274826 / 109908 | 1216633 / 718455 | 127251 / 91805 | 2 / 1 |
| ff / unlimited | 537374 / 427794 | 1321658 / 772703 | 98206 / 72331 | 9 / 3955 |
| f8 / 21 | 488762 / 331449 | 679112 / 433292 | 62907 / 51252 | 12971 / 6623 |
| f8 / unlimited | 842500 / 973359 | 828527 / 543429 | 103692 / 62891 | 11785 / 26189 |

All ten points have zero admission-pressure and worker-queue drops, zero
receiver invalid/duplicate/out-of-window/wrong-run records, and zero outer
fragmentation. Socket and TAP counters count SKBs, which can contain multiple
datagrams or frames. The JSON retains the baseline drop counters as well.
The 20 Gbit/s gate, repeatable overload plateau and real-path recovery target
remain open.

Validation includes the release FIFO regression, the full release test suite,
Clippy and the minimum supported Rust version. One runtime test timed out on
a single frame after address migration; four diagnostic reruns passed. The
fixture now waits for both peers' generations before sending that frame,
because local installation alone does not establish peer readiness. The
initial timeout's cause was not captured and remains unattributed.

## Completed-frame drain threshold experiment (2026-11-06)

At `58e70fb`, changing only the completed-frame drain threshold from 16 to
32 retains the same 64-datagram, 64-record and 64-KiB receive-turn budgets,
64 reassembly slots, deadlines and pressure-triggered drain/retry. All 22
release kernel tests pass, including bursts, GRO expansion, blocked TAP and
tail-plus-new-head admission.

[Full observations](../../benches/tap-drain-threshold.json) use the preceding
60-second, 16-flow, eight-worker setup and the original load tool. Each row
starts fresh processes and namespaces. Untagged frames contain 1514 bytes;
single-tag frames contain 1518. Both carry 1472-byte UDP payloads at inner
MTU 1500. The outer payload ceiling remains 1452.

| Traffic / cookie / threshold / request Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: |
| Untagged / ff / 32 / 21 | 12.452 / 12.117 | 39.42 / 41.26 | 456.3 / 460.5 |
| Untagged / ff / 32 / unlimited | 18.171 / 15.005 | 45.32 / 55.98 | 642.7 / 661.6 |
| Untagged / f8 / 32 / 21 | 15.892 / 14.705 | 23.53 / 29.26 | 526.0 / 522.3 |
| Untagged / f8 / 32 / unlimited | 18.318 / 17.075 | 45.49 / 50.66 | 639.7 / 642.8 |
| Untagged repeat / ff / 16 / 21 | 16.810 / 15.542 | 18.41 / 24.62 | 569.7 / 583.7 |
| Untagged repeat / ff / 32 / 21 | 17.170 / 15.842 | 16.43 / 23.09 | 557.3 / 573.5 |
| Untagged repeat / f8 / 16 / 21 | 14.525 / 14.151 | 29.41 / 31.07 | 524.1 / 520.1 |
| Untagged repeat / f8 / 32 / 21 | 15.600 / 14.668 | 24.77 / 29.31 | 528.6 / 529.1 |
| Single tag / ff / 16 / 21 | 16.506 / 14.962 | 20.23 / 27.73 | 612.4 / 611.7 |
| Single tag / ff / 16 / unlimited | 15.851 / 12.372 | 54.08 / 66.82 | 607.7 / 603.7 |
| Single tag / ff / 32 / 21 | 16.449 / 15.551 | 20.12 / 24.54 | 613.9 / 618.4 |
| Single tag / ff / 32 / unlimited | 15.252 / 14.913 | 53.27 / 53.03 | 637.4 / 631.1 |

The larger threshold raises mean USO groups from roughly 10–11 to 14–17
frames. Aligned untagged placement improves in both paced comparisons.
However, the first original-cookie paced run concentrates work on four queues
per daemon: those workers reach 81–97% CPU while the others stay near 21–24%.
Its cause was not isolated. The repeat spreads work more evenly and performs
much better, demonstrating substantial run-to-run variation.

Tagged results also fail to establish an improvement in both directions.
At unlimited load, threshold 32 delivers less left-to-right traffic than
threshold 16, and both still fall below their paced goodput. **The experiment
is rejected; production retains threshold 16.** Larger write groups alone
have not solved worker imbalance or overload decline.

Tagged drop attribution, left/right:

| Threshold / request | TAP TX drops (SKBs) | Socket overflow (SKBs) | Inner UDP receive errors | Expired frames |
| --- | ---: | ---: | ---: | ---: |
| 16 / 21 | 256017 / 155314 | 2070095 / 1256899 | 52417 / 70299 | 5 / 2659 |
| 16 / unlimited | 1772759 / 2276780 | 1962955 / 1411254 | 84600 / 165296 | 3736 / 37537 |
| 32 / 21 | 208158 / 87520 | 2325207 / 1413031 | 55233 / 46887 | 4 / 1341 |
| 32 / unlimited | 1527179 / 1249358 | 1812179 / 1554049 | 79624 / 101215 | 18155 / 13032 |

All twelve new observations have zero admission-pressure and worker-queue
drops, invalid/duplicate/out-of-window/wrong-run receiver records, and outer
fragmentation. Full drop counters, reordering and per-worker CPU are in the
JSON. Most receiver processes remain above 89% CPU, so the next harness
check batches their UDP receives while keeping the daemon unchanged.

## Load receiver syscall reduction (2026-11-06)

The load tool now reuses the library's checked `recvmmsg` implementation and
services only sockets reported ready by `poll`. Each socket still receives
at most 16 kernel messages per turn. Payload, sequence, duplicate, GRO and
overflow validation remain unchanged; about 1 MiB of payload storage is
allocated before timing. The duplicate ancillary parser is removed.

[Release observations](../../benches/udp-load-receive-batch.json) use the unchanged
`58e70fb` daemon, threshold 16, and the single-tag settings above. These
measure the harness, not a daemon optimization.

| Receiver / request Gbit/s each way | Delivered Gbit/s | Missing after drain % | Daemon CPU % | Receiver CPU % |
| --- | ---: | ---: | ---: | ---: |
| Original / 21 | 16.506 / 14.962 | 20.23 / 27.73 | 612.4 / 611.7 | 93.3 / 92.6 |
| Batch only / 21 | 17.208 / 15.395 | 17.24 / 25.95 | 625.1 / 619.8 | 95.9 / 95.6 |
| Batch only / unlimited | 16.813 / 15.305 | 51.30 / 50.50 | 669.4 / 679.5 | 95.9 / 95.7 |
| Ready sockets / 21 | 16.047 / 14.761 | 21.79 / 28.24 | 615.4 / 611.2 | 85.4 / 81.0 |
| Ready sockets / unlimited | 16.085 / 14.745 | 44.55 / 48.89 | 689.9 / 681.9 | 86.2 / 83.5 |
| Final, including poll counter / 21 | 15.985 / 14.679 | 22.36 / 29.16 | 622.1 / 634.6 | 87.9 / 83.2 |

The original paced receivers made 23.46 / 25.04 million receive calls. The
final receivers make 5.63 / 5.53 million receive calls plus 2.52 / 2.86
million readiness polls. The combined count is about two thirds lower.
Batching alone reduced receive calls but kept probing empty sockets and
did not reduce CPU use.

The final paced row has left/right TAP drops 242842 / 128832 SKBs, socket
overflow 2702282 / 1423571 SKBs, inner UDP errors 39892 / 40106, and expired
frames 7 / 1321. All five new observations have zero admission-pressure and
worker-queue drops, invalid/duplicate/out-of-window/wrong-run receiver records,
and outer fragmentation; the JSON retains every row's drop attribution.

The syscall reduction is verified. A transport throughput improvement is not:
goodput remains variable and below target, and receiver CPU still exceeds
80% at these rates. More receiver capacity may be needed for the final gate.
Release tests cover multiple valid messages around an invalid sibling in one
receive call, IPv4/IPv6, GRO, truncation and allocation-free processing.
Clippy and Rust 1.89 checks pass.

## Encapsulated-flow hashing and tagged SRv6 (2026-11-06)

The flow key now looks through one IPv4, IPv6 or Ethernet encapsulation,
retaining the outer identity. It skips supported IPv6 extension headers,
stops at fragments and one inner level, and falls back to the outer key for
truncated inner headers. Encapsulated traffic retains strict pinning. No
allocation, queue growth, deadline change or wire change is involved.

[Seventeen release observations](../../benches/tap-srv6-inner-flow.json) compare the
FIFO-fixed baseline with this change. Both use the revised load receiver,
eight workers, 16 flows per direction unless noted, 60 seconds, a single VLAN,
500-entry TAP queues and a 1452-byte outer UDP ceiling. Every point starts
fresh processes and namespaces; builds and tests do not overlap load.

The new harness mode uses real kernel IPv6-in-IPv6 SRv6 encapsulation with a
one-segment routing header and End.DT6 decapsulation. The tagged frames are
1518 bytes and carry 1388 bytes of UDP payload. SRv6 traffic reaches TAP as
individual frames in these runs, even with 44-segment generator sends.
A low-rate smoke test delivered every frame both ways and reported zero
decapsulation errors. The JSON includes endpoint IPv6 and SRv6 route counters.

| Key / requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| Outer only / 1 | 1.000 / 1.000 | 0.820 / 0.690 | 17.676 / 30.751 | 60.0 / 65.5 |
| Inner flow / 1 | 1.000 / 1.000 | 0.997 / 0.997 | 0.0008 / 0 | 96.1 / 89.7 |
| Outer only / 5 | 4.993 / 4.993 | 1.265 / 1.199 | 74.569 / 75.899 | 115.0 / 122.4 |
| Inner flow / 5 | 4.979 / 4.974 | 4.634 / 4.864 | 6.454 / 1.704 | 429.4 / 393.9 |
| Outer only / 21 | 8.027 / 7.896 | 1.271 / 1.263 | 84.093 / 83.937 | 116.3 / 127.6 |
| Inner flow / 21 | 7.184 / 7.149 | 5.622 / 5.882 | 21.473 / 17.437 | 539.9 / 489.5 |
| Outer only / unlimited | 7.893 / 7.607 | 1.229 / 1.181 | 84.369 / 84.415 | 118.5 / 124.4 |
| Inner flow / unlimited | 7.122 / 7.093 | 5.558 / 5.816 | 21.689 / 17.733 | 529.7 / 486.3 |

The baseline puts each direction on one transmit lane and one receive worker.
At higher rates those receive workers reach 91–99% CPU. The new key spreads
the inner flows and raises the unlimited result by about 4.5–4.9 times.
This verifies the report's encapsulation bottleneck. It does not establish
the 20 Gbit/s gate or the lossy real-path target.

The generators saturate near 8 Gbit/s with the baseline and 7 Gbit/s with the
busier candidate. Thus the 21 Gbit/s request is not a 21 Gbit/s offered load.
Candidate receivers reach about 90% CPU, and its busiest workers reach
94–97%. Receiver CPU includes its two-second drain; daemon CPU covers the
load interval. The unlimited SRv6 result is about 1.1% below its requested-21 result,
with a slightly lower offered rate. Repeated plateau validation remains open.

Drop attribution at the 5 Gbit/s request, left/right:

| Key | TAP TX drops (SKBs) | Socket overflow (SKBs) | Inner UDPv6 receive errors | Expired frames |
| --- | ---: | ---: | ---: | ---: |
| Outer only | 13635728 / 13494796 | 372366 / 340476 | 0 / 0 | 1190 / 2380 |
| Inner flow | 190128 / 255995 | 21644 / 215375 | 8942 / 23935 | 0 / 0 |

At 1 Gbit/s, the baseline's large bursts already overflow TAP and socket
queues despite low average CPU. With one-segment sends, baseline delivery
rises to 0.990 / 0.982 Gbit/s with 0.412 / 1.320% missing. Its sustained
ceiling still stays near 1.3 Gbit/s. The inner-flow one-segment unlimited
control delivers 1.889 / 1.948 Gbit/s, with 0.398 / 0.385% missing and
560.3 / 505.4% daemon CPU. Its generators offer only 1.903 / 1.962 Gbit/s;
smaller sends cost much more CPU. These controls separate burst pressure
from the verified single-lane ceiling.

A single-flow SRv6 unlimited control with the new key delivers only
1.208 / 1.169 Gbit/s at 113.5 / 127.1% daemon CPU. Hashing cannot divide one
flow. Its 84.98 / 84.63% missing and per-frame cost remain deployment gaps.

Ordinary single-tag UDP retains its existing key and reader-local lane
policy. Its new paced control delivers 16.394 / 14.456 Gbit/s, with
20.67 / 30.15% missing at 622.3 / 620.4% CPU. Unlimited load falls to
12.421 / 12.975 Gbit/s, with 67.09 / 65.64% missing at 530.6 / 534.5% CPU.
The latter concentrates load on alternating workers: roughly 78–92% CPU on
the busy halves and 40–51% on the others. This repeats the earlier imbalance
pattern; its exact cause and the remaining overload decline are unresolved.

All seventeen observations have zero admission-pressure and worker-queue
drops, invalid/duplicate/out-of-window/wrong-run receiver records, and outer
fragmentation. The JSON retains every run's drop counters, per-worker CPU
and reordering. The parser tests cover both outer IP versions, inner IP and
tagged Ethernet, SRH, fragments, depth limits, truncation and non-IP fallback.

Default and release suites, Clippy and Rust 1.89 checks pass. All 22 library
kernel tests, the socket/TAP foundation test and both runtime tests pass,
including allocation checks, reconnect, foreign rename and namespace move.

## Whole-super-frame handoff (2026-11-06)

The TAP reader now hands each retained super-frame to its selected transmit
owner once. Expansion happens there, with the same 64-frame/64-KiB turn
budget, original deadline and lane. This removes per-child handoffs and
moves segmentation work off a busy reader. It still copies each child's
payload. Input queues remain bounded to 128 entries; one reservation budget
covers both readers and transmit owners.

[Fourteen release observations](../../benches/tap-super-frame-handoff.json) compare
`7895a64` with this change, using the previous section's load tool, CPU
placement, outer ceiling and 60-second isolation. QinQ uses 1522-byte frames
and strict hashing; single-tag controls use 1518-byte frames and the existing
reader-local policy. Both carry 1472-byte UDP payloads.

| Variant / requested Gbit/s each way | Actual offered Gbit/s | Delivered Gbit/s | Missing after drain % | Daemon CPU % |
| --- | ---: | ---: | ---: | ---: |
| QinQ baseline / 8 | 7.978 / 7.984 | 7.890 / 7.865 | 0.260 / 0.646 | 291.2 / 278.9 |
| QinQ handoff / 8 | 7.980 / 7.972 | 7.934 / 7.866 | 0.239 / 0.989 | 261.9 / 248.5 |
| QinQ baseline / 16 | 15.891 / 15.901 | 9.686 / 9.967 | 38.731 / 36.994 | 363.1 / 358.3 |
| QinQ handoff / 16 | 15.843 / 15.882 | 13.070 / 13.763 | 16.768 / 12.594 | 458.4 / 462.9 |
| QinQ baseline / 21 | 20.914 / 20.907 | 8.368 / 10.202 | 59.835 / 51.020 | 350.2 / 337.8 |
| QinQ handoff / 21 | 20.812 / 20.872 | 13.001 / 14.331 | 37.198 / 30.988 | 469.5 / 496.9 |
| QinQ baseline / unlimited | 51.649 / 49.751 | 9.322 / 10.087 | 81.881 / 79.643 | 364.9 / 346.0 |
| QinQ handoff / unlimited | 46.432 / 44.295 | 12.999 / 14.146 | 71.840 / 67.880 | 464.3 / 488.7 |
| Single-tag baseline / 21 | 20.748 / 20.768 | 16.394 / 14.456 | 20.669 / 30.145 | 622.3 / 620.4 |
| Single-tag handoff / 21 | 20.740 / 20.802 | 15.873 / 14.920 | 23.145 / 27.994 | 624.1 / 628.4 |
| Single-tag baseline / unlimited | 37.905 / 37.923 | 12.421 / 12.975 | 67.089 / 65.642 | 530.6 / 534.5 |
| Single-tag handoff / unlimited | 30.416 / 31.475 | 16.049 / 14.867 | 47.028 / 52.578 | 671.2 / 661.1 |

QinQ repeats deliver 13.218 / 13.396 Gbit/s at the 16 Gbit/s request and
13.546 / 14.000 unlimited, with 459.6 / 458.9% and 471.7 / 488.1% daemon CPU.
Moving expansion verifies a throughput gain for this workload. At 8 Gbit/s,
similar delivery uses about 10% less daemon CPU. At higher rates, more workers
do useful work and total CPU rises. The single-tag unlimited result no longer
collapses relative to its paced point in this sweep. Neither this sweep nor
the two QinQ repeats establish the final five-run gate.

Drop attribution at unlimited load, left/right:

| Variant | TAP TX drops (SKBs) | Socket overflow (SKBs) | Inner UDP receive errors | Expired frames |
| --- | ---: | ---: | ---: | ---: |
| QinQ baseline | 4891638 / 4569473 | 36402 / 9969 | 1155 / 1324 | 0 / 0 |
| QinQ handoff | 3835642 / 3162056 | 783383 / 33313 | 6385 / 17616 | 0 / 0 |
| Single-tag baseline | 2551184 / 2349650 | 2023171 / 966511 | 35759 / 47666 | 14059 / 1348 |
| Single-tag handoff | 1168292 / 1253968 | 1859603 / 1618021 | 65329 / 97988 | 5702 / 14222 |

The additional QinQ unlimited repeat expires 97160 frames on the right.
Pressure has shifted from TAP ingress toward socket delivery; loss remains
far above target. Generator CPU reaches 94–98% in unlimited runs. Receiver
CPU reaches 76–81% for QinQ and 84–88% for single-tag traffic.

QinQ reordering rises from under 0.02% to roughly 9–10% in one direction
under load; the other stays near 0.2%. The repeat confirms this increase.
The targeted handoff test preserves source and frame-ID order, but the
end-to-end cause remains unverified. Single-tag reordering was already high
and remains about 48–52% under unlimited load. These are unresolved gaps,
especially for TCP and QUIC; throughput alone does not close them.

All fourteen observations have zero admission-pressure and worker-queue
drops, invalid/duplicate/out-of-window/wrong-run receiver records, and outer
fragmentation. The JSON includes per-flow counts, per-worker CPU and every
drop counter.

Release/default suites, Clippy, Rust 1.89 and formatting pass. All 23 library
kernel tests and both runtime tests pass. The new handoff regression covers
44 normal segments, 10000 one-byte segments, a following ordinary frame,
bounded expansion, full input/return queues, quiesce and reservation return.

## Wake ordering review and address-request continuation

A source review found no classic empty-queue/rearm race in worker handoffs.
Every successful SPSC push marks the destination for notification, and each
worker writes those eventfds before sleeping. The eventfds use level-triggered
readiness. After consuming a wake, the receiver drains queues before sleeping
again; exhausting a worker-pair queue's 64-item budget requests another turn.
A full outgoing queue can still wait for the existing 1 ms backpressure retry.

The separate external address-request queue holds 1,024 entries, but its drain
previously stopped after 64 without requesting another turn. When one consumed
wake covered more than 64 peer updates, the remainder could wait for another
event or timer. The drain now returns a continuation flag to the worker loop.
A deterministic queue test covers empty, partial, exact-budget, over-budget and
full-capacity batches using only that initial wake. This is a separate correctness
fix; it does not explain the single-peer throughput or migration observations.

Validation: 347 all-feature and 338 default-feature ordinary release tests,
Clippy and formatting pass. All 73 library kernel checks and three runtime
tests pass on Linux 6.8. The separate intermittent Linux 7 migration failure
remains under investigation; this change does not claim to fix it.

## Bridged feedback-fix follow-up (November 8)

A separate release-build control/fixes/control run used four workers and lanes,
QinQ bridges, 1,522-byte frames, 4.5 ms routed delay and 0.1% independent outer
datagram loss. UDP used four flows, individual source frames and source bridge
checksum/segmentation offloads disabled; TCP used one stream with normal
offloads. Each load lasted 20 seconds, followed by two seconds to drain. UDP
rates are aggregate per direction. CPU is daemon CPU percent (100% is one core);
TCP CPU includes the drain interval. These are single observations, not confidence
intervals. Raw counters and observations are in
[the bridged results](../../benches/tap-feedback-bridge.json).

| Build | Load | Delivered Gbit/s L→R / R→L | UDP missing % / TCP retransmissions L→R / R→L | CPU % L / R |
| --- | --- | --- | --- | --- |
| Production before | UDP 1 Gbit/s | 0.240 / 0.600 | 73.66 / 34.02 | 235.0 / 239.3 |
| Production before | UDP unlimited | 0.183 / 0.206 | 92.52 / 91.15 | 274.2 / 370.5 |
| Both fixes | UDP 1 Gbit/s | 0.171 / 0.712 | 81.20 / 21.94 | 237.6 / 230.6 |
| Both fixes | UDP unlimited | 0.216 / 0.214 | 91.27 / 90.93 | 272.8 / 368.0 |
| Production after | UDP 1 Gbit/s | 0.178 / 0.490 | 80.48 / 45.58 | 234.6 / 238.9 |
| Production after | UDP unlimited | 0.062 / 0.113 | 97.46 / 95.39 | 281.7 / 365.4 |
| Production before | TCP unlimited | 0.115 / 0.354 | 343 / 523 | 67.1 / 79.9 |
| Both fixes | TCP unlimited | 0.318 / 0.338 | 645 / 227 | 86.0 / 97.1 |
| Production after | TCP unlimited | 0.284 / 0.316 | 201 / 298 | 80.5 / 91.8 |

Overload collapse remains: with both fixes, reverse UDP goodput fell from 0.712
to 0.214 Gbit/s as offered load increased. The corrected ACK and Startup
semantics do not establish a general performance improvement. The controls also
vary substantially. The 20 Gbit/s local and 5 Gbit/s access-line targets remain
unmet; this isolated test does not measure the real access line.

For the combined-fix UDP points, counter deltas below are left/right endpoint
counts. Admission attempts, queue entries, frames and socket datagrams are
different units and must not be added into one loss estimate.

| Load | Admission pressure | Queue drops | ACK buffer drops | Unsent frame expiry | Socket overflow | TAP TX drops |
| --- | --- | --- | --- | --- | --- | --- |
| 1 Gbit/s | 133 / 912 | 1494 / 1806 | 1369 / 1793 | 1256739 / 337416 | 967 / 460 | 0 / 0 |
| Unlimited | 2839 / 2608 | 1521322 / 655946 | 2838 / 1812 | 2344565 / 3008068 | 1356 / 138 | 873 / 127 |

Further profiling must distinguish sender scheduling and recovery work, ACK queue
pressure, and ordinary-frame bridge/TAP overhead. These remain hypotheses about
the residual collapse, not established explanations.
