# UnQuic design

UnQuic is a Linux user-space transport that carries Ethernet frames over
IPv6 UDP. It never fragments an outer packet, repairs lost pieces of a
frame, and paces its sending with BBRv3. It does not encrypt.

This file is the specification: the requirements, the wire format, and the
rules the implementation follows. Section numbers are stable, because the
code cites them. [design-log.md](archive/design-log.md) keeps the full text as it
stood on December 3, with every dated amendment, the measurements behind
each choice and the implementation rules too detailed for this file.
[implementation-notes.md](archive/implementation-notes.md) describes the code.

Linux is the platform, whatever the distribution or init system. The
minimum kernel is 5.0. Every newer kernel facility is detected at run time
and has a fallback.

The project is pure Rust, built for `*-unknown-linux-musl` targets. The
library depends on `libc` alone, and the transport, the congestion
controller and the UUID type are written in-tree. Three Cargo features add
crates: `dns` resolves hostnames, `uuid-compat` converts to the `uuid`
crate, and `bin` builds the daemon. The library reads no ordinary files or
environment variables and writes no diagnostics. It may open kernel
interfaces such as `/dev/net/tun` and sockets, and the `dns` layer may read
`/etc/resolv.conf` when the system resolver is selected. The daemon handles
configuration files and the command line. Nothing depends on systemd,
D-Bus, GNU user space or desktop conventions.

# 1 Deployment and motivation

The tunnel this project replaces uses the kernel's L2TPv3 with IPv6
fragmentation to carry frames larger than the underlay allows. On a lossy
path that is a poor fit: losing one fragment loses the whole frame. UnQuic
splits frames itself into pieces that it can repair one at a time, packs
them into datagrams, and applies congestion control.

The target network is NTT NGN. It is a test environment for performance,
and the transport works on any IPv6 path. The operator observed these
properties, which the provider does not guarantee:

| Property | Value |
| --- | --- |
| Access | Shared 10G-EPON |
| Underlay | IPv6 only, UDP |
| IP MTU | 1500 bytes. Other paths are probed from 1280 to 9000 |
| Round trip | About 4.5–7.5 ms |
| Idle jitter | Under about 1.5 ms |
| Loss | Nonzero |
| Direct throughput | About 5 Gbit/s |
| Host | Two to four cores at modest clock rates |

# 2 Requirements

## 2.1 Transport and addressing

| ID | Requirement |
| --- | --- |
| R01 | Expose Linux TAP interfaces. Support an inner MTU from 1500 to 9000 with up to two VLAN tags, 9022 frame bytes, without outer fragmentation |
| R02 | Send UDP over IPv6 only. Every outer packet fits the path MTU and has no Fragment header |
| R03 | Identify a peer by a hostname or IPv6 literal and a fixed UDP receive port |
| R04 | Each endpoint has a fixed port used only for receiving. The daemon never sends from it |
| R05 | Keep several source ports per destination, chosen at run time. All traffic leaves through them toward the peer's fixed port |
| R06 | Support binding sockets to an interface or VRF, the same for receive and transmit |

## 2.2 Session and Ethernet behavior

| ID | Requirement |
| --- | --- |
| R07 | Identify a session by a 128-bit UUID cookie, independent of any UDP five-tuple |
| R08 | Use no encryption. The cookie is the only admission check |
| R09 | A TAP can join a Linux bridge or Open vSwitch and carry VLAN or macvlan interfaces |
| R10 | Carry any Ethernet traffic: many MAC addresses, unicast, broadcast, multicast, tagged and non-IP frames |

## 2.3 Performance and congestion

| ID | Requirement |
| --- | --- |
| R11 | Deliver at least 5 Gbit/s over the access line of section 1 on a host of two to four cores, and at least 20 Gbit/s each way at once between two daemons in local containers at inner MTU 1500 |
| R12 | Outperform comparable tunnels under equal conditions. Section 16 fixes the margin |
| R13 | Respond to congestion and tolerate some loss without collapse. Several ports must not multiply the congestion budget |
| R14 | Suit a small CPU budget: batching, offloads, bounded memory |
| R15 | Validate bridged, OVS, VLAN and multiple-MAC workloads, since TCP from the host alone proves too little |

# 3 Scope and terminology

One TAP is one point-to-point Ethernet session between two daemons. A
daemon can serve many sessions and peers. Linux bridge or OVS joins
sessions together, which keeps switching out of the transport.

| Term | Meaning |
| --- | --- |
| Daemon | The process |
| Peer | A configured remote endpoint |
| Session | The Ethernet service that a cookie identifies |
| Transmit lane | One UDP socket with a source port of its own, and its packet accounting |
| Path group | The lanes believed to share a bottleneck |
| Inner frame | The Ethernet frame the TAP presents, without FCS or TAP metadata |
| Outer datagram | One UDP datagram on the wire |
| Record | An item inside a datagram that parses by itself |
| Frame piece | A DATA record holding a byte range of one inner frame |

