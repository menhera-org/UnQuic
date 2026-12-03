//! Thread ownership and control for the Linux transport.
//!
//! All transport storage is reserved before TAP readiness. Runtime workers own
//! packet state; the control handle reads status and queues cold address updates.

use crate::{
    config::{Config, Validated},
    counters::{Counters, LaneCounters, LaneSnapshot, Snapshot},
    handshake::State,
    reassembly, spsc,
    tap::Tap,
    worker::{Event, Wake, Worker},
};
use std::{
    ffi::CString,
    io,
    mem::size_of,
    net::{Ipv6Addr, SocketAddrV6},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
};

pub(crate) const BUFFERS: usize = 128;
pub(crate) const LANES: usize = 64;
pub(crate) const STACK_BYTES: usize = 512 * 1024;

/// Independently observed transport state for one configured session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionStatus {
    /// Handshake and liveness state.
    pub state: State,
    /// Last successfully applied TAP carrier state.
    pub carrier: bool,
    /// Last completed local commit barrier; zero before the first connection.
    pub generation: u64,
}

/// Startup, statistics and shutdown handle. A handle belongs to one run only.
#[derive(Clone, Default)]
pub struct Control(Arc<ControlState>);

#[derive(Default)]
struct ControlState {
    started: AtomicBool,
    ready: AtomicBool,
    shutdown: AtomicBool,
    stopped: AtomicBool,
    shared: OnceLock<Arc<Shared>>,
    handover: AtomicBool,
    // (session, queue, descriptor) released by workers stopping for a handover.
    handed: Mutex<Vec<(usize, usize, std::os::fd::OwnedFd)>>,
    // Duplicates of every TAP queue made at startup, once asked for.
    copies: Mutex<Option<Vec<(usize, usize, std::os::fd::OwnedFd)>>>,
}

#[derive(Clone, Copy)]
pub(crate) struct AddressRequest {
    pub peer: usize,
    pub address: SocketAddrV6,
}

/// `Shared::open_lanes` for a session that never folds its lanes, and for one
/// that uses them all until it has first been quiet.
pub(crate) const LANES_ALWAYS: u8 = u8::MAX;
pub(crate) const LANES_UNFOLDED: u8 = u8::MAX - 1;

pub(crate) struct Shared {
    pub config: Validated,
    // How many stores' worth of frame slots a session's owners share.
    pub frame_scale: usize,
    // Whether workers reserve the wide pools of offload-frame planes.
    pub wide_planes: bool,
    pub wakes: Vec<Arc<Wake>>,
    pub owners: Vec<Box<[AtomicU8]>>,
    pub status: Vec<AtomicU8>,
    pub generations: Vec<AtomicU64>,
    pub counters: Vec<Counters>,
    pub session_counters: Vec<Counters>,
    pub peer_counters: Vec<Counters>,
    pub receive_counters: Vec<LaneCounters>,
    pub transmit_counters: Vec<Vec<LaneCounters>>,
    pub bound: Vec<AtomicU64>,
    pub requests: Mutex<spsc::Producer<AddressRequest>>,
    pub address_pending: Vec<AtomicBool>,
    pub address_ready: Vec<AtomicU64>,
    // Next lane for a new flow per session, under daemon.balance_flows.
    pub flow_cursors: Vec<std::sync::atomic::AtomicUsize>,
    // The flow table all TAP readers share; empty unless daemon.balance_flows.
    pub flows: Box<[AtomicU64]>,
    // Per session, the stripes TAP readers claim for flows one worker cannot
    // carry; empty unless daemon.stripe_flows and daemon.balance_flows.
    pub stripes: Vec<Box<[crate::worker::Stripe]>>,
    // Per session and transmit lane, its owner's backlog mark; empty with stripes.
    pub backlog: Vec<Box<[AtomicU64]>>,
    // Per session, how far its receive lanes' owners are rotated; nonzero
    // only under daemon.rotate_lanes. Worker 0 writes.
    pub rotation: Vec<AtomicU8>,
    // Per session, one bit for each transmit lane whose path failed its
    // baseline. The lane's owner writes it and TAP readers route around it.
    pub failed_lanes: Vec<AtomicU64>,
    // Milliseconds of worker time before which no worker sends another
    // padded path-MTU probe.
    pub probe_next: AtomicU64,
    // Per session, how many of its data lanes new frames use: LANES_ALWAYS
    // with daemon.fold_lanes off, LANES_UNFOLDED for all of them until the
    // session has been quiet. The owner of the first data lane writes it and
    // TAP readers route by it.
    pub open_lanes: Vec<AtomicU8>,
    // Per session, set by any worker that saw one of those lanes fall behind.
    pub lane_pressed: Vec<AtomicBool>,
    // Per worker, the smoothed thousandths of its time it was not asleep.
    pub busy: Vec<AtomicU64>,
}

