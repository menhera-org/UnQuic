# Configuration

The daemon reads one TOML file that describes three kinds of object:

- An endpoint is a local UDP address and port that the daemon listens on.
- A peer is a remote host, reached through one endpoint.
- A session is an Ethernet link to one peer. Each session has its own TAP
  device.

One endpoint can serve many peers, and one peer can carry many sessions.

```toml
[[endpoints]]
name = "default"
listen_address = "::"
listen_port = 40000
bind_device = "vrf-ngn"

[[peers]]
name = "peer-a"
endpoint = "default"
host = "test.example.invalid"
peer_port = 40000
tx_lanes = 4

[[sessions]]
name = "unquic0"
peer = "peer-a"
cookie = "<uuid-v4>"
tap_name = "unquic0" # defaults to sessions.name
inner_mtu = 2400
mac = "02:00:00:00:00:01" # optional
```

Replace `<uuid-v4>` with the output of `unquic gen-uuid`. Both hosts use
the same cookie for a session. `unquic check-config FILE` reports the first
error in a file, and an unknown field is an error.

## Files

The daemon reads the file it is given and then every `*.toml` file in the
directory of the same name plus `.d`, in file-name order. For
`/etc/unquic/unquic.toml` that directory is `/etc/unquic/unquic.toml.d/`.
The files are joined into one document, so each peer or session can have a
file of its own. A `[daemon]` table may appear in one file only. A parse
error gives a byte position counted through the joined files.

A file without tables is valid. The daemon starts on it, creates no TAP and
waits for a reload.

## Endpoints

| Field | Default | Meaning |
| --- | --- | --- |
| `name` | required | Unique name that peers refer to |
| `listen_address` | required | Local IPv6 address. `::` listens on every address |
| `listen_port` | required | UDP port, 1–65535 |
| `scope_id` | 0 | Interface index, needed for a link-local `listen_address` |
| `bind_device` | none | Interface or VRF to bind the sockets to |

Two endpoints cannot share a port, device and scope.

## Peers