The first version excludes encryption, NAT traversal, Ethernet switching,
compression, a byte-stream interface and kernel bypass. The transport
borrows packet acknowledgement, loss detection and pacing from QUIC. It is
not wire-compatible with QUIC and has no streams.

The largest inner frame is 9022 bytes: MTU 9000, a 14-byte Ethernet header
and two VLAN tags. Buffers and reassembly slots are sized from it.

The library owns its worker threads. It offers a blocking `run` that takes
a parsed configuration, and a control handle for counters, carrier and peer
addresses. The daemon is a thin wrapper.

# 4 Socket and peer model

Each endpoint receives on its fixed port. For each destination it keeps a
pool of transmit sockets whose source ports stay the same while they live.

| Traffic | From | To |
| --- | --- | --- |
| A sends data | A's port i | B's fixed port |
| B acknowledges | B's port j | A's fixed port |

An ACK names the lane it acknowledges, so its own source port means
nothing. Nothing is ever sent to the source port of a received packet. A
firewall must therefore admit traffic to the fixed port explicitly: the
return traffic is not the reverse five-tuple of anything sent.

The fixed port is served by several sockets in a `SO_REUSEPORT` group, one
per worker. The distinct source ports give the receiving card distinct
flows to spread over its queues [S3, S4]. Sockets bind to the configured
interface or VRF with `SO_BINDTODEVICE` [S5].

Hostnames are resolved outside the packet workers and refreshed in the
background. A failed lookup keeps the working address. A changed address
needs a new handshake before it carries data (section 5.3).

# 5 Session cookie and lifecycle

Every datagram carries the session's 16-byte cookie. The receiver rejects
an unknown cookie before it allocates anything or replies. `unquic
gen-uuid` produces a UUIDv4 from `getrandom(2)`; the operator provisions it
on both hosts, and the daemon never generates or replaces one [S6].

The cookie is a bearer value. Anyone who reads it can forge data and
feedback. The handshake below stops a host from adopting stale state by
accident, and adds no security [S7].

## 5.1 Connection identity and roles

Neither endpoint configures a role. Either may send HELLO. When two HELLOs
cross, the lower tag, compared as an unsigned 128-bit integer, stays the
initiator. The other endpoint drops its attempt and answers as responder
with a fresh tag. Equal tags restart with a fresh one.

Each side picks a random nonzero 128-bit receive tag: I for the initiator,
R for the responder. Packets to the responder carry R, and packets to the
initiator carry I, so a reflected packet fails. A connection is the
confirmed pair (I, R) under the cookie. Tags come from `getrandom(2)`, are
never derived from a clock and are never stored. A replacement connection
reuses neither tag.

The receiver admits a packet by cookie, wire validity and protocol state,
whatever its source address or port. Data and feedback must carry the
current receive tag and can never establish a connection.

All durations use monotonic time. No wall-clock value goes on the wire.

## 5.2 Four-message handshake (wire version 1)

A handshake datagram holds exactly one handshake record, with a zero
receive tag, lane zero and packet number zero.

1. An endpoint picks I and sends HELLO(I, parameters).
2. The responder records a pending candidate, picks R and sends
   CHALLENGE(I, R, parameters). An active connection stays in place.
3. The initiator accepts a CHALLENGE for its pending I only, and sends
   CONFIRM(I, R).
4. The responder accepts a CONFIRM for its exact pending pair only,
   installs the connection and sends READY(I, R). The initiator installs on
   READY.

The parameters are the fixed receive port (2 bytes), the largest inner
frame (2), mandatory features (4) and optional features (4). Version 1 has
no mandatory features, and a peer rejects mandatory bits it does not know.
It ignores optional bits it does not know. The frame ceiling is the smaller
of the two advertised sizes, between 1514 and 9022. The advertised port
must match the configuration.

A session has at most one active connection and one pending handshake. A
pending attempt lasts 10 seconds. The initiator repeats HELLO, then
CONFIRM, once a second. A session sends at most four handshake datagrams a
second.

Duplicates are harmless. A repeated CONFIRM for the active pair gets READY
again and resets nothing. A repeated HELLO gets the same CHALLENGE. After a
restart, lost candidate state is never rebuilt from CONFIRM or READY: the
peer must begin again with HELLO, so replayed old messages cannot install a
connection.

Installing a connection discards the old one's packet, frame and lane state
through a barrier that every worker passes. Events queued before the
barrier carry the old tags and are dropped. Outstanding transmissions of
the old connection are counted lost once, so a replacement creates no free
congestion credit.

## 5.3 Liveness, path changes, and lanes

A session is configured, establishing, active, degraded or inactive. A
confirmed connection is active and raises the TAP's carrier. An idle
connection sends a PROBE each second in each direction. After 3 seconds
without fresh feedback it is degraded, and either side may start a
replacement handshake. After 30 seconds it is inactive: carrier falls, the
connection is discarded and both sides keep trying.

When a peer's address changes, the daemon holds the new address as a
candidate and uses it for data only after a handshake completes on it. It
never learns a destination from a received packet.

