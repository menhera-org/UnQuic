//! Raw IPv6 transport configuration and startup-only name resolution.
//!
//! Named endpoints may serve many peers; each peer may serve many sessions.
//! Validation consumes the configuration and builds immutable numeric indices.
//! DNS lives in the optional resolution layer, outside this module and workers.

use crate::{MacAddress, UnquicUuid, uuid::CookieIndex};
use std::{
    collections::BTreeMap,
    ffi::CString,
    fmt,
    net::{Ipv6Addr, SocketAddrV6},
};

/// Parsed configuration, supplied explicitly by a caller.
#[derive(Clone, Debug, Default)]
pub struct Config {
    /// Daemon-wide resource settings.
    pub daemon: Daemon,
    /// Named local receive endpoints.
    pub endpoints: Vec<Endpoint>,
    /// Transmit destinations, each referencing one endpoint.
    pub peers: Vec<Peer>,
    /// Ethernet sessions, each referencing one peer.
    pub sessions: Vec<Session>,
}

/// Daemon-wide resource limits.
#[derive(Clone, Debug)]
#[cfg_attr(feature = "bin", derive(serde::Deserialize))]
#[cfg_attr(feature = "bin", serde(deny_unknown_fields))]
#[cfg_attr(feature = "bin", serde(default))]
pub struct Daemon {
    /// Total transport storage ceiling, including metadata and queues.
    pub memory_limit: usize,
    /// Deviation from BBR draft 07, on by default: outside bandwidth probing,
    /// cut the short-term bounds only after a loss round above 2% loss or one
    /// whose RTT samples show queueing delay.
    pub tolerate_random_loss: bool,
    /// Loss rate, in permille, above which a loss round counts as too lossy
    /// while `tolerate_random_loss` is on; 20–200, default 20 (draft 07's 2%).
    /// Raising it keeps throughput on lossy unqueued paths; the queue check
    /// still cuts whenever RTT samples show queueing.
    pub loss_threshold_permille: u16,
    /// On by default since November 13: pin each new flow to the next lane
    /// round-robin instead of its hash lane, so a few heavy flows use separate
    /// transmit workers. One table, shared by every TAP reader, keeps a flow on
    /// its lane while it sends. False restores plain hash lanes.
    pub balance_flows: bool,
    /// Off (0) by default: an idle lane holding less than two datagrams of
    /// frames waits up to this many microseconds (at most 1000) for more, so
    /// light traffic packs frame tails together at the cost of that latency.
    pub tx_hold_us: u32,
    /// 300 by default since November 27; 0 turns it off. A worker turn that
    /// drained its sockets and TAP queue and took in less than sixteen
    /// frames' worth of input waits until this many microseconds (at most
    /// 1000) after its start before it polls again, so a moderate rate of
    /// single frames is handled in fewer, larger turns. An idle worker, one
    /// with a backlog and one whose read came back full never wait.
    // DECISION(2026-11-27): turn_hold_us defaults to 300. Why: the hold cuts a daemon's CPU
    //   15-30% on single frames at 0.5-2 Gbit/s each way, and 300 takes 4-8% more off than 200
    //   on the real path and on the relay bed for 0.1 ms more delay and no more loss
    //   (bench-log.md). Rejected: 400 and above (more saved, but frames lost at 1 Gbit/s: 2.8% at
    //   400 against 1.9% at 1% path loss); off (the CPU is the user's priority).
    // FAILED(2026-11-27): 200 as the default, chosen from one round -> four to twelve rounds a
    //   setting showed 300 saving 4-8% more with the same loss. Now: 300.
    pub turn_hold_us: u32,
    /// 1000 by default since November 27, and at most 1000: a worker awake a
    /// twentieth of the time or more holds its small turns this long in place
    /// of `turn_hold_us`, until it is awake less than a fiftieth. A value
    /// under `turn_hold_us` counts as that one, so 0 gives one hold at every
    /// load; with `turn_hold_us` 0 no turn holds.
    pub busy_hold_us: u32,
    /// On by default since November 12, a deviation from BBR draft 07: the
    /// ProbeRTT window covers half the bandwidth over min_rtt plus the
    /// receiver's 1 ms ACK delay, not over min_rtt alone, so a steady offer
    /// below half the bandwidth is not cut during the probe.
    pub probe_rtt_ack_delay: bool,
    /// On by default since November 13: with more than one transmit lane,
    /// lane 0 carries only ACKs and control, so data never fills the packet
    /// history they number from. Data uses the other lanes.
    pub control_lane: bool,
    /// On by default since November 20: advertise optional feature
    /// `OFFLOAD_FRAMES`. When both peers advertise it, each sends a TAP GSO
    /// super-frame as offload frames of up to 12 or so segments instead of
    /// one frame per segment, with the transport checksum left partial
    /// (design section 6). Receiving needs no extra memory; sending reserves
    /// 64 sets of coverage planes per worker, about 420 KiB.
    pub offload_frames: bool,
    /// On by default since November 15: advertise optional feature
    /// `PARTIAL_CHECKSUMS`. When both peers advertise it, frames the sender
    /// cuts from a TAP GSO super-frame leave its TCP or UDP checksum partial,
    /// and the receiving TAP's kernel completes it, so neither daemon sums
    /// the payload.
    pub partial_checksums: bool,
    // DECISION(2026-11-27): stripe_flows stays off by default. Why: across the real path a
    //   striped flow of UDP trains delivered 2.2-2.8 Gbit/s against 1.2-2.7 with a fifth to a
    //   half of its frames out of sequence and up to twice the CPU, and single frames and TCP
    //   gained nothing; the design's bar was order. Rejected: on by default (every flow that
    //   fills a lane for 10 ms would be reordered).
    /// Off by default: advertise optional feature
    /// `STRIPED_FLOWS`. Where both peers advertise it, a flow that one
    /// transmit worker cannot carry is striped across the session's data
    /// lanes, and the receiver restores each stripe's order on one worker
    /// before its TAP (design section 13.1, item 6).
    pub stripe_flows: bool,
    /// On by default since November 20: when one worker reads nearly all of a
    /// session's TAP frames, rotate the session's receive lanes among the
    /// workers so that worker receives the peer's control lane and no data
    /// lane (design section 13.1). With two workers, worker 0 receives the
    /// peer's data lane instead. Acts only on a session with as many TAP
    /// queues as workers whose endpoint serves no other session.
    pub rotate_lanes: bool,
    /// On by default since November 27: a session with two or more data lanes
    /// closes those its load does not need after five quiet seconds, down to
    /// the first, and opens the next when an open lane's worker is busy
    /// seven tenths of the time or a lane falls behind. A new connection
    /// starts with all of them. Opening or closing a lane moves only that
    /// lane's flows. False uses every lane always.
    // DECISION(2026-11-27): a session folds its light load onto one data lane by itself.
    //   Why: across the real path one data lane in place of three cost a daemon 18% less CPU at
    //   0.5 Gbit/s each way of single frames and a quarter less on trains, and an operator who
    //   sizes lanes for a peak pays for them all day. Folding itself measured 8-10% and up to
    //   18% there, and its cost, up to a third of a second of single frames when a load
    //   doubles on one lane of a slow host, is smaller than what the CPU is worth to the
    //   user. Rejected: leaving it to `tx_lanes` (the peak then decides the idle cost); a
    //   rate threshold (a lane's capacity depends on the machine and on the frames); off by
    //   default (the saving would reach nobody who did not read this far).
    pub fold_lanes: bool,
}
impl Default for Daemon {
    fn default() -> Self {
        Self {
            memory_limit: 256 * 1024 * 1024,
            tolerate_random_loss: true,
            loss_threshold_permille: 20,
            balance_flows: true,
            tx_hold_us: 0,
            turn_hold_us: 300,
            busy_hold_us: 1000,
            probe_rtt_ack_delay: true,
            control_lane: true,
            offload_frames: true,
            partial_checksums: true,
            stripe_flows: false,
            rotate_lanes: true,
            fold_lanes: true,
        }
    }
}