impl Control {
    /// Creates a handle without starting threads or opening devices.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether every configured TAP exists in the running instance.
    ///
    /// This does not imply administrative link-up, carrier, a bound socket or a
    /// connected peer. It becomes false when run returns.
    pub fn ready(&self) -> bool {
        self.0.ready.load(Ordering::Acquire)
    }

    /// Whether run has returned after joining all its workers.
    pub fn stopped(&self) -> bool {
        self.0.stopped.load(Ordering::Acquire)
    }

    /// Requests exit and wakes all workers. Safe before run or after it returns.
    pub fn shutdown(&self) {
        self.0.shutdown.store(true, Ordering::Release);
        if let Some(shared) = self.0.shared.get() {
            for wake in &shared.wakes {
                let _ = wake.notify();
            }
        }
    }

    pub(crate) fn quitting(&self) -> bool {
        self.0.shutdown.load(Ordering::Acquire)
    }

    /// Like [`shutdown`](Self::shutdown), but workers release their TAP queue
    /// descriptors instead of closing them; collect them with
    /// [`take_handed_queues`](Self::take_handed_queues) after run returns.
    pub fn handover(&self) {
        self.0.handover.store(true, Ordering::Release);
        self.shutdown();
    }

    pub(crate) fn handing_over(&self) -> bool {
        self.0.handover.load(Ordering::Acquire)
    }

    pub(crate) fn keep_queue(&self, session: usize, queue: usize, fd: std::os::fd::OwnedFd) {
        if let Ok(mut handed) = self.0.handed.lock() {
            handed.push((session, queue, fd));
        }
    }

    /// Queues released by a handover, as (session, queue index, descriptor)
    /// sorted by session and queue. Empty unless [`handover`](Self::handover) ran.
    pub fn take_handed_queues(&self) -> Vec<(usize, usize, std::os::fd::OwnedFd)> {
        let mut handed = self
            .0
            .handed
            .lock()
            .map(|mut handed| std::mem::take(&mut *handed))
            .unwrap_or_default();
        handed.sort_by_key(|&(session, queue, _)| (session, queue));
        handed
    }

    /// Asks the coming run to duplicate every TAP queue descriptor as it sets
    /// the TAPs up, for a service manager's descriptor store. Call before run
    /// and collect with [`take_queue_copies`](Self::take_queue_copies) once
    /// [`ready`](Self::ready); copies nobody collected close when run returns.
    pub fn keep_queue_copies(&self) {
        if let Ok(mut copies) = self.0.copies.lock() {
            copies.get_or_insert_with(Vec::new);
        }
    }

    /// The duplicates [`keep_queue_copies`](Self::keep_queue_copies) asked
    /// for, as (session, queue index, descriptor) in that order. Each refers
    /// to the same queue as the worker's own descriptor.
    pub fn take_queue_copies(&self) -> Vec<(usize, usize, std::os::fd::OwnedFd)> {
        self.0
            .copies
            .lock()
            .ok()
            .and_then(|mut copies| copies.take())
            .unwrap_or_default()
    }

