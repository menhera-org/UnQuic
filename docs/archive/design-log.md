# NGN Ethernet Transport Initial Requirements and Design

Linux is the platform contract, independent of distribution or init system.
Ubuntu 26.04/Linux 7.0 is a deployment validation target, not an exclusive
target or minimum kernel. Optional facilities need runtime detection and
documented fallbacks. Versioned kernel source citations are evidence about
those implementations; test version-sensitive behavior on each supported
deployment kernel.

**Draft 0.1 • 4 November 2026 • Human-life Information Platforms Institute Menhera®**

Build a Linux userspace Ethernet transport over IPv6 UDP for general deployment. Closed-area NTT NGN is a performance validation environment, not a required network. The transport must carry inner MTUs of at least 1500 over an IPv6-only UDP underlay, without emitting outer IP fragments. The target access line has IP MTU 1500; the final transport must also use larger path MTUs where discovery confirms them. It must use loss-tolerant congestion control and target sustained delivered throughput of at least 5 Gbit/s on modest 2–4-core hosts over routed IPv6 10G-EPON access lines with 4.5–7.5 ms RTT and nonzero packet loss.

Encryption is deliberately absent. A session UUID is the sole session admission cookie. The project must turn that deployment choice into materially lower processing cost and substantially higher throughput than WireGuard, SoftEther VPN, and comparable solutions under equivalent conditions.

This initial design distinguishes **confirmed requirements**, **proposed implementation choices**, and **open decisions**. It is a basis for prototyping and review; the byte-level protocol and performance acceptance profile are not yet frozen.

The project is named UnQuic and is written in pure Rust, built for `*-unknown-linux-musl` targets (see implementation-notes.md). The library core depends only on `libc`; the transport, congestion controller, and UUID types are implemented in-tree, calling the kernel through `libc` wherever a syscall or socket option is needed. The in-tree UUID type is named `UnquicUuid` to avoid collisions with external UUID types. The crate is a library; the daemon binary is built only with the `bin` feature. Optional Cargo features pull in further crates: `dns` for FQDN resolution, `uuid-compat` for conversions to the `uuid` crate, and `bin` for the daemon's config parsing. Random bytes come from Linux's `getrandom(2)` through `libc::syscall(SYS_getrandom, ...)`, without an additional crate or filesystem access. `bin` enables `dns`, so the daemon always accepts FQDN hosts. Functions that can be `const fn` should be.

**Platform contract:** Linux means the kernel only. Host assumptions are limited to the interfaces, files, and permissions needed by the selected features: for example, `/dev/net/tun` for TAP creation and `/etc/resolv.conf` when using `iphost`'s system resolver. Document each additional assumption with the feature that needs it; do not infer a distribution or userspace environment from the presence of the Linux kernel. Standalone operation must not depend on XDG or other freedesktop.org conventions, GNU userspace, Android or ChromeOS facilities, systemd, or D-Bus. Future optional systemd integration and DEB/RPM packaging are allowed; configuration and startup must also work without them. Do not link against systemd or D-Bus libraries.

**Library I/O boundary:** the library must not access ordinary filesystem files, read environment variables, or use stdio, with one explicit filesystem exception: `iphost` may read `/etc/resolv.conf` when its system resolver is selected. Resolver modes that bypass the system resolver do not require that file. Access to kernel interfaces, including opening `/dev/net/tun`, sockets, and ioctls, is allowed. The caller or daemon handles application configuration files and command-line I/O and supplies explicit configuration to the library.

# 1 Deployment and motivation

The existing rs-l2tpd deployment uses the Linux L2TPv3 dataplane and native IPv6 fragmentation to carry frames larger than the underlay allows. NTT engineers have advised that packet loss makes naive fragmentation a poor fit for these NGN paths. Losing one fragment makes the whole encapsulated frame unavailable; moving the split into UDP alone does not remove this problem.

The proposed transport combines independently recoverable frame pieces, efficient packing, batching, and congestion control. Its opportunity is both lower CPU cost and better delivered goodput under loss.

The following are operator-provided deployment observations, not provider guarantees:

| Property | Current design input |
| - | - |
| Access | Shared 10G-EPON NTT NGN |
| Underlay | IPv6-only UDP |
| Underlay IP MTU | 1500 bytes on the target access line; probe other paths from 1280 up to 9000 bytes |
| RTT | Approximately 4.5–7.5 ms |
| Idle jitter | Less than approximately 1.5 ms |
| Loss | Nonzero; rate and burst distribution remain to be measured |
| Direct underlay throughput | Approximately 5 Gbit/s |
| Host budget | 2–4 cores with modest clock rates |

Available bandwidth may change with shared-access load. Idle jitter does not bound delay under congestion. The measured 5 Gbit/s is a comparison baseline, not a permanent pacing rate.

# 2 Confirmed requirements

The requirement identifiers below describe commitments established for this project. Proposed values and mechanisms appear separately.

## 2.1 Transport and addressing

- **R01 Ethernet service.** Expose Linux TAP interfaces and preserve Ethernet service across the underlay. Support a configurable inner MTU of at least 1500. Larger values must be carried by transport segmentation without outer IP fragmentation; the maximum is 9000 with up to two VLAN tags (9022 frame bytes).

- **R02 Outer transport.** Send UDP over IPv6 only. Every emitted outer IPv6 packet must fit the applicable path MTU and must not contain an IPv6 Fragment header.

- **R03 Endpoint configuration.** Identify each peer by an FQDN or IPv6 literal and a fixed UDP receive port.

- **R04 Receive port.** Each named endpoint has a fixed UDP port number used exclusively for receiving protocol traffic. The daemon never sends protocol packets from its configured receive ports.

- **R05 Transmit ports.** Maintain several dynamically allocated source ports per destination. Data, ACKs, probes, repair traffic, and session-control messages all leave through these dynamic ports and target the peer's fixed receive port.

- **R06 Interface and VRF binding.** Support binding the relevant local sockets to a Linux interface or VRF. Receive and transmit scope must be consistent.

## 2.2 Session and Ethernet behavior

- **R07 Session identity.** Identify a session by a 128-bit UUID cookie, independently of any one UDP five-tuple.

- **R08 Deliberately unencrypted operation.** Use no encryption. The session cookie is the sole session admission mechanism over the semi-trusted closed-area underlay.

- **R09 Device composition.** Support adding TAPs to Linux bridges or OVS and creating VLAN or macvlan interfaces over them, subject to normal Linux stacking rules.

- **R10 Ethernet transparency.** Support multiple MAC addresses, unicast, broadcast, multicast, tagged frames, and non-IP Ethernet traffic. The service must not depend on IPv4 or IPv6 being present inside a frame.

## 2.3 Performance and congestion

- **R11 Throughput.** Target sustained delivered inner goodput of at least 5 Gbit/s on the specified 2–4-core deployments over routed IPv6 10G-EPON with 4.5–7.5 ms RTT and nonzero packet loss, when contemporaneous underlay capacity supports the encapsulation and repair overhead. Local container tests must also sustain at least 20 Gbit/s in each direction simultaneously at inner MTU 1500, with CPU use reported.

- **R12 Competitive margin.** Substantially outperform WireGuard, SoftEther VPN, and comparable solutions under equivalent host, underlay, MTU, and service conditions. The numerical margin remains an acceptance decision.

- **R13 Congestion control.** Respond to congestion while tolerating some packet loss without disproportionate throughput collapse. Multiple dynamic ports must not bypass aggregate congestion control.

- **R14 Efficient Linux dataplane.** Design for the limited CPU budget, with batching, suitable offloads, bounded memory, and measured queue distribution.

- **R15 Supported-path performance.** Include bridged, OVS, VLAN, and multiple-MAC workloads in validation; host-originated TCP alone is insufficient.

# 3 Proposed scope and terminology

**Proposed initial scope:** one TAP represents one bidirectional point-to-point Ethernet session between two daemons. A daemon can host multiple sessions and peers. Bridging sessions together is the responsibility of Linux bridge or OVS. This keeps transport state separate from Ethernet switching.

A daemon is the process; a peer is a configured remote endpoint. A session is the UUID-identified Ethernet service. A transmit lane is a persistent dynamic-port UDP socket and its packet-accounting state. A path group is the set of lanes believed to share the relevant underlay bottleneck.

An inner frame is the Ethernet frame presented by TAP, excluding FCS and excluding TAP metadata. An outer datagram is one UDP datagram on the wire. A record is an independently parseable item inside its payload. A frame piece is a DATA record containing a byte range of one inner frame.

**Proposed exclusions for the first implementation:** encryption and per-packet cryptographic authentication, Internet NAT traversal, built-in Ethernet switching, compression, a reliable byte-stream interface, and kernel bypass. These exclusions focus the first implementation; packet numbers, duplicate suppression, and robust parsing are still necessary.

This is a custom UDP transport inspired by QUIC's packet acknowledgment, loss detection, and pacing mechanisms. It does not claim QUIC wire compatibility or reuse QUIC stream semantics.

The initial minimum kernel target is Linux 5.0, with offload fallbacks; qualify it with live-kernel tests before declaring release support. The maximum inner frame is fixed at 9022 bytes: MTU 9000 plus a 14-byte Ethernet header plus two VLAN tags, excluding FCS and TAP metadata. Buffer pools, reassembly slots, and TAP reads are sized from this constant; lowering it later is free.

**Library shape:** the library owns its pinned worker threads. It exposes a blocking run function that takes parsed configuration and returns on shutdown, and a control handle for counters, carrier state, and configuration reload. The daemon is the only known caller and is a thin wrapper over this API.

# 4 Socket and peer model

Each endpoint receives on its configured fixed port. It creates a pool of dynamic-port transmit sockets for each destination and keeps their source ports stable while the sockets remain active. The source port is not randomly changed for every packet.

| Traffic | Source socket | Destination socket |
| - | - | - |
| A sends data | A dynamic port i | B fixed receive port |
| B acknowledges A | B dynamic port j | A fixed receive port |
| B sends data | B dynamic port j | A fixed receive port |
| A acknowledges B | A dynamic port i | B fixed receive port |

An ACK carries the identity of the original sender's lane and the packet ranges it acknowledges. Its own source port is unrelated to that identification. No protocol reply is sent to the observed dynamic source port.

The fixed receive port may be implemented by several sockets in a `SO_REUSEPORT` group. One port number does not require one file descriptor or one receive worker. Dynamic source ports provide distinct UDP flows for NIC RSS; RSS queue selection and reuseport socket selection must both be measured. Plain hashing does not guarantee an even distribution. [S3, S4]

Dynamic transmit sockets may use UDP `connect()` for destination selection and error handling. Normal protocol responses still arrive on the fixed receive port. The daemon must separately handle asynchronous socket errors and ICMPv6 feedback associated with transmit sockets. Deployments must permit inbound traffic to the fixed port explicitly; reverse protocol traffic is not necessarily the reverse five-tuple of an outbound datagram.

Configure each receive endpoint's address, port and binding scope explicitly. Endpoints in different VRFs may share a port number; endpoints may also use different port numbers. Apply `SO_BINDTODEVICE` before transmission to the selected interface or VRF; avoid depending on global cross-VRF socket acceptance. [S5]

Resolve FQDNs to IPv6 addresses outside the packet-processing loop. Select and validate a destination address, keep it stable during a path generation, and refresh DNS asynchronously. DNS failure should not immediately tear down a working path. Address changes require path validation and new path measurements. DNS lookup routing must be configured separately if resolution itself must use a particular VRF.

# 5 Session cookie and lifecycle

Carry the configured session UUID as 16 binary bytes in every datagram. Reject duplicate local cookies and unknown cookies before allocating packet state or replying. The `unquic gen-uuid` subcommand generates UUIDv4 cookies using `libc::syscall(SYS_getrandom, ...)` with flags zero; a short read or interruption is an error the operator retries, never a reason to substitute weaker randomness. Provision the cookie out of band and use a public session label in diagnostics. The daemon never generates or replaces the configured session cookie. [S6]

The cookie is a bearer value, without confidentiality or cryptographic payload integrity. An observer who learns it can forge data and feedback. The following handshake prevents accidental stale-state adoption; it does not change that accepted security boundary. [S7]

## 5.1 Connection identity and roles

Roles are elected per attempt; neither endpoint configures a role. Both endpoints may start with HELLO. When two unchallenged HELLO attempts cross, compare their nonzero tags as unsigned 128-bit integers: the lower tag remains I and its sender remains the initiator. The other endpoint abandons its outgoing attempt, generates a fresh R (not its abandoned HELLO tag), and replies with CHALLENGE. This switch retains the original pending deadline. Equal tags abandon the local attempt and require a fresh tag; the send limits still apply. If HELLO arrives before a local attempt exists, accept it as a responder directly.

Election applies only while waiting for the first challenge. Once an endpoint has sent CHALLENGE or accepted one, its pending pair and role are fixed until confirmation or expiry; unrelated HELLOs are ignored. An active connection retains its own role while a replacement is pending, and a replacement may elect the opposite role. Roles control establishment and directional tag selection only; Ethernet traffic is bidirectional.

Use independent, nonzero 128-bit random receive tags, I chosen by the initiator and R by the responder. Reject R equal to I. Established initiator-to-responder packets carry R; responder-to-initiator packets carry I. A connection is the confirmed pair (I, R), scoped by the configured cookie. Tag ordering is used only to break a simultaneous-HELLO tie; it never expresses freshness. Tags are never derived from a clock or persisted. Neither tag of an active pair may be reused by its replacement. A new connection resets packet/frame accounting only after confirmation. On a bound receive socket, admit packets by cookie, wire validity and protocol state, regardless of their source address or source port. Data and feedback must match the current local receive tag; they never establish or replace a connection. Different tags in each direction also reject reflected packets.

Generate tags with `libc::syscall(SYS_getrandom, ...)` using `GRND_NONBLOCK`, handling short reads and interruptions. If entropy is not ready, retry establishment later; report other errors and keep carrier down without a weak fallback. Randomness is needed only for establishment, not per packet. TAP creation/readiness proceeds independently. All durations below use monotonic time; no wall-clock value goes on the wire.

## 5.2 Four-message handshake (wire version 1)

Handshake packets contain exactly one handshake record, a zero receive tag, lane zero, and packet number zero. They are not packet-ACKed. Both endpoints send from dynamic ports to the configured fixed port. Validate the cookie, version, record and handshake state before handling it. Source addresses and source ports are not admission checks. The advertised fixed port must match configuration; a packet cannot redirect replies to an arbitrary endpoint.

1. Either endpoint creates fresh I and sends HELLO(I, initiator parameters); simultaneous attempts use the election rule above.
2. The responder records a pending candidate, creates fresh R, and sends CHALLENGE(I, R, responder parameters). It preserves any active connection.
3. The initiator accepts CHALLENGE only for its pending I, fixes R and the peer parameters, and sends CONFIRM(I, R). A different R or changed parameters for that attempt is ignored.
4. The responder accepts CONFIRM only for its exact pending pair, installs that connection, and sends READY(I, R). The initiator installs it only on READY matching its exact pending pair. DATA arriving before local installation is dropped and can be repaired normally after establishment.

Parameters are fixed receive port (2 bytes), maximum inner frame size (2), mandatory features (4), and optional features (4). All integers are big-endian. Mandatory feature bits are zero in v1; reject unsupported mandatory bits. Optional bits are zero on send and ignored if unknown. The negotiated frame ceiling is the smaller advertised size, which must be between 1514 and 9022 bytes. If the local configured MTU/tag depth requires frames exceeding that ceiling, reject the candidate, report the mismatch, and keep carrier down if no compatible connection is already active. This does not remove TAPs or retract daemon readiness.

There is at most one active connection and one pending handshake per session. A pending attempt lasts 10 seconds without extension by duplicates. The initiator retransmits HELLO every second until it has a challenge, then CONFIRM every second until READY; after expiry either endpoint starts again with fresh I, even if it was responding. An explicitly requested replacement continues until confirmation, including while the old connection remains healthy. For the same pending I and identical parameters, the responder resends its existing challenge, not a new R. While a candidate is pending, other HELLOs are ignored until it expires or commits, except for the unchallenged election above. A changed HELLO body with the same I is invalid. Send the first reply for each new handshake phase immediately. Limit repeated replies and retransmissions of a phase to once per second, and cap all handshake traffic at four datagrams per second per session with a burst of four; suppress excess duplicates.

Remember the active pair and its negotiated parameters. Duplicate CONFIRM for that pair resends READY without resetting packet, frame, or congestion state; duplicate READY is a no-op. At the active responder, HELLO for the active I can only repeat its existing challenge. The active initiator ignores such a reflected HELLO. Duplicate CONFIRM is answered only by the active responder; duplicate READY never changes state. A different HELLO can create a pending candidate but cannot clear active state. After a process restart, lost candidate state is never reconstructed from CONFIRM or READY: a new HELLO must obtain a fresh challenge. Thus an old HELLO plus old CONFIRM cannot install a connection after a restart. Delayed messages for an older pair cannot overwrite a later connection. Loss of READY is handled by repeated CONFIRM. Simultaneous startup and restart use the same bounded tag election. A restarted endpoint never adopts an abandoned HELLO tag as R, so delayed CONFIRM cannot bypass the fresh challenge.

A new connection commit discards the old connection's packet, frame, pending-write, and lane state through a worker barrier. Events and queued transmissions carry their connection tags and are rechecked before use; stale events cannot affect the replacement. Cancel outstanding grants, reconcile all successful sends, and report any remaining unacknowledged old transmissions as lost exactly once before releasing their congestion charges; replacing a connection must not manufacture free inflight credit. A commit must not reset counters under a retained tag. Re-exec without a versioned transport-state handover starts a fresh handshake even if TAP descriptors survive.

## 5.3 Liveness, path changes, and lanes

States are configured, establishing, active, degraded, and inactive. TAP existence determines daemon readiness independently of these states. A confirmed connection becomes active and raises carrier. On an idle connection, send an ACK-eliciting PROBE once per second in each direction. Only an ACK newly covering an outstanding ACK-eliciting packet, or the first matching PROBE_REPLY for an unanswered probe, demonstrates feedback for that direction; repeated old packets do not refresh it. After 3 seconds without such feedback, enter degraded, keep congestion-limited traffic and probes running, and let either endpoint start a replacement handshake. After 30 seconds, enter inactive and lower carrier; discard the active connection using the same worker barrier and congestion-accounting settlement as replacement. Both endpoints continue attempts with fresh election tags. Valid fresh feedback can restore a degraded connection before replacement or inactivity.