Lane IDs are 16-bit and nonzero, allocated upward and never reused within a
connection. A direction has at most 64 active lanes. A receive lane is
identified by cookie, receive tag and lane ID, whatever tuple its packets
arrive from.

A retired lane stops sending, and its frames are abandoned: an old frame is
never repaired on another lane. LANE_RETIRE tells the receiver, which drops
the lane's state and rejects later packets for it.

# 6 Packet and record format

This is wire version 1. All integers are big-endian and encoded field by
field. A datagram with an unknown version, a nonzero reserved bit, an
unknown record type or a bad length is rejected whole, before it changes
any state.

| Field | Bytes | Value |
| --- | ---: | --- |
| Magic | 2 | `0x5551`, ASCII `UQ` |
| Version | 1 | 1 |
| Flags | 1 | 0 |
| Session cookie | 16 | |
| Receive tag | 16 | The destination's tag. Zero in a handshake |
| Transmit lane ID | 2 | Zero in a handshake |
| Record area length | 2 | Bytes after this header |
| Packet number | 8 | Counts transmissions on the lane. Zero in a handshake |
| Total | 48 | |

The record area fills the rest of the UDP payload and holds 1 to 64
records. Each record begins with its type (1 byte), flags (1) and length
including this prefix (2).

| Type | Name | Body |
| --- | --- | --- |
| 0 | PADDING | Zero bytes of any length |
| 1 | DATA | Frame ID (8), frame length (4), offset (4), piece bytes |
| 2 | ACK | Lane (2), range count (1), zero (1), delay in µs (4), then pairs of first and last packet number (8 each) |
| 3 | HELLO | I (16), parameters (12) |
| 4 | CHALLENGE | I (16), R (16), parameters (12) |
| 5 | PROBE | Empty |
| 6 | PROBE_REPLY | Lane (2), zero (2), packet number (8), received payload length (2), zero (2) |
| 7 | FRAME_ABANDON | Lane (2), origin (1), reason (1), frame ID (8) |
| 8 | CONFIRM | I (16), R (16) |
| 9 | READY | I (16), R (16) |
| 10 | LANE_RETIRE | Lane (2), zero (2) |

A frame ID is the lane ID in the high 16 bits and a sequence in the low
48. The sequence starts at 1 and never wraps or resets within a connection.
A frame is 14 bytes to the negotiated ceiling. Where pieces overlap, the
receiver keeps the bytes that arrived first. A repair keeps the frame ID
and offsets of the bytes it resends.

Every transmission on a lane takes a new packet number, starting at 1.
Repairs and retries take new numbers too.

An ACK holds 1 to 32 ranges, descending and disjoint. Its delay is the time
the receiver held the highest packet, at most 1000 µs. An ACK that names a
packet never sent is rejected. DATA, PROBE, FRAME_ABANDON and LANE_RETIRE
elicit an ACK. The receiver acknowledges after 48 such packets on a lane or
after 1 ms, and at once when it sees a gap. ACKs for several lanes can
share a datagram and may travel on any lane.

A PROBE_REPLY echoes a probe's lane, number and received size. It proves
liveness and size, and a path-MTU probe is a PROBE with PADDING. Packet
accounting still goes through ACK.

FRAME_ABANDON says that the sender stopped sending a frame (origin 0) or
that the receiver discarded it (origin 1). The reasons are deadline (1),
resource limit (2), lane retirement (3) and TAP failure (4). It is
advisory: each side frees its buffers at its own deadline whether or not
the record arrives. After an origin-0 abandonment, late pieces cannot
recreate the frame.

Three optional features change DATA. Each applies only when both peers
advertise its bit, so a peer without it interoperates.

| Bit | Feature | DATA flag | Effect |
| --- | --- | --- | --- |
| 0 | `OFFLOAD_FRAMES` | 1 | The frame is a 10-byte descriptor followed by a run of whole segments from one TCP or UDP super-frame, at most 18,044 bytes. The descriptor is a virtio-net header with big-endian fields: checksum flags, segmentation type, header length, segment size, checksum start and offset. The receiver writes the run to its TAP in one call, or segments it in software |
| 1 | `PARTIAL_CHECKSUMS` | 2 | An ordinary frame whose TCP or UDP checksum holds only the pseudo-header sum. The receiving kernel completes it. A sender sets it only on frames it cut from a super-frame |
| 2 | `STRIPED_FLOWS` | 4 | The frame begins with an 8-byte tag: a 16-bit stripe number and a 48-bit sequence. Section 13.1 describes striping |

Every piece of a frame carries the same flags. Flags 1 and 2 never combine,
because the descriptor already says whether the checksum is partial. Flag 4
combines with either. Repair, abandonment and lifetime treat descriptors
and tags as frame bytes.

On a 1500-byte path the UDP payload is 1452 bytes, and one DATA record
holds 1384 frame bytes. A 1514-byte frame becomes pieces of 1384 and 130
bytes. On the 1280-byte minimum the piece ceiling is 1164.