    /// Queues an IPv6 candidate for a configured peer without changing its port.
    ///
    /// Call after readiness. Resolution belongs to the caller. A new address
    /// carries data only after a fresh handshake and worker commit barrier.
    /// A pending candidate preserves the old connection and transmit sockets.
    ///
    /// WouldBlock means startup has not published the control queue, an update
    /// for this peer is already queued, or the bounded command ring is full.
    /// Updates serialize while sessions still use both address slots.
    /// This cold control operation takes a mutex; packet workers never take it.
    /// InvalidInput rejects an invalid peer index or address/scope combination;
    /// BrokenPipe means shutdown was requested or run has stopped.
    pub fn supply_peer_address(
        &self,
        peer: usize,
        address: Ipv6Addr,
        scope_id: u32,
    ) -> io::Result<()> {
        if !crate::config::unicast(address) || (address.is_unicast_link_local() && scope_id == 0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if self.quitting() || self.stopped() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let shared = self.0.shared.get().ok_or(io::ErrorKind::WouldBlock)?;
        let configured = shared
            .config
            .config()
            .peers
            .get(peer)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let pending = &shared.address_pending[peer];
        pending
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| io::ErrorKind::WouldBlock)?;
        let request = AddressRequest {
            peer,
            address: SocketAddrV6::new(address, configured.peer_port, 0, scope_id),
        };
        let result = shared
            .requests
            .lock()
            .map_err(|_| io::Error::from(io::ErrorKind::Other))
            .and_then(|mut queue| {
                queue
                    .try_push(request)
                    .map_err(|_| io::ErrorKind::WouldBlock.into())
            });
        if result.is_err() {
            pending.store(false, Ordering::Release);
            return result;
        }
        shared.wakes[0].notify()
    }

    /// Samples a session by its index in Config.sessions, without allocation.
    pub fn session(&self, index: usize) -> Option<SessionStatus> {
        let value = self
            .0
            .shared
            .get()?
            .status
            .get(index)?
            .load(Ordering::Acquire);
        Some(SessionStatus {
            state: match value & 7 {
                1 => State::Establishing,
                2 => State::Active,
                3 => State::Degraded,
                4 => State::Inactive,
                _ => State::Configured,
            },
            carrier: value & 8 != 0,
            generation: self.0.shared.get()?.generations[index].load(Ordering::Acquire),
        })
    }

    /// Aggregates a session's worker totals across all its connections.
    ///
    /// Counts and occupancies sum; RTT/delay use the maximum and MTU the
    /// smallest nonzero value. MTU state prefers failed, probing, baseline,
    /// confirmed, then unknown. Unsupported stage-3 gauges remain zero.
    pub fn session_counters(&self, session: usize) -> Option<Snapshot> {
        let shared = self.0.shared.get()?;
        shared.config.config().sessions.get(session)?;
        let start = session * shared.workers();
        let mut result = Snapshot::default();
        for counters in &shared.session_counters[start..start + shared.workers()] {
            result.merge(counters.snapshot());
        }
        Some(result)
    }

    /// Aggregates this peer's sessions plus peer-owned socket setup errors.
    pub fn peer_counters(&self, peer: usize) -> Option<Snapshot> {
        let shared = self.0.shared.get()?;
        shared.config.config().peers.get(peer)?;
        let mut result = Snapshot::default();
        for session in 0..shared.config.config().sessions.len() {
            if shared.config.peer_for_session(session) == Some(peer) {
                result.merge(self.session_counters(session)?);
            }
        }
        let start = peer * shared.workers();
        for counters in &shared.peer_counters[start..start + shared.workers()] {
            result.merge(counters.snapshot());
        }
        Some(result)
    }

    /// Samples a current local transmit lane, numbered from one.
    pub fn transmit_lane_counters(&self, session: usize, lane: u16) -> Option<LaneSnapshot> {
        self.0
            .shared
            .get()?
            .transmit_counters
            .get(session)?
            .get(usize::from(lane.checked_sub(1)?))?
            .snapshot()
    }

    /// Samples a registered remote receive lane from its current worker owner.
    ///
    /// None means unregistered, retired or changing identity during this read.
    /// Drops before owner admission appear in worker/session totals.
    pub fn receive_lane_counters(&self, session: usize, lane: u16) -> Option<LaneSnapshot> {
        let shared = self.0.shared.get()?;
        let owner = shared.owners.get(session)?[usize::from(lane)].load(Ordering::Acquire);
        if owner == 0 || owner == 255 {
            return None;
        }
        let start = (session * shared.workers() + usize::from(owner - 1)) * LANES;
        shared.receive_counters[start..start + LANES]
            .iter()
            .filter_map(LaneCounters::snapshot)
            .find(|snapshot| snapshot.lane == lane)
    }

    /// Samples one worker's cumulative totals; fields are sampled independently.
    pub fn worker_counters(&self, worker: usize) -> Option<Snapshot> {
        Some(self.0.shared.get()?.counters.get(worker)?.snapshot())
    }
}