Resolve addresses outside workers. Keep the active address stable while it works; a DNS failure keeps it. For a changed address, allow one candidate address alongside the active address and require a new handshake before using it for data. Either endpoint may attempt the candidate. Receive admission remains independent of the sender's address, including for HELLO; replies always use the configured transmit destination. Retire the old address on commit. Do not learn a new destination from an arbitrary packet. Reset path measurements for an address or binding change; a session-only reconnect on an unchanged path must not grant an independent congestion budget.

Lane IDs are 16-bit, nonzero, allocated monotonically per sending direction within a connection, with at most 64 active lanes. Zero is reserved for handshake packets. Never reuse an ID or reset its packet counter within that connection. Start a new handshake before exhausting IDs. Each local transmit lane uses one fixed source-address/source-port/destination/binding tuple. A local transmit tuple change retires that lane. A receive lane is identified by cookie, current receive tag and remote lane ID, independently of the packet's source tuple. Freeze receive reuseport membership while connections are active; changing worker/socket membership requires fresh connections, while keeping TAPs.

On lane retirement, stop sending on it and abandon all its outstanding frames. Retain compact transmit accounting for late ACKs or loss declaration until its congestion charges are settled; retirement does not release inflight credit by itself. Never repair an old frame on a replacement lane. The replacement gets a new lane ID and only new frames. Send LANE_RETIRE naming the old lane through a surviving or replacement lane, with bounded control retries. Reject a retirement record naming its own carrying lane. The receiver marks that lane retired, drops its reassembly and pending TAP writes, and rejects later packets for it. Retired lane bits remain until the connection ends (8192 bytes cover the entire ID space). A lost retirement message cannot cause cross-lane duplicates: old frames are never resent elsewhere, and their own windows and deadlines still apply. If retirement cannot free receiver lane capacity, reconnect rather than reuse an ID.

# 6 Packet and record format

The initial implementation uses wire version 1, replacing the unimplemented epoch-based version 0. Any incompatible future format change increments the version. Do not accept version 0. All integers are big-endian; encode explicitly rather than serializing native structures. Unknown versions, nonzero reserved flags, unknown record types, and malformed lengths are rejected without changing state.

| Field | Bytes | Purpose |
| - | -: | - |
| Magic | 2 | `0x5551` (ASCII `UQ`) |
| Version | 1 | `1` |
| Flags | 1 | Zero |
| Session cookie | 16 | Configured admission cookie |
| Receive tag | 16 | Destination's confirmed tag; zero for handshake |
| Transmit lane ID | 2 | Sender's lane; zero for handshake |
| Record area length | 2 | Exact bytes following the common header |
| Packet number | 8 | Per-lane transmission number; zero for handshake |
| Total | 48 | Common header |

Every record starts with type (1 byte), flags (1, zero), and record length including this prefix (2). The record area must exactly fill the UDP payload after the header, contain at least one record, and have at most 64 records. Validate the entire datagram before dispatch or state changes; a bad trailing record cannot leave a partially applied packet.

The fixed v1 record bodies are below. Sizes exclude the 4-byte record prefix.

| Type | Name | Body |
| - | - | - |
| 0 | PADDING | Zero bytes, any body length; no effect |
| 1 | DATA | Frame ID (8), total frame length (4), byte offset (4), nonempty piece bytes |
| 2 | ACK | Acknowledged lane (2), range count (1), reserved zero (1), ACK delay in microseconds (4), then inclusive packet-number pairs (8-byte start, 8-byte end) |
| 3 | HELLO | I (16), initiator parameters (12); 28 bytes |
| 4 | CHALLENGE | I (16), R (16), responder parameters (12); 44 bytes |
| 5 | PROBE | Empty body; packet number identifies the probe |
| 6 | PROBE_REPLY | Probed lane (2), reserved zero (2), probed packet number (8), received UDP payload length (2), reserved zero (2); 16 bytes |
| 7 | FRAME_ABANDON | Frame's lane (2), origin (1), reason (1), frame ID (8); 12 bytes |
| 8 | CONFIRM | I (16), R (16); 32 bytes |
| 9 | READY | I (16), R (16); 32 bytes |
| 10 | LANE_RETIRE | Retired sender lane (2), reserved zero (2); 4 bytes |

Established packets may mix records except handshake records, which are always isolated. DATA's frame ID is `(lane_id << 48) | frame_sequence`; the low 48 bits start at 1 and increase for each new frame on that lane. Its high bits must match the datagram's lane. Frame sequences never wrap or reset under that connection tag; retire the lane before exhaustion. A frame's total length is 14 through the negotiated frame ceiling. Offsets and lengths must fit that total without integer overflow. Reject inconsistent total lengths for an incomplete frame. Overlaps keep the first retained bytes, as section 8.1 specifies; fully covered pieces are duplicates. Every repair preserves the frame ID and offsets.

Every established physical transmission, including control and ACK-only packets, gets a new packet number starting at 1 on its lane. Retries use new numbers. Never reuse a number after a failed or partially successful batched send; track which allocated numbers actually reached a successful send syscall. Records refer only to the current connection; neither an ACK nor an abandonment record can reach a retired connection through an old tag.

ACK ranges have a count from 1 to 32 and are strictly descending, disjoint, nonadjacent, inclusive ranges with nonzero endpoints. The delay applies to the highest acknowledged packet, measured from reception to ACK construction and capped at 1000 microseconds. Reject future numbers and known unsent holes; ignore portions older than bounded sender history. Process ranges against retained sent entries, never by iterating an attacker-supplied integer span. Account each physical transmission at most once, even if several ACKs or repairs cover it.

A datagram containing DATA, PROBE, FRAME_ABANDON, or LANE_RETIRE elicits an ACK. ACK, PROBE_REPLY, and PADDING alone do not. Schedule feedback after 48 accepted ACK-eliciting packets on a lane or after 1 ms, whichever comes first; a newly detected gap schedules it immediately. (The count was 16 until November 16; above about 16,000 packets a second on a lane it sent several ACKs a millisecond that the sender did not need. It was 64 for some hours that day and is 48 because a sender reports at most 64 acknowledged packets to its controller in one pass: an ACK of 64 or more cost it a second report round trip.) ACK records for several lanes of one session may share a datagram. Emit at most the newest 32 ranges from the receive window. Duplicate ACK-eliciting packets may trigger repeated feedback, limited to once per millisecond per lane. Missing older ranges can cause a bounded repair, never unbounded ACK history. ACKs may travel through any local transmit lane and name the original sender's lane explicitly. Retain a constructed ACK snapshot when its send submits no datagram; retry after a bounded backoff while its connection and receive owner remain current. Failed submission must not silently consume the feedback schedule. Count these deferrals separately from incoming ACK-buffer drops.

A PROBE_REPLY echoes the received probe's lane, packet number and actual UDP payload length. Accept it only against a live matching sent-probe entry; do not treat its claims as an ACK for arbitrary data. It validates liveness/size but packet-ACK accounting still occurs through ACK. A PMTU probe contains PROBE plus PADDING and no DATA. Encode its fixed prefix separately and borrow shared zero padding for scatter/gather submission. Probe records and replies do not create ping-pong loops.

FRAME_ABANDON origin 0 means the frame sender stopped sending; origin 1 means the receiver discarded the frame. Reasons are deadline (1), resource limit (2), lane retirement (3), or TAP failure (4). Its frame ID must name its body lane. Origin 0 must travel on that same sender lane; if the lane has failed, use LANE_RETIRE instead. Origin 1 may travel through any local lane. Route origin 0 to the remote lane's reassembly owner and origin 1 to the local lane's transmit owner. A frame already written to TAP is never undone. Retire pending state and stop repairs. For origin 0, mark the frame sequence terminal even if its first piece has not arrived, advancing the receive frame window if necessary without allocating payload storage. This prevents reordered data from recreating a cancelled frame. For origin 1, unknown or already retired transmit frames are a no-op. Duplicates and sequences below the window floor never reopen state. Control retries use at most two retransmissions and a 100 ms lifetime. Abandonment is advisory: loss of this record does not prevent local expiry or release of buffers.

**Offload frames (November 13 amendment; implemented behind
`daemon.offload_frames`).** Optional feature bit 0, `OFFLOAD_FRAMES`, lets
a peer send a run of a TAP GSO super-frame's segments, or one frame with a
partial checksum, as a single DATA frame. It applies only when both
endpoints advertise it in their handshake parameters; a peer without it
keeps today's frames and complete checksums, so an old peer interoperates
by ignoring the unknown bit.

- A DATA record whose flags byte has bit 0 set carries a piece of an
  offload frame. Every piece of one frame must carry the same bit; a
  mismatch is rejected like an inconsistent total length.
- An offload frame's bytes begin with a 10-byte descriptor, then one
  Ethernet frame. The descriptor is a virtio-net header with big-endian
  fields: checksum flags (1; 1 means the transport checksum is partial),
  segmentation type (1; 0 none, 1 TCP over IPv4, 4 TCP over IPv6, 5 UDP,
  plus 0x80 for TCP with ECN), header length (2), segment size (2),
  checksum start (2) and checksum offset (2). It is validated against the
  frame before delivery, as a TAP read's header is, and a frame that fails
  is discarded like a failed TAP write. The total frame length includes
  the descriptor and is at most 65,535 bytes.
- A sender cuts a super-frame into runs of whole segments of at most two
  jumbo frames (18,044 bytes, four reassembly slots since slots were
  halved on November 15), each with its own rewritten headers
  (lengths, TCP sequence and flags, IPv4 identification) and the run's
  pseudo-header checksum seed, so a receiving lane holds 32 offload frames.
  Whole super-frames, up to eight slots, left a lane only eight; under a
  loss burst those eight waited for repairs and every new frame's
  datagrams were refused, which in one measured round lost 19% of frames.
  A run of one segment goes as an ordinary frame.
- The receiver writes the frame to its TAP with the equivalent virtio-net
  header when the TAP accepts that offload. Otherwise it segments the frame
  in software and completes any partial checksum, as TAP input expansion
  does today. A frame with a partial checksum skips the receiver's
  pre-coalescing checksum check; nothing has been computed to check.
- Repair, abandonment, lifetime and per-byte coverage are unchanged. A lost
  datagram repairs only its pieces. A receiver stores an offload frame in
  a run of consecutive ordinary reassembly slots, at most fifteen of the
  4,544-byte slots for the largest, so receiving needs no memory beyond
  today's; ordinary frames
  take the lowest free slots and offload frames the highest free run.
  Senders keep offload frames' coverage in a bounded pool of wide planes,
  charged to `memory_limit`; when it runs out, segments go as ordinary
  frames. The pool held 64 planes per worker until November 25. Where
  `memory_limit` still has room once the frame slots are paid for, it now
  holds planes for an eighth of the worker's frame slots: a run of twelve
  segments takes one slot where its segments would take twelve, and with
  64 planes a lane whose round trip held more runs than that sent the
  rest as ordinary frames.
- A receive lane has 128 slots, and an offload frame with a missing piece
  holds up to four of them until its repair arrives, where an ordinary
  frame holds one. So a sending worker keeps an allowance of planes in
  use, at first the whole pool (November 25). An offload frame whose
  acknowledgements leave prefix order, or that has a loss, is holed: that
  is what a hole at the receiver looks like from the sender. Each frame
  that becomes holed halves the allowance, down to 64, and each offload
  frame released without one raises it by one. At a loss rate of one
  datagram in a hundred the allowance stays at 64, which bounds the frames
  in flight and so the holes the sender has not seen yet; at one in a
  thousand it stays near two hundred.
- Integrity of a partial-checksum frame in transit rests on the outer UDP
  checksum, as for any tunnel carrying offloaded traffic.

**Partial checksums (November 15 amendment, decision 9; on by default as
`daemon.partial_checksums`).** Optional feature bit 1, `PARTIAL_CHECKSUMS`,
lets a peer send an ordinary frame whose TCP or UDP checksum field holds
only the pseudo-header sum, so neither endpoint sums the payload. Like
bit 0, it applies only when both endpoints advertise it.

- A DATA record whose flags byte has bit 1 set carries a piece of such a
  frame. Every piece of one frame carries the same bit, and bits 0 and 1
  never appear together: an offload frame's descriptor already says
  whether its checksum is partial. Flags 3 is invalid DATA; higher values
  stay reserved.
- A sender sets it only on frames it cut from a TAP GSO super-frame, whose
  payload never left the kernels holding it. A frame read with a complete
  checksum, which may have been corrupted before it reached the TAP, keeps
  the receiver's verification before coalescing, so a coalesced write
  cannot launder it.
- No descriptor travels. The receiver finds the checksum by parsing the
  Ethernet header (up to two VLAN tags), IPv4 or IPv6 (with hop-by-hop,
  routing and destination-option headers) and the TCP or UDP header. It
  coalesces such a frame without checking its checksum and writes it,
  coalesced or alone, with a NEEDS_CSUM virtio-net header for its kernel
  to complete; a TAP without virtio headers completes it in software
  first. A frame that is neither TCP nor UDP is written unchanged.

With a 1500-byte outer IP ceiling and no extension headers, the UDP payload ceiling is `1500 - 40 - 8 = 1452`. One DATA record holds `1452 - 48 - 20 = 1384` frame bytes. A 1514-byte Ethernet frame splits into 1384 and 130 bytes before packing. At the 1280-byte IPv6 baseline, the equivalent frame-piece ceiling is 1164 bytes.

# 7 Packing and segmentation

The transport must segment inner frames itself. Linux must never silently perform outer IPv6 fragmentation. Set `IPV6_DONTFRAG` on every transmit socket, handle `EMSGSIZE` and validated Packet Too Big feedback, and retain a per-path payload limit. Do not assume a specific access-line MTU. A configured limit or a benchmark's fixed MTU is not confirmation of end-to-end capacity. Start each lane at the IPv6 1280-byte baseline (1232-byte UDP payload) and use RFC 8899 DPLPMTUD to validate larger sizes, including above 1500 where available. Cap outer IPv6 packets at 9000 bytes (8952 bytes of UDP payload), even on loopback; bound probes and data by reserved buffer capacities; never allocate a larger packet buffer on the hot path. A local interface or route MTU can bound the search but cannot confirm end-to-end delivery. New paths restart at the baseline. The inner TAP MTU stays independently configured. Keep per-lane state because source-port paths can differ; ACK of ordinary traffic alone cannot validate an unsent larger size. Only a matching padded PROBE_REPLY confirms its size. Carrier reports handshake activation; it does not guarantee usable PMTU. A failed path keeps DATA blocked after reconnect until baseline confirmation succeeds, and queued frames retain their original expiry deadlines. New frames leave a lane whose path has failed for the next data lane whose path has not, and return when the baseline is confirmed (November 27). A lane that fails has its unanswered packets declared lost at once and ends its path group's probe-timeout silence, which was its own, so those packets do not stop the grants of the lanes its flows move to. Path-MTU discovery is the per-lane liveness check, so lanes need no timer of their own. Workers share one pace for padded probes, one probe per 3 ms across all of them, besides the congestion and pacing budget each probe claims. A validated smaller limit reduces segmentation immediately; an unusable path below the baseline fails clearly. Probe loss never licenses fragmentation. [S8]

Allow one datagram to contain several records, including a frame tail followed by a piece of another frame. Each record contains enough information to recover its frame independently. No frame boundary may depend on successfully parsing a preceding datagram.

For a 1500-byte inner IP packet, the ordinary Ethernet frame is 1514 bytes. With the v1 record layout, sending it alone produces pieces of 1384 and 130 bytes. Packing the short tail with already queued data reduces packet count. The same approach applies to larger inner MTUs.

Packing should use data already available to the worker. Flush promptly when the queue empties; do not wait indefinitely for enough traffic to fill a datagram. Balance batch size against pacing burst size and latency.

Construct UDP GSO buffers as sequences of complete UDP payloads, each with its own common header. All but the final segment in a GSO submission have the configured segment size. GSO does not create custom protocol headers. A partially filled tail ends that submission or is sent separately; avoid wasteful padding merely to force batching.

For fresh DATA, end planned batches on frame boundaries within the GSO aggregate byte limit. Dropping a local aggregate then drops whole groups of frames rather than leaving orphan pieces in neighboring aggregates. This does not change per-datagram recovery on the routed path or permit outer IP fragmentation.

A missing datagram may contain pieces of several frames. Recover its still-needed content selectively and keep completion independent across frames. Packing must not become a connection-wide ordered stream.

# 8 Loss recovery and ordering

Use selective repair of missing byte ranges with bounded persistence. Moving fragmentation into UDP does not by itself prevent split-count loss amplification: this repair mechanism must recover missing pieces, rather than routinely losing whole frames when one piece is lost. Keep original payloads until every range is acknowledged, abandoned, or expired; an ACK means transport acceptance, not successful TAP or application delivery. Repairs retain frame identity but get new packet numbers. At most two repair transmissions may cover any byte range, and do not repair while another known outstanding copy already covers it. Whole-frame delivery is best effort; unrelated frames never wait for it. [S1]

## 8.1 Acceptance, delivery, and pressure

Validate the entire datagram, including every frame length, before retaining any DATA. Packet ACK eligibility starts only after all nonterminal DATA bytes are retained by the reassembly owner. If new frames cannot obtain slots, retain validated pieces for existing frames without allocating new slots, advancing packet/frame windows or applying control records. Drain completed frames to TAP and retry the same datagram once when slots were freed. If it still cannot fit, discard its unretained pieces without ACKing or marking the packet received. Frame coverage and terminal history suppress duplicate delivery on retry. A full handoff queue drops the datagram without ACK. Never evict an unrelated accepted frame to admit a new packet.

DATA for a frame already delivered, abandoned, expired, or below the frame window is terminal: discard it without allocating or writing to TAP again. Such duplicates can be packet-ACKed; when the frame was discarded rather than delivered, schedule a bounded FRAME_ABANDON if still useful. Packet ACKs never promise reliable frame delivery. A receiver may later abandon previously ACKed pieces at the frame deadline or on a TAP error and reports this when possible; it never retracts packet ACKs.

Overlapping DATA keeps the first retained byte at each offset. A changed total frame length rejects the whole datagram before applying records; later pieces cannot resize accepted storage.

A complete frame enters a bounded TAP-write queue once. While queued it remains ineligible for a second enqueue. A successful full-frame write marks it delivered; `EAGAIN` retains that same entry until writable or expired. Other write failures, including an unexpected short write, discard it and mark it terminal; never retry a partial frame as another Ethernet frame. Expiry or abandonment of an incomplete/queued frame also marks it terminal before releasing buffers.

## 8.2 Bounded duplicate history