# 7 Packing and segmentation

The transport splits inner frames itself. Every transmit socket sets
`IPV6_DONTFRAG`, so the kernel never fragments.

Each lane discovers its own path MTU as RFC 8899 describes [S8]. It starts
at the IPv6 minimum, 1280 bytes, and sends padded probes of larger sizes up
to 9000 bytes or the configured ceiling. Only a PROBE_REPLY for a padded
probe confirms a size. `EMSGSIZE`, a validated Packet Too Big message, and
full datagrams that vanish while small ones arrive all lower the size. A
path that fails even the minimum blocks DATA on its lane until a probe
succeeds; new frames move to the next data lane meanwhile and return
afterwards. Discovery thus serves as the liveness check for each lane.

A datagram may hold several records, such as the tail of one frame and the
head of the next. Each record carries enough to place its bytes without any
other datagram. A worker packs what it already has and flushes when its
queue empties. It never waits to fill a datagram unless `tx_hold_us` says
so.

A UDP GSO send is a sequence of complete payloads, each with its own
header. A batch of fresh data ends on a frame boundary.

# 8 Loss recovery and ordering

The sender keeps each frame's bytes until they are acknowledged, abandoned
or expired, and resends only the missing ranges. Any byte is repaired at
most twice. Delivery of a frame is best effort, and no frame waits for
another [S1].

## 8.1 Acceptance, delivery, and pressure

The receiver validates a whole datagram before it keeps any of it, and
acknowledges a packet only once all its DATA bytes are stored. When it has
no slot for a new frame, it drains completed frames to the TAP and tries
the datagram once more, then drops what did not fit without acknowledging
it. It never evicts an accepted frame to admit a new one.

Pieces of a frame that was already delivered, abandoned or expired are
discarded. An ACK means the transport accepted a packet. It does not
promise that the frame reached the TAP.

A complete frame enters the TAP write queue once. `EAGAIN` keeps it queued
until the TAP is writable or the frame expires. Any other failure discards
it.

## 8.2 Bounded duplicate history

Each receive lane keeps a window of 65,536 packet numbers and one of 65,536
frame sequences. A number below a window's floor is old for the rest of the
connection, so neither a timer nor a reused slot can make an old packet
new, and no frame reaches the TAP twice.

Every store has a fixed size, set at startup:

| Limit | Value |
| --- | --- |
| Receive frames per session, incomplete and queued | 8192 |
| Retained transmit frames per session | 8192, 16,384 or 32,768, as `memory_limit` allows |
| Payload storage per session and direction | 64 MiB |
| Active lanes per direction | 64 |
| Sent-packet history per lane | 65,536 entries |
| Total transport memory | `memory_limit`, 256 MiB by default |

The daemon checks these against `memory_limit` before it creates a TAP and
refuses a configuration that does not fit. A full sent-packet history
pushes back on new data and never forgets an unresolved packet. A PTO probe
always fits. Feedback work per worker turn is bounded as well.
design-log.md gives the accounting rules.

## 8.3 Timers and initial ordering policy

RTT estimation, loss detection and probe timeouts follow RFC 9002 sections
5 and 6 [S9], with an initial RTT of 333 ms, a maximum ACK delay of 1 ms, a
packet threshold of 3 and a time threshold of 9/8. Thresholds apply within
one lane.

A frame's sender deadline is its TAP read time plus four smoothed round
trips, kept between 20 and 100 ms. The receiver's deadline is 100 ms after
the frame's first piece. Repairs extend neither. A completed frame goes to
the TAP at once, without a reorder queue.

A probe timeout sends at most two probes per path group, with a backoff
capped at one second. After three timeouts without feedback the remaining
packets are counted lost once, and only probes continue.

### Choosing a lane

Each inner flow stays on one lane, so its frames keep their order. The flow
key is the addresses, protocol and ports of an IP packet, with one level of
IP-in-IP or Ethernet-in-IP looked into. For other traffic it is the MAC
addresses, VLAN tags and EtherType. The key is local and never sent.

- Balanced lanes (`balance_flows`). A flow's first frame takes the
  session's next lane in turn, and the flow keeps it while it sends. A
  shared table of 16,384 flows holds the choice. A flow may change lanes
  only after a second of silence, which is longer than any frame lives, so
  a move cannot reorder.
- Control lane (`control_lane`). With more than one lane, lane 0 carries
  only ACKs and control. Otherwise lost data could fill lane 0's packet
  history and leave ACKs waiting for numbers.
- Lane folding (`fold_lanes`). A session with two or more data lanes uses
  only as many as its load needs. It opens the next lane when an open
  lane's worker is busy 0.7 of its time or a lane falls behind, and closes
  lanes after five quiet seconds. Opening or closing one lane moves that
  lane's flows only, and each end folds its own sending without telling
  the peer.