/// A fixed-port receive endpoint; source addresses are not admission filters.
#[derive(Clone, Debug)]
#[cfg_attr(feature = "bin", derive(serde::Deserialize))]
#[cfg_attr(feature = "bin", serde(deny_unknown_fields))]
pub struct Endpoint {
    /// Unique local endpoint name.
    pub name: String,
    /// Local IPv6 address; unspecified binds all addresses in this scope.
    pub listen_address: Ipv6Addr,
    /// Fixed nonzero receive-only port.
    pub listen_port: u16,
    /// Numeric interface index for a link-local listen address; otherwise zero.
    #[cfg_attr(feature = "bin", serde(default))]
    pub scope_id: u32,
    /// Optional interface or VRF binding.
    pub bind_device: Option<CString>,
}

impl Endpoint {
    /// Socket address to bind, without DNS or interface-name lookup.
    pub const fn socket_addr(&self) -> SocketAddrV6 {
        SocketAddrV6::new(self.listen_address, self.listen_port, 0, self.scope_id)
    }
}

/// One transmit destination, shared by any number of sessions.
///
/// No hostname is stored here. A resolution helper can supply an initial IPv6
/// address or later candidate; None leaves transmission waiting without delaying
/// TAP creation. Receive admission never compares a packet's source with this.
#[derive(Clone, Debug)]
pub struct Peer {
    /// Unique local peer name.
    pub name: String,
    /// Name of the local receive endpoint and transmit binding scope.
    pub endpoint: String,
    /// Initial raw IPv6 transmit destination, or None until supplied.
    pub address: Option<Ipv6Addr>,
    /// Remote fixed receive port; never an observed source port.
    pub peer_port: u16,
    /// Numeric interface index for link-local destinations; otherwise zero.
    pub scope_id: u32,
    /// Number of local transmit lanes, from 1 through 64.
    pub tx_lanes: usize,
    /// Discovery ceiling in UDP payload bytes, 1232..=8952; DATA starts at 1232.
    pub outer_payload_limit: usize,
    /// Explicit congestion group, or None to share the endpoint's binding scope.
    pub path_group: Option<String>,
}