Each active receive lane has a 65536-packet sliding window and a separate 65536-frame-sequence window. Each window has a monotonically increasing lower acceptance bound. Advance it when a validated, admitted higher number would exceed the window; numbers below the lower bound are permanently old until this connection ends. Discard incomplete or queued frames displaced by the frame bound and report abandonment when possible. Keep terminal bits for delivered/expired/abandoned frames inside the window. Old packets are never made new by a timer expiring or a ring slot being reused. A delayed repair with a new packet number still fails its old frame's terminal/window check.

Do not deduplicate using only a time-limited completion cache. Window advancement may discard unusually reordered traffic; this is bounded loss, never duplicate Ethernet delivery. Only the owning worker changes these windows. Retired-lane bits reject the whole lane before frame lookup, so its windows can be freed safely. For still-active lanes, preserve the lower bounds even through long idle periods.

Initial resource limits are 8192 retained transmit frames and 8192 receive frames (incomplete plus queued complete) per session, with 64 MiB of payload storage per direction and at most 64 active lanes per direction. The daemon's default total transport-memory ceiling is 256 MiB, including metadata, histories, and queues; caller-provided ceilings may raise or lower it. Refuse reservations beyond either limit. The sender also keeps at most 65536 sent-packet entries per lane; if advancing would overwrite an unresolved entry, apply backpressure rather than forget its inflight charge. On startup validate fixed allocations against the ceiling. Unknown cookies allocate nothing; pending handshakes, lane tables and worker queues are bounded separately. These are initial implementation limits, not performance claims. (November 19 amendment: the retained transmit frames follow the memory ceiling. A session keeps 8192, 16,384 or 32,768 of them, the most that `memory_limit` pays for and that its owners' stores hold without taking slots from another session; one session costs about 46 MiB for each 8192. A lane's slots hold the frames it has in flight as well as those that wait behind them. At 5.5 Gbit/s over a 7.5 ms path the frames in flight took three quarters of an even share of 8192, and the lane refused TAP reads it could have sent a few milliseconds later; bench-log.md. The 64 MiB payload bound and the receive limits are unchanged.)

Bound sampling metadata in a shared fixed pool. Keep complete sampling state for
each retained, unacknowledged charged transmission, including declared losses.
Under pressure, retire resolved sender-history prefixes with a bounded work
budget. A reservation, unresolved charge or pending validated ACK blocks
retirement. Advance the history floor monotonically and ignore later ACKs below
it; do not retain ACK identities after discarding the sampling state they need.
Retirement never declares loss, releases congestion credit or shortens a deadline.
Apply earlier accounting reports before reusing any reclaimed metadata slot.
PTO timers and third-PTO loss settlement must progress even when the pool is full.
The history API retires one resolved number per call, so callers can budget holes
as well as transmissions. An explicit terminal flag lets the maximum packet
number retire once without wrapping the history floor.

Resolved entries without a sampling handle (acknowledged packets, canceled
holes and uncharged feedback) need no owner report. Retire them, within the
same bounded budget, as each ACK finishes rather than waiting for pressure;
only entries holding a handle need a retirement report. A declared loss keeps
its handle for a late ACK and stops this local retirement, so start reported
retirement once the history span exceeds half its capacity, long before DATA
reaches the limit and long after any useful late ACK. Check that a number can
be reserved before allocating it, so a refused attempt leaves no hole that
moves the reservation limit. Probes alone may use the last 64 numbers below
that limit, and control traffic the 64 before them. DATA stops 128 short, which
also leaves room for one refused plan's allocated numbers. A lane whose
unacknowledged tail blocks retirement cannot otherwise send anything that
would reveal the tail's fate, so a PTO probe must always fit.

Each history entry carries a two-byte sampling handle without growing its
16-byte storage. ACK application takes that handle into its retained report;
loss copies it, and explicit retirement takes it for reclamation. A live-handle
count blocks implicit floor advancement and reset. A handle returns to the
worker's records only after its report has copied the record; an ACKed entry
cannot later return the same handle through retirement. Unsent handles remain
owned by the worker's current plan.

Retain frame coverage in stable, preallocated slots alongside the worker's
payload views. Index the packet-to-frame journal by the worker's record handle,
not the reusable sent-history ring index. Reserve a whole claimed prefix's
mappings before I/O, and clear unsuccessful mappings before releasing an unsent
plan's handles. For ACK and explicit retirement, finish worker-local mapping
updates before returning their handles to the worker's records.
Loss keeps mappings for a late original ACK. Frame expiry removes payload
mappings without settling the independent packet congestion charge.

Budget feedback coverage separately from history bitmap scans: at most 128
piece operations and 64 KiB of covered ranges per worker turn. Begin a packet
only with at least 64 piece credits and 9000 byte credits left, then debit its
actual work. The immutable encoded packet must establish the mapped-byte bound
before submission. Each packet finishes atomically; the report-entry cursor may
continue next turn. Frame cleanup has its own bounded mapping budget, and frame
identities cannot recycle while a mapping or prepared plan still refers to them.

Initially allocate 32 journal mappings per actual frame slot, reserving half
for repairs. This is a bounded capacity policy, not a guarantee for every
fragmentation pattern. Pressure delays fresh work while ready repairs retain
service; all work still obeys the original frame deadline and pacing limits.
When both fresh and repair queues have work, alternate bounded batches. Stop
refilling a nonempty batch while the opposite class waits, preserving its live
plan, partial-frame suffix and claim until it drains.
Charge coverage, journal heads, mappings and queues to the existing transport
memory ceiling. Refuse oversized configurations rather than silently changing
their requested lane counts, quotas or memory limit.

Each worker keeps its own 65,535 send records; a handle means nothing outside
that worker, so a report carries copies of the records the controller needs and
names the session generation and lane they belong to. Keep the reserved report
separate from feedback buffers. Return an incoming ACK's transfer buffer after validated
ranges enter fixed history storage; retain its timing and completion fence until
the final coordinator report returns. Preserve worker report order within each path group.
Quiescence must drain reservations, pending ACK work, reports and old sampling
handles, not merely queued transmit frames.

Successful ACK-only and PROBE_REPLY transmissions carry no ordinary congestion
charge. Retain their submission identity and timestamp while inside sender
history, but allow them to age out without an ACK; otherwise one-way feedback
could fill the ring before an ACK-eliciting probe is sent. This does not mark
them acknowledged. Pending reservations and unresolved charged transmissions
still block eviction. Canceled reservations remain known-unsent holes until
they fall below the history floor. Payload expiry alone never resolves a charge.

## 8.3 Timers and initial ordering policy

Use RFC 9002 sections 5 and 6 for RTT estimation, per-lane packet/time loss detection, and probe timeouts, with these transport parameters: initial RTT 333 ms, maximum ACK delay 1 ms, timer granularity 1 ms for loss detection, packet threshold 3, and time threshold 9/8. Pacing has its own finer schedule. ACK delay cannot reduce a sample below observed minimum RTT. Apply packet thresholds only within one lane, never across unrelated packet-number spaces. [S9]

Bound ordinary ACK admission as well as loss-scan work. Finish already admitted
ACK transactions, then their resulting loss passes before admitting more ACKs.
(November 16: an ACK owes a pass only when a packet below its largest
acknowledged number is still outstanding. Packet and time thresholds apply to
nothing else, so on a path without loss or reordering no pass runs and nothing
waits for the ACK's report to return.)
Validate ACKs at the TX owner before enqueue. Valid queued ACKs protect covered
packets during these preceding scans, including forced passes for a live
connection. Keep scans finite and request another turn when the last fence
clears with useful ACK work waiting. Stale connection tags and future or
known-unsent packet claims cannot protect packets or stall cleanup.
If a scan was already active, finish its fixed endpoint and run a fresh pass
using the newer ACK evidence. Keep waiting ACKs in bounded input storage; a
continuous stream must not postpone loss detection indefinitely.

Bound fresh logical work separately from retained payload: at most 2 MiB per
TX lane, counting repeated headers in unexpanded GSO input and unsent original
ranges in materialized frames. Permit one larger legal source only when the
lane's balance is zero. Reject excess sources before ownership exchange, so
admitted tails retain service. Successful original submission and unsent
cleanup release this budget exactly once; repair and ACK retirement do not.
Keep physical quotas and original deadlines unchanged. Count these rejected
sources in `tx_backlog_drops`, a subset of `queue_drops`.

Within that admission limit, stop materializing fresh frames once unsent
materialized bytes reach 64 times the lane's current discovered UDP payload
limit; allow at most one frame of overshoot. Retain remaining children in source
buffers. Preserve source order within each lane while servicing other lanes.
Hold foreign readers' replacement TX credits while this bound is full, release
them after sends or expiry, and always return RX and stale-connection credits.
Held TX credits alone must not cause retry polling. This bounds wasted expansion
and propagates backpressure without enlarging storage or shortening deadlines.

At transmit-owner source admission, set the sender deadline to the original TAP read time plus `clamp(4 * smoothed_rtt, 20 ms, 100 ms)`, capped by the original read deadline. All frames expanded from that source inherit this fixed deadline. Reject overdue sources before expansion; waiting for ownership or queue capacity never extends retention. The receiver deadline is 100 ms after the first retained piece and is not extended by repairs or duplicates. The two-repair limit and the deadline both apply. Deliver completed frames immediately in v1; do not add a per-flow reorder queue before measurements justify one. Pin each inner flow to a lane, with a fallback key of MAC addresses, VLAN stack, and EtherType for non-IP or unparseable traffic. Fragmented IP traffic uses a consistent address/protocol key without transport ports for all fragments. Strict flow pinning is the baseline. It may be relaxed where measurements show
that cross-worker handoffs harm performance; retain it otherwise. Current
measurements justify reader-local lanes for unfragmented UDP with at most one
VLAN tag when a session has a TAP queue on every worker: hash among that
reader's owned lanes. Stacked VLANs, TCP, fragmented IP and other traffic
retain strict pinning. QinQ measurements show that hashing across all lanes
avoids stranding transmit workers when TAP input concentrates on one queue.
Keep strict hashing across all lanes for sessions using fewer queues, or
when the reader owns no lane. A lane change
applies only to new frames: a frame's pieces and repairs stay on its original lane.
Any such change must document possible cross-lane reordering and verify overload
behavior. eBPF is excluded because production hosts may prohibit loading programs.

**Balanced flow lanes (November 10 amendment; `daemon.balance_flows`, on by
default since November 13 together with the control lane below: alone it met
its decision-workload bar on November 11 but cut the loopback overload
check; see bench-log.md).** Fixed-key flow hashing can place a few heavy flows on the same
transmit worker. With the switch, frames that would use strict hashing go
through a direct-mapped table of 16,384 flows that every TAP reader shares:
a flow's first frame takes the session's next lane round-robin, and the flow
keeps that lane while it sends. Only after a second of silence, longer than
any frame's sender and receiver lifetimes, may it take a new lane, so a move
cannot reorder frames. Each entry is one atomic word (a 32-bit key tag, the
lane and a 24-bit millisecond stamp) updated by compare-and-swap, so a flow
the kernel moves to another TAP queue keeps its lane. An active entry is
never evicted: a flow whose entry another active flow holds uses its hash
lane.
(November 13: the table replaced per-reader four-way tables, under which a
flow that changed readers changed lanes and reordered up to 1.4 million
frames per direction on the decision workload; bench-log.md.)

**Control lane (November 13 amendment; `daemon.control_lane`, on by
default with balanced lanes).** ACKs and other non-handshake control records take packet numbers
from lane 0's sent history. That history spans at most 65,536 numbers, and
under loss its floor waits behind lost data packets until they are retired,
which a steady ACK stream postpones. Lane 0's data can then fill the history,
and ACKs wait for numbers, which causes more loss (bench-log.md). With the
switch, a peer with more than one transmit lane keeps lane 0 for ACKs and
control: balanced lanes rotate over lanes 1 and up, and a frame whose hash
or reader-local choice is lane 0 takes lane 1 + hash mod (lanes − 1)
instead. The wire format is unchanged, and so is a peer with one lane.

**Lane folding (November 27 amendment; `daemon.fold_lanes`, on by
default).** Lanes beyond what a load needs cost CPU: every data lane is
another worker's share of the sending, and the same frames leave in more and
smaller batches. A session with two or more data lanes therefore uses only
the first `k` of them. A new connection has them all, since it may begin
under any load, and folds once it has been quiet. The lane chosen for a
frame as above
is its home; a frame whose home is not among the first `k` takes one of them
by its flow's hash, mixed anew for each closed lane so the open ones share
evenly. Lanes close from the last down, so changing `k` by one moves the
flows of that one lane and no others. A moved flow's frames already queued
on its old lane may arrive after newer ones on the new lane, once per move.

The owner of the session's first data lane decides, each time it turns and
at most every 10 ms; a worker with nothing to do turns about once a second,
so an idle session folds later and loses nothing by it. Each worker
publishes the share of its time it was not asleep, smoothed over about four
such windows. The next lane opens when an open lane's owner was busy 0.7
of its time, or when any worker reported an open lane behind: its owner
still held more than 1 MiB unsent for 5 ms on end after its sends, refused
a frame at admission, could not be handed one, or let one expire. The
backlog covers what this end cannot see, a far end whose one receiving
worker is full or a path that is. Expiry covers loss: one lane's repairs
would have to do the work of all, and on a path with 1% loss one lane lost
1.9% of the frames at 1 Gbit/s where three lost 0.5%. The same reports keep
every lane open while all are.
Lanes close after 500 quiet looks in a row (five seconds under load) in
which nothing was reported behind, down to the number that would carry what
the open lanes' owners did together at no more than 0.6 apiece, each owner
counted once. The owners' other work is counted with it, which keeps what
stays open from reopening the rest. If a lane does reopen within that wait
after a close, the wait doubles, up to ten minutes, and stays doubled until
a close holds for the whole of it, which halves it again. An end that is
idle while its peer needs the lanes, or a load that sits at the edge, then
does not open and close them for ever. A lane whose path has failed gives
way to the next data lane, open or not, and a look sees open lanes only, so
while any lane of the session has failed every lane stays open. Nothing
changes on the wire and the peer is not involved; each end folds its own
sending.

The flow key includes one unfragmented IPv4, IPv6 or Ethernet encapsulation
(IP protocol numbers 4, 41 and 143). Retain the outer key and add the inner
addresses, protocol and available transport ports, plus inner MAC addresses
and VLAN stack for Ethernet. Skip supported IPv6 extension headers, including
segment routing headers. Stop at fragments and after one inner level;
malformed inner headers fall back to the outer key. Encapsulated traffic
retains strict pinning. This key is local and never transmitted.

An individual PTO sends at most two probe datagrams per path group, with exponential backoff capped at one second, or at the unbacked period when that is longer, so that probes keep the idle liveness cadence through an outage and a returning path is found within about a second; one PTO does not declare all outstanding traffic lost. Retiring a frame does not erase the congestion charge for its outstanding packets. Free payloads at their deadlines but retain packet accounting until ACK or loss. If feedback is absent for three consecutive PTO periods, treat remaining outstanding transmissions as lost once and tell BBR; continue only backed-off probes until feedback resumes. Reset the PTO backoff on newly acknowledged ACK-eliciting traffic, and when a connection commits: its handshake round trip is fresh evidence for the path, and its first packets may reach a peer that has not yet installed it. The aggregate controller, not each lane independently, grants probe allowance. These at-most-two probes may exceed the congestion window when it is full, as in RFC 9002, but are still charged to inflight bytes and paced; no other packet bypasses the window this way.

LANE_RETIRE and FRAME_ABANDON retries consume ordinary transmission credit and stop at their own limits. Neither controls the correctness of local duplicate suppression. FEC and intentional per-flow reordering remain later measured experiments.

# 9 Congestion control and pacing

Implement BBRv3 directly in-tree for the first production controller, pinned to draft-ietf-ccwg-bbr-07. Use that revision's state machine, estimator updates, gains and loss responses; do not substitute a simpler loss controller or silently follow a newer draft. The reference remains experimental, so performance and coexistence still require measurement. [S11]

**Random-loss tolerance (November 10 amendment; on by default since November 11, with the queue check below).** With `daemon.tolerate_random_loss`, a loss round outside bandwidth probing cuts the short-term bounds only when the ACK that ends it shows more than draft 07's 2% loss threshold over that packet's flight, the test that already stops probing. Everything else follows the draft. Under steady random loss the draft's per-round cut ratchets `bw_shortterm` down to the latest round's delivery, and traced runs at 1% loss pace at about half of `max_bw` (bench-log.md). A round that loses more than 2% still cuts at once, and lower loss stays bounded by probing's `inflight_longterm`. Coexistence with competing traffic is not yet measured, so the switch stays off by default until it is. (November 11: measured. Without a queue check the switch took 20% of a competing TCP flow's share at a quarter-BDP bottleneck, so a loss round also cuts when any of its RTT samples exceeds `min_rtt` by more than max(`min_rtt` / 8, 250 µs): congestion loss arrives with a filled queue, random loss on an unqueued path does not. With that check the TCP share is unchanged and the lossy single-flow target still rises 4–26%, so the switch is on by default; bench-log.md.) (November 16: the check judges a round by its smallest RTT sample, less the receiver's reported ACK hold, instead of by any sample. A standing queue delays every packet of a round, while the largest of a round's hundreds of samples sat 0.5–1.25 ms above `min_rtt` from host jitter alone and tripped the check in 88% of lossy rounds, which pinned pacing to the offered load and expired about 1% of frames in the sender. With the smallest sample that loss falls to 0.02–0.04% and the competing TCP share is not reduced; bench-log.md.) (November 12: `daemon.loss_threshold_permille`, 20–200 with default 20, replaces the 2% threshold in every loss-rate test while the switch is on: the probe-time inflight bound and its inflight-at-loss estimate, the short-term cut, Startup's loss exit and ProbeBW_UP. The queue check still cuts at any rate. At 5% random loss 100 lifts one flow from under 10 Mbit/s to about 0.45 Gbit/s with a competing TCP flow's share unchanged; at 1% it costs one direction 3%. bench-log.md.)

**Window RTT floor (November 11 amendment).** Draft 07 sizes every window from `min_rtt`. RTT samples exclude the peer's reported ACK delay, yet a lane holds feedback for up to 1 ms (sixteen ACK-eliciting packets or 1 ms then, 48 since November 16) and loaded workers batch their own work, so on sub-millisecond paths the feedback loop is far longer than `min_rtt` and the window shrinks to the offload budget. The BDP behind every window therefore uses the larger of `min_rtt` and the receiver's 1 ms maximum ACK delay. Paths longer than 1 ms are unchanged. On the loopback check this more than doubled the window-limited direction and left the check CPU-bound (bench-log.md). (November 12: with `daemon.probe_rtt_ack_delay`, on by default, ProbeRTT's half-BDP window spans `min_rtt` plus that 1 ms ACK delay, the time a steady offer's bytes stay in flight. Half the bandwidth still drains the bottleneck queue. At 0.5 Gbit/s over 4.5 ms the plain window held some episodes at their cap and dropped frames; with the switch no episode stayed at its window, and with host stalls counted out the remaining loss halved. bench-log.md.)