- A frame and its repairs stay on the lane first chosen.
- Unfragmented UDP with at most one VLAN tag, in a session with a TAP
  queue on every worker, may use a lane that the reading worker owns. This
  saves a handoff between workers.

eBPF is excluded, because a production host may refuse to load programs.

# 9 Congestion control and pacing

The controller is BBRv3 as draft-ietf-ccwg-bbr-07 specifies it [S11],
written in-tree. It departs from the draft in three places, each on a
measurement:

| Setting | Departure |
| --- | --- |
| `tolerate_random_loss` | Outside bandwidth probing, a loss round cuts the short-term bounds only when it lost more than `loss_threshold_permille` (2% by default) or when its smallest RTT sample shows a queue: more than max(`min_rtt` / 8, 250 µs) above `min_rtt`. Random loss on an empty path then costs no rate, and a competing TCP flow keeps its share |
| Window floor | Every window is sized from the larger of `min_rtt` and the receiver's 1 ms ACK delay, since on a path shorter than a millisecond the feedback loop is longer than the path |
| `probe_rtt_ack_delay` | ProbeRTT's window spans `min_rtt` plus that 1 ms |

One controller serves each sending direction of a path group, for every
session and lane in it, so adding peers or lanes does not multiply the
budget. By default a group is the peers of endpoints that share a listen
address, scope and device. A `path_group` name joins peers across
endpoints.

Every successful transmission is charged its outer IP bytes. The initial
window is ten datagrams.

Workers send without asking the controller's owner for each batch:

- After each pass over feedback, the owner publishes the group's pacing
  rate, window, send quantum and delivery snapshot. Workers read them
  without a lock.
- In-flight bytes are one atomic counter per group. Just before a send, a
  worker adds its bytes if the sum stays within the window, and claims
  pacing credit from the group's shared next-send time: at most one quantum
  and 64 datagrams a claim. After the send it gives back what was not sent.
- Each transmission records the delivery snapshot it read and its time
  before the system call.
- The lane's owner applies ACKs and losses to its own history and sends the
  controller one bounded report per ACK. A full report ring stops that
  worker's sends. Accounting is never dropped.

An application-limited period is marked as the draft requires, from a
per-group mask of workers that hold unsent data.

Pacing runs in user space on monotonic deadlines and `timerfd`. It needs no
`fq` qdisc.

ACKs and probe replies need no window credit, or feedback could deadlock.
They share a ceiling per path group of 4 MiB/s plus one thirty-second of
the bytes received, with a burst of sixteen datagrams.

The outer packet carries no ECN mark and DSCP zero. Inner fields pass
unchanged.

# 10 Linux dataplane

Workers are pinned threads over `std` and `libc`. Each waits in
`epoll_wait()` on its sockets, TAP queues, an `eventfd` and a `timerfd`.
There is no async runtime: the load is a few busy sockets, and the batched
calls it needs (`recvmmsg`, `sendmmsg`, UDP GSO and GRO) sit below what
such runtimes offer [S12, S18].

Hot paths take no locks and allocate nothing. One worker owns each piece of
protocol state, and workers exchange work through bounded queues. Protocol
transitions take the time as an argument and make no system calls.

A worker owns each transmit lane's packet state and each receive lane's
reassembly. A lane's transmit owner is `(lane − 1) mod n`. Its receive
owner is `(cookie_low32 + lane − 1 + r) mod n`, where `r` is the session's
rotation (section 13.1). A classic BPF program on the reuseport group
steers each lane to its owner. Where the kernel refuses the program,
ordinary hashing applies and a worker forwards a datagram that reached the
wrong owner.

Each ordered pair of workers shares one bounded single-producer queue of
1024 entries, with an `eventfd` to wake the consumer. A full data queue
drops the datagram unacknowledged. Commits, retirements and congestion
reports are retried and never dropped. Every queued event names its
connection and is discarded after a commit barrier.

TAPs are created with `IFF_TAP`, `IFF_NO_PI`, `IFF_VNET_HDR` and several
queues [S2]. On the read side the worker accepts TCP and UDP super-frames
and partial checksums, and cuts them into frames or offload frames. It
reads up to 64 frames a turn through a private io_uring where the kernel
has one. On the write side it combines consecutive frames of one flow into
a single TSO or USO write when their headers allow it, and falls back to
plain writes when the TAP refuses.

A received GRO buffer is split into its datagrams, and each is validated
alone.

# 11 Ethernet device behavior

The transport preserves MAC addresses, EtherType or length, payload, VLAN
tags and frame boundaries. It supports 802.1Q and 802.1ad tags, stacked,
with their priority bits, and LLC traffic such as IS-IS. Tagged frames are
the usual workload and a primary test case [S14].

Linux bridge or OVS owns forwarding policy. The daemon has no forwarding
table, STP or VLAN policy [S15, S16].

| Attachment | Example |
| --- | --- |
| Linux bridge | `ip link set tap0 master br0` |
| OVS system port | `ovs-vsctl add-port ovs0 tap0 -- set Interface tap0 type=system` |
| VLAN | `ip link add link tap0 name tap0.100 type vlan id 100` |
| Macvlan | `ip link add link tap0 name mv0 type macvlan mode bridge` |