impl Peer {
    /// Initial transmit address, without resolving names or opening sockets.
    pub const fn socket_addr(&self) -> Option<SocketAddrV6> {
        match self.address {
            Some(ip) => Some(SocketAddrV6::new(ip, self.peer_port, 0, self.scope_id)),
            None => None,
        }
    }
}

/// One Ethernet session. Handshake roles are elected, never configured.
#[derive(Clone, Debug)]
#[cfg_attr(feature = "bin", derive(serde::Deserialize))]
#[cfg_attr(feature = "bin", serde(deny_unknown_fields))]
pub struct Session {
    /// Unique local session name.
    pub name: String,
    /// Name of the peer carrying this session.
    pub peer: String,
    /// Explicitly provisioned admission cookie, unique across the daemon.
    pub cookie: UnquicUuid,
    /// TAP name, or None to use the session name.
    pub tap_name: Option<String>,
    /// Inner IP MTU, from 1500 through 9000.
    pub inner_mtu: u16,
    /// Interface MAC, or None for deterministic hostname/name derivation.
    pub mac: Option<MacAddress>,
    /// Number of TAP queues, from 1 through 64.
    #[cfg_attr(feature = "bin", serde(default = "one_queue"))]
    pub queue_count: usize,
}

#[cfg(feature = "bin")]
const fn one_queue() -> usize {
    1
}

impl Session {
    /// Effective TAP name; this does not allocate.
    pub fn tap_name(&self) -> &str {
        self.tap_name.as_deref().unwrap_or(&self.name)
    }
}

/// Validation failure. Diagnostics retain no cookie or user-provided value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigError {
    /// Configuration field, such as peers.endpoint.
    pub field: &'static str,
    /// Zero-based entry index, or None for a daemon-wide constraint.
    pub index: Option<usize>,
    /// Fixed description of the violated constraint.
    pub reason: &'static str,
}
impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(index) = self.index {
            write!(f, "{} entry {}: {}", self.field, index, self.reason)
        } else {
            write!(f, "{}: {}", self.field, self.reason)
        }
    }
}
impl std::error::Error for ConfigError {}

/// Immutable configuration with names resolved once to numeric indices.
///
/// Construction allocates; all lookups are allocation-free and lock-free.
pub struct Validated {
    config: Config,
    endpoint_for_peer: Vec<usize>,
    peer_for_session: Vec<usize>,
    path_group_for_peer: Vec<usize>,
    path_groups: usize,
    cookies: CookieIndex,
}

impl Validated {
    /// Validated configuration, immutable for the lifetime of the indices.
    pub const fn config(&self) -> &Config {
        &self.config
    }

    /// Resolves a peer index to its endpoint index in constant time.
    #[inline]
    pub fn endpoint_for_peer(&self, peer: usize) -> Option<usize> {
        self.endpoint_for_peer.get(peer).copied()
    }

    /// Number of independent sending-direction path groups.
    pub const fn path_groups(&self) -> usize {
        self.path_groups
    }