impl Shared {
    pub fn workers(&self) -> usize {
        self.wakes.len()
    }

    pub fn peer_bound(&self, peer: usize) -> bool {
        let Some(endpoint) = self.config.endpoint_for_peer(peer) else {
            return false;
        };
        self.bound[endpoint].load(Ordering::Acquire) == u64::MAX >> (64 - self.workers())
    }

    pub fn publish_state(&self, session: usize, state: State, carrier: bool) {
        let state = match state {
            State::Configured => 0,
            State::Establishing => 1,
            State::Active => 2,
            State::Degraded => 3,
            State::Inactive => 4,
        };
        self.status[session].store(state | (u8::from(carrier) << 3), Ordering::Release);
    }
}

/// Creates TAPs first, starts transport workers, and blocks until shutdown.
///
/// Readiness means TAP existence; sockets, address availability and handshakes
/// never delay it. The caller manages administrative link state. All workers
/// are joined and newly created TAPs are closed before this returns.
///
/// Initial addresses come from Config. The caller can supply initial or refreshed
/// IPv6 candidates through Control after TAP readiness.
///
/// InvalidInput reports configuration errors; OutOfMemory reports a reservation
/// above the configured ceiling or accounting overflow. Reusing a Control
/// returns AlreadyExists. Device, thread and fatal worker errors propagate.
/// A shutdown request does not skip validation or device setup. After return,
/// retained Control clones keep final counters and metadata, but no TAP queues.
pub fn run(config: Config, control: Control) -> io::Result<()> {
    run_adopting(config, control, Vec::new())
}

/// Fails as [`run`] would before it opens any device: on an invalid
/// configuration, or on storage above `memory_limit`.
pub fn check(config: Config) -> io::Result<()> {
    plan(config).map(drop)
}

/// The validated configuration, its worker count and its frame scale.
fn plan(config: Config) -> io::Result<(Validated, usize, usize)> {
    let config = config
        .validate()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let count = config
        .config()
        .sessions
        .iter()
        .map(|s| s.queue_count)
        .max()
        .unwrap_or(1);
    let frame_scale = frame_scale(&config, count)?;
    Ok((config, count, frame_scale))
}