### MAC address

A session may configure a unicast, nonzero MAC. Otherwise the daemon
hashes `<hostname>\0<interface name>` with SHA-256 and maps the first three
digest bytes `h` to `60:a4:34:4x:xx:xx`, where the low nibble of the fourth
byte is `h[0] & 0x0f` and the last two bytes are `h[1]` and `h[2]`. The
range is Menhera's. The 20-bit suffix can collide, and an explicit MAC
settles a collision.

The daemon sets the MTU and the MAC and never brings the interface up. The
administrator or a network manager owns its state, addresses and bridge
membership. The transport controls carrier.

### Lifetime and identity

A TAP stays for the daemon's lifetime and beyond. Peer failure, socket
errors, reconnects, reloads and restarts never delete or recreate it. Only
an explicit instruction removes it.

The configured name is the name the device is created with. If someone
renames the device or moves it to another network namespace, the daemon
keeps using its open queues and never renames it back, moves it back or
creates a replacement under the old name.

### Restart handover, version 1

TAP queues survive a restart of the daemon, so the device keeps its index,
MAC, bridge membership and upper devices. Transport state does not survive,
and every session reconnects.

- TAPs are persistent (`TUNSETPERSIST`), so closing every descriptor never
  removes one.
- `unquic restart <pid-file>`, SIGUSR2 or SIGHUP starts a handover.
- The daemon first runs the new executable with `adopt-version`, which must
  print `unquic-adopt 1`, and with `check-config` on the configuration
  file. Each must succeed within three seconds, or the running daemon
  continues unchanged.
- Workers stop and UDP sockets close. The daemon then execs itself with the
  queues as descriptors 3 onward, announced through `LISTEN_PID`,
  `LISTEN_FDS` and `LISTEN_FDNAMES`. Each name is
  `tap.<queue>.<queue count>.<session name in hex>`. If the exec fails, the
  daemon restarts its workers on the same queues.
- The new process adopts the queues of each session whose name and queue
  count are unchanged, closes the others and creates what is new. A session
  removed from the file keeps its device until an explicit removal.

### No panics

Production code does not panic: no unchecked indexing or arithmetic, no
`unwrap` and no `expect`. Aborting on panic and catching an unwind are not
substitutes.

# 12 Configuration and operations

The configuration separates daemon-wide limits, receive endpoints, peers
and sessions. The file is TOML, parsed in the daemon. The library takes
parsed values. [config-model.md](config-model.md) describes every field.

```toml
[[endpoints]]
name = "default"
listen_address = "::"
listen_port = 40000
bind_device = "vrf-ngn"

[[peers]]
name = "peer-a"
endpoint = "default"
host = "peer-a.example.net"
peer_port = 40000
tx_lanes = 4

[[sessions]]
name = "ngn-a"
peer = "peer-a"
cookie = "<uuid-v4>"
tap_name = "tap-ngn-a" # optional; defaults to the session name
inner_mtu = 2400
# mac = "02:00:00:00:00:01" # optional; omit to derive from hostname and TAP name
```

The core works on raw IPv6 addresses. The `dns` layer uses `iphost` 0.4.4
to resolve hostnames in a helper thread, and a peer may start without an
address. The resolver mode is configurable, and the modes that bypass the
system resolver never fall back to it.

The daemon keeps counters for every session, peer and lane: delivered
bytes, outer bytes, repairs, duplicates, expired frames, queue drops, RTT,
pacing rate, bytes in flight and path MTU. On SIGUSR1 it prints them with
the facts about the host that explain a result: kernel, CPUs, socket-buffer
ceilings, and each underlay device's driver, MTU, queues and offloads.
`unquic status <pid-file>` requests and prints the same report. Cookies
never appear in output.

A reload is a restart through the handover of section 11. A session that
did not change keeps its TAP and reconnects.

The daemon needs `CAP_NET_ADMIN`, `CAP_NET_RAW` and `CAP_NET_BIND_SERVICE`
and nothing else of root. It runs without a service manager. Under systemd
it speaks the notification protocol itself over `NOTIFY_SOCKET`, without
linking a systemd library, and stores every TAP queue in the manager's
descriptor store, so the queues stay attached across a crash.

## 12.1 Startup readiness and optional systemd unit

The daemon is ready when every configured TAP exists, created or adopted.
Readiness waits for nothing else: neither DNS, nor a route, nor a binding
device, nor a peer.

`unquic start` forks twice. The original parent waits and exits 0 once the
TAPs exist and the PID file is written, or reports failure. Any init system
can wait for that exit.