    /// Resolves a peer to its stable path-group index without allocation.
    ///
    /// Named groups share across endpoints. Default groups share an exact local
    /// address, scope ID and device binding, regardless of ports or peer names.
    #[inline]
    pub fn path_group_for_peer(&self, peer: usize) -> Option<usize> {
        self.path_group_for_peer.get(peer).copied()
    }

    /// Resolves a session index to its peer index in constant time.
    #[inline]
    pub fn peer_for_session(&self, session: usize) -> Option<usize> {
        self.peer_for_session.get(session).copied()
    }

    /// Resolves a cookie to its session index without allocating unknown state.
    #[inline]
    pub fn session_for_cookie(&self, cookie: UnquicUuid) -> Option<usize> {
        self.cookies.find(cookie)
    }
}

impl Config {
    /// Validates all entries and freezes their name/index relationships.
    ///
    /// This performs no file, environment, socket or DNS operations. Fixed
    /// runtime allocations must also be checked against memory_limit at startup.
    pub fn validate(self) -> Result<Validated, ConfigError> {
        if self.daemon.memory_limit == 0 {
            return Err(ConfigError {
                field: "daemon.memory_limit",
                index: None,
                reason: "must be nonzero",
            });
        }
        if !(20..=200).contains(&self.daemon.loss_threshold_permille) {
            return Err(ConfigError {
                field: "daemon.loss_threshold_permille",
                index: None,
                reason: "must be 20 through 200",
            });
        }
        if self.daemon.tx_hold_us > 1000 {
            return Err(ConfigError {
                field: "daemon.tx_hold_us",
                index: None,
                reason: "must be at most 1000",
            });
        }
        if self.daemon.turn_hold_us > 1000 {
            return Err(ConfigError {
                field: "daemon.turn_hold_us",
                index: None,
                reason: "must be at most 1000",
            });
        }
        if self.daemon.busy_hold_us > 1000 {
            return Err(ConfigError {
                field: "daemon.busy_hold_us",
                index: None,
                reason: "must be at most 1000",
            });
        }
        let endpoints = names(
            self.endpoints.iter().map(|e| e.name.as_str()),
            "endpoints.name",
        )?;
        let peers = names(self.peers.iter().map(|p| p.name.as_str()), "peers.name")?;
        names(
            self.sessions.iter().map(|s| s.name.as_str()),
            "sessions.name",
        )?;
        for (index, endpoint) in self.endpoints.iter().enumerate() {
            if endpoint.listen_port == 0 {
                return Err(invalid("endpoints.listen_port", index, "must be nonzero"));
            }
            if !valid_address(endpoint.listen_address, endpoint.scope_id, true) {
                return Err(invalid(
                    "endpoints.listen_address",
                    index,
                    "requires IPv6 unicast or unspecified; link-local requires scope_id",
                ));
            }
            if let Some(device) = &endpoint.bind_device
                && !interface_name(device.to_bytes())
            {
                return Err(invalid(
                    "endpoints.bind_device",
                    index,
                    "invalid interface name",
                ));
            }
            if self.endpoints[..index].iter().any(|previous| {
                previous.listen_port == endpoint.listen_port
                    && previous.bind_device == endpoint.bind_device
                    && previous.scope_id == endpoint.scope_id
                    && (previous.listen_address == endpoint.listen_address
                        || previous.listen_address.is_unspecified()
                        || endpoint.listen_address.is_unspecified())
            }) {
                return Err(invalid(
                    "endpoints.listen_address",
                    index,
                    "overlapping receive endpoints in the same binding scope",
                ));
            }
        }
        let mut endpoint_for_peer = Vec::with_capacity(self.peers.len());
        for (index, peer) in self.peers.iter().enumerate() {
            let endpoint = endpoints
                .get(peer.endpoint.as_str())
                .ok_or_else(|| invalid("peers.endpoint", index, "unknown endpoint"))?;
            endpoint_for_peer.push(*endpoint);
            if peer.peer_port == 0 {
                return Err(invalid("peers.peer_port", index, "must be nonzero"));
            }
            if let Some(ip) = peer.address
                && !valid_address(ip, peer.scope_id, false)
            {
                return Err(invalid(
                    "peers.address",
                    index,
                    "requires IPv6 unicast; link-local requires scope_id",
                ));
            }
            if !(1..=64).contains(&peer.tx_lanes) {
                return Err(invalid(
                    "peers.tx_lanes",
                    index,
                    "must be from 1 through 64",
                ));
            }
            if !(crate::BASE_UDP_PAYLOAD..=crate::socket::MAX_UDP_PAYLOAD)
                .contains(&peer.outer_payload_limit)
            {
                return Err(invalid(
                    "peers.outer_payload_limit",
                    index,
                    "must be from 1232 through 8952",
                ));
            }
            if peer
                .path_group
                .as_deref()
                .is_some_and(|name| !valid_name(name))
            {
                return Err(invalid(
                    "peers.path_group",
                    index,
                    "must be nonempty without NUL",
                ));
            }
        }
        #[derive(PartialEq, Eq, PartialOrd, Ord)]
        enum Group<'a> {
            Named(&'a str),
            Binding(Ipv6Addr, u32, Option<&'a std::ffi::CStr>),
        }
        let mut groups = BTreeMap::new();
        let path_group_for_peer = self
            .peers
            .iter()
            .enumerate()
            .map(|(index, peer)| {
                let endpoint = &self.endpoints[endpoint_for_peer[index]];
                let key = match peer.path_group.as_deref() {
                    Some(name) => Group::Named(name),
                    None => Group::Binding(
                        endpoint.listen_address,
                        endpoint.scope_id,
                        endpoint.bind_device.as_deref(),
                    ),
                };
                let next = groups.len();
                *groups.entry(key).or_insert(next)
            })
            .collect();
        let path_groups = groups.len();
        let mut peer_for_session = Vec::with_capacity(self.sessions.len());
        let mut taps = BTreeMap::new();
        for (index, session) in self.sessions.iter().enumerate() {
            let peer = peers
                .get(session.peer.as_str())
                .ok_or_else(|| invalid("sessions.peer", index, "unknown peer"))?;
            peer_for_session.push(*peer);
            let tap = session.tap_name();
            if !interface_name(tap.as_bytes()) || tap.contains('%') {
                return Err(invalid(
                    "sessions.tap_name",
                    index,
                    "invalid TAP name or automatic-name pattern",
                ));
            }
            if taps.insert(tap, index).is_some() {
                return Err(invalid(
                    "sessions.tap_name",
                    index,
                    "duplicate effective TAP name",
                ));
            }
            if !(1500..=9000).contains(&session.inner_mtu) {
                return Err(invalid(
                    "sessions.inner_mtu",
                    index,
                    "must be from 1500 through 9000",
                ));
            }
            if !(1..=64).contains(&session.queue_count) {
                return Err(invalid(
                    "sessions.queue_count",
                    index,
                    "must be from 1 through 64",
                ));
            }
        }
        let cookies =
            CookieIndex::new(self.sessions.iter().map(|s| s.cookie)).map_err(|_| ConfigError {
                field: "sessions.cookie",
                index: None,
                reason: "duplicate session cookie",
            })?;
        Ok(Validated {
            config: self,
            endpoint_for_peer,
            peer_for_session,
            path_group_for_peer,
            path_groups,
            cookies,
        })
    }
}

pub(crate) const fn unicast(ip: Ipv6Addr) -> bool {
    !ip.is_unspecified() && !ip.is_multicast() && ip.to_ipv4_mapped().is_none()
}

fn valid_address(ip: Ipv6Addr, scope: u32, allow_unspecified: bool) -> bool {
    (unicast(ip) || (allow_unspecified && ip.is_unspecified()))
        && (!ip.is_unicast_link_local() || scope != 0)
}

fn interface_name(name: &[u8]) -> bool {
    !name.is_empty()
        && name.len() < libc::IFNAMSIZ
        && name != b"."
        && name != b".."
        && !name
            .iter()
            .any(|b| *b == 0 || *b == b'/' || *b == b':' || b.is_ascii_whitespace())
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('\0')
}

fn names<'a>(
    values: impl Iterator<Item = &'a str>,
    field: &'static str,
) -> Result<BTreeMap<&'a str, usize>, ConfigError> {
    let mut names = BTreeMap::new();
    for (index, name) in values.enumerate() {
        if !valid_name(name) {
            return Err(invalid(field, index, "must be nonempty without NUL"));
        }
        if names.insert(name, index).is_some() {
            return Err(invalid(field, index, "duplicate name"));
        }
    }
    Ok(names)
}

fn invalid(field: &'static str, index: usize, reason: &'static str) -> ConfigError {
    ConfigError {
        field,
        index: Some(index),
        reason,
    }
}