Use one controller owner per sending direction and path group, shared by every session and lane in that group. A peer names its configured path group; default to one group per binding scope so adding peers or ports does not multiply the access-link budget. The default binding scope is the endpoint's exact local IPv6 address, numeric scope ID and binding device; endpoint names and UDP ports do not split it. Explicit names share across endpoints. Configure the same name when distinct local bindings share a bottleneck. Separate groups require explicit configuration for separate bottlenecks. Lane/session replacement within an unchanged group does not reset or duplicate its controller. Address/binding changes discard stale path measurements through that owner.

Charge outer IP bytes, including IPv6 and UDP headers, for each successful physical transmission of data, repair, probes, abandonment, and lane retirement. Set the controller's maximum segment size from the effective outer IP ceiling and its initial window to ten such datagrams. Use BBRv3's TCP-style offload budget of three send quanta (November 10 amendment: workers each claim up to one quantum per batched send and the receiver acknowledges every 16 datagrams, the queueing the draft's TCP budget describes; one quantum left loopback senders window-limited, bench-log.md) and its delivery-rate sampling rules, with shared delivered-byte counters and per-transmission send metadata. ACK duplicate suppression must precede sampling. A repair and its late original are distinct delivered transmissions for bandwidth accounting, while their frame bytes are delivered only once. Keep application-limited and host-queue-limited observations distinguishable. Retain PMTU provenance per successful transmission. An ACK whose newly delivered transmissions are all PMTU probes must not establish BBR's three-round bandwidth plateau: probe cadence is not application supply. Mixed DATA/probe samples remain eligible. This transport-specific exclusion does not mark an application-limited bubble or exclude probe bytes from delivery, loss, RTT or congestion accounting. [S11]

The controller owner serializes send/ACK/loss reports from lane owners and issues byte grants covering both pacing and inflight limits. Reserve inflight credit before granting it. Grants expire for future sends after 100 microseconds, but reserved credit is not reusable until the worker reports sent and unused bytes; expiry alone must not double-spend it. Check grant validity with a fresh timestamp immediately before each nonblocking syscall. A call that starts within its grant interval can return after expiry; still account for every successful physical transmission, retaining the pre-syscall timestamp for its successful prefix in sent history and delivery sampling. A timestamp taken after the call returns can be later than that packet's ACK if the sending thread was descheduled. The socket API checks permission and captures time after message construction and again before a retry without GSO; a failed first attempt cannot lend its timestamp or permission to the retry. Failed/partially successful `sendmmsg` submissions return only unsent credit, and each successful GSO segment is a separate transmission. Bounded report queues must retain accounting events: a full queue stops further grants/sends until reports drain, rather than dropping inflight updates.

The first shared-owner implementation issued per-batch grants from the controller owner, awaited every grant's report, and committed sends in timestamp order before applying feedback. The replacement below supersedes it; git history and bench-log.md keep its description and measurements.

**Replacement sender (November 9 amendment; implemented).** The batching cost has been measured: one quantum per owner round trip and an ordered commit that waits for the slowest worker cap delivery far below the gates, while a diagnostic build without the shared sender recovers most of the pre-integration rate (bench-log.md). The replacement keeps one congestion budget per path group, accounting for every successful transmission including partial sends, exact send-time delivery sampling, and each packet's send before its ACK. It removes per-batch grants, the shared sampling slab and ordered commits:

- The controller owner remains BBR's only writer. After each bounded feedback pass it publishes, per group, the pacing rate, congestion window, send quantum, PTO probe allowance and a delivery snapshot: delivered bytes, delivered time, first-send time and the application-limited marker. Workers read the publication with a sequence check and no lock; a torn read retries.
- Inflight is one atomic counter per group. Immediately before a nonblocking syscall a worker adds its prepared bytes, but only if the sum stays within the published window; PTO probes may exceed it as today, still charged. It also claims pacing credit from the group's atomic next-send time, at most one quantum and 64 maximum datagrams per claim. A claim made after that time keeps the lateness, up to half its own interval (November 26), so a worker that sleeps until its turn still sends at the published rate; an idle group saves up no more than half a claim. After the syscall it removes unsent bytes from inflight. Unused pacing credit is not refunded.
- Each successful transmission records, in its lane's sent history, the delivery snapshot it read, its pre-syscall time and the inflight total after its own charge. Sends never wait for other workers' reports. A send charged from zero inflight restarts the delivery interval at its own time, as in draft 07, and stamps the restart with the publication's ACK count. Later sends use that restart instead of the published times until a publication with more ACKs supersedes it; the published snapshot alone would lose the restart whenever a late ACK precedes the next publication.
- The lane's transmit owner applies ACKs and losses to its own history, which orders every packet's send before its ACK. It releases inflight through the atomic and queues one bounded report per ACK for the controller: newly delivered and lost bytes, the original receive time, and the send record of the newest newly acknowledged packet. The controller computes the draft-07 rate sample from that record and its own delivered counter, as for a single sender. Loss reports carry lost bytes and their send records likewise.
- Each worker has a bounded report ring. A full ring stops that worker's sends; accounting is never dropped. PTO, ProbeRTT, stalled-PTO settlement and PMTU provenance keep their present meaning and act through the published window and probe allowance.

Before any rate sweep, show equivalence with the ordered sampler: extend the 4,374-case chronological oracle and the draft-07 vectors to concurrent workers, including partial sends, reordered reports and losses.

The implementation differs from the outline above in these details. Records are 64 bytes in a per-worker slab of 65,535, addressed by the handle each sent-history entry keeps; that handle also keys the worker's recovery journal. Each worker has one bounded report, returned after the controller applies it. (November 19: an ACK is one report whatever it covers. A lane settles an ACK in passes of at most 64 packets, releasing their inflight charge and frame coverage as it goes, and adds up what the controller needs: settled packets, newly delivered bytes, the newest send record and whether anything but a path-MTU probe was delivered. Only the pass that ends the ACK sends the report. Until then each pass was a report of its own, so a lane could settle 64 packets per round trip with the controller owner, and a lane whose ACKs grew past 64 packets fell behind: at about 100,000 packets a second per lane, with workers that sleep between events, two thirds of the bytes waited 2 to 10 ms for their release while round-trip samples read under 0.2 ms, and each lane stopped near 1 Gbit/s. bench-log.md.) A PTO round's allowance travels with its probe command, and workers drop commands from a round older than the published one. Each successful syscall also sends the controller owner a summary of its packets for the PTO timers, MTU and window-use evidence. A probe takes the place of an unclaimed DATA plan, which keeps its reservations. A claim refused by a full window retries after 50 µs.

Application-limited bubbles follow draft 07's prerequisites without a shared queue length (November 10 amendment). Each worker counts its unsent fresh bytes per path group and holds one bit in the group's atomic mask while it has any. New data that finds the mask empty, inflight below the published window, none of the worker's own frames waiting for repair, and no admission refused since it last held unsent data marks the bubble at the published delivered count plus inflight. Sends stamp their records application-limited until the published delivered count passes that marker; ProbeRTT's bubble still comes from the controller's sampler, and a send joins either. A later mark replaces an earlier one, as in the draft. A worker cannot see other workers' pending repairs. A probe or other control datagram claimed while the mask is empty marks the bubble the same way (November 26): an idle session's liveness probes are one small datagram a second, and unmarked they ended Startup within three seconds of the handshake, so the first load climbed from a few Mbit/s. Without this, ACKs of sparse traffic before a load counted as full rounds and could end Startup before any load arrived (bench-log.md).

When a claim submits its entire prefix, retain the prepared but never-attempted suffix with its original packet numbers, payload spans and reservations. Keep payload source slots stable until that suffix is consumed or discarded. After the send completes and no job owns the plan, compact consumed metadata and append waiting frames within the existing frame, datagram, byte and turn budgets. Preserve every retained packet's bytes and length; append new datagrams rather than extending its final packet. Defer refill across allocator gaps so each request retains consecutive packet identities. A partial or failed socket attempt discards the remaining plan and retries unsent frame ranges with fresh numbers. Expiry, PMTU shrink and connection retirement cancel every reservation belonging to a discarded plan. Control packets that overtake a retained plan require fresh identities before DATA submission; canceled numbers are never reused.

Initially pace in userspace using monotonic deadlines and `timerfd`, without requiring an `fq` qdisc or host networking changes. Workers send only with current grants. Cap the combined outstanding burst allowance at the smaller of BBR's send quantum and 64 maximum-size datagrams, spread across workers; GSO aggregates obey that limit too. Under the replacement sender this cap applies to each pacing claim instead; claims from several workers overlap only as far as the shared pacing clock allows. Timestamp at successful nonblocking socket submission and bound queued socket work. This is a testable baseline; kernel pacing remains a measured optimization. [S11]

ACK-only and PROBE_REPLY traffic can proceed without data-window credit to avoid feedback deadlock, but share a separate 4 MiB/s ceiling per path group with a 16-datagram burst. Coalesce pending ACKs and discard stale feedback when bounded queues fill; do not invent delivery progress. Handshake messages use the per-session one-per-second retry/reply limits and this same control ceiling. This is a ceiling, not a fixed send rate. All these bytes remain visible in counters. Under the replacement sender, each receive owner was to send its ACKs on its own transmit lane rather than through worker 0, spreading ACK reception across the peer's workers, under a control ceiling of 4 MiB/s plus 1/32 of the outer bytes it received for the sessions it acknowledges over the same interval. Sending from receive owners was measured on November 10 and rejected (bench-log.md), so worker 0 still sends every ACK. The ceiling follows the received traffic since November 19: each ACK reaches worker 0 with the outer bytes its lane received since the lane's previous ACK, a thirty-second of them is control the path group may send beyond the 4 MiB/s, and an idle group keeps at most sixteen maximum-size datagrams of that allowance. At 20 Gbit/s each way ACKs alone take about 4 MiB/s. Handshake limits are unchanged. Worker/controller scheduling must give bounded service to feedback, fresh frames, and repairs; sender queue expiry drops whole unsent frames where possible.

BBRv3 receives receiver-pressure losses as well as network losses; no static 5 Gbit/s pacing rate is inferred from deployment measurements. Keep outer ECN disabled and outer DSCP zero in v1, preserving inner fields. ECN needs an explicit wire feedback extension before enabling it. Controller-disabled modes are confined to isolated experiments and cannot pass production acceptance. The real-NGN throughput and latency profile, including random and burst loss and competing traffic, remains a release gate.

# 10 Linux dataplane

Create Ethernet TAP devices using `IFF_TAP`, `IFF_NO_PI`, and multiqueue support. Internal `IFF_VNET_HDR` metadata permits byte-exact local USO/TSO writes without changing wire frames or requiring peer negotiation. Runtime reads enable partial checksums and UDP/TCP segmentation where supported. Validate and remove metadata before
transmitting any frame. A wire representation of inner offloads remains a negotiated extension. Configure offloads explicitly and record their effective state. [S2]

**No async runtime.** The dataplane is plain threads over `std` and `libc`, not `tokio` or another async runtime. The workload is a handful of always-busy sockets and one TAP fd, not many idle connections, so readiness notification and task scheduling are pure overhead. Tokio's UDP API issues one syscall per packet and has no `recvmmsg`, `sendmmsg`, UDP GSO, or UDP GRO support; using those means dropping to `AsyncFd` plus `libc`, leaving the runtime as nothing but an event loop. Its work-stealing scheduler moves tasks between cores and defeats the one-worker-owns-its-buffers model below, and its 1 ms timer granularity is too coarse for pacing at hundreds of thousands of packets per second. Tailscale's WireGuard work and quinn's UDP layer both ended up on raw batched sockets for the same reasons. [S18] Workers are pinned threads that wait in `epoll_wait()` on sockets, TAP queues, `eventfd`, and `timerfd`; receive calls are nonblocking and batched. Section 9 fixes userspace pacing as the baseline.

Hot paths must not allocate or take locks. Keep protocol state under one worker's exclusive ownership and exchange work through bounded queues. State transitions use supplied monotonic timestamps and make no syscalls. Obtain time and randomness outside those transitions; randomness is needed only for establishment. Test allocation counts and measure state-transition costs before claiming speedups.

Minimize hot-path syscalls with preallocated buffer pools, bounded descriptor rings, nonblocking I/O, `sendmmsg()`, `recvmmsg()`, UDP GSO, and UDP GRO where supported. Batch queue notifications and arm timers only when the next deadline changes. Use fewer system calls and fewer full stack traversals per byte. GSO and GRO fallbacks must preserve correctness when an interface, driver, or binding scope cannot support them. [S12]

On UDP GRO receive, split the buffer into its logical datagrams using the returned segment metadata and validate each datagram, including its cookie. A coalesced receive buffer is not one large protocol packet.

Keep frame buffers and reassembly slots owned by one worker. Retain references for repair and use scatter/gather I/O where it avoids extra payload copies. Measure whether packing into contiguous buffers or gathering slices is faster on target machines. Ordinary TAP and socket I/O still involves kernel copies.

Use zero-copy operations where ownership and the platform permit them. Queue and
buffer sizes may increase when controlled measurements show better performance;
keep explicit bounds, include reserved storage in the memory ceiling, and check
latency and overload behavior alongside throughput.

Start with a small worker count and several stable transmit lanes. Measure NIC queue counters, reuseport distribution, softirq CPU, and cross-worker traffic. Optional reuseport steering can align session/lane ownership with receive workers, but must not route all traffic for a session to one core merely because the cookie is shared. [S3, S4]

**Worker ownership and routing (v1).** A worker owns each transmit lane's packet state and each receive lane's reassembly, frame windows, and TAP-write queue. Keep an explicit connection-tag/lane-to-owner table; reuseport hashing is a delivery optimization, not the source of protocol identity. First reception registers a remote lane with the session control owner before admitting its data. Assign its owner as `cookie_low32.wrapping_add(u32::from(lane_id) - 1) % session_queue_count`, using the cookie's low word in network byte order, so consecutive lane IDs and single-lane sessions spread across workers independently of reuseport collisions; bound pending registration buffers and drop excess without ACK. Bind each endpoint's entire reuseport group on the control worker in worker-index order, then transfer descriptors through bounded control queues. A failed bind closes the partial group before retrying. Classic reuseport BPF uses the same wrapping sum modulo the global worker count; failure retains ordinary hashing. Registration, handshake packets, mixed-cookie GRO and sessions with fewer queues retain the forwarding fallback. Do not bind receive lane identity to a source tuple or reject packets because that tuple changed. Check retirement before allocation. Established DATA normally remains on its registered receive worker. If a packet arrives elsewhere, forward the complete datagram to that owner rather than creating another reassembly table. ACK and origin-1 abandonment go to the named local transmit owner; origin-0 abandonment and retirement go to the remote receive owner. Validate all records before dispatch, and apply datagram acceptance on the receive owner.

Use one bounded SPSC queue per ordered producer/consumer worker pair, initially 1024 entries each. The local-owner case needs no queue. Batch handoffs and signal the destination's nonblocking `eventfd` after publishing each batch; `EAGAIN` means a wakeup is already pending. The destination drains its eventfd and all incoming queues before sleeping, so enqueueing work cannot rely on unrelated socket traffic to wake it. A full DATA queue drops the datagram without ACK; a full ACK queue may drop feedback and let bounded recovery handle it. Control commits/retirements and congestion-accounting reports must be retried with backpressure, never silently dropped. Workers keep draining inbound queues while retrying; they must not block waiting for space in each other's queues. Tag every queued event with its connection identity and discard stale events after a commit barrier. Queue ownership remains single-producer even with four workers; no queue accepts writes from two producers.

There is no encryption or per-packet cryptographic authentication pass. The implementation should not introduce transformation buffers or worker handoffs that exist only to support such a stage. Preserve ordinary UDP checksums and use hardware/kernel checksum support.

Avoid assuming every frame is host-generated TCP. Forwarded Ethernet frames, inner IPv6 extension headers, non-IP payloads, and unavailable offloads must remain supported.

**Local TAP read batching.** A worker may submit up to 64 nonblocking `READV` operations through a private io_uring, borrowing existing pool buffers. Keep virtio metadata separate from Ethernet bytes. Runtime TAPs enable Internet-checksum offload and complete partial checksums in place after validating offsets and frame bounds, matching [skb_checksum_help](https://github.com/torvalds/linux/blob/v6.8/net/core/dev.c#L3088-L3107). UDP L4 super-frame reads use both USO flags; TCP reads use TSO4/TSO6 with classic ECN support. Older kernels without USO retain TCP and checksum offloads. Select the lane on the reader and hand the whole input to its transmit owner once. Retain raw input in the existing pool and expand at most 64 frames or 64 KiB per worker turn, yielding between complete frames. Preserve source order within each transmit lane and rotate the first session each turn. Keep the original deadline and connection tag. Borrow the original payload and rewrite only each segment's header where possible; use bounded compact slabs for ordinary frames and headers beyond the reserved header capacity. Keep sources alive through expansion and the last frame reference, including partial sends and later repairs. Charge retained source bytes once, charge slab high-water bytes until recycle, and reserve source/frame metadata against the existing byte, frame and startup-memory limits. Per-lane pending FIFOs preserve admission order across bounded turns; round-robin lane service must not scan every frame behind a blocked batch. For TCP, preserve options, advance sequence numbers, retain FIN/PSH only on the last segment and CWR only on the first, matching [Linux TCP segmentation](https://github.com/torvalds/linux/blob/v7.0/net/ipv4/tcp_offload.c). Adjust UDP/TCP checksum seeds for the new transport length as in [Linux UDP segmentation](https://github.com/torvalds/linux/blob/v6.8/net/ipv4/udp_offload.c#L297-L333); preserve IPv4 options, VLANs and supported IPv6 extensions. Consume every accepted completion before forwarding or releasing those buffers; preserve read order and the RX reserve. Use ordinary reads when ring setup or the operation is unavailable. No SQPOLL or persistent reads cross worker turns. An unrecoverable outstanding-request failure must not return borrowed memory. [Linux 6.8's NOWAIT path](https://github.com/torvalds/linux/blob/v6.8/io_uring/rw.c#L684-L697) disables retry, and [io_uring_enter](https://man7.org/linux/man-pages/man2/io_uring_enter.2.html) reports submissions separately from completions. TAP writes do not use the ring: batching single-frame writes through it was measured on November 27 and rejected (bench-log.md).

Transmit quotas divide the session limit among the union of TAP readers and
transmit owners: `max(queue_count, min(worker_count, tx_lanes))` workers.
Charge each source and produced frame to the worker retaining it. A foreign
source exchanges ownership with an empty owner buffer; the empty buffer
returns the reader's credit without copying payload. Keep transfer credits
charged until the return is consumed. Bound each owner's input queue to 128
entries and reject excess; source handoff must not create a second independent
reservation budget. When other workers also transmit for the session, a
reader stops reading its TAP an eighth of its pool before admission would
refuse foreign sources (November 12 amendment): otherwise owners that also
read TAP queues fill their pools with their own reads and refuse other
readers' handoffs, and few flows deliver less as the offer rises (bench-log.md).

**Local TAP coalescing.** Within a bounded receive flush, combine compatible complete UDP frames into a USO write or consecutive TCP data frames into a TSO write by borrowing their payloads. Preserve up to two 802.1Q/802.1ad tags, including VID and PCP/DEI, and require identical tag stacks within a group. Validate original checksums and exact header/length relationships. IPv4 requires DF and consecutive IDs. UDP permits no IP options or extensions. TCP permits IPv4 options and IPv6 hop-by-hop, destination and type-4 routing headers within a 128-byte header bound; active SRH checksum validation uses Segment List[0]. TCP requires matching ACK numbers, windows, options and flags, with consecutive sequence numbers. ECE is preserved; PSH closes the group. Other control/reserved flags, empty payloads and noncanonical zero checksums retain ordinary writes. Preserve per-flow order, including barriers at incompatible frames in that flow. Keep every selected slot on transient write failure and release only selected slots on success or permanent failure. Do not wait for more frames. Disable only the rejected offload on a queue after EINVAL/EOPNOTSUPP and retain ordinary writes. This changes neither packet admission nor the 100 ms receive deadline.

**Experimental extension:** transport a negotiated, normalized representation of supported inner GSO and partial-checksum metadata, reconstructing it at the destination TAP. This could avoid segmenting and later coalescing inner packets in userspace. It is not a prerequisite for correctness or the first interoperable format. Validate metadata, cap aggregate size, and test bridge/OVS forwarding and loss behavior. Never interpret an ordinary oversized Ethernet frame as a GSO object. [S13]

# 11 Ethernet device behavior

Preserve source/destination MAC addresses, EtherType or length fields, payload, VLAN tags, and frame boundaries. Do not rewrite MAC addresses to the TAP's own address. Support IEEE 802.3/LLC traffic such as IS-IS and normal multicast and broadcast behavior.

VLAN-tagged frames are the normal deployment workload; untagged IP-containing
frames are uncommon. Performance validation must use tagged traffic as a
primary case, including single-tag and stacked-tag paths, rather than infer
its throughput from untagged-IP results.

Support 802.1Q and 802.1ad tags, including stacked tags and PCP/DEI bits. The Linux TAP path can materialize a VLAN tag from skb metadata into the bytes returned to userspace; tests must exercise this path rather than assuming all tags were already in-line. [S14]

Distinguish inner interface MTU, ordinary Ethernet-frame size, and an offloaded GSO object. MTU 2400 corresponds to 2414 bytes without VLAN tags and 2422 bytes with two tags, excluding FCS. Account separately for TAP metadata. Negotiate and enforce frame and aggregate limits; v1 supports MTU up to 9000 and up to two VLAN tags within its 9022-byte frame ceiling.

The daemon must allow Linux bridge or OVS to own forwarding policy. It need not implement an FDB, STP, or VLAN access/trunk policy. Reserved link-local traffic is transported if delivered to the daemon; bridge/OVS policy may consume or filter it before that point. [S15, S16]

The following independent configurations should work with existing bridge devices:

| Attachment | Example |
| - | - |
| Linux bridge | `ip link set tap0 master br0` |
| OVS system port | `ovs-vsctl add-port ovs0 tap0 -- set Interface tap0 type=system` |
| VLAN upper | `ip link add link tap0 name tap0.100 type vlan id 100` |
| Macvlan upper | `ip link add link tap0 name mv0 type macvlan mode bridge` |

These examples do not imply that all attachments can coexist on the same lower device. Preserve normal Linux stacking constraints. The daemon retains the TAP file descriptors when OVS uses it as a system port. [S16, S17]

**TAP creation decisions:** accept `Option<MacAddress>` for the interface MAC.
`MacAddress` is an in-tree checked type that rejects the all-zero address and
multicast addresses, including broadcast. Both globally and locally administered
unicast addresses are valid. `Some(mac)` sets that address during setup.
For `None`, read the current UTS hostname with `gethostname` and hash the exact
bytes `<hostname>\0<interface name>` using in-tree SHA-256. Include one NUL
separator, no trailing NUL, and no case normalization. Map the first three digest
bytes `h` to `[0x60, 0xa4, 0x34, 0x40 | (h[0] & 0x0f), h[1], h[2]]`, within
Menhera's `60:a4:34:4x:xx:xx` MAC-M range. Hostname lookup failure aborts creation without a
random fallback; an explicit MAC bypasses lookup. The 20-bit suffix can collide,
and identical name pairs produce identical addresses. Configure explicit MACs
to resolve duplicates on the same Ethernet network. Name changes affect future
creation only; existing devices retain their MAC.

The library sets the configured MTU and chosen MAC but never brings the
interface administratively up. The caller or a network manager such as
systemd-networkd or ifupdown owns administrative
state, addressing and bridge membership. Carrier remains under transport
control and is independent of administrative state. Queues can move out of the
`Tap` into their owning workers; any queue can set carrier for the device. The
interface MAC does not replace source or destination MACs in transported frames.

**TAP lifetime and identity:** once published, a TAP must remain present for the
daemon's lifetime. Peer failure, socket errors, worker recovery, configuration
updates and transport reconnects must not delete or recreate it. Removal requires
an explicit instruction to remove that interface; shutdown or restart alone is
not such an instruction. Preserve device identity, MAC, bridge/OVS membership and
VLAN/macvlan children. Session failure may change carrier, never device lifetime.

External interface renames are supported and authoritative. Treat the configured
TAP name as its creation name, not its identity. Keep using the existing queue
descriptors and device identity after a rename; never rename it back, recreate
the old name or attach to another device that later acquires that name. Renames
must not change the MAC, session association or forwarding behavior, including
across descriptor handover.

Support an external process moving a TAP into another network namespace when
the kernel permits it. Continue using its open queue descriptors; keep transport
workers and UDP sockets in their existing namespace. Never move the TAP back,
recreate its old name or change the destination namespace's network policy.
An ifindex can change during a move or be reused in another namespace, so it
alone is not device identity. The external administrator owns any required
administrative-up or attachment changes. A move may interrupt traffic while
the device is down; resume forwarding when usable without discarding the session.
If the kernel rejects a move, leave the existing TAP untouched. Destruction of
the destination namespace or explicit external device deletion is device removal,
not a move that can be made transparent.

**Required restart support:** retain and hand over TAP queue file descriptors
across daemon re-exec without a last-descriptor-close gap. TAPs and their existing
attachments must survive; UDP sockets may close and be recreated. Follow
rs-l2tpd's descriptor-preservation approach: it preserves L2TP tunnel sockets,
while UnQuic preserves TAP descriptors. Optional systemd descriptor storage may
also retain descriptors across a crash for the next process to adopt. The daemon
handles descriptor announcements, environment variables and re-exec; the library
receives explicitly supplied, validated descriptors. Define and version the
handover format before implementing adoption, and retain the original descriptors
if preparation or exec fails. Preserving TAPs does not itself preserve userspace
transport state or guarantee uninterrupted forwarding.

**Handover format, version 1 (November 10; implemented).** A termination
signal that reaches the new image before it installs its handlers ends it
without cleanup; the persistent TAPs remain for the next start.
It follows rs-l2tpd's adoption protocol with TAP queues in place of sockets.

- Persistence. Created TAPs are marked persistent (`TUNSETPERSIST`), so closing
  every descriptor (a crash, a failed adoption, shutdown) never removes them.
  Only an explicit removal instruction clears persistence and closes the
  queues. A later start attaches to a persistent TAP of the configured name only
  when it is a multiqueue TAP without packet information owned by this user;
  otherwise startup fails rather than adopting another device.
- Trigger. `unquic restart <pid-file>` checks the PID file as `rs-l2tpd
  --restart` does and sends the daemon SIGUSR2. SIGHUP has the same effect
  (November 27), so a restart is also how the daemon reloads its
  configuration file.
- Probe. Before anything stops, the daemon runs the resolved executable with
  `adopt-version`; it must print exactly `unquic-adopt 1` and a newline and
  exit 0 within three seconds. It then runs the executable with `check-config`
  and the configuration file's path, which must exit 0 within three seconds
  (November 27): the successor judges the file, because an upgraded binary
  may read keys the running one does not know. Any other result keeps the
  running daemon unchanged and is logged.
- Exec. Workers stop and UDP sockets close; TAP queue descriptors stay open.
  The daemon execs the same arguments with the queues as descriptors 3 onward
  in configuration order, session by session and queue by queue, announced
  with `LISTEN_PID`, `LISTEN_FDS` and `LISTEN_FDNAMES`. Each name is
  `tap.<queue>.<queue count>.<session name in hex>`, since colons separate
  the names. `UNQUIC_REEXEC` is
  `1:<pid>` and `UNQUIC_PIDFILE` carries the published PID-file state. The
  descriptor shuffle runs in a thread with a private descriptor table, so a
  failed exec leaves the caller's table unchanged and the daemon restarts its
  workers on the original queues.
- Adoption. The new process accepts the announcement only when the marker
  names its own PID. It adopts a configured session's queues when the
  announcement names that session with the configured queue count and
  carries every one of its queues, each a multiqueue TAP without packet
  information per `TUNGETIFF`, all reporting one device; it adopts them
  without renaming or changing MTU, MAC or administrative state, and reports
  readiness as soon as every session has its queues. Since November 27 the
  configuration may have changed between the two images, so the new process
  closes every other announced queue, which leaves those persistent TAPs in
  place, and creates or reattaches by name the TAP of each session that
  adopted nothing: a session that is new, or whose queue count changed. A
  session that left the file keeps its device until an explicit removal. A
  malformed announcement or a descriptor that is not such a TAP queue is
  still a startup failure. Until November 27 any missing, extra or mismatched
  descriptor was one.

**No production panics:** production library and daemon code must not panic.
Validate fallible inputs and operations, propagate or handle errors, and preserve
TAP ownership while recovering from transport or worker failures. This includes
implicit panics from indexing, arithmetic and unchecked `unwrap`/`expect` calls;
invariants must be proven or checked without panic. Aborting on panic or catching
an unwind is not a substitute. Test assertions are allowed. Audit existing code
and inject failure cases before claiming this requirement is met.

# 12 Configuration and operations

Separate daemon-wide resource limits, named receive endpoints, peer transport configuration, and per-session Ethernet configuration. One peer may carry multiple sessions; shared lanes or separate lane pools must still observe the appropriate aggregate congestion budget.

An illustrative configuration shape follows. Names and default values are proposed, and the cookie is a placeholder. The file is TOML, parsed with `serde` and `toml` under the `bin` feature; the library core takes already-parsed values and never touches the file.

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

The core configuration and transport use raw IPv6 addresses. The optional `dns` layer depends on exactly `iphost v0.4.4` and uses its `IpHost`/`FQDN` types and resolver; do not duplicate hostname parsing. It supplies resolved IPv6 candidates to the core from a helper thread. The daemon enables this layer for its TOML host fields. A core peer may initially have no address, so TAP creation and readiness never wait for DNS. Hostname values and resolver locks/allocations stay outside packet-processing workers. Each peer references a named endpoint containing its local listen address, fixed port and optional binding device. The daemon creates a receive socket set per endpoint; different endpoints may use different ports or VRFs. Peer `host` and `peer_port` specify the remote destination. See [config-model.md](../config-model.md) for the configuration shape. Define scope identifiers for link-local literals if those addresses are supported. Cookie changes are explicit administrative operations; do not silently replace a configured cookie during reconnect.

Resolver selection must be configurable. `iphost`'s `ipv6`, `ra`, and `dhcpv6` modes bypass system resolvers and must work without `/etc/resolv.conf`. Using FQDNs or enabling the `dns` feature does not imply use of the system resolver. Do not silently fall back to the system resolver when a mode that bypasses it was selected. IPv6-literal endpoints require no resolver.

Expose per-session, per-peer, and per-lane counters for delivered frame bytes, outer bytes, repairs, duplicates, expired frames, queue drops, reassembly occupancy, RTT, feedback delay, pacing rate, bytes in flight, and path-MTU state. Distinguish malformed/unknown-cookie packets from operational loss without logging secrets. Keep counter sets with their worker owners and publish batch totals where possible. Updates use Relaxed atomics and control reads use Acquire; snapshots sample fields independently and never serve as synchronization for transport state. RTT and feedback delay use nanoseconds, pacing uses outer IP bytes per second, and byte/occupancy gauges state their units.

Record kernel version, CPU model, active cores and frequency, NIC/driver, queue mapping, offload state, binding scope, and effective socket-buffer limits in diagnostic output. Include socket overflow and softnet/NIC drops in performance investigations.

**Report as implemented (November 27).** On SIGUSR1 the daemon prints its version, the kernel release and the number of CPUs it may use; the CPU model, its clock and the allowed CPU list; the kernel's socket-buffer ceilings; and for each underlay device (an endpoint's bound device, or the device a peer's current address routes through) its driver, MTU, channel counts, poll settings and the offloads that matter here. It logs these host lines once at every start as well, after it has reported readiness. In the report then come the counters of every worker, session (with its state, carrier and generation), lane and peer, under their configured names. With a PID file it also writes the report to `<pid-file>.status`, which `unquic status <pid-file>` requests and prints. Effective socket-buffer sizes and fallbacks are among the worker counters. A device behind a sub-interface or inside a container reports that interface's driver, since the card below it is not visible there. For queue mapping the device line gives the channel counts, the header fields the card hashes UDP over IPv6 by (`udp6_hash`) and, where the driver counts them, the packets each receive queue has taken (`rx_queue_packets`). Which receive queue one flow lands on is not in the report: the kernel records a socket's receiving CPU and NAPI instance only for connected UDP sockets, and receive sockets accept any source (section 5).

Bound every queue, ACK history, incomplete-frame table, completion cache, and retained transmit-buffer set. Define behavior on allocation pressure, device removal, interface renaming, DNS failure, path change, and daemon restart. Configuration reload must preserve unrelated sessions.

**Reload as implemented (November 27).** A reload is a restart through the handover of section 11: the daemon checks the file with the successor binary, then re-executes on it. This preserves less than the requirement above asks for. An unrelated session keeps its TAP device, with its ifindex, MAC, attachments and upper devices, but its transport state restarts and it reconnects, so its forwarding pauses until a new handshake completes; that pause is not yet measured. Workers fix their per-session and per-peer state when they start, and changing sessions inside running workers would put that state behind new synchronization on the forwarding path. Revisit if a deployment with many sessions needs reloads that do not interrupt the others.

Keep privileges limited to what is needed to create/configure TAPs and bind sockets; allow attaching to appropriately provisioned devices. The daemon must run directly without a service manager. Future optional systemd integration may implement notification and descriptor-store protocols directly over Unix sockets with descriptor passing, without linking against systemd or D-Bus libraries. Keep this integration in the daemon and preserve the library I/O boundary. DEB/RPM packaging may supply service units and distribution-specific installation hooks; these must not become prerequisites for standalone operation. The exact privilege model is an implementation decision.

**Privilege model as implemented (November 27, reversible).** The daemon needs three capabilities and nothing else of root: `CAP_NET_ADMIN` to create and configure TAPs, set carrier and queue length, and force socket buffers past the kernel's ceilings; `CAP_NET_RAW` to bind sockets to a device and for the RA resolver; `CAP_NET_BIND_SERVICE` for ports below 1024. The printed unit runs it as root with exactly those in `CapabilityBoundingSet=` and with `NoNewPrivileges=yes`. A dedicated user was rejected for the unit: it would need the same capabilities made ambient and a provisioned directory for the PID file, for no smaller set of powers. The unit adds no file-system sandboxing, because the configuration and PID paths are the operator's.

**Service-manager integration as implemented (November 27).** When `NOTIFY_SOCKET` is set the daemon speaks the notification protocol itself over that Unix socket. Once its TAPs are ready it sends a duplicate of every TAP queue descriptor with `FDSTORE=1` under the queue's handover name, then `READY=1`; it sends `STOPPING=1` when asked to stop. A start that receives descriptors from the manager (`LISTEN_PID` naming it, without the re-exec marker of section 11) adopts them by the handover's rules. It is more forgiving than a handover in one way: a stored set it cannot use at all is closed and ignored, because the manager would pass the same set to every restart. For each queue it does not adopt it sends `FDSTOREREMOVE=1`, then a `BARRIER=1` pipe, and waits for the manager to close the pipe before it attaches any TAP by name: a device with a stored queue still attached refuses that attachment. The effect is that queues stay attached across a crash and across the manager's restart of the service, and a clean stop, after which the manager empties its store, closes them.

## 12.1 Startup readiness and optional systemd unit

Readiness means that all configured TAP interfaces exist, whether newly created or adopted through descriptor handover. Report readiness exactly once after this condition holds. Do not report success while any configured TAP is missing. TAP carrier may remain down; readiness does not require DNS resolution, an underlay address or route, a binding interface or VRF to appear, a peer handshake, or working forwarding. TAP creation and adoption must therefore proceed independently of underlay socket setup and peer establishment. Later session degradation changes carrier and diagnostics, not the completed startup readiness signal.

Follow rs-l2tpd's daemon startup model: double-fork, let the original parent wait for the daemon's readiness report, and exit that parent successfully only after all configured TAPs exist. If startup fails or the daemon dies before readiness, the parent reports failure. Any init system, supervisor, or launcher can wait for this parent exit status; daemon operation and this readiness signal do not require systemd or a notification service. Publish the daemon PID file before the parent reports success. Keep process management, PID-file handling, and readiness reporting in the daemon; the library exposes the TAP state needed to determine readiness without using files, environment variables, or stdio for that report. Foreground operation remains available for launchers that supervise the process directly.

The future optional systemd integration consumes this same parent-exit readiness signal. When used, the embedded unit and packaged copies must share one template: `Before=network.target` in `[Unit]`, `RequiredBy=network.target` in `[Install]`, and `Type=forking`, `PIDFile=`, `ExecReload=` (the binary's `restart` on the PID file), `TimeoutStartSec=infinity`, `Restart=on-failure`, `NotifyAccess=all` and `FileDescriptorStoreMax=4096` (for the descriptor store of section 12; the daemon is a grandchild of the started process, hence `all`), `CapabilityBoundingSet=CAP_NET_ADMIN CAP_NET_RAW CAP_NET_BIND_SERVICE` and `NoNewPrivileges=yes` in `[Service]`. The lines from `ExecReload=` on were added on November 27. Enabling the unit makes `network.target` require the service, so startup through `network.target` pulls in the daemon, the ordering makes the target wait for the configured TAPs to exist, and a daemon that fails to start fails the target. `network-online.target` is not named: systemd orders it after `network.target`. The service must not require, want, or be ordered after `network.target`, `network-online.target` or any wait-online service; the daemon must not wait for connectivity that may itself depend on those TAPs. The user set these lines on November 26; before that the unit named both targets.

# 13 Performance budget

Use delivered inner bytes per second as the headline result and report the precise measurement layer. Record outer IP bytes and repair/control bytes separately. Do not compare TCP payload throughput with Ethernet or outer-wire throughput without conversion.

For illustration, 5 Gbit/s of inner IP traffic requires the following rates when packets are full-sized. MTU 2400 is an example larger-MTU test point, not an operator-specified requirement:

| Inner MTU | Inner frames per second | Outer packets per second with two per frame |
| - | -: | -: |
| 1500 | 416667 | 833333 |
| 2400 | 260417 | 520833 |

Assuming packing delivers an average of 1350 inner IP bytes per outer packet, the outer rate would be about 463000 packets/s. This average is a planning assumption below the 1384-byte frame-data ceiling for a 1500-byte outer path; actual efficiency depends on Ethernet overhead, frame sizes, record boundaries, and partial batches.

At 5 Gbit/s and RTT 4.5–7.5 ms, the bandwidth-delay product is approximately 2.81–4.69 MB per direction. Retaining 20 ms of payload for recovery would require about 12.5 MB per direction before metadata and copies. Bounds should scale with the configured memory ceiling and measured path, not with arbitrary tiny packet counts.

Two 2 GHz cores provide approximately 8640 aggregate CPU cycles per outer packet at 463000 packets/s. That budget includes their kernel and userspace processing and is not evenly available if a queue concentrates work on one core. Full-duplex 5 Gbit/s in each direction roughly doubles packet work.

At an assumed 90 percent effective encapsulation efficiency, delivering 5 Gbit/s needs about 5.56 Gbit/s of outer traffic. Adding repair traffic equal to 10 percent of original transmissions raises this illustrative demand to about 6.11 Gbit/s. These are arithmetic budgets, not measured results.

The local container acceptance requirement is at least 20 Gbit/s of delivered inner goodput in each direction simultaneously at inner MTU 1500, with CPU use reported. This requirement provides processing headroom for the 5 Gbit/s real-access target. Both require measurements through the complete transport; codec or socket microbenchmarks cannot establish either result. Existing WireGuard implementations already use substantial batching and offload optimization. [S18]

## 13.1 Top-down budget for 20 Gbit/s on a low-power box (November 13 amendment)

Targets include four-core boxes of the R86S class. This budget starts from
what such a box supplies and divides it among the operations each frame
needs. The hardware figures are assumptions until measured on the box
itself: four cores at 2.0 GHz base and 2.9 GHz burst, and single-socket
LPDDR4x memory.

**Supply.** Four cores give 8.0–11.6 billion cycles a second, between base
and burst clocks. Keeping a tenth for the kernel's housekeeping, interrupts
and management leaves 7.2–10.4 billion.

**Demand.** 20 Gbit/s of 1514-byte frames each way is 1.65 million frames a
second each way. Each box sends one stream and receives the other: 3.3
million frame events a second. At a 1452-byte outer payload, frames take
1.06 datagrams each when packed fully and 1.14 as measured, so 1.75–1.88
million datagrams a second each way.

**Budget per frame event: 2,200–3,150 cycles, kernel and userspace
together.** That covers the inner side (NIC, bridge and TAP), the outer
side (UDP send or receive), and everything the daemon does.

**Where it goes today.** Measured per frame event at `f1788ab`, on an
offer-limited loopback run whose emulated outer path segments in software
(bench-log.md):

| Operation | Kernel now | Userspace now | Target, both | How |
| --- | --- | --- | --- | --- |
| Outer UDP send (`sendmmsg`) | 850 | 150 | 350 | NIC segmentation; `MSG_ZEROCOPY` for large sends |
| Outer UDP receive (`recvmmsg`) | 460 | – | 250 | GRO |
| TAP read and input expansion | 300 | 370 | 150 | Large frames: one read and no expansion per super-frame |
| TAP write and output coalescing | 640 | 350 | 200 | Large frames: one write per super-frame |
| Wakes, polls, timers, eventfd reads | 880 | – | 250 | Fewer cross-worker handoffs, batched wakes |
| ACK and control sends | 200 | – | 100 | Fewer, larger ACKs |
| Transmit planning, claim, finish, submit | – | 600 | 200 | One compact per-packet record |
| Recovery staging of acknowledged packets | – | 330 | 80 | Pieces inline, staged during ACK application |
| ACK application and controller reports | – | 200 | 80 | One summary per ACK |
| Receive admission and dispatch | – | 890 | 300 | One decode pass, compact slot index, no reassembly copy |
| Queues and the rest | – | 260 | 100 | |
| **Total** | **3,330** | **3,150** | **2,060** | |

The inner side's NIC and bridge work is not in these figures and comes out
of the same budget; with GRO on the inner NIC it might take a few hundred
cycles per frame event, which has to be measured. The target column then
fits the 3,150-cycle budget at burst clock with margin, and comes close to
the 2,200-cycle budget at base clock. The large-frame lines carry most of
the reduction: per-frame work (input expansion, output coalescing, frame
records) is then paid once per GSO super-frame of up to 44 segments rather
than per frame. Small or non-GSO traffic keeps the per-frame costs, so its
rate in frames a second, not bytes, sets that limit.

**Where it goes on November 16.** The same point profiled at `6fcf89d`,
with the profile's phases mapped onto the rows above and kernel and
userspace added together. The ranges span the two daemons of one round
(bench-log.md):

| Operation | `f1788ab` | `6fcf89d` | Target |
| --- | --- | --- | --- |
| Outer UDP send | 1,000 | 970–1,030 | 350 |
| Outer UDP receive | 460 | 410–440 | 250 |
| TAP read and input expansion | 670 | 450–530 | 150 |
| TAP write and output coalescing | 990 | 900–945 | 200 |
| Wakes, polls, timers, eventfd reads | 880 | 705–715 | 250 |
| ACK and control sends | 200 | 100–110 | 100 |
| Transmit planning, claim, finish, submit | 600 | 370–410 | 200 |
| Recovery staging of acknowledged packets | 330 | 225–240 | 80 |
| ACK application and controller reports | 200 | 70–80 | 80 |
| Receive admission and dispatch | 890 | 715–765 | 300 |
| Queues and the rest | 260 | 290 | 100 |
| **Total** | **6,480** | **5,230–5,540** | **2,060** |

Two of the daemon's own rows, both of them ACK work, have reached their
targets. The four
syscall rows hold 2,700–2,950 of the total against a target of 950, and
this test bed inflates them: a TAP write carries the frame through a
bridge and a veth pair, and the outer path segments in software. They
fall with NIC offloads on the box and with offload frames, which bring
the total to 4,360–4,670 here. Near saturation with four workers the
total is 5,160–5,360, so load does not thin these costs out by itself.
Wakes are the largest row the daemon controls. Two attempts to remove
them one message at a time missed their bars, one costing 4.8% and the
other gaining about 1% (bench-log.md). Later the same day they went
together: a third of all wakes returned a box to its pool and a fifth
told the controller owner of a send it already timed, and a worker now
gets neither unless it sleeps waiting for exactly that. With the pass an
ACK cannot need skipped as well, and per-turn visits to empty receive
slots gone, CPU per delivered bit on this point fell by about 9% over
the afternoon. The table above predates that. (November 19: a profile of
`34aced8` on the same point reads 4,180–4,270 cycles per frame event, about
2,200 of them in the four system-call rows and 335 in wakes, polls and
timers; bench-log.md has the phases.)
The wakes left are work for their target.

**Balance across four workers (November 16).** Past saturation the box is
short of balance before it is short of cycles. A lane's receive owner is
`(cookie_low32 + lane − 1) mod n`, so the session cookie decides which
worker receives what, and nothing aligns that with the worker the kernel
hands a session's TAP frames to. In three rotations of four that worker
reads the TAP, transmits a lane and receives a data lane as well. Giving
the reader the peer's control lane instead
delivered 8–13% more at overload (bench-log.md). The reader is known only
once traffic flows, so the alignment has to happen at run time: a receive
lane's owner must be able to change while the lane is in use. Moving
flows between transmit lanes cannot do it, because the sender does not
know which of its lanes the peer's reader receives.

**Receive-lane rotation (November 16 amendment; `daemon.rotate_lanes`,
on by default since November 20).** Each session has a rotation `r`, zero at start, and a
lane's receive owner is `(cookie_low32 + lane − 1 + r) mod n`. The
steering program adds the same `r`, so the kernel keeps delivering each
lane to its owner. There is no wire change and the peer is not involved.
With four workers at overload it delivered 3–7% more at 8 Gbit/s offered
each way and 16% more at 10 (bench-log.md).

- **When.** Worker 0 looks once a second. If one worker made at least
  nine tenths of a session's TAP reads since the last look, and at least
  1,000 of them, worker 0 picks the `r` that gives that worker the peer's
  control lane. A session rotates at most once in ten seconds. With two
  workers (November 20) worker 0 instead picks the `r` that gives worker
  0 the peer's data lane, whatever the reads say: worker 1 transmits the
  only data lane, and the reader rule could leave it receiving that lane
  too.
- **Where.** Only where steering can follow: the session has as many TAP
  queues as there are workers, and its endpoint serves no other session,
  because one steering program serves the whole endpoint.
- **Handover.** Worker 0 publishes `r` and tells every worker; each also
  looks for itself once a second. A worker takes each receive lane whose
  owner changed out of its slot, as on retirement but without resetting
  it, sends it to the new owner and then publishes that owner in the
  owner table. The lane carries its frames in reassembly and its ACK
  state. Packets that still reach the old owner are forwarded through the
  same queue and so arrive behind the lane. A worker whose queue to the
  new owner is full keeps the lane until its next look. An ACK in flight
  for a moved lane returns to its pool without effect, and the new owner
  acknowledges again. A lane that arrives after its connection was
  replaced is retired.
- **Steering.** Worker 0 attaches the program with the new `r` at its
  next look, a second later, when the lanes have moved. Until then the
  kernel delivers to the old owners, which forward.
- **Order.** A lane has one owner at a time, and the old owner's TAP
  writes are complete before the new owner's first, so a flow's frames
  stay in order.

**A reader that transmits nothing (November 19 amendment).** With
sixteen workers the reading worker is the limit before any lane is: it
reads every frame of the session, which costs about a third of what
transmitting them does, and it carried a transmit lane of its own on top.
A TAP reader therefore places no new flow on a lane it transmits itself
while at least six other data lanes remain. With six others to share the
transmit work the reader is the busiest worker even with none of its own;
with fewer, as on a four-worker box, the others would be, and lanes stay
in turn as before. Where every worker reads its own TAP queue the rule
costs nothing, because the other readers still fill each worker's lane.
With the ACK change of section 9 this brought sixteen workers from
15.9–17.8 / 12.0–12.1 Gbit/s to 20.3–20.5 / 20.0–20.4 at 21 Gbit/s
offered each way. It also changes where frames wait when the lanes are
held back: a reader with a lane of its own stops reading when that lane
backs up, and frames then wait in the TAP ring with no deadline running;
a reader without one reads on until the lane owners hold its buffer
credit, and frames past their lifetime expire. On the routed 4.5 ms path
with 1% loss a round's worst point lost 0.03–0.05% of its frames where it
had lost 0.01%, and the largest delay fell by about 10 ms (bench-log.md).

**Memory bandwidth.** Each payload byte is copied five times by the CPU
across the two boxes: the sender's TAP read and UDP send, then the
receiver's UDP receive, reassembly copy and TAP write. Per box that is 12.5
GB/s of copying at 20 Gbit/s each way, about 25 GB/s of memory traffic when
the data is not cache-resident. That is at or above what a single-socket
LPDDR4x box sustains. The reassembly copy has to go: the receiver writes a
frame to the TAP from the receive buffers that carry it. Large sends can use
`MSG_ZEROCOPY`.

**Order of work**, each change judged as CPU per delivered bit at an
offer-limited point, in rotating rounds with an A/A copy. (November 13:
inline packet pieces, the first part of item 1, showed no gain, because the
remaining per-packet costs are mostly per frame; offload frames, items 3
and 4, now come first. Later that day they landed behind
`daemon.offload_frames`, as runs of up to two reassembly slots rather than
whole super-frames, and cut CPU per delivered bit 14.7% with both daemons
on.)

1. One compact per-packet record on the transmit owner, holding the
   packet's frame pieces inline in the common case and replacing journal
   nodes, send records and repeated plan-piece passes; recovery staged
   during ACK application; one ACK summary per ACK. No wire change.
2. Receive without the reassembly copy, and one decode pass per datagram.
   No wire change.
3. Large frames: an optional handshake feature lets a DATA frame carry a TAP
   GSO super-frame (TCP or UDP segmentation, up to 64 KiB) with its
   segmentation metadata. The receiver writes it with a virtio-net header
   when its TAP accepts that offload and segments it in software otherwise.
   Repair, lifetime and coverage keep their per-byte semantics. Large-frame
   reassembly slots come from their own bounded pool charged to
   `memory_limit`.
4. Deferred checksums: a frame whose transport checksum the sender left
   partial carries its checksum start and offset, and the receiver asks the
   kernel to complete it, which a NIC with checksum offload does for free.
   Peers without the feature keep complete checksums. Today each frame is
   summed twice per hop, about 150 cycles each for 1,500 bytes: the sender
   completes every GSO segment's checksum, and the receiver verifies every
   frame's checksum before coalescing so that a coalesced write cannot
   launder a corrupted frame. A frame marked partial needs neither, since
   its payload has not left the kernels that hold it.
5. Fewer cross-worker wakes: batch handoffs per turn and keep frames on
   reader-local lanes where flow balance allows.
6. One flow striped across transmit workers with a receive-side reorder
   stage (decision 7), built on the large-frame identity.

The kernel columns can only be confirmed on the box itself, with real NICs.

**The ACK line (November 16).** A lane acknowledges after 64 packets or
1 ms, where it took sixteen, and ACKs due together for one session's
lanes share a datagram. On the full-size point the control lane carries
less than half the bytes it did and CPU per delivered bit falls 1.6–1.8%
(bench-log.md). A split profile of that build puts control sends at 100–110
cycles per frame event against about 200 before, which is this line's
target. The count became 48 later that day: at 64 two ACKs in three
overflowed the 64 packets a sender reports in one pass and cost it a
second round trip with its controller, and at 48 CPU per delivered bit
fell a further 5.7%.

**The compact per-packet record (item 1).** Today one sent DATA datagram
touches five structures on its transmit owner: the flight plan, a 64-byte
send record for delivery sampling, a 16-byte sent-history entry with four
bitmaps, one journal node per frame piece linked into both a packet list
and a frame list, and each frame's coverage planes. ACK application then
fills an 80-byte report entry per packet, the owner reads it, and staging
walks the journal again. The replacement:

- A packet record per send-record handle, one 64-byte cache line: batch
  reference, ordinal in its batch, outer bytes, flags, and up to three
  inline pieces (frame slot, slot generation, start, end, attempt).
  Packets with more pieces, which only small frames produce, keep using
  the journal for the rest.
- A delivery sample per `sendmmsg` call rather than per packet: send order
  base, send time, first-sent time, delivered time, delivered and lost
  bytes, in-flight before the call, and the application-limited,
  host-limited and path-MTU flags. A packet's sample is rebuilt from its
  batch and ordinal, bit for bit what the per-packet record holds today.
  Batches are reference-counted in a ring sized at startup.
- Frame slots carry a generation. An inline piece whose generation no
  longer matches is skipped, so frame expiry and cleanup no longer walk
  per-frame journal lists; the frame list stays only for overflow pieces.
- ACK application settles coverage and releases records in the same pass
  over newly acknowledged packets, and sends the controller owner one
  summary per ACK: newly acknowledged bytes, the newest delivery sample,
  settled count, path-MTU-only flag and timing. Loss reports keep
  per-packet entries; losses are rare.

Invariants that must survive: no allocation, lock or panic on the hot
path; packet numbers are claimed before I/O and canceled numbers never
reused; a lost packet keeps its record and pieces until a late ACK or
retirement, and a late ACK never releases in-flight bytes twice; a pending
validated ACK protects the packets it covers from loss; an ACK covering an
unsent or future number is rejected before any change; a frame is freed
only when fully acknowledged or at its deadline; BBR's samples and ACK
timing are unchanged; history reset and quiescence drain batch references.

Landing order, each measured on its own: delivery samples per call (with a
test that rebuilt samples equal per-packet ones); inline pieces with slot
generations; ACK application that stages coverage in the same pass; the
per-ACK summary. Expected together: transmit planning 600 → about 200,
staging 330 → about 80, ACK application 200 → about 80 cycles per frame
event.

**One hot line per frame (November 15 amendment, replacing the plan
above).** Measurement did not support the per-packet record. Inline
pieces showed no gain on November 13, and on November 15 a split profile
put building and storing a packet's send record at about 20 cycles and
its history update at about 30, so delivery samples per call would save
about 15 cycles per frame event. The sender's bookkeeping, about 900
cycles per frame event at the full-size point, is per frame instead: a
frame passes through about ten stages (insert, bind, queueing, selection,
reservation, send finish, ACK staging, detach, release and cleanup), and
its state lives in six places, so most stages touch several cache lines
that the previous stage left cold:

| State | Where | Size per frame |
| --- | --- | --- |
| Identity, deadline, source range, offset, lane, flags, rewritten header | `frames::Frame` | 208 bytes, four lines |
| Coverage scalars (length, sent, unacknowledged, prefix) | `FrameRecovery`, after 3.4 KB of inline planes | one line on its own page |
| Bound identity and place (fresh, batch, retained, repair, cleanup) | recovery slot | 16 bytes |
| Head of its piece list | journal frame entry | 16 bytes |
| Queue links | link array | 4 bytes |
| Expiry heap position | position array | 2 bytes |

The replacement keeps one 64-byte line per frame with every field a stage
reads or writes, and moves the rest out of line: the rewritten header
bytes, read only when packing and the kernel copies them, and the coverage
planes, used only after a loss. Landing order, each measured on its own:
coverage planes out of line, which packs the coverage scalars densely
instead of one per page; the header bytes out of line, with the frame's
remaining fields narrowed so that they and the coverage scalars fit one
line; then the recovery slot, the journal head, the links and the expiry
position folded into it. The invariants listed above for the per-packet
record still apply.

The first step was measured the same day and showed no effect: with the
planes out of line, CPU per delivered bit was level with HEAD's copy on
the full-size point and within A/A noise on the small-frame point
(bench-log.md). Free frame slots are reused last in, first out, so the few
hundred frames in flight per worker keep their state cached wherever it
lives. The sender's per-frame cost is the length of the code path through
about ten stages, not cache misses, and this plan is on hold; fewer
stages per frame, not fewer lines, would have to come next.

**A frame fast path (November 15 amendment).** The user chose to shorten
the common frame's lifecycle: sent whole in one batch, acknowledged by
one ACK, never lost. After its last piece is acknowledged such a frame
still passes through detach (it sits in no queue), unsent-byte
accounting (it has none), two place transitions, a second frame-and-source
lookup for its owner, and the cleanup queue, which a later pass empties
by looking the frame up again. The fast path frees it in the ACK pass
itself when three things hold: it is retained (in no queue or batch),
its coverage is complete, and no other packet maps it. Every other frame
takes today's path, so loss, repair, expiry, abandonment and connection
replacement are unchanged. The freeing work that remains is real (the
expiry heap entry, the frame slot, the source's reference), so the
expected gain is the bookkeeping around it: small at the full-size point,
where an earlier change that only skipped the cleanup queue measured
nothing, and larger at the small-frame point, where cleanup alone takes
about 6% of the busy cycles. It is judged there first, with the
full-size point and the lossy path as no-regression checks. If it lands,
the same rule applies on the send side: a fresh frame sent whole skips
its separate retained transition. It landed the same day: −2.8% CPU per
delivered bit on the small-frame point, level on the full-size point
(bench-log.md).

**Receive without the reassembly copy (item 2; November 14 amendment;
tried and rejected the same day, bench-log.md).** Four builds of the scheme
below cost 15–20% more CPU per delivered bit, because TAP writes stopped
coalescing; the cause was not found, so receive keeps its copy.
Today every DATA piece is copied from the receive buffer into its frame's
reassembly slot, and the TAP write reads the slot. The receiver instead
leaves a piece where it arrived when it can, and writes the frame to the
TAP by gathering its pieces from the receive buffers.

- A receive buffer usually holds one lane's GRO run of up to about 44
  datagrams, and packing puts a frame's tail and the next frame's head in
  consecutive datagrams. Nearly every frame therefore starts and completes
  within one buffer; at most the frame straddling the buffer's end does
  not.
- Admission is unchanged in what it accepts, reserves and acknowledges.
  A new frame still reserves its slots, the coverage bitmap still records
  every byte, and a packet is still ACK-eligible only when all its DATA
  bytes are retained. A piece whose bytes are all new may be retained as a
  reference into the buffer being drained (offset within it, length and
  offset within the frame) instead of a copy; a frame holds a few such
  references, and a piece that overlaps covered bytes, or that would
  exceed them, is copied as today. A frame's bytes are then its slot's
  bytes and its references, in frame order.
- Before a receive buffer leaves the worker, whether released or handed to
  another worker, every lane that took references into it settles them:
  complete frames are written to the TAP, as many as the TAP accepts, and
  every other frame still referring to the buffer, incomplete or not yet
  written, gets those bytes copied into its slot. Settling copies at most
  what today's admission copies, so retention, memory and pressure
  behaviour are the same; references never outlive their buffer.
- The TAP write path takes each frame as a short list of byte ranges
  rather than one slice: plain writes gather them with `writev`, USO and
  TSO coalescing read the headers from the frame's first range and append
  each range's payload, and the pre-coalescing checksum covers every
  range. Offload frames gather the same way.

Expected gain: one fewer copy of every received byte, a fifth of the
copying either box does at 20 Gbit/s (2.5 of 12.5 GB/s), and the copy's share of receive
admission's 890 cycles per frame event. Measure it on the full-size
efficiency point, with and without offload frames, and on the lossy path,
where frames wait longer and more of them are settled by copying.

**Single-flow striping (item 6; decision 7; November 15 amendment; not
yet implemented).** One flow keeps one lane, so one transmit worker sends
it, and on the 1500-byte path that worker stops one flow near 1 Gbit/s
whatever the loss rate: a third of it is the kernel sending through the
emulated path and a quarter userspace bookkeeping (bench-log.md, November 13).
The 5 Gbit/s single-flow gate needs the flow's frames sent by several
workers. Striping without reordering was measured on November 11: sixteen-
frame runs over every lane lifted one flow 24–36% and doubled the frames
it reordered. This amendment adds the order back.

Where the order has to be restored follows from the lane formulas. A lane's
transmit owner is `(lane − 1) mod n` and its receive owner
`(cookie_low32 + lane − 1) mod n`, so lanes that share a receive owner also
share a transmit owner: a flow spread over several transmit workers always
completes on several receive workers. Those workers cannot each write their
own frames in turn, even with a shared next-sequence counter, because a
host bridge to a NIC that picks transmit queues per CPU (XPS) may reorder
frames written from different CPUs. One worker per striped flow writes all
of its frames.

- **Negotiation.** Optional feature bit 2, `STRIPED_FLOWS`, under
  `daemon.stripe_flows`, off by default: measured across the real path on
  November 27 it missed its bar on order (a fifth to a half of a striped
  flow's frames out of sequence; bench-log.md), so it stays an option. A peer
  without it receives no striped frames.
- **Wire.** DATA flag bit 2 marks a piece of a striped frame. Like an
  offload frame's descriptor, its first 8 bytes are a stripe tag: a 16-bit
  stripe number, unique among the session's live stripes, and a 48-bit
  sequence counting that stripe's frames from 1. The tag is part of the
  frame's bytes, so repair, coverage and lifetime treat it as payload and
  a lost piece cannot lose the order. Bits 0 and 2 may combine, so an
  offload frame can be striped whole; bits 1 and 2 may combine as well,
  since the tag precedes the Ethernet header the receiver parses.
- **Choosing flows.** Only a flow that one worker cannot carry is
  striped. Its entry in the shared flow table gains a stripe state: when
  the flow's lane holds more unsent bytes than one pacing round of its
  path for longer than a pacing round, the next TAP read of the flow
  allocates a stripe number and starts striping; after the table's
  one-second silence the stripe ends with the entry. Other flows are
  untouched and keep their order by lane, as today.
- **Sending.** The TAP reader assigns each read of a striped flow (one
  super-frame, or one frame) to the next of the session's data lanes in
  turn, leaving out the lanes it transmits itself while two others
  remain (November 16: it already handles every frame of the flow once),
  and takes the frames' stripe sequences from the stripe's counter
  in the flow table, one atomic add per read. Each transmit owner sends its
  share on its own lane exactly as today, with the tag prepended to every
  frame's rewritten header.
- **Receiving.** Each striped frame completes on its lane's receive owner
  as now. The stripe's writer is the worker `stripe mod n`. Any other
  receive owner copies a completed striped frame into a transfer buffer
  and hands it to the writer through the existing worker queues; the copy
  is the price of a single writer, paid only by striped flows. The writer
  keeps a reorder window of 256 frames per stripe and writes frames to its
  TAP queue in sequence, after removing the tag. Transfer buffers are the
  workers' pooled 64 KiB buffers, each packed with length-prefixed frames,
  so a 256-frame window needs only a few of them; the writer tracks up to
  16 stripes and 64 buffers, holds each buffer until all its frames are
  written or dropped, and writes a frame that finds no stripe slot out of
  sequence rather than drop it. A stripe silent for a second starts
  afresh, so a reused stripe number cannot meet its old window.
- **Gaps.** A frame missing from the sequence holds the frames behind it
  until it arrives, until every lane carrying the stripe has delivered a
  later sequence (November 16: each lane delivers in rising sequence
  apart from repairs, so the frame is then known to be late), until it is
  abandoned or expires on the lane that carries it, or until the oldest
  held frame has waited the hold limit, 5 ms; then
  the window skips the gap. (The limit was to be min(2 × smoothed RTT,
  5 ms). November 16: it stays fixed. Since the writer stopped waiting for
  repairs the limit covers lanes that lag each other, and that lag does
  not shrink with the path: on a 0.5 ms path a 1 ms limit delivered a
  quarter to a third less and reordered ten times as many frames, and
  10 ms did no better than 5, bench-log.md.) A lane counts among the stripe's lanes until
  it has been silent for a second, as long as a stripe may idle, so a
  flow that pauses between bursts keeps its lanes; the hold limit covers
  a lane that has stopped. An abandoned
  or expired striped frame that never arrived cannot name its sequence, so
  the hold limit covers it. A full window skips the oldest gap at once.
  Held frames keep their own deadlines, and the reorder buffers are charged
  to `memory_limit`.
- **Counters.** Striped frames sent and received, frames held, gaps
  skipped by arrival, timeout and full window, and frames delivered out of
  sequence (zero unless a gap was skipped).

Landing order: the receiver's reorder window as a unit with tests for
every gap rule (landed first, `reorder::Window`); the wire flag, tag and
negotiation with codec tests (landed second; receive lanes refuse striped
pieces until the writer exists); the writer handoff, including two-slot
runs for a striped frame longer than one reassembly slot (landed behind
`daemon.stripe_flows`); tag insertion in the sender, where a TAP input
with a stripe number and next sequence prefixes each frame's rewritten
header with the tag on negotiated lanes (landed, unused until flow
selection; it does not yet stripe offload frames, so a striped input is cut
into ordinary frames); the sender's flow selection
and lane rotation (landed with tag insertion). Flow selection simplifies
"one pacing round" to fixed values and replaces the unsent-byte test with
admission refusals: a flow is striped once its lane's owner has kept
refusing frames for the lane for 10 ms, with no gap of 100 ms or more
between refusals. On the single-flow target the owner fills its
retained-frame quota and refuses frames long before 1 MiB is unsent,
so a byte threshold never fires. The signal is the lane's, not the
flow's, so a small flow sharing a refusing lane may take a stripe too;
the 16 slots per session bound that. Measure on
the stage 3 single-flow target (7.5 ms RTT, 0.5% and 1% loss, four
workers, 5 Gbit/s offered), stating the bar first: delivery above the
November 11 striped range in both directions, frames reordered at the
generator near zero instead of millions, and on the full-size and lossy
points, which carry no striped flow unless one is detected, no change.
A larger outer MTU or a NIC that segments in hardware remains the cheaper
answer where a path allows it.

**First measurement (November 15).** Every piece landed behind
`daemon.stripe_flows` and the bar was missed: about 8% more delivery at
0.5% loss, ten times the reordering, and runs where one direction
collapsed (bench-log.md). Two parts of this section do not fit the stage 3
path. First, a repair takes at least one round trip, 7.5 ms there, so a
hold limit capped at 5 ms skips every lost frame and delivers it out of
sequence; the cap was chosen for latency, but it makes order through
loss impossible on any path whose RTT exceeds it. Second, a 256-frame
window covers about 2.5 ms at 1.2 Gbit/s and well under 1 ms at the
5 Gbit/s goal. Before striping is measured again, the hold limit and
window have to be sized from the path: a hold above one smoothed RTT
plus the repair delay, and a window of rate × hold, which on the stage
3 path at 5 Gbit/s is several thousand frames and several MB per stripe.
Whether that memory and latency is worth one flow's order is the open
question. (November 16: it need not be answered. The writer now skips a
gap once every lane has passed it, so it never waits for a repair, and a
repaired frame arrives late exactly as it does on an unstriped flow. The
hold limit and window only have to cover the skew between lanes.) The
writer's placement matters as well: on a worker that also
reads the TAP it saturates first, and the TAP's queue choice varies, so
a fixed stripe-to-worker map cannot avoid it. (November 16: no map can.
A multi-queue TAP delivers a flow's frames to the queue that last wrote
that flow, so the reverse direction's reads follow the stripe's writer
wherever it is placed. The reading worker is kept out of the flow's
transmit rotation instead.)

# 14 Validation and acceptance

Freeze a repeatable acceptance profile before declaring the performance requirements met. It must name the endpoint hardware and core budget, inner MTU, frame mix, flow count, traffic direction, attachment topology, loss profile, and contemporaneous direct-underlay capacity.

Functional tests need only what any Linux host or container can provide: a kernel at or above the supported minimum, `/dev/net/tun`, and `CAP_NET_ADMIN` in the test's network namespace. There is no reference environment; tests must create every interface, namespace, and route they use and remove them afterwards, so they run the same on any contributor's machine.

## 14.1 Functional gates

- **V01 Transport invariants:** capture outside the sending host's offload boundary and verify IPv6 UDP only, packet sizes within the limit, no Fragment headers, all destinations at fixed receive ports, and no protocol transmission from a fixed receive port.

- **V02 Session correctness:** test valid/unknown cookies, duplicate configuration, malformed records, bad ACK ranges, duplicate and reordered datagrams, late originals after repairs, and no duplicate Ethernet delivery.

- **V03 Lifecycle:** test random-tag establishment, delayed old packets, lane replacement, loss of all feedback, peer reboot, DNS address changes, and persistent TAP reattachment. Without systemd, verify that the original parent waits while any configured TAP is missing, exits successfully once all exist despite unavailable DNS, underlay bindings, routes, or peers, and reports failure if startup fails or the daemon dies before readiness. For optional systemd integration, verify that the enabled embedded/packaged unit makes `network.target` require the daemon and wait for its readiness, without reverse dependencies or wait-online dependencies.

- **V04 Ethernet composition:** test Linux bridge, OVS system ports, VLAN/QinQ, macvlan, multiple MACs, multicast, broadcast, and non-IP/LLC traffic. Verify frame contents and MTU handling.

- **V05 Binding and offloads:** test ordinary interface and VRF binding, lower effective PMTU, software fallbacks, GSO/GRO boundaries, VLAN metadata, partial checksums, and receive truncation.

- **V06 Resource behavior:** stress reassembly limits, loss bursts, ACK-history limits, queue backpressure, and sustained receiver overload. Verify bounded memory and recovery without corrupting unrelated sessions.

### Protocol and ownership regression cases

The implementation must exercise these cases with deterministic loss, reordering, clock-independent randomness fixtures, and bounded queues. The real handshake and reassembly implementations are exercised in `tests/handshake.rs` and `tests/reassembly.rs`; the earlier test-only model has been removed. These tests complement the socket/TAP container tests.

- Lose each handshake message, duplicate every message, start both endpoints together with either tag order and equal-tag collisions, restart either or both endpoints, replay old HELLO/CONFIRM/READY after a newer connection, and change the wall clock. Only the current pending exchange may commit; duplicate confirmation never resets active counters. A pending attempt must not evict working data state.
- Deliver valid-cookie, current-tag packets from changed source addresses and
  ports on the bound receiver; they must pass admission without changing the
  configured transmit destination. Unknown cookies and stale tags still fail.
- Confirm the responder, lose READY, and resend CONFIRM. The responder repeats READY without reinstalling state; the initiator eventually commits. If a responder restarts between challenge and confirmation, the old confirmation is rejected and a fresh attempt succeeds.
- Deliver FRAME_ABANDON before a frame's first piece and verify that reordered data cannot recreate it. Deliver a frame, lose its ACK, retire its lane, then deliver old pieces and attempted repairs on another lane. The frame reaches TAP once. After the frame window advances or a lane retires, even a repair carrying a new packet number cannot recreate it.
- Fill reassembly, TAP-write, and handoff queues. Unreserved datagrams are not ACKed; accepted frames either complete once or become terminal. Expired completion bits never reopen sequence numbers below a window floor. Exercise memory ceilings with many sessions and lanes.
- Route feedback from three workers to one owner, wake an otherwise idle owner, fill queues, and commit a new connection with old events still queued. Verify the per-pair producer contract, no lost wakeups, and no stale state mutation.
- Feed BBR duplicate ACKs, ACK loss, reordered ranges, late originals after repairs, sender stalls, receiver drops, and partial GSO/sendmmsg completion. Assert that reservations plus actual inflight bytes respect the shared budget and that no session/lane replacement multiplies it. Pin deterministic controller vectors to draft 07 before optimizing.

## 14.2 Performance comparisons

Compare the direct underlay, existing kernel L2TPv3 with fragmentation, the new transport, kernel WireGuard carrying an equivalent L2 service, and an appropriately configured SoftEther deployment. Record exact versions, acceleration settings, and encapsulation stacks. Plain WireGuard L3 may be an additional diagnostic baseline but is not the equivalent-service comparison.

Use the same endpoints, CPU/core budget, inner MTU, offered traffic, and underlay conditions. Do not disable a competitor's normal acceleration. Preserve supported inner MTUs rather than obtaining the result by silently reducing them.

Test MTU 1500 and proposed larger test points such as 2400 and 9000 if supported. Include small-frame and mixed-size traffic, single and multiple inner flows, both one-way directions, simultaneous bidirectional traffic, and bridged/OVS traffic from separate traffic generators.

Measure on a controlled link with approximately the observed RTT and reproducible independent and burst loss, then on real NGN paths. Record real loss and loaded delay before selecting impairment parameters. Host-side loss injection must be placed so it operates on intended on-wire packets rather than accidentally dropping entire offload aggregates.

**Proposed measurement procedure:** at least five runs with at least 60 seconds of steady-state measurement per profile; retain cold-start results separately. Measure the direct underlay before and after real-network runs. Use longer runs where shared-access variation is material.

Report goodput, total endpoint CPU including softirq, per-core load, p50/p95/p99 latency under load, frame loss/expiry, repair overhead, memory, and queue drops. A throughput gain accompanied by excessive queueing must remain visible.

**Required throughput:** local container tests must sustain at least 20 Gbit/s in each direction simultaneously at inner MTU 1500 and report CPU use. The real-access target is at least 5 Gbit/s over routed IPv6 10G-EPON with 4.5–7.5 ms RTT and nonzero packet loss. Record the achieved rate for each direction separately; an aggregate local result of 20 Gbit/s does not pass. Measure delivered inner goodput, excluding duplicates and repair/control bytes, and state the measurement layer. Local results do not establish real-access performance.

**Pass criteria, frozen November 27.** Section 16 gives the two throughput profiles (workers, flows, offered rate, run count) and the competitive margin of 1.5-fold. “Nonzero loss” is 1% independent loss on the controlled link, and on a real path whatever that path loses. Burst loss is measured and reported separately and is not a pass criterion in version 1. Loaded latency is reported at p50 and p99 with every result and has no pass threshold in version 1: a frame that would wait longer than its deadline is dropped, not delayed (section 8). These were frozen from the profiles that had been measured, under the instruction to finish without stopping for decisions; whoever owns acceptance can change a row and rerun it.

If a comparison already reaches the available underlay ceiling, report that fact and CPU cost at equal goodput. Do not claim a large throughput margin that the measured path cannot demonstrate.

# 15 Implementation stages

**Current status (November 27):** stages 1 and 4 are complete. Stages 2 and 3
are implemented. The daemon reloads its configuration by the handover of
section 11, reports host facts and worker, session, lane and peer counters
with session state on request, checks a configuration file without
starting, and under systemd keeps its TAP queues in the manager's
descriptor store (section 12). The local rate of 20 Gbit/s each way was first reached on
November 19 with sixteen workers per daemon, by a margin of one or two
percent; its acceptance profile was frozen on November 27 (section 16). Sixteen workers also
pass 5 Gbit/s each way over a local routed path with loss, and since
November 20 four workers do when the path's emulation runs on other cores.
Runs across a real path of the target network began on November 25, and
since November 26 four workers carry 5.5 Gbit/s across it in one
direction; a test host's network card holds the other near 2 Gbit/s.
The gate of 5 Gbit/s over the lossy access path was set for a box of two to
four cores on a real line. Such a box is still unmeasured, and stage 5,
measured optimisation, was closed on November 27 with what bounds the
daemon's CPU from there. roadmap-log.md and bench-log.md record both. Offload
frames (section 6) are implemented behind `daemon.offload_frames`, on by
default since November 20. The record
below is chronological. Implemented foundations are
`UnquicUuid` parsing/provisioning, duplicate-checked cookie indexing,
`MacAddress` validation, IPv6 sockets with separate receive/transmit APIs, and
persistent multiqueue TAP creation, reattachment, explicit removal and frame
I/O. The version-1 wire codec
validates complete datagrams before dispatch and has fixed byte vectors for all
eleven record types, the three DATA flags and the optional feature bits in
tests/vectors/wire-v1. The handshake's state transitions are fixed as
transcripts in tests/vectors/handshake-v1. TAP creation accepts an
optional MAC and leaves administrative state unchanged. Tests cover the public
types, loopback socket invariants and live TAP behavior in an isolated network
namespace; see implementation-notes.md for commands and coverage limits. The pure handshake
state machine implements automatic role election, bounded retries, negotiated
parameters, replacement and liveness transitions using supplied monotonic times.
The runtime now applies commit and carrier events through the worker barrier.
ACK, handshake and PROBE_REPLY transmissions share the path group's fixed
4 MiB/s control scheduler and sixteen-datagram burst, charging successful
outer bytes.
Deferred handshakes retain one flight, recheck identity/expiry and update retry
clocks on successful submission. Four reserved feedback buffers per worker
carry ACK snapshots through bounded handoffs; a rotating control queue gives
blocked groups and buffer returns bounded service. ACK delay includes queue
residence finalized at submission, and the same pre-send timestamp enforces
duplicate spacing. Data submissions recheck frame expiry before each socket
attempt, including GSO fallback. Handshake/liveness timers and PMTU proofs
use pre-send time; receive buffers retain post-receive time across GRO expansion
and handoff. Delayed control sends start their service at submission rather
than accumulating credit from an earlier worker turn. Incoming ACKs now route
to TX histories through 32 transfer buffers per worker; a newer ACK replaces
one still waiting for its lane. DATA and probes claim the group's shared send budget, which the
BBR controller's owner publishes. Release forwarding, reconnect, allocation and
routed-MTU regression tests pass. Before PTO, the runtime waits for each
worker's bounded loss scan, including the final report return. Third-expiry
forced settlement completes before probes. Accepted ACK transactions finish
first; new ACKs wait behind the finite scan. Per-destination FIFO ordering
preserves these barriers when handoff queues fill.
Section 9's replacement sender replaced per-batch grants and ordered commits
after measurements showed they capped throughput. Each worker keeps 65,535
send records; reports carry the records the controller needs, and a randomized
oracle and the draft-07 vectors check its samples against the chronological
sampler. The controller has fixed cycle vectors, model/loss/recovery boundary
tests and allocation checks; tests/vectors/bbr-07/README.md records draft
interpretations.
Worker-local payload retention, packet-to-frame mappings and two-generation
selective repair are connected. ACK/retirement coverage work and frame cleanup
are bounded independently of congestion-charge settlement. Application-limited
bubbles come from each group's unsent-data mask (section 9).
Configuration
validation now freezes named endpoint/peer/session relationships into numeric
indices. Cookie lookup uses short scans for small sets and randomized hashing
for larger sets, with an allocation check and repeatable benchmark. The optional
iphost resolution layer supplies IPv6 candidates above the raw-address core.
Atomic counters now cover the section 12 totals and gauges with explicit units
and allocation-free snapshots. The fixed SPSC worker handoff ring has concurrent,
wraparound, ownership and Miri tests. A pure two-phase commit barrier tracks
quiescence and installation, with full-queue and stale-acknowledgment tests.
The receive foundation now has fixed frame storage, whole-packet ACK admission with existing-frame progress under pressure,
permanent packet/frame windows, expiry and a retained TAP-write queue. Its tests
replace the frame model, including pressure, repair and allocation checks.
Baseline segmentation and inner-flow selection now cover the full frame-size
range, VLANs and IPv4/IPv6 fragments, with allocation and exhaustion tests.
Batched socket APIs use recvmmsg and scatter/gather sendmmsg, with original
frame slices, partial-completion tests and allocation checks. The owned worker
runtime now forwards frames between TAPs for configured or supplied IPv6 peers.
Its container test covers two workers/four transmit lanes per endpoint,
bidirectional 60/1514/1518/9022-byte frames, kernel VLAN tag materialization,
carrier loss and reconnection after restart. Forwarding checks observe no
allocations or deallocations. Readiness, buffer ownership, memory reservations
and remaining runtime gaps are documented in implementation-notes.md. Candidate-address
updates preserve active paths through fresh handshakes and worker barriers.
Tests cover failed candidates, migration back, unchanged destinations, multiple
peers/sessions and independent endpoint readiness. Workers publish per-session,
per-peer and per-lane counters in batches; lane snapshots include the local
connection generation. implementation-notes.md defines byte accounting, lifetime, aggregation
and currently unsupported gauges. Socket APIs now support caller-supplied payload
limits, scatter/gather UDP GSO with fallback, and validated UDP GRO splitting.
Worker sends and receives now use these offloads with ordinary-I/O fallback.
An unchanged GRO buffer can cross session and lane owners; each segment is
validated independently. Fixed receive pools and per-origin frame reservations
keep each session below the directional frame/byte limits without shared hot
reservations. Workers now pack multiple frames per datagram and retain batches
through partial sends. Metadata uses frame indices/ranges without payload copies
or self-references; expiry preserves live frames and quiescence drains batches.
The socket API gathers original slices within a fixed descriptor budget.
Each worker's frame-view allocation follows its participating session quotas,
with the existing 8192-view ceiling shared across sessions.
Generated sequences, small-frame bursts and partial batches have regression tests.
A ten-second bidirectional TAP storm checks observed packing, integrity, duplicate
suppression and zero allocations/deallocations, while reporting drops. bench-log.md
records the release throughput/CPU baseline; overload loss is severe and the
throughput gate has not passed. Receive-side ACK scheduling/range construction
is implemented over the existing bitmap. Pure sender history now validates whole
ACKs against actual submissions, preserves unresolved charges and rejects known
unsent holes. Each entry uses 16 bytes plus four bitmap bits, preserving full
monotonic timestamp range and precision. A 128-byte summary per history skips
empty inflight words during bounded loss scans; summary reads also consume the
scan budget. ACK application has a resumable work
budget covering word scans, range transitions and callbacks. A pending ACK pins
history metadata and prevents loss declarations for covered packets; validation
still completes before any callback. TX owners apply ACKs and bounded loss
scans, retaining reports until the controller consumes them.
Pure RTT, loss-deadline, PTO-period and frame
lifetime calculations and per-frame byte coverage are implemented. Coverage
tracks at most two repairs per byte and rejects stale loss against a newer
outstanding copy; packet charges remain separate. The packer accepts exact
repair ranges while retaining original frame lengths and IDs. A pure bounded
packet-to-frame journal now supports reservation before I/O, late-ACK mappings
after loss and direct cleanup by packet or frame. Shared PTO backoff and the
three-expiry stop/settlement transition now use indexed group timers and shared
probe allowances. Worker messages preserve unused pending probe commands and
their round across connection replacement; since November 10 a committed
replacement resets the group's backoff and silence, and backoff is capped at
one second (section 8.3). Due liveness probes retain
their deadline while a DATA flight is busy, rotate across sessions before fresh
DATA, and retry history pressure after 1 ms. PTO probes retain priority.
Stalled PTO rounds rotate installed sessions before lanes, preventing an
unanswered lane from monopolizing the group's probes. Selection is constant
time and preserves the aggregate two-probe allowance and existing backoff.
Payload retention, selective repair and the BBRv3 controller of section 9 are
connected. bench-log.md's table of current gaps says which performance gates are
met.
Per-lane MTU discovery now starts DATA at 1232 bytes
and probes up to the configured ceiling, defaulting to 8952 bytes. Limits and
gauges reflect confirmation rather than operator assertions. Release routed
tests verify 9000/1500/1280-byte outer paths with returned and filtered PTB and
recovery after the real upward retry interval. DATA-quoted PTB now validates
the destination and exact current-path, current-generation sent header against
retained successful history. Unsent reservations and quotes older than newer
MTU evidence cannot lower the limit. Periodic probes detect silent reductions.
The foreground daemon now parses the documented TOML, provisions cookies through
gen-uuid, refreshes hostnames through per-peer iphost helpers after readiness,
and joins transport workers on SIGINT/SIGTERM. Tests cover delayed DNS, address
refresh and signal cleanup. `unquic start` adds section 12.1's double-fork
readiness with a PID file, and `unquic systemd-unit` prints its unit template.
No performance acceptance claim has been made.

1. **Socket and device foundation.** Implement fixed receive-only sockets, dynamic transmit pools, IPv6/interface/VRF binding, UUID lookup, TAP ownership, and counters. Validate R01–R10 and the port invariants.

2. **Batched transport.** Implement frame records, packing, bounded reassembly, UDP GSO/GRO, and TAP offload handling. Establish CPU and packet-rate baselines against L2TPv3.

3. **Recovery and congestion.** Implement the v1 selective-repair/ACK rules and BBRv3 aggregate pacing and congestion control. Evaluate loss and latency together; this stage is required for a production candidate.

4. **Composition and robustness.** Complete the bridge/OVS/VLAN/macvlan matrix, resource stress, restart and path-change behavior, and sustained bidirectional tests.

5. **Measured optimization.** Profile the remaining bottleneck. Evaluate inner GSO representation, steering, single-flow striping, and FEC only where measurements justify their complexity.

6. **Protocol freeze.** Resolve the open decisions, publish exact encodings/state transitions and test vectors, and repeat the acceptance suite against the frozen version.

Maintain a clear distinction between a throughput experiment and an interoperable production protocol. Promote mechanisms only after correctness and the supported topologies have been exercised.

# 16 Decisions and remaining acceptance work

| Decision | Initial direction |
| - | - |
| Numeric competitive margin | Frozen November 27: at least 1.5 times the goodput a static kernel L2TPv3 pseudowire with IPv6 fragmentation delivers between the same endpoints over the same path, in each direction; where both reach the path's ceiling, no more endpoint CPU at equal goodput (section 14.2) |
| Local throughput | Required: ≥20 Gbit/s each direction simultaneously at inner MTU 1500; report CPU. Profile frozen November 27: sixteen workers per daemon, thirty-two flows with two VLAN tags sent as 44-segment trains, 21 Gbit/s offered each way, five runs of 60 s, all five at or above 20; the hardware is the row bench-log.md gives for that run |
| Real-access throughput | Required target: ≥5 Gbit/s over routed IPv6 10G-EPON, RTT 4.5–7.5 ms and nonzero loss. Profile frozen November 27: four workers per daemon, sixteen flows sent as 44-segment trains, 6 Gbit/s offered, each direction alone and both at once. On the controlled link: 1% independent loss at 4.5 and at 7.5 ms, ten runs of 60 s. On a real path: its own loss, with plain UDP over the same path measured beside it as the ceiling. Hardware rows are bench-log.md's |
| Outer path MTU | Discover per lane from 1280 to 9000 bytes; NTT NGN target ceiling is 1500, while other paths may differ |
| Maximum inner MTU and tag depth | Fixed: MTU 9000 with two VLAN tags, 9022-byte frame ceiling (section 3) |
| Controller implementation | Decided: in-tree BBRv3 draft 07, one owner/budget per direction and path group (section 9) |
| Retry and frame deadlines | Initial two-repair limit and bounded RTT-based sender / 100 ms receiver deadlines (section 8); tune by measurement |
| Reordering policy | Decided: unfragmented UDP with at most one VLAN tag hashes within each reader's owned lanes when all workers have TAP queues; strict flow hashing otherwise. Queue migration may reorder new frames. Immediate completed-frame delivery; extra reorder buffering deferred |
| Restart protocol | Decided: automatic tag election, random directional receive tags, HELLO/CHALLENGE/CONFIRM/READY (section 5) |
| Abandonment protocol | Decided: transport-acceptance ACKs, bounded advisory abandonment, permanent window floors and lane tombstones (sections 6 and 8) |
| Wire layout | v1: 48-byte common header and exact record bodies (section 6). Interoperability vectors are published: `tests/vectors/wire-v1` for the encodings and `tests/vectors/handshake-v1` for the handshake's state transitions |
| Worker and lane counts | Start small; determine from queue and CPU measurements |
| Feedback routing | Decided: per-worker-pair bounded SPSC queues, eventfd wakeups, explicit lane owners (section 10) |
| Library API | Decided: library owns worker threads, blocking run plus control handle (section 3) |
| Public identity types | Decided: in-tree `UnquicUuid` and checked nonzero unicast `MacAddress` |
| TAP MAC and administrative state | Decided: `Option<MacAddress>`; None derives a Menhera MAC-M address using SHA-256 over hostname, NUL and interface name. The caller/network manager brings interfaces up; any owned queue controls carrier (section 11) |
| DNS refresh and address migration | Keep a working address; one candidate and a new handshake for change (section 5) |
| Inner offload representation | Experimental, negotiated extension |
| ECN and DSCP policy | Decided: outer Not-ECT and DSCP zero; preserve inner fields; ECN feedback deferred |
| FEC | Optional experiment after selective repair is measured |
| Minimum kernel and service packaging | Kernel target 5.0. The kernel suite ran on Linux 5.0.0 on November 27 (emulated, `tests/qemu-kernel.sh`); implementation-notes.md lists each newer interface and what the daemon does without it. Optional service integration and packages do not raise core runtime requirements |

These decisions do not weaken the confirmed constraints: encryption remains absent, the fixed port remains receive-only, all outgoing protocol traffic uses dynamic per-destination ports, native outer fragmentation remains prohibited, and the library core depends on nothing beyond `libc`.

# 17 Technical references

The deployment figures and project requirements come from the operator's brief. The references below support Linux behavior and transport mechanisms; they do not establish this project's performance.

- **S1** [RFC 8085 UDP Usage Guidelines](https://www.rfc-editor.org/rfc/rfc8085.html) — message sizing, independently repairable pieces, and congestion control across sockets.

- **S2** [Linux Universal TUN TAP driver](https://docs.kernel.org/networking/tuntap.html) — Ethernet TAP devices and multiqueue operation.

- **S3** [Linux socket manual](https://man7.org/linux/man-pages/man7/socket.7.html) — reuseport, socket binding, and receive-overflow reporting.

- **S4** [Linux networking scaling](https://docs.kernel.org/networking/scaling.html) — RSS, receive queues, and CPU distribution.

- **S5** [Linux VRF documentation](https://docs.kernel.org/networking/vrf.html) — VRF-aware sockets and binding scope.

- **S6** [RFC 9562 UUIDs](https://www.rfc-editor.org/rfc/rfc9562.html) — UUIDv4 layout and random-bit count.

- **S7** [RFC 3931 L2TPv3 section 8](https://www.rfc-editor.org/rfc/rfc3931.html#section-8) — cookie protection and its boundary.

- **S8** [RFC 8899 Datagram PLPMTUD](https://www.rfc-editor.org/rfc/rfc8899.html) — robust path-MTU discovery for datagram transports.

- **S9** [RFC 9002 QUIC Loss Detection and Congestion Control](https://www.rfc-editor.org/rfc/rfc9002.html) — RTT estimation, loss detection, and probe timers.

- **S10** [RFC 3366 Advice on link ARQ](https://www.rfc-editor.org/rfc/rfc3366.html) — recovery persistence, reordering, and latency tradeoffs.

- **S11** [BBR congestion control draft 07](https://datatracker.ietf.org/doc/html/draft-ietf-ccwg-bbr-07) — experimental BBRv3 specification, dated 2 November 2026.

- **S12** [Linux UDP manual](https://man7.org/linux/man-pages/man7/udp.7.html) — UDP_SEGMENT and UDP_GRO.

- **S13** [Linux segmentation offloads](https://docs.kernel.org/networking/segmentation-offloads.html) — GSO, GRO, and checksum metadata relationships.

- **S14** [Linux TAP implementation](https://codebrowser.dev/linux/linux/drivers/net/tun.c.html) — VLAN materialization and carrier control; the cited view follows its published source snapshot.

- **S15** [Linux bridge documentation](https://docs.kernel.org/networking/bridge.html) — VLAN handling and reserved multicast forwarding policy.

- **S16** [Open vSwitch common configuration issues](https://docs.openvswitch.org/en/stable/faq/issues/) — external TAP ownership and bridge attachment.

- **S17** [Linux ip link manual](https://man7.org/linux/man-pages/man8/ip-link.8.html) — VLAN and macvlan configuration.

- **S18** [Tailscale throughput optimization report](https://tailscale.com/blog/more-throughput) — evidence that optimized encrypted tunnels already exploit batching and offloads; its benchmark numbers are not predictions for this project.