The unit that `unquic systemd-unit` prints, and that the packages ship,
has `Before=network.target` in `[Unit]` and `RequiredBy=network.target` in
`[Install]`. Its `[Service]` section has `Type=forking`, `PIDFile=`,
`ExecReload=`, `TimeoutStartSec=infinity`, `Restart=on-failure`,
`NotifyAccess=all`, `FileDescriptorStoreMax=4096`, the three capabilities
in `CapabilityBoundingSet=` and `NoNewPrivileges=yes`. Enabling it makes
`network.target` wait for the TAPs. The unit must not be ordered after
`network.target`, `network-online.target` or a wait-online service, because
connectivity may depend on those TAPs.

# 13 Performance budget

The headline figure is delivered inner bytes per second. Outer bytes and
repair bytes are reported beside it.

| Inner MTU | Frames per second at 5 Gbit/s | Outer packets per second at two a frame |
| --- | ---: | ---: |
| 1500 | 416,667 | 833,333 |
| 2400 | 260,417 | 520,833 |

With packing at an average of 1350 inner bytes a packet, 5 Gbit/s is about
463,000 packets a second. Two 2 GHz cores then have about 8,640 cycles for
each packet, kernel and user space together. At a round trip of 4.5–7.5 ms
the bandwidth-delay product is 2.8–4.7 MB a direction.

## 13.1 Top-down budget for 20 Gbit/s on a low-power box

A box with four cores at 2.0–2.9 GHz supplies 7.2–10.4 billion cycles a
second after a tenth is kept for the kernel's housekeeping. At 20 Gbit/s
each way of 1514-byte frames it handles 3.3 million frame events a second,
which leaves 2,200–3,150 cycles for each. The implementation measured
4,180–4,270 on November 19, about half of it in four system calls: UDP
send and receive, TAP read and write. That half is the kernel's and falls
only with cards that segment and coalesce UDP. design-log.md has the
budget row by row and the history of each attempt to cut it.

Four mechanisms came out of this budget:

- Offload frames and partial checksums (section 6) pay the work of a frame
  once for a run of segments and stop both daemons summing payloads.
- Receive-lane rotation (`rotate_lanes`). When one worker makes nine tenths
  of a session's TAP reads, worker 0 changes the session's rotation `r` so
  that this worker receives the peer's control lane and no data lane. The
  lanes move between workers with their state, and a lane has one owner at
  a time, so order holds. It acts only on a session with a TAP queue on
  every worker whose endpoint serves no other session.
- A reader that transmits nothing. A TAP reader puts no new flow on a lane
  it transmits itself while at least six other data lanes remain.
- Single-flow striping (`stripe_flows`, off by default). A flow that one
  worker cannot carry is spread over the session's data lanes. Each frame
  carries a stripe tag, and one worker per stripe writes the frames in
  sequence from a window of 256, skipping a gap after 5 ms or once every
  lane has passed it. Across a real path a fifth to a half of a striped
  flow's frames still arrived out of sequence, so it stays an option.

Three plans were measured and dropped: a compact record for each packet, a
single cache line for each frame, and receiving without the reassembly
copy. None lowered CPU per delivered bit.

# 14 Validation and acceptance

The functional tests need a kernel at or above the minimum, `/dev/net/tun`
and `CAP_NET_ADMIN` in a network namespace of their own. They create and
remove everything they use.

## 14.1 Functional gates

| ID | Gate |
| --- | --- |
| V01 | Transport invariants, captured outside the sender's offloads: IPv6 UDP only, sizes within the limit, no Fragment header, every destination a fixed port, nothing sent from a fixed port |
| V02 | Session correctness: unknown cookies, malformed records, bad ACK ranges, duplicates, reordering, late originals after repairs, and no frame delivered twice |
| V03 | Lifecycle: establishment, delayed old packets, lane replacement, lost feedback, peer reboot, address changes, TAP reattachment and readiness |
| V04 | Ethernet composition: bridge, OVS, VLAN and QinQ, macvlan, many MACs, multicast, broadcast and non-IP traffic |
| V05 | Binding and offloads: interface and VRF binding, a smaller path MTU, software fallbacks, GSO and GRO boundaries, partial checksums |
| V06 | Resource behavior: reassembly limits, loss bursts, history limits, backpressure and receiver overload, with bounded memory |

Regression tests replay the handshake with every message lost, duplicated
or replayed, and with both ends starting at once. They deliver an
abandonment before its frame, fill every queue, route feedback between
workers across a commit, and feed the controller duplicate, lost and
reordered ACKs. Fixed vectors pin the wire encodings
(`tests/vectors/wire-v1`), the handshake's transitions
(`tests/vectors/handshake-v1`) and the controller (`tests/vectors/bbr-07`).

## 14.2 Performance comparisons

Compare with the direct underlay and with the kernel's L2TPv3 over the same
endpoints, cores, inner MTU, offered load and path. Leave a competitor's
normal acceleration on.

A result reports goodput for each direction, total CPU including softirq,
latency at p50 and p99, frames lost or expired, repair overhead, memory and
queue drops. Loss is injected where it acts on wire packets and not on
whole offload aggregates.

The pass criteria were frozen on November 27, and section 16 gives the
profiles. Nonzero loss means 1% independent loss on a controlled link, and
on a real path whatever that path loses. Latency has no threshold: a frame
that would wait past its deadline is dropped.