/// Like [`run`], but session `i` uses `adopted[i]` when it is `Some`, a TAP
/// handed over by a previous process (see [`Tap::adopt`]), instead of
/// creating or reattaching one. Each adopted TAP must have the session's
/// queue count; missing entries mean create.
pub fn run_adopting(config: Config, control: Control, adopted: Vec<Option<Tap>>) -> io::Result<()> {
    if control.0.started.swap(true, Ordering::AcqRel) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    struct Finish(Control);
    impl Drop for Finish {
        fn drop(&mut self) {
            self.0.0.ready.store(false, Ordering::Release);
            self.0.0.stopped.store(true, Ordering::Release);
            // A retained handle keeps no TAP queue open.
            if let Ok(mut copies) = self.0.0.copies.lock() {
                *copies = None;
            }
        }
    }
    let _finish = Finish(control.clone());
    let (config, count, frame_scale) = plan(config)?;
    let wide_planes = wide_planes(&config, count, frame_scale);
    let sessions = config.config().sessions.len();
    let peers = config.config().peers.len();
    let endpoints = config.config().endpoints.len();
    let balance_flows = config.config().daemon.balance_flows;
    let fold_lanes = config.config().daemon.fold_lanes;
    let striping = balance_flows && config.config().daemon.stripe_flows;
    if peers > (u32::MAX as usize >> 7) || adopted.len() > sessions {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let (request_tx, request_rx) = spsc::channel();
    let wakes = (0..count)
        .map(|_| Wake::new().map(Arc::new))
        .collect::<io::Result<Vec<_>>>()?;
    #[cfg(feature = "trace")]
    crate::trace::init(count);
    let transmit_counters = (0..sessions)
        .map(|session| {
            let peer = config
                .peer_for_session(session)
                .ok_or(io::ErrorKind::InvalidInput)?;
            Ok((0..config.config().peers[peer].tx_lanes)
                .map(|_| LaneCounters::new())
                .collect())
        })
        .collect::<io::Result<_>>()?;
    let (stripes, backlog) = if striping {
        (
            (0..sessions)
                .map(|_| {
                    (0..crate::worker::STRIPE_SLOTS)
                        .map(|_| crate::worker::Stripe::default())
                        .collect()
                })
                .collect(),
            (0..sessions)
                .map(|session| {
                    let lanes = config
                        .peer_for_session(session)
                        .map_or(0, |peer| config.config().peers[peer].tx_lanes);
                    (0..lanes).map(|_| AtomicU64::new(0)).collect()
                })
                .collect(),
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let shared = Arc::new(Shared {
        config,
        frame_scale,
        wide_planes,
        wakes,
        owners: (0..sessions)
            .map(|_| (0..65_536).map(|_| AtomicU8::new(0)).collect())
            .collect(),
        status: (0..sessions).map(|_| AtomicU8::new(0)).collect(),
        generations: (0..sessions).map(|_| AtomicU64::new(0)).collect(),
        counters: (0..count).map(|_| Counters::new()).collect(),
        session_counters: (0..sessions * count).map(|_| Counters::new()).collect(),
        peer_counters: (0..peers * count).map(|_| Counters::new()).collect(),
        receive_counters: (0..sessions * count * LANES)
            .map(|_| LaneCounters::new())
            .collect(),
        transmit_counters,
        bound: (0..endpoints).map(|_| AtomicU64::new(0)).collect(),
        requests: Mutex::new(request_tx),
        address_pending: (0..peers).map(|_| AtomicBool::new(false)).collect(),
        address_ready: (0..peers * count).map(|_| AtomicU64::new(0)).collect(),
        flow_cursors: (0..sessions)
            .map(|_| std::sync::atomic::AtomicUsize::new(0))
            .collect(),
        flows: if balance_flows {
            (0..crate::worker::FLOW_SLOTS)
                .map(|_| AtomicU64::new(0))
                .collect()
        } else {
            Box::default()
        },
        stripes,
        backlog,
        rotation: (0..sessions).map(|_| AtomicU8::new(0)).collect(),
        failed_lanes: (0..sessions).map(|_| AtomicU64::new(0)).collect(),
        probe_next: AtomicU64::new(0),
        open_lanes: (0..sessions)
            .map(|_| {
                AtomicU8::new(if fold_lanes {
                    LANES_UNFOLDED
                } else {
                    LANES_ALWAYS
                })
            })
            .collect(),
        lane_pressed: (0..sessions).map(|_| AtomicBool::new(false)).collect(),
        busy: (0..count).map(|_| AtomicU64::new(0)).collect(),
    });
    let mut workers = (0..count)
        .map(|id| Worker::new(id, Arc::clone(&shared), control.clone()))
        .collect::<io::Result<Vec<_>>>()?;
    Worker::init_senders(&mut workers)?;
    workers[0].requests = Some(request_rx);
    for from in 0..count {
        for to in 0..count {
            if from != to {
                let (tx, rx) = spsc::channel();
                workers[from].outgoing[to] = Some(tx);
                workers[to].incoming[from] = Some(rx);
            }
        }
    }
    let mut adopted = adopted.into_iter();
    for (index, session) in shared.config.config().sessions.iter().enumerate() {
        let tap = match adopted.next().flatten() {
            Some(tap) if tap.queue_count() == session.queue_count => tap,
            Some(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "adopted TAP has a different queue count",
                ));
            }
            None => {
                let name =
                    CString::new(session.tap_name()).map_err(|_| io::ErrorKind::InvalidInput)?;
                Tap::create(&name, session.inner_mtu, session.queue_count, session.mac)?
            }
        };
        tap.enable_input_offloads()?;
        tap.raise_queue()?;
        if let Ok(mut copies) = control.0.copies.lock()
            && let Some(copies) = copies.as_mut()
        {
            for (queue, fd) in tap.duplicate_queues()?.into_iter().enumerate() {
                copies.push((index, queue, fd));
            }
        }
        for (worker, queue) in workers.iter_mut().zip(tap.into_queues()) {
            worker.attach_tap(index, queue)?;
        }
    }
    if control.0.shared.set(Arc::clone(&shared)).is_err() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    control.0.ready.store(true, Ordering::Release);
    let mut threads = Vec::with_capacity(count);
    let mut result = Ok(());
    for worker in workers {
        match std::thread::Builder::new()
            .stack_size(STACK_BYTES)
            .spawn(move || worker.run())
        {
            Ok(thread) => threads.push(thread),
            Err(error) => {
                control.shutdown();
                result = Err(error);
                break;
            }
        }
    }
    for thread in threads {
        let outcome = thread
            .join()
            .unwrap_or_else(|_| Err(io::ErrorKind::Other.into()));
        if result.is_ok() {
            result = outcome;
        }
    }
    result
}

/// The most frame slots per session that `memory_limit` pays for. Retained
/// frames are what a lane has in flight plus what waits behind them, so a
/// long or fast path needs more than one store's worth (design section 13).
fn frame_scale(config: &Validated, workers: usize) -> io::Result<usize> {
    let limit = config.config().daemon.memory_limit;
    crate::worker::FRAME_SCALES
        .into_iter()
        .find(|&scale| storage_bytes(config, workers, scale).is_some_and(|bytes| bytes <= limit))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::OutOfMemory,
                "transport storage exceeds memory_limit",
            )
        })
}