| Field | Default | Meaning |
| --- | --- | --- |
| `name` | required | Unique name that sessions refer to |
| `endpoint` | required | Name of the endpoint to use |
| `host` | required | IPv6 literal or hostname of the peer |
| `peer_port` | required | The peer's `listen_port` |
| `scope_id` | 0 | Interface index, needed when the peer's address is link-local |
| `tx_lanes` | 1 | UDP flows to send on, 1–64. See [Sizing](#sizing-queues-and-lanes) |
| `outer_payload_limit` | 8952 | Largest UDP payload to try, 1232–8952. See [MTU](#mtu) |
| `path_group` | by endpoint | Name of the congestion group. See below |
| `refresh_seconds` | 60 | Seconds between lookups of a hostname, 1–86400 |
| `resolver` | `system` | How to look up a hostname. See [Daemon resolver selection](#daemon-resolver-selection) |

`host` only tells the daemon where to send. The daemon admits a received
packet by its cookie, whatever address it came from, and never learns a
destination from received traffic. Multicast and IPv4-mapped addresses are
rejected.

Peers in one path group share a congestion controller and a sending budget.
Without `path_group`, peers share a group when their endpoints have the
same `listen_address`, `scope_id` and `bind_device`. Give peers on
different endpoints the same `path_group` when they share a bottleneck.

## Sessions

| Field | Default | Meaning |
| --- | --- | --- |
| `name` | required | Unique name of the session |
| `peer` | required | Name of the peer to use |
| `cookie` | required | UUID shared with the other host, unique in the file |
| `tap_name` | `name` | Name of the TAP device to create |
| `inner_mtu` | required | MTU of the TAP, 1500–9000 |
| `mac` | derived | MAC address of the TAP, nonzero and unicast |
| `queue_count` | 1 | TAP queues, 1–64. See [Sizing](#sizing-queues-and-lanes) |

A TAP name is at most 15 bytes and contains no whitespace, slash, colon or
percent sign. Without `mac`, the daemon derives a stable address from the
host name and the TAP name.

The daemon creates the TAP and sets its MTU and MAC. Your network manager
brings it up, gives it addresses and adds it to a bridge. Once the daemon
reports readiness you may rename the device or move it to another network
namespace, and the daemon keeps using it there. `unquic remove-tap NAME` deletes
the TAP of a session you have removed from the file.

## Sizing queues and lanes

The daemon runs as many worker threads as the largest `queue_count` in the
file. Each queue of a session is read by one worker, and each lane of a
peer is sent by one worker. The two counts need not match.

Both default to one, which suits light use. A host that carries a gigabit
or more wants four of each. Every extra worker costs CPU even at light
load, because the same frames arrive in more and smaller batches. On a test
bed, 0.5 Gbit/s each way of single frames cost 63% of a core with two
queues and two lanes and 102% with four and four.

Size `queue_count` for the load the host carries most of the time. You can
size `tx_lanes` for the peak, since a session sends on one data lane while
its load is light and opens the others as the load grows. A box with four
slow cores can start with two queues and two lanes, which leaves two cores
for the kernel's packet work. [BENCH.md](BENCH.md) has the measurements.

With more than one lane, lane 0 carries acknowledgements and control, and
data uses the others. A session with two or more data lanes keeps working
when the path of one of them fails.

## MTU

The daemon never fragments. Each lane starts with 1232-byte UDP payloads,
which fit any IPv6 path, and probes upward. It lowers the size again when
the kernel or an ICMPv6 Packet Too Big message reports a smaller path, or
when probes time out.

`outer_payload_limit` caps the probing. The default of 8952 allows 9000-byte
IPv6 packets. A value of 1452 stops at 1500-byte packets. `inner_mtu` is
independent of the path: a frame larger than one packet is split across
several and joined at the other host.

## Daemon settings

The optional `[daemon]` table tunes the whole daemon. The defaults suit
most hosts.

| Field | Default | Meaning |
| --- | --- | --- |
| `memory_limit` | 268435456 | Bytes of transport storage. The daemon refuses to start when the configured sessions need more |
| `turn_hold_us` | 300 | Microseconds, 0–1000, that a worker handling a trickle of frames waits to collect more before it wakes again. This saves CPU for that much delay. 0 turns it off |
| `busy_hold_us` | 1000 | The same wait, 0–1000, used while the worker is awake a twentieth of the time or more |
| `tx_hold_us` | 0 | Microseconds, 0–1000, that an idle lane waits to fill a datagram before it sends |
| `fold_lanes` | true | Send on one data lane at light load and open the others as load grows |
| `balance_flows` | true | Place new flows on lanes in turn. False places them by hash |
| `control_lane` | true | Reserve lane 0 for acknowledgements and control |
| `rotate_lanes` | true | When one worker reads nearly all of a session's TAP frames, give its incoming data lanes to the other workers |
| `offload_frames` | true | Carry a TCP segmentation super-frame in a few large frames. Used when both hosts enable it |
| `partial_checksums` | true | Let the receiving kernel complete TCP and UDP checksums. Used when both hosts enable it |
| `stripe_flows` | false | Spread one heavy flow over every data lane. Used when both hosts enable it. It raised a single flow's throughput in tests and delivered up to half of its frames out of order |
| `tolerate_random_loss` | true | Keep the sending rate through loss that comes without queueing delay |
| `loss_threshold_permille` | 20 | Loss rate, 20–200 per thousand, above which the daemon slows down anyway. Raise it only on a path that loses more than 2% at random |
| `probe_rtt_ack_delay` | true | Allow for the receiver's 1 ms acknowledgement delay during BBR's ProbeRTT phase |

`tolerate_random_loss` and `probe_rtt_ack_delay` depart from the BBRv3
draft. [implementation-notes.md](archive/implementation-notes.md#configuration-details)
records when each default was chosen and the measurement behind it.

## Daemon resolver selection

A peer whose `host` is a hostname is looked up after the TAPs exist, so a
slow or failing lookup never delays startup. Each hostname has its own
helper thread. The daemon repeats the lookup `refresh_seconds` after the
last one finished.

When a lookup fails, the daemon keeps the address it has and logs
`peer <name> lookup found no address` once. When the address changes, the
session reconnects to the new one.

A `[peers.resolver]` table after a peer's fields selects where the lookup
goes:

| `mode` | Other fields | Looks up through |
| --- | --- | --- |
| `system` | none | The operating system's resolver. This is the default |
| `static` | `nameservers`, optional `bind_device` | The listed DNS servers |
| `ra` | `interface` | The DNS servers that IPv6 router advertisements announce on the interface |
| `dhcpv6` | `interface`, optional `client_mac` | The DNS servers that stateless DHCPv6 reports on the interface |
| `ipv6` | `interface`, optional `client_mac` | DHCPv6 servers where there are any, otherwise those from router advertisements |

Only `system` reads `resolv.conf`, and the other modes never fall back to
it.

```toml
[peers.resolver]
mode = "static"
nameservers = ["[2001:db8::53]:53"]
bind_device = "vrf-ngn"
```

```toml
[peers.resolver]
mode = "ipv6"
interface = "eth0"
client_mac = "02:00:00:00:00:01"
```

`client_mac` makes the daemon send a DHCPv6 client identifier built from
that MAC address. Set it to the interface's real address where the network
requires a matching identifier. Without it the daemon sends none.

Two cases need care:

- `dhcpv6` and `ipv6` receive replies on UDP port 546. If the host's
  network manager already runs a DHCPv6 client on that interface, as
  systemd-networkd does, the replies go to that client and the lookup never
  completes. Either use `system` there, or stop that client: for
  systemd-networkd, set `DHCP=no` in `[Network]` and `DHCPv6Client=no` in
  `[IPv6AcceptRA]` for the interface.
- `ra` needs router advertisements that carry a recursive DNS server
  option.