# 15 Implementation stages

| Stage | Contents | State |
| --- | --- | --- |
| 1 | Sockets, TAP ownership, cookie lookup, counters | Complete |
| 2 | Frame records, packing, reassembly, UDP and TAP offloads | Complete |
| 3 | Selective repair, ACKs, BBRv3 pacing and congestion control | Complete |
| 4 | Bridge, OVS, VLAN and macvlan matrix, restart and path changes | Complete |
| 5 | Measured optimisation | Closed November 27 |
| 6 | Protocol freeze and test vectors | Done November 27 |

[ROADMAP.md](ROADMAP.md) has the acceptance results and the open work.

# 16 Decisions and remaining acceptance work

| Subject | Decision |
| --- | --- |
| Competitive margin | At least 1.5 times the goodput of a kernel L2TPv3 tunnel with IPv6 fragmentation between the same endpoints, in each direction. Where both reach the path's ceiling, no more CPU at equal goodput |
| Local throughput | At least 20 Gbit/s each way at once at inner MTU 1500. Profile: sixteen workers a daemon, thirty-two flows with two VLAN tags in 44-segment trains, 21 Gbit/s offered each way, five runs of 60 s, all at or above 20 |
| Real-access throughput | At least 5 Gbit/s. Profile: four workers a daemon, sixteen flows in 44-segment trains, 6 Gbit/s offered, each direction alone and both at once. On a controlled link, 1% loss at 4.5 and 7.5 ms in ten runs of 60 s. On a real path, its own loss, with plain UDP measured beside it as the ceiling |
| Outer path MTU | Discovered for each lane from 1280 to 9000 bytes |
| Inner MTU | Up to 9000 with two VLAN tags, a 9022-byte frame |
| Controller | BBRv3 draft 07 in-tree, one for each direction and path group |
| Deadlines | Two repairs for a byte. Sender deadline from the RTT, receiver deadline 100 ms |
| Ordering | Flows pinned to lanes. Completed frames delivered at once, without a reorder queue |
| Handshake | Tag election, random receive tags, HELLO, CHALLENGE, CONFIRM, READY |
| Abandonment | ACKs mean acceptance. Abandonment is advisory. Window floors are permanent |
| Wire layout | Version 1, with published vectors |
| Feedback routing | Bounded queues for each pair of workers, eventfd wakeups, explicit lane owners |
| Library API | The library owns its threads: a blocking `run` and a control handle |
| TAP MAC and state | Derived or configured MAC. The administrator brings the interface up |
| Address change | Keep a working address. One candidate, and a new handshake to use it |
| ECN and DSCP | Outer Not-ECT and DSCP zero |
| FEC | Not built. Closed on December 1 |
| Minimum kernel | 5.0, tested there in an emulated machine |

Whatever else changes, encryption stays absent, the fixed port stays
receive-only, the kernel never fragments an outer packet, and the library
depends on `libc` alone.

# 17 Technical references

- S1 [RFC 8085, UDP Usage Guidelines](https://www.rfc-editor.org/rfc/rfc8085.html)
- S2 [Linux TUN/TAP driver](https://docs.kernel.org/networking/tuntap.html)
- S3 [socket(7)](https://man7.org/linux/man-pages/man7/socket.7.html)
- S4 [Linux networking scaling](https://docs.kernel.org/networking/scaling.html)
- S5 [Linux VRF](https://docs.kernel.org/networking/vrf.html)
- S6 [RFC 9562, UUIDs](https://www.rfc-editor.org/rfc/rfc9562.html)
- S7 [RFC 3931, L2TPv3, section 8](https://www.rfc-editor.org/rfc/rfc3931.html#section-8)
- S8 [RFC 8899, Datagram PLPMTUD](https://www.rfc-editor.org/rfc/rfc8899.html)
- S9 [RFC 9002, QUIC Loss Detection and Congestion Control](https://www.rfc-editor.org/rfc/rfc9002.html)
- S10 [RFC 3366, Advice on link ARQ](https://www.rfc-editor.org/rfc/rfc3366.html)
- S11 [BBR congestion control, draft 07](https://datatracker.ietf.org/doc/html/draft-ietf-ccwg-bbr-07)
- S12 [udp(7)](https://man7.org/linux/man-pages/man7/udp.7.html)
- S13 [Linux segmentation offloads](https://docs.kernel.org/networking/segmentation-offloads.html)
- S14 [Linux TAP implementation](https://codebrowser.dev/linux/linux/drivers/net/tun.c.html)
- S15 [Linux bridge](https://docs.kernel.org/networking/bridge.html)
- S16 [Open vSwitch common configuration issues](https://docs.openvswitch.org/en/stable/faq/issues/)
- S17 [ip-link(8)](https://man7.org/linux/man-pages/man8/ip-link.8.html)
- S18 [Tailscale throughput report](https://tailscale.com/blog/more-throughput)