/// Whether `memory_limit` also pays for the wide pools of offload-frame
/// planes once it has paid for `frame_scale`. They come second, so they never
/// cost a configuration frame slots or its start.
fn wide_planes(config: &Validated, workers: usize, frame_scale: usize) -> bool {
    storage_bytes(config, workers, frame_scale)
        .zip(crate::worker::wide_surplus(
            config.config(),
            workers,
            frame_scale,
        ))
        .and_then(|(bytes, surplus)| bytes.checked_add(surplus))
        .is_some_and(|bytes| bytes <= config.config().daemon.memory_limit)
}

fn storage_bytes(config: &Validated, workers: usize, frame_scale: usize) -> Option<usize> {
    let raw = config.config();
    let sessions = raw.sessions.len();
    let commands = spsc::CAPACITY * size_of::<AddressRequest>() + 512;
    let queues = workers.checked_mul(workers - 1)?.checked_mul(
        spsc::CAPACITY
            .checked_mul(size_of::<Event>())?
            .checked_add(512)?,
    )?;
    let reassembly = sessions
        .checked_mul(LANES)?
        .checked_mul(reassembly::Lane::storage_bytes())?;
    let lane_counters = sessions
        .checked_mul(workers)?
        .checked_mul(LANES)?
        .checked_mul(size_of::<LaneCounters>())?;
    let totals = sessions
        .checked_add(raw.peers.len())?
        .checked_mul(workers)?
        .checked_mul(size_of::<Counters>())?;
    let transmit = (0..sessions).try_fold(0_usize, |total, session| {
        let peer = config.peer_for_session(session)?;
        total.checked_add(
            raw.peers[peer]
                .tx_lanes
                .checked_mul(size_of::<LaneCounters>())?,
        )
    })?;
    let flows = if raw.daemon.balance_flows {
        crate::worker::FLOW_SLOTS * size_of::<AtomicU64>()
    } else {
        0
    };
    let flows = if raw.daemon.balance_flows && raw.daemon.stripe_flows {
        // Stripe slots per session, and the backlog marks counted with the lanes.
        let marks = transmit / size_of::<LaneCounters>() * size_of::<AtomicU64>();
        sessions
            .checked_mul(crate::worker::STRIPE_SLOTS * size_of::<crate::worker::Stripe>())?
            .checked_add(marks)?
            .checked_add(flows)?
    } else {
        flows
    };
    let shared = sessions
        .checked_mul(65_536 + size_of::<Box<[AtomicU8]>>() + 2 + size_of::<AtomicU64>())?
        .checked_add(workers.checked_mul(STACK_BYTES + size_of::<Counters>() + 256)?)?
        .checked_add(flows)?;
    // Config owns caller-supplied capacities; count those even when mostly empty.
    let mut configuration = raw
        .endpoints
        .capacity()
        .checked_mul(size_of::<crate::config::Endpoint>())?
        .checked_add(
            raw.peers
                .capacity()
                .checked_mul(size_of::<crate::config::Peer>())?,
        )?
        .checked_add(
            raw.sessions
                .capacity()
                .checked_mul(size_of::<crate::config::Session>())?,
        )?;
    for endpoint in &raw.endpoints {
        configuration = configuration
            .checked_add(endpoint.name.capacity())?
            .checked_add(
                endpoint
                    .bind_device
                    .as_ref()
                    .map_or(0, |d| d.as_bytes_with_nul().len()),
            )?;
    }
    for peer in &raw.peers {
        configuration = configuration
            .checked_add(peer.name.capacity())?
            .checked_add(peer.endpoint.capacity())?
            .checked_add(peer.path_group.as_ref().map_or(0, String::capacity))?;
    }
    for session in &raw.sessions {
        configuration = configuration
            .checked_add(session.name.capacity())?
            .checked_add(session.peer.capacity())?
            .checked_add(session.tap_name.as_ref().map_or(0, String::capacity))?;
    }
    // Numeric references and a conservative bound for cookie hash buckets.
    configuration = configuration
        .checked_add(raw.peers.len().checked_mul(2 * size_of::<usize>())?)?
        .checked_add(sessions.checked_mul(128)?)?;
    [
        Worker::storage_bytes(config, workers, frame_scale)?,
        commands,
        lane_counters,
        totals,
        transmit,
        raw.endpoints.len().checked_mul(size_of::<AtomicU64>())?,
        raw.peers
            .len()
            .checked_mul(1 + workers.checked_mul(size_of::<AtomicU64>())?)?,
        queues,
        reassembly,
        shared,
        configuration,
    ]
    .into_iter()
    .try_fold(4096_usize, |sum, value| sum.checked_add(value))?
    .checked_mul(5)?
    .checked_div(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_validation_and_startup_shutdown_errors_precede_queue_access() {
        let control = Control::new();
        for address in [
            Ipv6Addr::UNSPECIFIED,
            Ipv6Addr::from([0xff; 16]),
            "::ffff:127.0.0.1".parse().unwrap(),
            "fe80::1".parse().unwrap(),
        ] {
            assert_eq!(
                control
                    .supply_peer_address(0, address, 0)
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::InvalidInput
            );
        }
        assert_eq!(
            control
                .supply_peer_address(0, Ipv6Addr::LOCALHOST, 0)
                .unwrap_err()
                .kind(),
            io::ErrorKind::WouldBlock
        );
        control.shutdown();
        assert_eq!(
            control
                .supply_peer_address(0, Ipv6Addr::LOCALHOST, 0)
                .unwrap_err()
                .kind(),
            io::ErrorKind::BrokenPipe
        );
    }

    #[test]
    fn memory_ceiling_and_single_use_fail_before_opening_devices() {
        let mut config = Config::default();
        config.daemon.memory_limit = 1;
        // check reports the same failure without a Control or a device.
        assert_eq!(
            check(config.clone()).unwrap_err().kind(),
            io::ErrorKind::OutOfMemory
        );
        assert!(check(Config::default()).is_ok());
        let control = Control::new();
        assert_eq!(
            run(config, control.clone()).unwrap_err().kind(),
            io::ErrorKind::OutOfMemory
        );
        assert!(!control.ready());
        assert!(control.stopped());
        assert_eq!(
            run(Config::default(), control).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
    }

    #[test]
    fn recovery_storage_respects_default_and_explicit_memory_limits() {
        use crate::config::{Endpoint, Peer, Session};
        let mut config = Config::default();
        config.endpoints.push(Endpoint {
            name: "rx".into(),
            listen_address: Ipv6Addr::LOCALHOST,
            listen_port: 40000,
            scope_id: 0,
            bind_device: None,
        });
        config.peers.push(Peer {
            name: "peer".into(),
            endpoint: "rx".into(),
            address: Some(Ipv6Addr::LOCALHOST),
            peer_port: 40001,
            scope_id: 0,
            tx_lanes: 8,
            outer_payload_limit: 8952,
            path_group: None,
        });
        config.sessions.push(Session {
            name: "memory-test".into(),
            peer: "peer".into(),
            cookie: crate::UnquicUuid::from_bytes([1; 16]),
            tap_name: None,
            inner_mtu: 1500,
            mac: None,
            queue_count: 8,
        });
        let normal = config.clone().validate().unwrap();
        let normal_bytes = storage_bytes(&normal, 8, 1).unwrap();
        assert!(normal_bytes <= normal.config().daemon.memory_limit);
        // The default limit has no room left for wide plane pools here, and
        // the daemon starts without them.
        assert_eq!(frame_scale(&normal, 8).unwrap(), 1);
        assert!(!wide_planes(&normal, 8, 1));

        config.peers[0].tx_lanes = 64;
        let larger = config.clone().validate().unwrap();
        let larger_bytes = storage_bytes(&larger, 8, 1).unwrap();
        assert!(larger_bytes > larger.config().daemon.memory_limit);
        assert!(larger_bytes > normal_bytes);
        assert_eq!(
            frame_scale(&larger, 8).unwrap_err().kind(),
            io::ErrorKind::OutOfMemory
        );

        config.daemon.memory_limit = larger_bytes;
        let explicit = config.clone().validate().unwrap();
        assert_eq!(storage_bytes(&explicit, 8, 1), Some(larger_bytes));
        assert_eq!(explicit.config().peers[0].tx_lanes, 64);
        assert_eq!(explicit.config().sessions[0].queue_count, 8);
    }

    #[test]
    fn frame_slots_grow_with_the_memory_limit() {
        use crate::config::{Endpoint, Peer, Session};
        let mut config = Config::default();
        config.endpoints.push(Endpoint {
            name: "rx".into(),
            listen_address: Ipv6Addr::LOCALHOST,
            listen_port: 40000,
            scope_id: 0,
            bind_device: None,
        });
        config.peers.push(Peer {
            name: "peer".into(),
            endpoint: "rx".into(),
            address: Some(Ipv6Addr::LOCALHOST),
            peer_port: 40001,
            scope_id: 0,
            tx_lanes: 4,
            outer_payload_limit: 1452,
            path_group: None,
        });
        config.sessions.push(Session {
            name: "scale-test".into(),
            peer: "peer".into(),
            cookie: crate::UnquicUuid::from_bytes([1; 16]),
            tap_name: None,
            inner_mtu: 1500,
            mac: None,
            queue_count: 4,
        });
        let bytes = |scale| storage_bytes(&config.clone().validate().unwrap(), 4, scale).unwrap();
        let [one, two, four] = [bytes(1), bytes(2), bytes(4)];
        assert!(one < two && two < four);
        // The default limit pays for double with four workers, as implementation-notes.md
        // says, and for the wide plane pools on top.
        let default = Config::default().daemon.memory_limit;
        assert!(two <= default && default < four);
        let validated = config.clone().validate().unwrap();
        assert!(wide_planes(&validated, 4, 2));
        // A limit that pays for the frame slots alone keeps them and goes without.
        config.daemon.memory_limit = two;
        let validated = config.clone().validate().unwrap();
        assert_eq!(frame_scale(&validated, 4).unwrap(), 2);
        assert!(!wide_planes(&validated, 4, 2));
        config.daemon.memory_limit = default;
        // The limit that pays for exactly a scale selects it; a byte less, the one below.
        for (limit, scale) in [(one, 1), (two - 1, 1), (two, 2), (four - 1, 2), (four, 4)] {
            config.daemon.memory_limit = limit;
            let validated = config.clone().validate().unwrap();
            assert_eq!(frame_scale(&validated, 4).unwrap(), scale);
        }
        config.daemon.memory_limit = usize::MAX;
        assert_eq!(
            frame_scale(&config.clone().validate().unwrap(), 4).unwrap(),
            4
        );
        // With a second session each owner's store holds two quotas, so only double fits.
        let mut second = config.sessions[0].clone();
        second.name = "other".into();
        second.cookie = crate::UnquicUuid::from_bytes([2; 16]);
        config.sessions.push(second);
        assert_eq!(
            frame_scale(&config.clone().validate().unwrap(), 4).unwrap(),
            2
        );
        config.sessions.pop();
        config.daemon.memory_limit = one - 1;
        assert!(frame_scale(&config.validate().unwrap(), 4).is_err());
    }

    #[test]
    fn accounting_includes_reserved_config_capacity_and_worker_queues() {
        let empty = Config::default().validate().unwrap();
        let baseline = storage_bytes(&empty, 1, 1).unwrap();
        let mut reserved = Config::default();
        reserved.peers.reserve(10_000);
        let reserved = reserved.validate().unwrap();
        assert!(storage_bytes(&reserved, 1, 1).unwrap() > baseline + 1_000_000);
        assert!(storage_bytes(&empty, 4, 1).unwrap() > baseline * 4);
    }
}
