//! Worker-owned polling primitives and transport loop support.

mod feedback;
mod frames;
mod recovery;
mod sender;
use recovery::Place;

use crate::sys::{cvt, invalid};
use std::{
    io,
    mem::{size_of, zeroed},
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    sync::Arc,
    time::Duration,
};

const WAKE_TOKEN: u64 = 0;
const TIMER_TOKEN: u64 = 1;

/// Nonblocking eventfd shared only for batch notifications.
pub(crate) struct Wake {
    fd: OwnedFd,
    /// Set by the owning worker before it blocks, cleared when it wakes.
    sleeping: std::sync::atomic::AtomicBool,
    /// Set with `sleeping` when the owner blocks with work that waits for a
    /// box another worker holds, so that the box's return must wake it.
    returns: std::sync::atomic::AtomicBool,
}

impl Wake {
    pub(crate) fn new() -> io::Result<Self> {
        // SAFETY: eventfd has no pointer arguments and returns a new descriptor.
        let fd = cvt(unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) })?;
        Ok(Self {
            // SAFETY: fd is a newly created descriptor with one owner.
            fd: unsafe { OwnedFd::from_raw_fd(fd) },
            sleeping: std::sync::atomic::AtomicBool::new(false),
            returns: std::sync::atomic::AtomicBool::new(false),
        })
    }

    /// Wakes the owner after work was published to one of its queues, but only
    /// if it is blocked or about to block; a busy owner drains its queues anyway.
    ///
    /// Pairs with [`Wake::sleep`]: either this sees the flag or the owner's
    /// recheck sees the published work.
    pub(crate) fn notify_queued(&self) -> io::Result<()> {
        std::sync::atomic::fence(Ordering::SeqCst);
        if self.sleeping.load(Ordering::Relaxed) {
            self.notify()
        } else {
            Ok(())
        }
    }

    /// Wakes the owner for a box returned to its pool, but only if it sleeps
    /// with work waiting for one; otherwise the box waits in its queue for
    /// the owner's next turn. Pairs with [`Wake::sleep`] as notify_queued does.
    pub(crate) fn notify_return(&self) -> io::Result<()> {
        std::sync::atomic::fence(Ordering::SeqCst);
        if self.sleeping.load(Ordering::Relaxed) && self.returns.load(Ordering::Relaxed) {
            self.notify()
        } else {
            Ok(())
        }
    }

    /// Marks the owner as about to block, and whether a returned box must
    /// wake it. The caller must then recheck every incoming queue and call
    /// [`Wake::awake`] instead of blocking if any has work.
    fn sleep(&self, returns: bool) {
        self.returns.store(returns, Ordering::Relaxed);
        self.sleeping.store(true, Ordering::Relaxed);
        std::sync::atomic::fence(Ordering::SeqCst);
    }

    fn awake(&self) {
        self.sleeping.store(false, Ordering::Relaxed);
    }

    pub(crate) fn notify(&self) -> io::Result<()> {
        let value = 1_u64;
        loop {
            // SAFETY: value contains exactly the eight bytes eventfd consumes.
            let count = unsafe {
                libc::write(
                    self.fd.as_raw_fd(),
                    (&value as *const u64).cast(),
                    size_of::<u64>(),
                )
            };
            if count == size_of::<u64>() as isize {
                return Ok(());
            }
            let error = if count < 0 {
                io::Error::last_os_error()
            } else {
                io::ErrorKind::WriteZero.into()
            };
            match error.kind() {
                io::ErrorKind::Interrupted => continue,
                io::ErrorKind::WouldBlock => return Ok(()),
                _ => return Err(error),
            }
        }
    }

    fn drain(&self) -> io::Result<()> {
        drain_counter(self.fd.as_fd())
    }
}

/// One worker's epoll and absolute monotonic timer.
pub(crate) struct Reactor {
    poll: OwnedFd,
    timer: OwnedFd,
    wake: Arc<Wake>,
    deadline: Option<Duration>,
    // Whether epoll_pwait2 (Linux 5.11) carries deadlines, so the timer is
    // never set; cleared on ENOSYS.
    pwait2: bool,
}

impl Reactor {
    pub(crate) fn new(wake: Arc<Wake>) -> io::Result<Self> {
        // SAFETY: epoll_create1 has no pointer arguments and returns a new fd.
        let fd = cvt(unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) })?;
        // SAFETY: fd is a new descriptor with one owner.
        let poll = unsafe { OwnedFd::from_raw_fd(fd) };
        // SAFETY: timerfd_create has no pointer arguments and returns a new fd.
        let fd = cvt(unsafe {
            libc::timerfd_create(
                libc::CLOCK_MONOTONIC,
                libc::TFD_NONBLOCK | libc::TFD_CLOEXEC,
            )
        })?;
        // SAFETY: fd is a new descriptor with one owner.
        let timer = unsafe { OwnedFd::from_raw_fd(fd) };
        let reactor = Self {
            poll,
            timer,
            wake,
            deadline: None,
            pwait2: true,
        };
        reactor.add(reactor.wake.fd.as_fd(), WAKE_TOKEN, libc::EPOLLIN as u32)?;
        reactor.add(reactor.timer.as_fd(), TIMER_TOKEN, libc::EPOLLIN as u32)?;
        Ok(reactor)
    }

    pub(crate) fn add(&self, fd: BorrowedFd<'_>, token: u64, events: u32) -> io::Result<()> {
        self.control(libc::EPOLL_CTL_ADD, fd, token, events)
    }

    pub(crate) fn modify(&self, fd: BorrowedFd<'_>, token: u64, events: u32) -> io::Result<()> {
        self.control(libc::EPOLL_CTL_MOD, fd, token, events)
    }

    pub(crate) fn remove(&self, fd: BorrowedFd<'_>) -> io::Result<()> {
        self.control(libc::EPOLL_CTL_DEL, fd, 0, 0)
    }

    fn control(
        &self,
        operation: i32,
        fd: BorrowedFd<'_>,
        token: u64,
        events: u32,
    ) -> io::Result<()> {
        let mut event = libc::epoll_event { events, u64: token };
        // SAFETY: event is initialized and writable for the syscall's duration.
        cvt(unsafe {
            libc::epoll_ctl(self.poll.as_raw_fd(), operation, fd.as_raw_fd(), &mut event)
        })?;
        Ok(())
    }

    pub(crate) fn wait(
        &self,
        events: &mut [libc::epoll_event],
        timeout_ms: i32,
    ) -> io::Result<usize> {
        if events.is_empty() || events.len() > i32::MAX as usize || timeout_ms < -1 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // SAFETY: events is writable for the bounded number of output records.
        let count = cvt(unsafe {
            libc::epoll_wait(
                self.poll.as_raw_fd(),
                events.as_mut_ptr(),
                events.len() as i32,
                timeout_ms,
            )
        })?;
        Ok(count as usize)
    }

    /// Polls without blocking, or blocks until an event or `deadline`. With
    /// epoll_pwait2 the deadline is its timeout, which saves setting and
    /// draining the timer, a syscall each, on every sleep; older kernels
    /// arm the timer instead.
    pub(crate) fn wait_until(
        &mut self,
        events: &mut [libc::epoll_event],
        block: bool,
        deadline: Option<Duration>,
    ) -> io::Result<usize> {
        if !block {
            return self.wait(events, 0);
        }
        if self.pwait2 {
            if events.is_empty() || events.len() > i32::MAX as usize {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let timeout = match deadline {
                Some(due) => {
                    let left = due.saturating_sub(monotonic_now()?);
                    Some(libc::timespec {
                        tv_sec: left
                            .as_secs()
                            .try_into()
                            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?,
                        tv_nsec: left.subsec_nanos().into(),
                    })
                }
                None => None,
            };
            let timeout = timeout
                .as_ref()
                .map_or(std::ptr::null(), std::ptr::from_ref);
            // SAFETY: events is writable for its bounded length, timeout is null
            // or a valid timespec, and a null signal mask needs no size.
            let count = unsafe {
                libc::syscall(
                    libc::SYS_epoll_pwait2,
                    self.poll.as_raw_fd(),
                    events.as_mut_ptr(),
                    events.len() as libc::c_int,
                    timeout,
                    std::ptr::null::<libc::sigset_t>(),
                    0_usize,
                )
            };
            if count >= 0 {
                return Ok(count as usize);
            }
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::ENOSYS) {
                return Err(error);
            }
            self.pwait2 = false;
        }
        self.arm(deadline)?;
        self.wait(events, -1)
    }

    pub(crate) fn drain(&mut self, token: u64) -> io::Result<()> {
        match token {
            WAKE_TOKEN => self.wake.drain(),
            TIMER_TOKEN => {
                drain_counter(self.timer.as_fd())?;
                self.deadline = None;
                Ok(())
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn arm(&mut self, deadline: Option<Duration>) -> io::Result<()> {
        // An earlier wake still services a later deadline; do not postpone it each turn.
        if self.deadline == deadline
            || matches!((self.deadline, deadline), (Some(armed), Some(due)) if armed <= due)
        {
            return Ok(());
        }
        let value = match deadline {
            Some(value) => value.max(Duration::from_nanos(1)),
            None => Duration::ZERO,
        };
        let seconds = value
            .as_secs()
            .try_into()
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        let spec = libc::itimerspec {
            it_interval: libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            },
            it_value: libc::timespec {
                tv_sec: seconds,
                tv_nsec: value.subsec_nanos().into(),
            },
        };
        #[cfg(feature = "profile")]
        let started = crate::profile::now();
        // SAFETY: spec is initialized; the old value is not requested.
        cvt(unsafe {
            libc::timerfd_settime(
                self.timer.as_raw_fd(),
                libc::TFD_TIMER_ABSTIME,
                &spec,
                std::ptr::null_mut(),
            )
        })?;
        #[cfg(feature = "profile")]
        crate::profile::syscall(1, started, 1);
        self.deadline = deadline;
        Ok(())
    }
}

fn drain_counter(fd: BorrowedFd<'_>) -> io::Result<()> {
    let mut value = 0_u64;
    loop {
        // SAFETY: value is a writable eight-byte eventfd/timerfd counter.
        let count = unsafe {
            libc::read(
                fd.as_raw_fd(),
                (&mut value as *mut u64).cast(),
                size_of::<u64>(),
            )
        };
        if count == size_of::<u64>() as isize {
            return Ok(());
        }
        let error = if count < 0 {
            io::Error::last_os_error()
        } else {
            io::ErrorKind::UnexpectedEof.into()
        };
        match error.kind() {
            io::ErrorKind::Interrupted => continue,
            io::ErrorKind::WouldBlock => return Ok(()),
            _ => return Err(error),
        }
    }
}

pub(crate) fn monotonic_now() -> io::Result<Duration> {
    let mut value = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: value is writable; CLOCK_MONOTONIC has a nonnegative epoch.
    cvt(unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut value) })?;
    Ok(Duration::new(value.tv_sec as u64, value.tv_nsec as u32))
}

/// epoll_pwait2 may sleep past its timeout by the thread's timer slack, 50 µs
/// by default, which delayed paced sends enough to lose frames; a timerfd has
/// no slack. One nanosecond is the least the kernel accepts (0 restores the default).
fn tighten_timer_slack() {
    // SAFETY: PR_SET_TIMERSLACK takes an integer and changes only this thread;
    // failure leaves the default slack, which is still correct, only later.
    unsafe { libc::prctl(libc::PR_SET_TIMERSLACK, 1 as libc::c_ulong) };
}

pub(crate) fn pin_to_allowed(index: usize) -> io::Result<()> {
    // SAFETY: a zeroed cpu_set_t is a valid empty set.
    let mut allowed: libc::cpu_set_t = unsafe { zeroed() };
    // SAFETY: allowed is writable for exactly the supplied size; pid 0 is self.
    cvt(unsafe { libc::sched_getaffinity(0, size_of::<libc::cpu_set_t>(), &mut allowed) })?;
    // SAFETY: allowed is initialized and CPU_COUNT only reads the set.
    let count = unsafe { libc::CPU_COUNT(&allowed) } as usize;
    if count == 0 {
        return Err(invalid("empty CPU affinity mask"));
    }
    let cpu = (0..libc::CPU_SETSIZE as usize)
        .filter(|&cpu| {
            // SAFETY: cpu is within the initialized CPU set's bounds.
            unsafe { libc::CPU_ISSET(cpu, &allowed) }
        })
        .nth(index % count)
        .ok_or_else(|| invalid("invalid CPU affinity mask"))?;
    // SAFETY: allowed is writable and cpu is in bounds.
    unsafe {
        libc::CPU_ZERO(&mut allowed);
        libc::CPU_SET(cpu, &mut allowed);
    }
    // SAFETY: the initialized mask applies only to this calling thread.
    cvt(unsafe { libc::sched_setaffinity(0, size_of::<libc::cpu_set_t>(), &allowed) })?;
    Ok(())
}

use crate::{
    BASE_UDP_PAYLOAD, MAX_FRAME_LEN,
    counters::Snapshot,
    handshake::{
        self, Connection, Effects, Tag,
        barrier::{Barrier, Command, Phase, Progress},
    },
    loss::WIDE_FRAME_LEN,
    pacing, pack, pmtu,
    reassembly::{self, Admission},
    runtime::{AddressRequest, BUFFERS, Control, LANES, LANES_ALWAYS, LANES_UNFOLDED, Shared},
    socket::{BATCH_SIZE, ReceiveDatagram, ReceiveSocket, SendDatagram, TransmitSocket},
    spsc::{Consumer, Producer},
    stripe,
    tap::TapQueue,
    wire::{self, Datagram, Header, Record},
};
use std::{
    collections::VecDeque,
    net::SocketAddrV6,
    ops::Range,
    sync::atomic::{AtomicU64, Ordering},
};

const TAP_TOKEN: u64 = 1 << 32;
const TX_TOKEN: u64 = 2 << 32;
const RETRY: Duration = Duration::from_millis(1);
const RECEIVE_BYTES: usize = 65_536;
// Absorb a synchronized GSO burst before bounding fresh work; an oversized source needs an empty lane.
const FRESH_BYTES: usize = 2 * 1024 * 1024;
// A bounded GRO backlog must not consume the transmit pool (or vice versa).
const RECEIVE_BUFFERS: usize = 8;
const _: () = assert!(RECEIVE_BUFFERS <= BATCH_SIZE && RECEIVE_BUFFERS < BUFFERS);

// Yield at datagram boundaries; one final datagram may exceed the record/byte target.
#[derive(Default)]
struct ReceiveBudget {
    datagrams: usize,
    records: usize,
    bytes: usize,
}

impl ReceiveBudget {
    fn exhausted(&self) -> bool {
        self.datagrams >= BATCH_SIZE || self.records >= BATCH_SIZE || self.bytes >= 64 * 1024
    }
}
// Receive quotas follow from fixed lane/slot counts, without shared reservations.
const _: () = assert!(LANES * reassembly::FRAME_CAPACITY <= 8192);
const _: () =
    assert!(LANES * reassembly::FRAME_CAPACITY * reassembly::SLOT_LEN <= 64 * 1024 * 1024);

/// Factors by which a session's frame slots may exceed one store's worth,
/// largest first; the runtime takes the first that fits `memory_limit`.
pub(crate) const FRAME_SCALES: [usize; 3] = [4, 2, 1];

/// Frames one owner retains for a session: `scale` even shares of a store,
/// and never more than a store holds.
const fn frame_quota(workers: usize, scale: usize) -> usize {
    let quota = scale * frames::CAPACITY / workers;
    if quota > frames::CAPACITY {
        frames::CAPACITY
    } else {
        quota
    }
}

/// Free buffers TAP reads leave beyond the receive reserve when other workers
/// transmit for the session. Reads then stop before admission does, so frames
/// other readers hand this owner still find exchange buffers; otherwise
/// owners that also read fill their pools with their own reads and refuse
/// every handoff.
const fn owner_reserve(workers: usize) -> usize {
    if workers > 1 { BUFFERS / 8 } else { 0 }
}

// A worker can retain frames only for sessions where it reads TAP or owns TX lanes.
// A scale above one is refused where the sessions' quotas would no longer fit one
// store together: a larger budget must not come out of another session's share.
fn frame_capacity(
    config: &crate::config::Config,
    workers: usize,
    id: usize,
    scale: usize,
) -> Option<usize> {
    if workers == 0 || id >= workers {
        return None;
    }
    config.sessions.iter().try_fold(0_usize, |slots, session| {
        let peer = config.peers.iter().find(|peer| peer.name == session.peer)?;
        let owners = session.queue_count.max(peer.tx_lanes.min(workers));
        if owners == 0 {
            return None;
        }
        if id >= owners {
            return Some(slots);
        }
        let slots = slots.saturating_add(frame_quota(owners, scale));
        (scale == 1 || slots <= frames::CAPACITY).then_some(slots.min(frames::CAPACITY))
    })
}

/// Coverage planes, 7 KiB each, that one worker reserves for offload frames
/// under `daemon.offload_frames`. `wide` gives one for an eighth of its frame
/// slots: a run of twelve segments takes one slot where its segments would
/// take twelve, so that covers the bytes the frame slots were sized for.
/// Otherwise it has WIDE_MIN, and a lane whose round trip holds more runs
/// than that sends the rest one frame per segment.
fn offload_slots(config: &crate::config::Config, capacity: usize, wide: bool) -> usize {
    if !config.daemon.offload_frames {
        0
    } else if wide {
        (capacity / 8).max(frames::Store::WIDE_MIN).min(capacity)
    } else {
        frames::Store::WIDE_MIN.min(capacity)
    }
}

/// Bytes the wide plane pools add to `Worker::storage_bytes`, which counts
/// the least. The memory limit pays for them only after the frame slots.
pub(crate) fn wide_surplus(
    config: &crate::config::Config,
    workers: usize,
    frame_scale: usize,
) -> Option<usize> {
    (0..workers).try_fold(0_usize, |bytes, id| {
        let capacity = frame_capacity(config, workers, id, frame_scale)?;
        let planes = offload_slots(config, capacity, true) - offload_slots(config, capacity, false);
        bytes.checked_add(planes.checked_mul(frames::Store::WIDE_BYTES)?)
    })
}

/// Entries in the `balance_flows` table every TAP reader shares: 128 KiB.
pub(crate) const FLOW_SLOTS: usize = 16_384;
/// A flow keeps its lane until silent this long, far beyond any frame's
/// 200 ms sender and receiver lifetimes, so moving it cannot reorder frames.
const FLOW_IDLE_MS: u64 = 1000;
const FLOW_MS_MASK: u64 = 0xff_ffff;

/// Milliseconds from a shared 24-bit stamp to `now`. Workers stamp with
/// the time their own turn began, so a stamp may lie a little ahead of the
/// worker reading it; up to a second ahead counts as just now instead of
/// wrapping to hours ago.
const fn stamp_age(now: u64, stamp: u64) -> u64 {
    let age = now.wrapping_sub(stamp) & FLOW_MS_MASK;
    if age > FLOW_MS_MASK - 1000 { 0 } else { age }
}

/// Stripes per session, one per writer slot of `stripe::Writer`.
pub(crate) const STRIPE_SLOTS: usize = 16;
/// A flow-table lane value with this bit names a stripe slot instead.
const STRIPED: usize = 0x80;
/// How long a lane's owner must keep refusing admission before the next read
/// of a flow on it stripes the flow.
// shortcut: fixed times stand in for the design's one pacing round; derive
// them from the lane's pacing rate if measurement shows striping starting
// too late or on paths that are merely congested.
const STRIPE_PRESS_MS: u64 = 10;
/// A refusal this long after the previous one starts a new episode.
const STRIPE_EPISODE_MS: u64 = 100;
/// A stripe slot silent this long may be claimed again: twice a flow entry's
/// idle time, so no live entry still names it, and past the writer's
/// one-second restart.
const STRIPE_IDLE_MS: u64 = 2 * FLOW_IDLE_MS;
const STRIPE_IN_USE: u64 = 1 << 32;
const STRIPE_REFUSING: u64 = 1 << 48;
const SEQUENCE_MASK: u64 = (1 << 48) - 1;

/// One stripe slot TAP readers share: a use stamp, and the next read number
/// (high 16 bits) and sequence (low 48 bits).
#[derive(Default)]
pub(crate) struct Stripe {
    stamp: AtomicU64,
    next: AtomicU64,
}

/// A transmit owner records refusing admission on its lane: the episode's
/// first refusal in bits 24..48 and its latest in bits 0..24. Only the
/// owner writes, at most once per millisecond.
fn mark_refusal(mark: &AtomicU64, ms: u64) {
    let now = ms & FLOW_MS_MASK;
    let old = mark.load(Ordering::Relaxed);
    let last = old & FLOW_MS_MASK;
    let new = if old == 0 || now.wrapping_sub(last) & FLOW_MS_MASK >= STRIPE_EPISODE_MS {
        STRIPE_REFUSING | now << 24 | now
    } else if last != now {
        old & !FLOW_MS_MASK | now
    } else {
        return;
    };
    mark.store(new, Ordering::Relaxed);
}

/// Whether a lane's owner is still refusing admission and has been for
/// STRIPE_PRESS_MS.
fn backlogged(mark: &AtomicU64, ms: u64) -> bool {
    let now = ms & FLOW_MS_MASK;
    let old = mark.load(Ordering::Relaxed);
    let (first, last) = ((old >> 24) & FLOW_MS_MASK, old & FLOW_MS_MASK);
    old != 0
        && stamp_age(now, last) < STRIPE_EPISODE_MS
        && last.wrapping_sub(first) & FLOW_MS_MASK >= STRIPE_PRESS_MS
}

/// Claims an idle stripe slot and restarts its reads and sequence at 1.
fn claim_stripe(stripes: &[Stripe], ms: u64) -> Option<usize> {
    let now = ms & FLOW_MS_MASK;
    stripes.iter().position(|stripe| {
        let old = stripe.stamp.load(Ordering::Acquire);
        (old == 0 || stamp_age(now, old) >= STRIPE_IDLE_MS)
            && stripe
                .stamp
                .compare_exchange(
                    old,
                    STRIPE_IN_USE | now,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_ok()
            && {
                stripe.next.store(1, Ordering::Release);
                true
            }
    })
}

/// Takes a striped read's lane, the next of the data lanes in turn, and the
/// first of its `frames` sequences. Lanes `own` names, those the reading
/// worker transmits itself, are left out while two others remain: that
/// worker already handles every frame of the flow once.
fn stripe_read(
    stripe: &Stripe,
    frames: usize,
    data: std::ops::Range<usize>,
    ms: u64,
    own: impl Fn(usize) -> bool,
) -> (usize, u64) {
    let now = ms & FLOW_MS_MASK;
    let stamp = stripe.stamp.load(Ordering::Relaxed);
    if stamp & FLOW_MS_MASK != now {
        let _ = stripe.stamp.compare_exchange(
            stamp,
            STRIPE_IN_USE | now,
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
    }
    let old = stripe
        .next
        .fetch_add((1 << 48) | frames as u64, Ordering::AcqRel);
    let turn = (old >> 48) as usize;
    let others = data.clone().filter(|&lane| !own(lane)).count();
    let lane = if others >= 2 {
        data.clone()
            .filter(|&lane| !own(lane))
            .nth(turn % others)
            .unwrap_or(data.start)
    } else {
        data.start + turn % data.len().max(1)
    };
    (lane, old & SEQUENCE_MASK)
}

/// Other data lanes a session needs before a TAP reader stops placing new
/// flows on the lanes it transmits itself. Reading costs a worker about a
/// third of what transmitting the same bytes does, so with six other lanes
/// to share the transmit work a worker that reads a whole TAP is the
/// busiest even with none of its own; with fewer, the others are (design
/// section 13.1).
const SPARE_LANES: usize = 6;

/// A new flow's data lane, the next in turn. Lanes `own` names, those the
/// reading worker transmits itself, are passed over while SPARE_LANES others
/// remain: a worker that reads every frame of a session then keeps its
/// capacity for reading, and one of many readers loses nothing, because the
/// other readers still fill its lanes.
fn next_lane(
    cursor: &std::sync::atomic::AtomicUsize,
    data: std::ops::Range<usize>,
    own: impl Fn(usize) -> bool,
) -> usize {
    let turn = cursor.fetch_add(1, Ordering::Relaxed);
    let others = data.clone().filter(|&lane| !own(lane)).count();
    if others >= SPARE_LANES && others < data.len() {
        data.clone()
            .filter(|&lane| !own(lane))
            .nth(turn % others)
            .unwrap_or(data.start)
    } else {
        data.start + turn % data.len().max(1)
    }
}

/// Pins a flow to the lane it first received, assigning new flows the lane
/// `turn` yields, round-robin across the data lanes `first..lanes`, so a few
/// heavy flows do not share one transmit worker. Every reader shares the
/// table, so a flow the kernel moves
/// to another TAP queue keeps its lane. Each entry holds a 32-bit key tag, the
/// lane and a 24-bit millisecond stamp. A flow whose entry another active flow
/// holds falls back to its hash lane among all `lanes`, as does every flow
/// without a table. `stripe` may move an active flow from its lane to a
/// stripe slot, which the entry then keeps and this returns with the STRIPED bit.
fn balanced_lane(
    slots: &[AtomicU64],
    mut turn: impl FnMut() -> usize,
    key: u64,
    hash: u64,
    data: std::ops::Range<usize>,
    ms: u64,
    mut stripe: impl FnMut(usize) -> Option<usize>,
) -> usize {
    let (first, lanes) = (data.start, data.end);
    let Some(slot) = slots.get(key as usize % slots.len().max(1)) else {
        return hash as usize % lanes;
    };
    let tag = (key >> 32) | 1;
    let now = ms & FLOW_MS_MASK;
    let mut old = slot.load(Ordering::Acquire);
    loop {
        let (old_tag, old_lane, old_ms) = (old >> 32, (old >> 24) & 0xff, old & FLOW_MS_MASK);
        let active = old != 0 && stamp_age(now, old_ms) < FLOW_IDLE_MS;
        let striped = old_lane as usize & STRIPED != 0;
        if active
            && old_tag == tag
            && !striped
            && (first..lanes).contains(&(old_lane as usize))
            && let Some(number) = stripe(old_lane as usize)
        {
            let lane = (STRIPED | number) as u64;
            // A lost race leaves the claimed stripe to go idle.
            if slot
                .compare_exchange(
                    old,
                    tag << 32 | lane << 24 | now,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_ok()
            {
                return lane as usize;
            }
            return old_lane as usize;
        }
        if active && old_tag == tag && (striped || (first..lanes).contains(&(old_lane as usize))) {
            if old_ms != now {
                // A lost race only leaves the stamp a millisecond older.
                let _ = slot.compare_exchange(
                    old,
                    tag << 32 | old_lane << 24 | now,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
            }
            return old_lane as usize;
        }
        if active && old_tag != tag {
            return hash as usize % lanes;
        }
        let lane = turn();
        match slot.compare_exchange(
            old,
            tag << 32 | (lane as u64) << 24 | now,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return lane,
            Err(current) => old = current,
        }
    }
}

/// How long a session keeps a rotation before worker 0 may change it.
const ROTATE_HOLD: Duration = Duration::from_secs(10);
/// TAP reads between two looks below which no worker counts as the reader.
const ROTATE_READS: u64 = 1000;

/// The rotation a session's receive lanes should have, if the reads name one.
///
/// With two workers, worker 1 transmits every data frame, on wire lane 2, so
/// worker 0 gets the peer's data lane whoever reads the TAP. With more, the
/// peer's control lane, wire lane 1, goes to the worker that made at least
/// nine tenths of the session's TAP reads, if one did and made ROTATE_READS
/// of them.
fn reader_rotation(reads: &[u64], cookie_low: u32) -> Option<u8> {
    if reads.len() == 2 {
        return Some((cookie_low.wrapping_add(1) % 2) as u8);
    }
    let total: u128 = reads.iter().map(|&read| u128::from(read)).sum();
    let (reader, &most) = reads.iter().enumerate().max_by_key(|&(_, &read)| read)?;
    if most < ROTATE_READS || u128::from(most) * 10 < total * 9 {
        return None;
    }
    let workers = reads.len() as u32;
    Some(((reader as u32 + workers - cookie_low % workers) % workers) as u8)
}

/// The endpoint whose steering program follows `session`'s rotation, if the
/// session can rotate: it has a TAP queue for each worker, and its endpoint
/// serves no other session, because one program steers the whole endpoint.
fn rotatable(config: &crate::config::Validated, session: usize, workers: usize) -> Option<usize> {
    let endpoint = |session| {
        config
            .peer_for_session(session)
            .and_then(|peer| config.endpoint_for_peer(peer))
    };
    let own = endpoint(session)?;
    let sessions = &config.config().sessions;
    (sessions.get(session)?.queue_count == workers
        && (0..sessions.len())
            .filter(|&other| endpoint(other) == Some(own))
            .count()
            == 1)
        .then_some(own)
}

/// First lane that carries data: 1 under `daemon.control_lane` when another
/// lane exists, so lane 0 keeps ACKs and control off data's packet history.
fn first_data_lane(control: bool, lanes: usize) -> usize {
    usize::from(control && lanes > 1)
}

/// Moves a frame that chose a control-only lane 0 to a data lane by its hash.
fn data_lane(lane: usize, first: usize, lanes: usize, hash: impl FnOnce() -> u64) -> usize {
    if lane < first {
        first + hash() as usize % (lanes - first)
    } else {
        lane
    }
}

/// Records for a session's TAP readers whether `lane`'s path has failed.
fn mark_lane(shared: &Shared, session: usize, lane: usize, failed: bool) {
    let Some(mask) = shared.failed_lanes.get(session) else {
        return;
    };
    if failed {
        mask.fetch_or(1 << (lane & 63), Ordering::Relaxed);
    } else {
        mask.fetch_and(!(1 << (lane & 63)), Ordering::Relaxed);
    }
}

/// The lane a new frame takes when `lane` was chosen for it: `lane` itself,
/// or the next data lane whose path has not failed when `lane`'s has. With
/// every data lane failed the choice stands.
// DECISION(2026-11-27): new frames leave a lane whose path failed for the next open data lane.
//   Why: such a lane sends no DATA until a baseline probe is answered, and its flows stood
//   still while the session stayed active. Rejected: a liveness timer per lane (path-MTU
//   discovery already probes each lane and knows when it fails).
fn open_lane(failed: u64, lane: usize, data: std::ops::Range<usize>) -> usize {
    if failed >> (lane & 63) & 1 == 0 || !data.contains(&lane) {
        return lane;
    }
    (1..data.len())
        .map(|step| data.start + (lane - data.start + step) % data.len())
        .find(|other| failed >> (other & 63) & 1 == 0)
        .unwrap_or(lane)
}

/// How often a worker publishes how busy it was, and the owner of a session's
/// first data lane reconsiders how many of them are open (daemon.fold_lanes).
const FOLD_WINDOW: Duration = Duration::from_millis(10);
/// A lane opens when the owner of an open one was awake this many
/// thousandths of its time, smoothed over a few windows.
const UNFOLD_BUSY: u64 = 700;
/// Lanes close down to as many as would carry what the open lanes' owners
/// did together at no more than this many thousandths apiece: under
/// UNFOLD_BUSY, and the owners' other work is counted with it, so that what
/// is left open does not at once reopen the rest.
const FOLD_BUSY: u64 = 600;
/// Quiet windows before lanes close: five seconds. A lane that has to
/// reopen within that wait after a close doubles the next wait, up to
/// FOLD_QUIET_MOST windows (ten minutes), and a close that holds for a whole
/// wait halves it again.
const FOLD_QUIET: u32 = 500;
const FOLD_QUIET_MOST: u32 = 64_000;
/// A lane that holds more fresh bytes than this after its sends, half of
/// what it may hold at all, for this long without a break counts as behind.
// FAILED(2026-11-27): 128 KiB as that mark -> one lane carrying 2 Gbit/s of trains keeps about
//   a millisecond of them queued for pacing, so a lane that was keeping up opened the rest.
//   Now: half the lane's limit, which only a lane that is losing ground reaches.
const FOLD_PRESS_BYTES: usize = FRESH_BYTES / 2;
const FOLD_PRESS_TIME: Duration = Duration::from_millis(5);
/// The awake share, in thousandths, at which a worker takes up the busy
/// hold, and the lower one at which it goes back to the quiet hold.
const BUSY_HOLD_ON: u64 = 50;
const BUSY_HOLD_OFF: u64 = 20;

/// The lane a new frame takes while only the first `open` of the data lanes
/// are in use: `home`, the lane chosen for it, when that is one of them, and
/// otherwise one of them by the flow's hash. Lanes close from the last down,
/// and a closing lane's flows spread over those still open, so opening or
/// closing one lane moves that lane's flows and no others.
fn fold_lane(
    home: usize,
    data: std::ops::Range<usize>,
    open: usize,
    hash: impl FnOnce() -> u64,
) -> usize {
    if open == 0 || open >= data.len() || !data.contains(&home) || home - data.start < open {
        return home;
    }
    let hash = hash();
    let mut lane = home - data.start;
    for closing in (open..data.len()).rev() {
        if lane == closing {
            // Mixed anew for each lane, or a flow's remainders by 4 and by 2
            // would agree and one lane would take more than its share.
            let mixed = (hash ^ (closing as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15))
                .wrapping_mul(0xff51_afd7_ed55_8ccd);
            lane = ((mixed >> 32) % closing as u64) as usize;
        }
    }
    data.start + lane
}

/// What the owner of a session's first data lane remembers between looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fold {
    /// Quiet windows counted toward closing a lane, and how many one needs.
    quiet: u32,
    need: u32,
    /// Windows since a lane last closed.
    closed: u32,
}

impl Fold {
    const NEW: Self = Self {
        quiet: 0,
        need: FOLD_QUIET,
        closed: u32::MAX,
    };
}

/// One look at a session by the owner of its first data lane: how many of
/// its `data` lanes stay open. `busy` holds the open lanes' owners' busy
/// thousandths, and `pressed` says a lane fell behind since the last look.
/// One lane opens at a time, at once. Lanes close together, down to the
/// number that fits, after `need` quiet looks in a row. A lane that reopens
/// within that wait after a close doubles the wait, so a far end that needs
/// the lanes while this end is idle, or a load that sits at the edge, does
/// not make them open and close for ever.
fn fold_step(
    open: u8,
    data: u8,
    busy: impl Iterator<Item = u64> + Clone,
    pressed: bool,
    mut state: Fold,
) -> (u8, Fold) {
    state.closed = state.closed.saturating_add(1);
    if state.closed == state.need {
        // The last close held for a whole wait.
        state.need = (state.need / 2).max(FOLD_QUIET);
    }
    let busiest = busy.clone().max().unwrap_or(0);
    if (pressed || busiest >= UNFOLD_BUSY) && open < data {
        if state.closed < state.need {
            state.need = state.need.saturating_mul(2).min(FOLD_QUIET_MOST);
            // FAILED(2026-11-27): leaving the count running here -> the wait halved again when
            //   it reached the doubled figure, so an edge load closed and reopened a lane every
            //   ten seconds for ever, and one burst that opened seven lanes doubled the wait
            //   seven times. Now: that close has failed, and the wait stays until one holds.
            state.closed = u32::MAX;
        }
        state.quiet = 0;
        return (open + 1, state);
    }
    let fit = busy.sum::<u64>().div_ceil(FOLD_BUSY).max(1);
    if pressed || open > data || fit >= u64::from(open) {
        state.quiet = 0;
        return (open, state);
    }
    state.quiet += 1;
    if state.quiet < state.need {
        return (open, state);
    }
    state.quiet = 0;
    state.closed = 0;
    (fit as u8, state)
}

/// Whether tap_lane spreads this frame across all lanes by its flow hash.
fn strict_lane(frame: &[u8], worker: usize, workers: usize, queues: usize, lanes: usize) -> bool {
    queues < workers || worker >= lanes || !pack::prefer_local_lane(frame)
}

fn tap_lane(frame: &[u8], worker: usize, workers: usize, queues: usize, lanes: usize) -> usize {
    // A session with fewer TAP queues still needs its other transmit workers.
    if strict_lane(frame, worker, workers, queues, lanes) {
        return pack::flow_hash(frame) as usize % lanes;
    }
    let count = (lanes - 1 - worker) / workers + 1;
    let slot = if count == 1 {
        0
    } else {
        pack::flow_hash(frame) as usize % count
    };
    worker + slot * workers
}

/// Pool entries move through queues by ownership, including on rejection.
pub(crate) struct Buffer {
    origin: usize,
    // Handed over by another TAP reader; such inputs never gate this worker's own reads.
    handed: bool,
    rx_counted: bool,
    tx_reserved: bool,
    segments: Option<crate::tap::Segments>,
    rx_reserved: bool,
    offset: usize,
    segment_size: usize,
    session: usize,
    tag: u128,
    lane: usize,
    length: usize,
    deadline: Duration,
    // A striped TAP input's stripe number and the sequence of its next frame.
    stripe: Option<(u16, u64)>,
    bytes: [u8; RECEIVE_BYTES],
}

impl Buffer {
    fn fresh_bytes(&self) -> io::Result<usize> {
        self.segments
            .map_or(Some(self.length), |segments| {
                segments.remaining_bytes(self.length)
            })
            .ok_or(io::ErrorKind::InvalidData.into())
    }

    fn advance(&mut self) -> bool {
        self.offset = if self.segment_size == 0 {
            self.length
        } else {
            (self.offset + self.segment_size).min(self.length)
        };
        self.rx_counted = false;
        self.offset < self.length
    }
}

pub(crate) enum Event {
    Receive {
        endpoint: usize,
        socket: ReceiveSocket,
    },
    Packet(Box<Buffer>),
    Frame(Box<Buffer>),
    Free(Box<Buffer>),
    // Completed striped frames for this worker's stripe writer.
    Stripe(Box<Buffer>),
    Feedback(Box<feedback::Feedback>),
    Sender(sender::Message),
    Register {
        buffer: Box<Buffer>,
        lane: Box<reassembly::Lane>,
    },
    LaneFree {
        session: usize,
        lane: Box<reassembly::Lane>,
    },
    // A receive lane in use, handed to its new owner after a rotation.
    Adopt {
        session: usize,
        tag: u128,
        lane: Box<reassembly::Lane>,
    },
    // Worker 0 changed a session's rotation: hand over what moved.
    Rotate,
    Barrier {
        session: usize,
        command: Command,
        path: usize,
    },
    Address(AddressChange),
    Acknowledge {
        session: usize,
        worker: usize,
        command: Command,
    },
    ProbeFeedback {
        session: usize,
        tag: u128,
        lane: u16,
        packet: u64,
        length: u16,
    },
    Reply {
        session: usize,
        tag: u128,
        lane: u16,
        packet: u64,
        length: u16,
    },
    Retire {
        session: usize,
        tag: u128,
        lane: u16,
    },
}

struct Session {
    tap: Option<TapQueue>,
    tap_registered: bool,
    tap_writable: bool,
    tap_readable: bool,
    tap_blocked: bool,
    tap_read_limit: usize,
    tap_retry: Duration,
    connection: Option<Connection>,
    path: usize,
    rx_index: Box<[u8]>,
    // Change only through put_rx and take_rx, which keep rx_occupied in step.
    rx: Vec<Option<Box<reassembly::Lane>>>,
    // One bit per rx slot holding a lane, so per-turn scans skip empty slots.
    rx_occupied: u64,
    free: Vec<Box<reassembly::Lane>>,
    returning: u64,
    retirements: Box<[u64]>,
    retire_pending: usize,
    tx: Vec<Option<pack::Lane>>,
    batches: Vec<Option<Box<TxBatch>>>,
    tx_ready: u64,
    // Lanes waiting out daemon.tx_hold_us in Worker::held, outside the ready queue.
    tx_held: u64,
    command: Option<Command>,
    acknowledged: Option<Command>,
    installed: Option<Command>,
    totals: Snapshot,
    // One retention budget covers both TAP readers and transmit owners.
    tx_workers: usize,
    tx_retained: usize,
    tx_bytes: usize,
    tap_inputs: VecDeque<usize>,
    unexpanded_bytes: Vec<usize>,
    slab: Option<usize>,
    rx_totals: Vec<Snapshot>,
    tx_totals: Vec<Snapshot>,
    ack_inflight: u64,
    // Outer bytes each receive lane took in since its last ACK was collected;
    // they earn the group's control allowance (design section 9).
    ack_received: Vec<u64>,
    rx_dirty: u64,
    tx_dirty: u64,
    // Present only with daemon.stripe_flows.
    stripes: Option<Box<Stripes>>,
}

/// One session's striped-flow state on one worker (design section 13.1,
/// item 6): transfer buffers being filled for each writer worker, and this
/// worker's writer with the buffers its held frames live in.
struct Stripes {
    out: Vec<Option<(Box<Buffer>, usize)>>,
    held: [Option<Box<Buffer>>; stripe::HOLDERS],
    writer: stripe::Writer<u8>,
    due: Option<Duration>,
    // Frames the writer released, in order, waiting for a TAP batch: the
    // held buffer, the frame's range in it and whether its checksum is partial.
    outbox: VecDeque<(u8, u32, u32, bool)>,
    // Outbox frames still pointing into each held buffer.
    queued: [u16; stripe::HOLDERS],
    // One bit per held buffer the writer let go of while the outbox needs it.
    released: u64,
}

/// Frames a writer may queue for the TAP; beyond it the newest are dropped.
const STRIPE_OUTBOX: usize = 1024;
const _: () = assert!(stripe::HOLDERS <= 64);

impl Stripes {
    fn new(workers: usize) -> Self {
        Self {
            out: (0..workers).map(|_| None).collect(),
            held: std::array::from_fn(|_| None),
            writer: stripe::Writer::new(),
            due: None,
            outbox: VecDeque::with_capacity(STRIPE_OUTBOX),
            queued: [0; stripe::HOLDERS],
            released: 0,
        }
    }
}

/// How long a writer holds frames behind a gap. It covers lanes that lag
/// each other, not repairs, so it does not follow the path's RTT: on a
/// 0.5 ms path 1 ms reordered ten times as many frames and 10 ms did no
/// better (bench-log.md, November 16).
const STRIPE_HOLD: Duration = Duration::from_millis(5);

impl Session {
    /// Installs a receive lane in an empty slot, returning the slot.
    fn put_rx(&mut self, lane: Box<reassembly::Lane>) -> io::Result<usize> {
        let slot = self
            .rx
            .iter()
            .position(Option::is_none)
            .ok_or(io::ErrorKind::InvalidData)?;
        self.put_rx_at(slot, lane)?;
        Ok(slot)
    }

    fn put_rx_at(&mut self, slot: usize, lane: Box<reassembly::Lane>) -> io::Result<()> {
        let entry = self.rx.get_mut(slot).ok_or(io::ErrorKind::InvalidData)?;
        *entry = Some(lane);
        self.rx_occupied |= 1_u64 << slot;
        Ok(())
    }

    fn take_rx(&mut self, slot: usize) -> Option<Box<reassembly::Lane>> {
        let lane = self.rx.get_mut(slot)?.take();
        self.rx_occupied &= !(1_u64 << slot);
        lane
    }
}

struct SessionControl {
    state: handshake::Session,
    barrier: Barrier,
    effects: Effects,
    carrier: bool,
    retry: Duration,
    probe_due: Duration,
    probe: Option<(u64, u16)>,
    handshake_path: usize,
    install_path: usize,
    pending_send: Option<Record<'static>>,
    send_due: Duration,
    queued: bool,
}

#[derive(Clone, Copy, Default)]
struct Selection {
    start: u16,
    end: u16,
    attempt: u8,
}

struct TxBatch {
    plan: pack::Batch,
    frames: [Option<usize>; pack::BATCH_CAPACITY],
    len: usize,
    pending: frames::Queue,
    repairs: frames::Queue,
    repair: bool,
    repair_next: bool,
    selection: [Selection; pack::BATCH_CAPACITY],
    // When this idle lane began waiting for more frames (daemon.tx_hold_us).
    hold_since: Option<Duration>,
}

impl TxBatch {
    fn new() -> Self {
        Self {
            plan: pack::Batch::new(),
            frames: std::array::from_fn(|_| None),
            len: 0,
            pending: frames::Queue::default(),
            repairs: frames::Queue::default(),
            repair: false,
            repair_next: true,
            selection: [Selection::default(); pack::BATCH_CAPACITY],
            hold_since: None,
        }
    }

    fn prepare(
        &mut self,
        lane: &mut pack::Lane,
        storage: &frames::Store,
        limit: usize,
    ) -> Result<(), pack::PackError> {
        let mut inputs = [pack::FrameInput {
            id: 0,
            header: &[],
            bytes: &[],
            offset: 0,
            end: 0,
            offload: false,
            partial: false,
            striped: false,
        }; pack::BATCH_CAPACITY];
        for (index, (input, frame)) in inputs.iter_mut().zip(&self.frames[..self.len]).enumerate() {
            *input = frame
                .and_then(|id| storage.input(id))
                .ok_or(pack::PackError::Frame)?;
            if self.repair {
                input.offset = usize::from(self.selection[index].start);
                input.end = usize::from(self.selection[index].end);
            }
        }
        if self.plan.is_empty() {
            self.plan.prepare(lane, &inputs[..self.len], limit)
        } else {
            self.plan.append(lane, &inputs[..self.len], limit)
        }
    }

    fn compact(&mut self) -> Result<(), pack::PackError> {
        let removed = self.frames[..self.len]
            .iter()
            .position(Option::is_some)
            .unwrap_or(self.len);
        // FIFO submission releases a prefix; expiry discards the plan before removing holes.
        if self.frames[removed..self.len].iter().any(Option::is_none) {
            return Err(pack::PackError::Frame);
        }
        self.plan.compact(removed)?;
        self.frames.copy_within(removed..self.len, 0);
        self.selection.copy_within(removed..self.len, 0);
        self.frames[self.len - removed..self.len].fill(None);
        self.len -= removed;
        Ok(())
    }

    fn discard(&mut self, history: Option<&mut crate::ack::History>) {
        if let Some(history) = history {
            for index in 0..self.plan.len() {
                if let Some(packet) = self.plan.packet(index) {
                    history.cancel(packet.number);
                }
            }
        }
        let mut len = 0;
        for index in 0..self.len {
            if self.frames[index].is_some() {
                self.frames.swap(len, index);
                self.selection.swap(len, index);
                len += 1;
            }
        }
        self.len = len;
        self.plan.clear();
    }
}

struct Tx {
    socket: Option<TransmitSocket>,
    blocked: bool,
    mtu: pmtu::Path,
    failed_payload: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct AddressChange {
    request: AddressRequest,
    path: usize,
    generation: u64,
}

struct Path {
    address: Option<SocketAddrV6>,
    probe_session: Option<usize>,
    lanes: Vec<Tx>,
}

struct PeerPaths {
    paths: [Path; 2],
    generation: u64,
    preparing: Option<AddressChange>,
    totals: Snapshot,
}

#[derive(Default)]
struct PeerControl {
    pending: Option<AddressRequest>,
    change: Option<AddressChange>,
    unsent: u64,
}

fn receive_address_requests(
    requests: &mut Consumer<AddressRequest>,
    controls: &mut [PeerControl],
) -> bool {
    for _ in 0..BATCH_SIZE {
        let Some(request) = requests.try_pop() else {
            return false;
        };
        debug_assert!(controls[request.peer].pending.is_none());
        controls[request.peer].pending = Some(request);
    }
    // A coalesced wake can cover more than one bounded drain.
    true
}

#[derive(Clone, Copy)]
enum TxExpiry {
    Input,
    Unsent,
    Partial,
    Sent,
}

pub(crate) struct Worker {
    sender: sender::State,
    #[cfg(test)]
    unpaced_fixture: bool,
    #[cfg(test)]
    io_time: Option<fn(Duration) -> io::Result<Duration>>,
    tap_reader: Option<crate::tap::Reader>,
    tap_start: usize,
    id: usize,
    shared: Arc<Shared>,
    control: Control,
    reactor: Reactor,
    pub outgoing: Vec<Option<Producer<Event>>>,
    pub incoming: Vec<Option<Consumer<Event>>>,
    sessions: Vec<Session>,
    controls: Vec<SessionControl>,
    control_budgets: Vec<pacing::Control>,
    receive: Vec<Option<ReceiveSocket>>,
    receive_overflow: Vec<u32>,
    pending_receive: VecDeque<(usize, usize, ReceiveSocket)>,
    receive_enabled: bool,
    rx_retained: usize,
    transmit: Vec<PeerPaths>,
    mtu_jobs: Vec<(usize, usize, usize)>,
    mtu_cursor: usize,
    mtu_start: usize,
    mtu_due: Duration,
    mtu_next: Duration,
    pub requests: Option<Consumer<AddressRequest>>,
    peer_controls: Vec<PeerControl>,
    #[allow(clippy::vec_box)] // Move pool handles without enlarging every handoff-ring slot.
    feedback_free: Vec<Box<feedback::Feedback>>,
    pending_control: VecDeque<feedback::Pending>,
    control_replies: usize,
    feedback_cursor: usize,
    feedback_retry: Duration,
    free: Vec<Box<Buffer>>,
    returns: Vec<Vec<Box<Buffer>>>,
    frames: frames::Store,
    recovery: recovery::Recovery,
    received: VecDeque<Box<Buffer>>,
    ready: VecDeque<(usize, usize)>,
    // Lanes in tx_held, and how long an idle lane may wait (daemon.tx_hold_us).
    held: Vec<(usize, usize)>,
    hold: Duration,
    // Input bytes of the turn in progress, and how long a turn that took in
    // little waits before the next poll: quiet_hold (daemon.turn_hold_us)
    // or, while the worker is busy, busy_hold (daemon.busy_hold_us).
    moved: usize,
    turn_hold: Duration,
    quiet_hold: Duration,
    busy_hold: Duration,
    // Lane folding (daemon.fold_lanes): when this worker last went to rest,
    // how long it rested in the window that began at busy_since, and per
    // session its quiet windows so far and how many a lane needs to close.
    rested: Option<Duration>,
    slept: Duration,
    busy_since: Duration,
    fold: Vec<Fold>,
    notifications: u64,
    // Workers pushed a returned box this turn; see Wake::notify_return.
    return_notifications: u64,
    counters: Snapshot,
    setup_due: Duration,
    retry_due: Option<Duration>,
    // Worker 0, under daemon.rotate_lanes: each worker's TAP reads per
    // session at the last look, when each session last rotated, and per
    // endpoint the rotation its steering program is due.
    tap_seen: Vec<u64>,
    rotated: Vec<Duration>,
    steer_due: Vec<Option<u8>>,
    #[cfg(feature = "profile")]
    phases: [u64; crate::profile::PHASES],
}

/// Adds the cycles spent evaluating `$e` to phase `$phase` (feature `profile` only).
macro_rules! phase {
    ($self:ident, $phase:expr, $e:expr) => {{
        #[cfg(feature = "profile")]
        let started = crate::profile::now();
        let result = $e;
        #[cfg(feature = "profile")]
        {
            $self.phases[$phase] =
                $self.phases[$phase].wrapping_add(crate::profile::now().wrapping_sub(started));
        }
        result
    }};
}

impl Worker {
    pub fn storage_bytes(
        validated: &crate::config::Validated,
        workers: usize,
        frame_scale: usize,
    ) -> Option<usize> {
        let config = validated.config();
        let mut per_worker = size_of::<Self>()
            .checked_add(crate::tap::Reader::storage_bytes()?)?
            .checked_add(
                feedback::BUFFERS
                    * (size_of::<feedback::Feedback>() + size_of::<Box<feedback::Feedback>>()),
            )?
            .checked_add(BUFFERS.checked_mul(size_of::<Buffer>() + size_of::<Box<Buffer>>())?)?
            .checked_add(workers.checked_mul(
                size_of::<Option<Producer<Event>>>() + size_of::<Option<Consumer<Event>>>(),
            )?)?
            .checked_add(
                workers
                    .checked_mul(BUFFERS)?
                    .checked_mul(2 * size_of::<Box<Buffer>>())?,
            )?
            .checked_add(workers.checked_mul(size_of::<Vec<Box<Buffer>>>())?)?
            .checked_add(
                config
                    .endpoints
                    .len()
                    .checked_mul(size_of::<Option<ReceiveSocket>>() + size_of::<u32>())?,
            )?;
        for endpoint in &config.endpoints {
            per_worker = per_worker.checked_add(
                endpoint
                    .bind_device
                    .as_ref()
                    .map_or(0, |d| d.as_bytes_with_nul().len()),
            )?;
        }
        for peer in &config.peers {
            per_worker = per_worker
                .checked_add(size_of::<PeerPaths>())?
                .checked_add(peer.tx_lanes.checked_mul(2 * size_of::<Tx>())?)?;
        }
        let mut batches = config.peers.iter().try_fold(0_usize, |bytes, peer| {
            bytes.checked_add(
                peer.tx_lanes
                    .checked_mul(2 * size_of::<(usize, usize, usize)>())?,
            )
        })?;
        for session in &config.sessions {
            let peer = config.peers.iter().find(|p| p.name == session.peer)?;
            batches = batches.checked_add(
                // One ready and one held entry per lane.
                peer.tx_lanes
                    .checked_mul(size_of::<TxBatch>() + 2 * size_of::<(usize, usize)>())?,
            )?;
            per_worker = per_worker
                .checked_add(size_of::<Session>() + 65_536 + 8192 + LANES * size_of::<Snapshot>())?
                .checked_add(BUFFERS * size_of::<usize>())?
                .checked_add(LANES.checked_mul(size_of::<Option<Box<reassembly::Lane>>>())?)?
                .checked_add(peer.tx_lanes.checked_mul(
                    size_of::<Option<pack::Lane>>()
                        + size_of::<Option<Box<TxBatch>>>()
                        + size_of::<Snapshot>()
                        + size_of::<usize>(),
                )?)?;
            // Transfer and held buffers come from the pool counted above.
            if config.daemon.stripe_flows {
                per_worker = per_worker
                    .checked_add(size_of::<Stripes>())?
                    .checked_add(stripe::Writer::<u8>::storage_bytes())?
                    .checked_add(STRIPE_OUTBOX * size_of::<(u8, u32, u32, bool)>())?
                    .checked_add(workers.checked_mul(size_of::<Option<(Box<Buffer>, usize)>>())?)?;
            }
        }
        let frame_storage = (0..workers).try_fold(0_usize, |bytes, id| {
            let capacity = frame_capacity(config, workers, id, frame_scale)?;
            bytes
                .checked_add(frames::Store::storage_bytes(capacity))?
                .checked_add(
                    offload_slots(config, capacity, false)
                        .checked_mul(frames::Store::WIDE_BYTES)?,
                )?
                .checked_add(recovery::Recovery::storage_bytes(capacity)?)
        })?;
        per_worker
            .checked_mul(workers)?
            .checked_add(sender::State::storage_bytes(validated, workers)?)?
            .checked_add(frame_storage)?
            .checked_add(batches)?
            .checked_add(
                config
                    .sessions
                    .len()
                    .checked_add(feedback::REPLIES)?
                    .checked_add(feedback::BUFFERS.checked_mul(workers)?)?
                    .checked_mul(size_of::<feedback::Pending>())?,
            )?
            .checked_add(
                config
                    .endpoints
                    .len()
                    .checked_mul(workers)?
                    .checked_mul(size_of::<(usize, usize, ReceiveSocket)>())?,
            )?
            .checked_add(
                config
                    .peers
                    .len()
                    .checked_mul(size_of::<PeerControl>() + size_of::<pacing::Control>())?,
            )?
            .checked_add(config.sessions.len().checked_mul(
                size_of::<SessionControl>() + LANES * size_of::<Box<reassembly::Lane>>(),
            )?)
    }

    pub fn new(id: usize, shared: Arc<Shared>, control: Control) -> io::Result<Self> {
        let count = shared.workers();
        let config = shared.config.config();
        let mut sessions = Vec::with_capacity(config.sessions.len());
        let mut controls = Vec::with_capacity(if id == 0 { config.sessions.len() } else { 0 });
        for (index, session) in config.sessions.iter().enumerate() {
            let peer = shared
                .config
                .peer_for_session(index)
                .ok_or(io::ErrorKind::InvalidInput)?;
            let endpoint = shared
                .config
                .endpoint_for_peer(peer)
                .ok_or(io::ErrorKind::InvalidInput)?;
            let mut free = Vec::with_capacity(if id == 0 { LANES } else { 0 });
            if id == 0 {
                for _ in 0..LANES {
                    free.push(Box::new(
                        reassembly::Lane::new(1, MAX_FRAME_LEN as u16)
                            .map_err(|_| io::ErrorKind::InvalidInput)?,
                    ));
                }
                controls.push(SessionControl {
                    state: handshake::Session::new(
                        wire::Params {
                            port: config.endpoints[endpoint].listen_port,
                            max_frame_len: MAX_FRAME_LEN as u16,
                            mandatory_features: 0,
                            optional_features: if config.daemon.offload_frames {
                                wire::OFFLOAD_FRAMES
                            } else {
                                0
                            } | if config.daemon.partial_checksums {
                                wire::PARTIAL_CHECKSUMS
                            } else {
                                0
                            } | if config.daemon.stripe_flows {
                                wire::STRIPED_FLOWS
                            } else {
                                0
                            },
                        },
                        config.peers[peer].peer_port,
                        session.inner_mtu + 22,
                    )
                    .map_err(|_| io::ErrorKind::InvalidInput)?,
                    barrier: Barrier::new(count).map_err(|_| io::ErrorKind::InvalidInput)?,
                    effects: Effects::default(),
                    carrier: false,
                    retry: Duration::ZERO,
                    probe_due: Duration::ZERO,
                    probe: None,
                    handshake_path: 0,
                    install_path: 0,
                    pending_send: None,
                    send_due: Duration::ZERO,
                    queued: false,
                });
            }
            sessions.push(Session {
                tap: None,
                tap_registered: false,
                tap_writable: false,
                tap_readable: true,
                tap_blocked: false,
                tap_read_limit: 8,
                tap_retry: Duration::ZERO,
                connection: None,
                path: 0,
                rx_index: vec![0; 65_536].into_boxed_slice(),
                rx: (0..LANES).map(|_| None).collect(),
                rx_occupied: 0,
                free,
                returning: 0,
                retirements: vec![0; 1024].into_boxed_slice(),
                retire_pending: 0,
                tx: (0..config.peers[peer].tx_lanes).map(|_| None).collect(),
                batches: (0..config.peers[peer].tx_lanes)
                    .map(|lane| (lane % count == id).then(|| Box::new(TxBatch::new())))
                    .collect(),
                tx_ready: 0,
                tx_held: 0,
                command: None,
                acknowledged: None,
                installed: None,
                totals: Snapshot::default(),
                tx_workers: session
                    .queue_count
                    .max(config.peers[peer].tx_lanes.min(count)),
                tx_retained: 0,
                tx_bytes: 0,
                tap_inputs: VecDeque::with_capacity(BUFFERS),
                unexpanded_bytes: vec![0; config.peers[peer].tx_lanes],
                slab: None,
                rx_totals: vec![Snapshot::default(); LANES],
                tx_totals: vec![Snapshot::default(); config.peers[peer].tx_lanes],
                ack_inflight: 0,
                ack_received: vec![0; LANES],
                rx_dirty: 0,
                tx_dirty: 0,
                stripes: config
                    .daemon
                    .stripe_flows
                    .then(|| Box::new(Stripes::new(count))),
            });
        }
        let free = (0..BUFFERS)
            .map(|_| {
                Box::new(Buffer {
                    origin: id,
                    handed: false,
                    rx_counted: false,
                    tx_reserved: false,
                    segments: None,
                    rx_reserved: false,
                    offset: 0,
                    segment_size: 0,
                    session: 0,
                    tag: 0,
                    lane: 0,
                    length: 0,
                    deadline: Duration::ZERO,
                    stripe: None,
                    bytes: [0; RECEIVE_BYTES],
                })
            })
            .collect();
        let batch_count = sessions
            .iter()
            .map(|s| s.batches.iter().filter(|b| b.is_some()).count())
            .sum();
        let tap_reader = crate::tap::Reader::new().ok();
        let counters = Snapshot {
            tap_read_fallbacks: u64::from(tap_reader.is_none()),
            ..Snapshot::default()
        };
        let mut mtu_jobs = Vec::with_capacity(
            config
                .peers
                .iter()
                .map(|peer| 2 * (id..peer.tx_lanes).step_by(count).count())
                .sum(),
        );
        for (peer, config) in config.peers.iter().enumerate() {
            for path in 0..2 {
                for lane in (id..config.tx_lanes).step_by(count) {
                    mtu_jobs.push((peer, path, lane));
                }
            }
        }
        Ok(Self {
            sender: sender::State::new(&shared.config, count, id)?,
            #[cfg(test)]
            unpaced_fixture: false,
            #[cfg(test)]
            io_time: None,
            tap_reader,
            tap_start: 0,
            id,
            control,
            reactor: Reactor::new(Arc::clone(&shared.wakes[id]))?,
            outgoing: (0..count).map(|_| None).collect(),
            incoming: (0..count).map(|_| None).collect(),
            receive: (0..config.endpoints.len()).map(|_| None).collect(),
            receive_overflow: vec![0; config.endpoints.len()],
            pending_receive: VecDeque::with_capacity(if id == 0 {
                config.endpoints.len() * count
            } else {
                0
            }),
            receive_enabled: true,
            rx_retained: 0,
            transmit: config
                .peers
                .iter()
                .map(|peer| {
                    let [first, second] = std::array::from_fn(|slot| -> io::Result<Path> {
                        Ok(Path {
                            address: if slot == 0 { peer.socket_addr() } else { None },
                            probe_session: None,
                            lanes: (0..peer.tx_lanes)
                                .map(|_| {
                                    Ok(Tx {
                                        socket: None,
                                        blocked: false,
                                        mtu: pmtu::Path::new(
                                            peer.outer_payload_limit,
                                            Duration::ZERO,
                                        )
                                        .ok_or(io::ErrorKind::InvalidInput)?,
                                        failed_payload: 0,
                                    })
                                })
                                .collect::<io::Result<_>>()?,
                        })
                    });
                    Ok(PeerPaths {
                        paths: [first?, second?],
                        generation: 0,
                        preparing: None,
                        totals: Snapshot::default(),
                    })
                })
                .collect::<io::Result<_>>()?,
            mtu_jobs,
            mtu_cursor: 0,
            mtu_start: 0,
            mtu_due: Duration::ZERO,
            mtu_next: Duration::MAX,
            requests: None,
            peer_controls: (0..if id == 0 { config.peers.len() } else { 0 })
                .map(|_| PeerControl::default())
                .collect(),
            control_budgets: (0..if id == 0 {
                shared.config.path_groups()
            } else {
                0
            })
                .map(|_| pacing::Control::new())
                .collect(),
            sessions,
            controls,
            feedback_free: (0..feedback::BUFFERS)
                .map(|_| Box::new(feedback::Feedback::new(id)))
                .collect(),
            pending_control: VecDeque::with_capacity(if id == 0 {
                config.sessions.len() + feedback::REPLIES + feedback::BUFFERS * count
            } else {
                0
            }),
            control_replies: 0,
            feedback_cursor: 0,
            feedback_retry: Duration::ZERO,
            free,
            returns: (0..count).map(|_| Vec::with_capacity(BUFFERS)).collect(),
            frames: {
                let capacity = frame_capacity(config, count, id, shared.frame_scale)
                    .ok_or(io::ErrorKind::InvalidInput)?;
                let mut store = frames::Store::new(capacity)?;
                store.reserve_wide(offload_slots(config, capacity, shared.wide_planes))?;
                store
            },
            recovery: recovery::Recovery::new(
                frame_capacity(config, count, id, shared.frame_scale)
                    .ok_or(io::ErrorKind::InvalidInput)?,
            )?,
            received: VecDeque::with_capacity(count * BUFFERS),
            ready: VecDeque::with_capacity(batch_count),
            held: Vec::with_capacity(batch_count),
            hold: Duration::from_micros(config.daemon.tx_hold_us.into()),
            moved: 0,
            turn_hold: Duration::from_micros(config.daemon.turn_hold_us.into()),
            quiet_hold: Duration::from_micros(config.daemon.turn_hold_us.into()),
            // Never shorter than the quiet hold, and off where that is off.
            busy_hold: Duration::from_micros(match config.daemon.turn_hold_us {
                0 => 0,
                quiet => config.daemon.busy_hold_us.max(quiet).into(),
            }),
            rested: None,
            slept: Duration::ZERO,
            busy_since: Duration::ZERO,
            fold: vec![Fold::NEW; config.sessions.len()],
            notifications: 0,
            return_notifications: 0,
            counters,
            setup_due: Duration::ZERO,
            retry_due: None,
            tap_seen: vec![0; config.sessions.len() * count],
            rotated: vec![Duration::ZERO; config.sessions.len()],
            steer_due: vec![None; config.endpoints.len()],
            #[cfg(feature = "profile")]
            phases: [0; crate::profile::PHASES],
            shared,
        })
    }

    pub fn attach_tap(&mut self, session: usize, tap: TapQueue) -> io::Result<()> {
        self.reactor.add(
            tap.as_fd(),
            TAP_TOKEN | session as u64,
            libc::EPOLLIN as u32,
        )?;
        self.sessions[session].tap = Some(tap);
        self.sessions[session].tap_registered = true;
        self.sessions[session].tap_readable = true;
        Ok(())
    }

    // Production reads the clock at the I/O boundary; fixtures may use supplied time.
    fn io_clock(&self, now: Duration) -> impl FnMut() -> io::Result<Duration> + use<> {
        #[cfg(test)]
        let override_time = self.io_time;
        move || {
            #[cfg(test)]
            if let Some(clock) = override_time {
                return clock(now);
            }
            let _ = now;
            monotonic_now()
        }
    }

    pub fn run(mut self) -> io::Result<()> {
        struct Stop(Control);
        impl Drop for Stop {
            fn drop(&mut self) {
                self.0.shutdown();
            }
        }
        let _stop = Stop(self.control.clone());
        if pin_to_allowed(self.id).is_err() {
            self.counters.affinity_failures = self.counters.affinity_failures.wrapping_add(1);
        }
        tighten_timer_slack();
        let mut events = [libc::epoll_event { events: 0, u64: 0 }; 128];
        let mut immediate = true;
        let mut event_start = 0;
        let mut publish_due = Duration::ZERO;
        let mut publish_turns = 0_u8;
        while !self.control.quitting() {
            let now = monotonic_now()?;
            // An interrupted wait comes straight back here.
            self.woke(now);
            self.fold_tick(now);
            let mut more = phase!(self, 0, self.drain_queues(now))?;
            if now >= self.setup_due {
                phase!(self, 1, self.setup(now))?;
            }
            more |= phase!(self, 2, self.distribute_receivers());
            more |= phase!(self, 3, self.addresses(now))?;
            more |= phase!(self, 4, self.service_sender(now))?;
            if self.sender.black_holes {
                self.mtu_black_holes(now);
            }
            phase!(self, 5, self.progress_barriers(now))?;
            phase!(self, 6, self.timers(now))?;
            more |= phase!(self, 7, self.mtu_timers(now))?;
            more |= phase!(self, 8, self.drain_packets(now))?;
            phase!(self, 9, self.drain_tap_inputs(now))?;
            more |= phase!(self, 10, self.flush_frames(now))?;
            self.press_backlogs(now);
            phase!(self, 11, self.flush_returns());
            more |= phase!(
                self,
                12,
                (0..self.sessions.len()).any(|session| self.tap_can_expand(session))
            );
            phase!(self, 13, self.flush_taps(now))?;
            phase!(self, 14, self.collect_acks(now))?;
            phase!(self, 15, self.flush_control(now))?;
            more |= phase!(self, 16, self.flush_sender_messages(now))?;
            phase!(self, 17, self.flush_notifications())?;
            more |= phase!(
                self,
                18,
                self.ready.iter().copied().any(|(session, lane)| {
                    let Some(peer) = self.shared.config.peer_for_session(session) else {
                        return false;
                    };
                    let tx = &self.transmit[peer].paths[self.sessions[session].path].lanes[lane];
                    let batch = self.sessions[session].batches[lane].as_ref();
                    batch.is_some_and(|batch| batch.len == 0 && batch.pending.is_empty())
                        || (!tx.blocked
                            && tx.mtu.payload_limit() != 0
                            && (!self.sender_enabled() || self.sender.job.is_none()))
                })
            );
            phase!(self, 19, self.receive_interest(more))?;
            publish_turns = publish_turns.wrapping_add(1);
            if now >= publish_due || publish_turns == 0 {
                phase!(self, 20, self.publish_counters());
                publish_due = now + Duration::from_millis(1);
                publish_turns = 0;
            }
            #[cfg(feature = "profile")]
            let arming = crate::profile::now();
            let mut deadline = self.deadline(now);
            if self.has_backpressure() {
                let due = self.retry_due.get_or_insert(now + RETRY);
                if *due <= now {
                    *due = now + RETRY;
                }
                deadline = Some(deadline.map_or(*due, |d| d.min(*due)));
            } else {
                self.retry_due = None;
            }
            let mut block = should_block(more || immediate, deadline, now);
            #[cfg(feature = "profile")]
            {
                self.phases[21] =
                    self.phases[21].wrapping_add(crate::profile::now().wrapping_sub(arming));
            }
            // DECISION(2026-11-27): a turn that took in under HOLD_BYTES waits out turn_hold from
            //   its start before the next poll. Why: at moderate rates of single frames a worker
            //   turned for every four frames, and each turn pays a TAP read, a sendmmsg and their
            //   wakes; fewer, larger turns cost up to 30% less CPU. Rejected: holding every turn
            //   (a backlogged worker then loses capacity); holding an idle worker (pure delay).
            let moved = std::mem::take(&mut self.moved);
            if block {
                // From here the worker rests until its wait returns.
                self.rested = Some(monotonic_now()?);
            }
            if block && let Some(until) = hold_until(moved, self.turn_hold, now, deadline) {
                phase!(self, 22, sleep_until(until));
            }
            if block {
                self.reactor.wake.sleep(self.wants_returns(now));
                // Work queued before the flag was visible got no wake; take it now.
                block = self.incoming.iter_mut().flatten().all(Consumer::is_empty);
            }
            #[cfg(feature = "trace")]
            let blocked = monotonic_now()?;
            let waited = phase!(
                self,
                if block { 22 } else { 27 },
                self.reactor.wait_until(&mut events, block, deadline)
            );
            self.reactor.wake.awake();
            let count = match waited {
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            immediate = false;
            let now = monotonic_now()?;
            self.woke(now);
            #[cfg(feature = "trace")]
            if block && now.saturating_sub(blocked) >= Duration::from_millis(1) {
                trace_event!(
                    self.id,
                    SLEPT,
                    0,
                    [
                        now.saturating_sub(blocked).as_nanos(),
                        deadline.map_or(u64::MAX, |due| due.saturating_sub(blocked).as_nanos()
                            as u64),
                        count
                    ]
                );
            }
            let start = event_start.min(count);
            event_start = if start + 1 < count { start + 1 } else { 0 };
            for event in events[start..count].iter().chain(&events[..start]) {
                let token = event.u64;
                match token >> 32 {
                    1 => {
                        let session = token as u32 as usize;
                        if event.events & libc::EPOLLOUT as u32 != 0 {
                            self.sessions[session].tap_blocked = false;
                        }
                        if event.events & libc::EPOLLIN as u32 != 0 {
                            phase!(self, 23, self.read_tap(session, now))?;
                        }
                    }
                    2 => phase!(self, 24, {
                        let peer = ((token as u32) >> 7) as usize;
                        let path = ((token as u32) >> 6 & 1) as usize;
                        let lane = token as usize & 63;
                        let tx = &mut self.transmit[peer].paths[path].lanes[lane];
                        if tx.blocked && event.events & libc::EPOLLOUT as u32 != 0 {
                            if let Some(socket) = &tx.socket {
                                self.reactor.modify(socket.as_fd(), token, 0)?;
                            }
                            tx.blocked = false;
                        }
                        if event.events & libc::EPOLLERR as u32 != 0 {
                            self.mtu_error(peer, path, lane, now)?;
                        }
                        Ok::<(), io::Error>(())
                    })?,
                    _ if token >= 2 => phase!(self, 25, self.read_socket(token as usize - 2, now))?,
                    _ => phase!(self, 26, self.reactor.drain(token))?,
                }
            }
        }
        #[cfg(feature = "profile")]
        crate::profile::report(self.id, &self.phases);
        self.publish_counters();
        if self.control.handing_over() {
            // A successor adopts these; closing them is not the device's end anyway.
            for (session, local) in self.sessions.iter_mut().enumerate() {
                if let Some(tap) = local.tap.take() {
                    self.control.keep_queue(session, self.id, tap.into_fd());
                }
            }
        }
        Ok(())
    }

    fn publish_counters(&mut self) {
        self.publish_sender();
        self.counters.reassembly_frames = self
            .sessions
            .iter()
            .map(|s| s.totals.reassembly_frames)
            .sum();
        self.counters.reassembly_bytes = self
            .sessions
            .iter()
            .map(|s| s.totals.reassembly_bytes)
            .sum();
        self.shared.counters[self.id].publish(&self.counters);
        for (peer, paths) in self.transmit.iter().enumerate() {
            self.shared.peer_counters[peer * self.shared.workers() + self.id]
                .publish(&paths.totals);
        }
        for (session, local) in self.sessions.iter_mut().enumerate() {
            self.shared.session_counters[session * self.shared.workers() + self.id]
                .publish(&local.totals);
            let mut dirty = local.rx_dirty;
            let base = (session * self.shared.workers() + self.id) * LANES;
            while dirty != 0 {
                let slot = dirty.trailing_zeros() as usize;
                dirty &= dirty - 1;
                self.shared.receive_counters[base + slot]
                    .counters
                    .publish(&local.rx_totals[slot]);
            }
            dirty = local.tx_dirty;
            while dirty != 0 {
                let slot = dirty.trailing_zeros() as usize;
                dirty &= dirty - 1;
                self.shared.transmit_counters[session][slot]
                    .counters
                    .publish(&local.tx_totals[slot]);
            }
            local.rx_dirty = 0;
            local.tx_dirty = 0;
        }
    }

    fn install_rx_counters(&mut self, session: usize, slot: usize) {
        let local = &mut self.sessions[session];
        let (Some(lane), Some(installed)) = (local.rx[slot].as_ref(), local.installed) else {
            return;
        };
        let lane = lane.id();
        local.rx_totals[slot] = Snapshot::default();
        local.ack_received[slot] = 0;
        local.rx_dirty &= !(1_u64 << slot);
        let index = (session * self.shared.workers() + self.id) * LANES + slot;
        self.shared.receive_counters[index].replace(
            lane,
            installed.generation,
            &local.rx_totals[slot],
        );
    }

    fn refresh_rx_counters(&mut self, session: usize, slot: usize) {
        let local = &mut self.sessions[session];
        let Some(lane) = local.rx[slot].as_ref() else {
            return;
        };
        let totals = &mut local.rx_totals[slot];
        let expired = lane.expired_frames().wrapping_sub(totals.expired_frames);
        let incomplete = lane
            .expired_incomplete_frames()
            .wrapping_sub(totals.rx_expired_incomplete_frames);
        let ready = expired.wrapping_sub(incomplete);
        for target in [&mut self.counters, &mut local.totals] {
            target.rx_expired_incomplete_frames =
                target.rx_expired_incomplete_frames.wrapping_add(incomplete);
            target.rx_expired_ready_frames = target.rx_expired_ready_frames.wrapping_add(ready);
        }
        totals.rx_expired_incomplete_frames = lane.expired_incomplete_frames();
        totals.rx_expired_ready_frames = lane
            .expired_frames()
            .wrapping_sub(lane.expired_incomplete_frames());
        let duplicates = lane
            .duplicate_pieces()
            .wrapping_sub(totals.duplicate_pieces);
        self.counters.expired_frames = self.counters.expired_frames.wrapping_add(expired);
        self.counters.duplicate_pieces = self.counters.duplicate_pieces.wrapping_add(duplicates);
        local.totals.expired_frames = local.totals.expired_frames.wrapping_add(expired);
        local.totals.duplicate_pieces = local.totals.duplicate_pieces.wrapping_add(duplicates);
        totals.expired_frames = lane.expired_frames();
        totals.duplicate_pieces = lane.duplicate_pieces();
        let frames = lane.retained_frames() as u64;
        let bytes = lane.retained_bytes() as u64;
        if expired != 0
            || duplicates != 0
            || totals.reassembly_frames != frames
            || totals.reassembly_bytes != bytes
        {
            totals.reassembly_frames = frames;
            totals.reassembly_bytes = bytes;
            local.rx_dirty |= 1_u64 << slot;
        }
    }

    fn push(&mut self, worker: usize, event: Event) -> Result<(), Event> {
        debug_assert_ne!(worker, self.id);
        // A missing queue reads as a full one; the caller keeps the event.
        let Some(outgoing) = self.outgoing[worker].as_mut() else {
            return Err(event);
        };
        // A box going back to its pool wakes its owner only if the owner
        // sleeps waiting for one.
        let returned = match &event {
            Event::Sender(sender::Message::ReportReturn(_) | sender::Message::AckReturn(_)) => true,
            Event::Feedback(feedback) => feedback.is_return(),
            _ => false,
        };
        // A Sent notice for a session the owner already times only moves a
        // PTO base later or adds one behind an earlier deadline, which the
        // owner can learn on its next turn.
        let routine = match &event {
            Event::Sender(sender::Message::Sent(sent)) => sent.routine(),
            _ => None,
        };
        match outgoing.try_push(event) {
            Ok(()) if returned => {
                self.return_notifications |= 1_u64 << worker;
                Ok(())
            }
            Ok(()) => {
                // Read the word after the push: the owner clears its bits before
                // the queue check that precedes its sleep, so one of us sees the other.
                let quiet = routine.is_some_and(|session| {
                    std::sync::atomic::fence(Ordering::SeqCst);
                    self.sender.owner_times(session)
                });
                if !quiet {
                    self.notifications |= 1_u64 << worker;
                }
                Ok(())
            }
            Err(event) => {
                // Unwoken returns may have filled the queue of a sleeping owner.
                self.notifications |= 1_u64 << worker;
                Err(event)
            }
        }
    }

    fn release(&mut self, mut buffer: Box<Buffer>) {
        let origin = buffer.origin;
        if origin == self.id {
            if buffer.rx_reserved {
                self.rx_retained -= 1;
                buffer.rx_reserved = false;
            }
            if buffer.tx_reserved {
                self.sessions[buffer.session].tx_retained -= 1;
                self.sessions[buffer.session].tx_bytes -= buffer.length;
                buffer.tx_reserved = false;
            }
            buffer.segments = None;
            buffer.offset = 0;
            buffer.segment_size = 0;
            buffer.rx_counted = false;
            buffer.handed = false;
            self.free.push(buffer);
        } else if self.hold_tx_credit(&buffer) {
            debug_assert!(self.returns[origin].len() < BUFFERS);
            self.returns[origin].push(buffer);
        } else if let Err(Event::Free(buffer)) = self.push(origin, Event::Free(buffer)) {
            debug_assert!(self.returns[origin].len() < BUFFERS);
            self.returns[origin].push(buffer);
        }
    }

    fn flush_returns(&mut self) {
        for origin in 0..self.returns.len() {
            for index in (0..self.returns[origin].len()).rev() {
                if self.hold_tx_credit(&self.returns[origin][index]) {
                    continue;
                }
                let buffer = self.returns[origin].swap_remove(index);
                if let Err(Event::Free(buffer)) = self.push(origin, Event::Free(buffer)) {
                    self.returns[origin].push(buffer);
                    break;
                }
            }
        }
    }

    fn flush_notifications(&mut self) -> io::Result<()> {
        let mut mask = std::mem::take(&mut self.notifications);
        // Workers sent only returned boxes this turn.
        let mut returns = std::mem::take(&mut self.return_notifications) & !mask;
        while mask != 0 {
            let worker = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            self.shared.wakes[worker].notify_queued()?;
        }
        while returns != 0 {
            let worker = returns.trailing_zeros() as usize;
            returns &= returns - 1;
            self.shared.wakes[worker].notify_return()?;
        }
        Ok(())
    }

    fn has_backpressure(&self) -> bool {
        !self.sender.outgoing.is_empty()
            || self
                .returns
                .iter()
                .flatten()
                .any(|b| !self.hold_tx_credit(b))
            || self
                .sessions
                .iter()
                .any(|s| s.command.is_some() || s.acknowledged.is_some() || s.retire_pending != 0)
            || self.controls.iter().any(|s| s.barrier.is_active())
            || self.peer_controls.iter().any(|p| p.unsent != 0)
    }

    fn address(&mut self, change: AddressChange) -> io::Result<()> {
        let paths = &mut self.transmit[change.request.peer];
        if change.generation <= paths.generation {
            return Ok(());
        }
        let path = &mut paths.paths[change.path];
        for tx in &mut path.lanes {
            if let Some(socket) = &tx.socket {
                self.reactor.remove(socket.as_fd())?;
            }
            tx.socket = None;
            tx.blocked = false;
            tx.failed_payload = 0;
            tx.mtu = pmtu::Path::new(
                self.shared.config.config().peers[change.request.peer].outer_payload_limit,
                Duration::ZERO,
            )
            .ok_or(io::ErrorKind::InvalidInput)?;
        }
        path.probe_session = None;
        path.address = Some(change.request.address);
        paths.generation = change.generation;
        paths.preparing = Some(change);
        self.setup_due = Duration::ZERO;
        Ok(())
    }

    fn addresses(&mut self, now: Duration) -> io::Result<bool> {
        let more = self
            .requests
            .as_mut()
            .is_some_and(|requests| receive_address_requests(requests, &mut self.peer_controls));
        for peer in 0..self.peer_controls.len() {
            if let Some(request) = self.peer_controls[peer].pending {
                let mut used = [false; 2];
                let mut barrier = false;
                for (index, session) in self.sessions.iter().enumerate() {
                    if self.shared.config.peer_for_session(index) == Some(peer) {
                        if session.connection.is_some() {
                            used[session.path] = true;
                        }
                        barrier |= self.controls[index].barrier.is_active();
                    }
                }
                if barrier {
                    continue;
                }
                let selected = self
                    .controls
                    .iter()
                    .enumerate()
                    .find(|(session, _)| {
                        self.shared.config.peer_for_session(*session) == Some(peer)
                    })
                    .map_or(0, |(_, control)| control.handshake_path);
                if (self.peer_controls[peer].change.is_none()
                    && self.transmit[peer].paths[selected].address == Some(request.address))
                    || self.peer_controls[peer]
                        .change
                        .is_some_and(|change| change.request.address == request.address)
                {
                    self.peer_controls[peer].pending = None;
                    self.shared.address_pending[peer].store(false, Ordering::Release);
                    continue;
                }
                if used == [true, true] {
                    continue;
                }
                let path = if used[0] { 1 } else { 0 };
                let generation = self.transmit[peer]
                    .generation
                    .checked_add(1)
                    .ok_or(io::ErrorKind::Other)?;
                let change = AddressChange {
                    request,
                    path,
                    generation,
                };
                for session in 0..self.controls.len() {
                    if self.shared.config.peer_for_session(session) == Some(peer) {
                        self.controls[session]
                            .state
                            .cancel_pending(now)
                            .map_err(io::Error::other)?;
                        self.controls[session].pending_send = None;
                        self.controls[session].handshake_path = self.sessions[session].path;
                        self.controls[session].retry = now + Duration::from_millis(100);
                    }
                }
                self.peer_controls[peer].pending = None;
                self.peer_controls[peer].change = Some(change);
                self.peer_controls[peer].unsent = u64::MAX >> (64 - self.shared.workers());
            }
            let Some(change) = self.peer_controls[peer].change else {
                continue;
            };
            let publishing = self.peer_controls[peer].unsent != 0;
            for worker in 0..self.shared.workers() {
                let bit = 1_u64 << worker;
                if self.peer_controls[peer].unsent & bit == 0 {
                    continue;
                }
                if worker == self.id {
                    self.address(change)?;
                } else if self.push(worker, Event::Address(change)).is_err() {
                    continue;
                }
                self.peer_controls[peer].unsent &= !bit;
            }
            if publishing && self.peer_controls[peer].unsent == 0 {
                self.shared.address_pending[peer].store(false, Ordering::Release);
            }
            if self.peer_controls[peer].unsent == 0
                && (0..self.shared.workers()).all(|worker| {
                    self.shared.address_ready[peer * self.shared.workers() + worker]
                        .load(Ordering::Acquire)
                        == change.generation
                })
            {
                self.peer_controls[peer].change = None;
                for session in 0..self.controls.len() {
                    if self.shared.config.peer_for_session(session) != Some(peer) {
                        continue;
                    }
                    self.controls[session].handshake_path = change.path;
                    let mut effects = self.controls[session]
                        .state
                        .reconnect(now, None)
                        .map_err(io::Error::other)?;
                    if effects.needs_tag {
                        effects = self.controls[session]
                            .state
                            .reconnect(now, Tag::generate()?)
                            .map_err(io::Error::other)?;
                    }
                    self.effects(session, effects, now)?;
                }
            }
        }
        Ok(more)
    }

    fn install_receiver(&mut self, endpoint: usize, mut socket: ReceiveSocket) -> io::Result<()> {
        self.counters.receive_buffer_fallbacks += u64::from(socket.buffer_fallback);
        match socket.receive_buffer_limit() {
            Ok(bytes) => self.counters.receive_buffer_bytes += bytes as u64,
            Err(_) => self.counters.socket_errors += 1,
        }
        if socket.enable_gro().is_err() {
            self.counters.socket_errors += 1;
        }
        self.reactor.add(
            socket.as_fd(),
            endpoint as u64 + 2,
            if self.receive_enabled {
                libc::EPOLLIN as u32
            } else {
                0
            },
        )?;
        self.receive[endpoint] = Some(socket);
        self.shared.bound[endpoint].fetch_or(1_u64 << self.id, Ordering::Release);
        Ok(())
    }

    fn distribute_receivers(&mut self) -> bool {
        for _ in 0..BATCH_SIZE {
            let Some((owner, endpoint, socket)) = self.pending_receive.pop_front() else {
                return false;
            };
            if let Err(Event::Receive { endpoint, socket }) =
                self.push(owner, Event::Receive { endpoint, socket })
            {
                self.pending_receive.push_front((owner, endpoint, socket));
                break;
            }
        }
        !self.pending_receive.is_empty()
    }

    fn setup(&mut self, now: Duration) -> io::Result<()> {
        self.setup_due = now + Duration::from_secs(1);
        let shared = Arc::clone(&self.shared);
        let config = shared.config.config();
        if self.id == 0 {
            for (index, endpoint) in config.endpoints.iter().enumerate() {
                if self.receive[index].is_some() {
                    continue;
                }
                let mut group: [Option<ReceiveSocket>; 64] = std::array::from_fn(|_| None);
                let mut failed = false;
                for slot in &mut group[..shared.workers()] {
                    match ReceiveSocket::bind(
                        endpoint.socket_addr(),
                        endpoint.bind_device.as_deref(),
                    ) {
                        Ok(socket) => *slot = Some(socket),
                        Err(_) => {
                            self.counters.socket_errors += 1;
                            failed = true;
                            break;
                        }
                    }
                }
                if failed {
                    continue; // Dropping every member makes a bind retry start a fresh group.
                }
                let Some(first) = group[0].take() else {
                    continue;
                };
                // A group bound late steers by the rotation its session has.
                let rotation = (0..config.sessions.len())
                    .find(|&session| {
                        rotatable(&shared.config, session, shared.workers()) == Some(index)
                    })
                    .map_or(0, |session| {
                        shared.rotation[session].load(Ordering::Relaxed)
                    });
                if first
                    .steer_group(shared.workers(), u32::from(rotation))
                    .is_err()
                {
                    // Kernel steering is optional; protocol ownership still routes every packet.
                    self.counters.socket_errors += 1;
                }
                self.install_receiver(index, first)?;
                for (owner, socket) in group.into_iter().enumerate().skip(1) {
                    if let Some(socket) = socket {
                        self.pending_receive.push_back((owner, index, socket));
                    }
                }
            }
        }
        if config.daemon.rotate_lanes {
            if self.id == 0 {
                for endpoint in 0..self.steer_due.len() {
                    if let Some(rotation) = self.steer_due[endpoint].take()
                        && let Some(receiver) = &self.receive[endpoint]
                        && receiver
                            .steer_group(shared.workers(), u32::from(rotation))
                            .is_err()
                    {
                        self.counters.socket_errors += 1;
                    }
                }
                self.choose_rotation(now);
            }
            self.hand_over()?;
        }
        for index in 0..config.peers.len() {
            let endpoint = self
                .shared
                .config
                .endpoint_for_peer(index)
                .ok_or(io::ErrorKind::InvalidInput)?;
            let Some(receiver) = &self.receive[endpoint] else {
                continue;
            };
            let paths = &mut self.transmit[index];
            for (path_index, path) in paths.paths.iter_mut().enumerate() {
                let Some(address) = path.address else {
                    continue;
                };
                for (lane, tx) in path.lanes.iter_mut().enumerate() {
                    if lane % self.shared.workers() != self.id || tx.socket.is_some() {
                        continue;
                    }
                    // A dynamic port must differ from every configured fixed port.
                    for _ in 0..16 {
                        match TransmitSocket::connect(receiver, address) {
                            Ok(mut socket) => {
                                let port = socket.local_addr()?.port();
                                if config.endpoints.iter().any(|e| e.listen_port == port) {
                                    continue;
                                }
                                socket.enable_mtu_discovery()?;
                                self.counters.transmit_buffer_fallbacks +=
                                    u64::from(socket.buffer_fallback);
                                let token = TX_TOKEN
                                    | ((index as u64) << 7)
                                    | ((path_index as u64) << 6)
                                    | lane as u64;
                                self.reactor.add(socket.as_fd(), token, 0)?;
                                tx.socket = Some(socket);
                                self.mtu_due = Duration::ZERO;
                                self.mtu_next = Duration::ZERO;
                                break;
                            }
                            Err(_) => {
                                self.counters.socket_errors =
                                    self.counters.socket_errors.wrapping_add(1);
                                paths.totals.socket_errors =
                                    paths.totals.socket_errors.wrapping_add(1);
                                break;
                            }
                        }
                    }
                }
            }
            if let Some(change) = paths.preparing
                && paths.paths[change.path]
                    .lanes
                    .iter()
                    .enumerate()
                    .all(|(lane, tx)| {
                        lane % self.shared.workers() != self.id || tx.socket.is_some()
                    })
            {
                self.shared.address_ready[index * self.shared.workers() + self.id]
                    .store(change.generation, Ordering::Release);
                paths.preparing = None;
                if self.id != 0 {
                    // A shared-state store, not a queue push: worker 0's recheck cannot see it.
                    self.shared.wakes[0].notify()?;
                }
            }
        }
        for (index, session) in self.sessions.iter_mut().enumerate() {
            if !session.tap_registered
                && now >= session.tap_retry
                && let Some(tap) = &session.tap
            {
                self.reactor
                    .add(tap.as_fd(), TAP_TOKEN | index as u64, libc::EPOLLIN as u32)?;
                session.tap_registered = true;
                session.tap_writable = false;
                session.tap_readable = true;
                session.tap_blocked = false;
            }
        }
        Ok(())
    }

    fn drain_queues(&mut self, now: Duration) -> io::Result<bool> {
        let mut more = false;
        for from in 0..self.incoming.len() {
            for index in 0..BATCH_SIZE {
                let event = self.incoming[from].as_mut().and_then(Consumer::try_pop);
                let Some(event) = event else { break };
                more |= index + 1 == BATCH_SIZE;
                match event {
                    Event::Receive { endpoint, socket } => {
                        self.install_receiver(endpoint, socket)?;
                        self.setup_due = now;
                    }
                    Event::Packet(buffer) => self.received.push_back(buffer),
                    // FAILED(2026-11-27): counting these handed-over frames as the turn's input for
                    //   the turn hold -> the same CPU, delay and loss on single frames and on
                    //   trains (roadmap-log.md). Now: only a worker's own reads count, as before.
                    Event::Frame(buffer) => self.input_frame(buffer, now)?,
                    Event::Free(buffer) => self.release(buffer),
                    Event::Stripe(buffer) => self.accept_stripes(buffer, now),
                    Event::Feedback(feedback) => self.receive_feedback(feedback)?,
                    Event::Sender(message) => self.sender_message(message, now)?,
                    Event::Register { mut buffer, lane } => {
                        let session = buffer.session;
                        if self.matches(session, buffer.tag) {
                            let id = lane.id();
                            let slot = self.sessions[session].put_rx(lane)?;
                            self.sessions[session].rx_index[usize::from(id)] = slot as u8 + 1;
                            self.install_rx_counters(session, slot);
                            // Direct receives queued during registration must not overtake its first packet.
                            self.received.push_front(buffer);
                        } else {
                            self.return_lane(session, lane)?;
                            if buffer.advance() {
                                self.received.push_back(buffer);
                            } else {
                                self.release(buffer);
                            }
                        }
                    }
                    Event::LaneFree { session, lane } => self.sessions[session].free.push(lane),
                    Event::Adopt { session, tag, lane } => {
                        if self.matches(session, tag) {
                            let id = lane.id();
                            let slot = self.sessions[session].put_rx(lane)?;
                            self.sessions[session].rx_index[usize::from(id)] = slot as u8 + 1;
                            self.install_rx_counters(session, slot);
                            // Its previous owner reported these already.
                            let local = &mut self.sessions[session];
                            if let Some(lane) = local.rx[slot].as_ref() {
                                let totals = &mut local.rx_totals[slot];
                                totals.expired_frames = lane.expired_frames();
                                totals.rx_expired_incomplete_frames =
                                    lane.expired_incomplete_frames();
                                totals.duplicate_pieces = lane.duplicate_pieces();
                            }
                        } else {
                            self.return_lane(session, lane)?;
                        }
                    }
                    Event::Rotate => self.hand_over()?,
                    Event::Barrier {
                        session,
                        command,
                        path,
                    } => self.command(session, command, path)?,
                    Event::Address(change) => self.address(change)?,
                    Event::Acknowledge {
                        session,
                        worker,
                        command,
                    } => self.acknowledge(session, worker, command, now)?,
                    Event::ProbeFeedback {
                        session,
                        tag,
                        lane,
                        packet,
                        length,
                    } => {
                        if self.matches(session, tag) {
                            self.feedback(session, lane, packet, length, now);
                        }
                    }
                    Event::Reply {
                        session,
                        tag,
                        lane,
                        packet,
                        length,
                    } => {
                        if self.matches(session, tag) {
                            self.queue_reply(session, tag, lane, packet, length, now);
                        }
                    }
                    Event::Retire { session, tag, lane } => {
                        if self.matches(session, tag) {
                            self.shared.owners[session][usize::from(lane)]
                                .store(255, Ordering::Release);
                        }
                    }
                }
            }
        }
        Ok(more)
    }

    /// The worker that owns wire lane `lane` on `session`'s receive side:
    /// `(cookie_low32 + lane − 1 + rotation) mod queues`, as the socket
    /// steering program computes it.
    fn rx_owner(&self, session: usize, lane: u16) -> usize {
        let config = &self.shared.config.config().sessions[session];
        let [.., a, b, c, d] = *config.cookie.as_bytes();
        let rotation = self.shared.rotation[session].load(Ordering::Relaxed);
        u32::from_be_bytes([a, b, c, d])
            .wrapping_add(u32::from(lane).wrapping_sub(1))
            .wrapping_add(u32::from(rotation)) as usize
            % config.queue_count
    }

    /// Under daemon.rotate_lanes: sends each receive lane this worker holds
    /// to the worker the session's rotation now gives it. The lane goes
    /// first and its new owner is published after, so packets that still
    /// arrive here follow it through the same queue.
    fn hand_over(&mut self) -> io::Result<()> {
        for session in 0..self.sessions.len() {
            let Some(connection) = self.sessions[session].connection else {
                continue;
            };
            let tag = connection.local_tag().get();
            let mut occupied =
                self.sessions[session].rx_occupied & !self.sessions[session].returning;
            while occupied != 0 {
                let slot = occupied.trailing_zeros() as usize;
                occupied &= occupied - 1;
                let Some(id) = self.sessions[session].rx[slot]
                    .as_ref()
                    .map(|lane| lane.id())
                else {
                    continue;
                };
                let owner = self.rx_owner(session, id);
                let published =
                    self.shared.owners[session][usize::from(id)].load(Ordering::Acquire);
                if owner == self.id || usize::from(published) != self.id + 1 {
                    continue;
                }
                // What the lane has counted so far stays in this worker's totals.
                self.refresh_rx_counters(session, slot);
                let Some(lane) = self.sessions[session].take_rx(slot) else {
                    continue;
                };
                if let Err(Event::Adopt { lane, .. }) =
                    self.push(owner, Event::Adopt { session, tag, lane })
                {
                    // The queue is full: keep the lane for the next attempt.
                    self.sessions[session].put_rx_at(slot, lane)?;
                    continue;
                }
                self.shared.owners[session][usize::from(id)]
                    .store(owner as u8 + 1, Ordering::Release);
                let local = &mut self.sessions[session];
                local.rx_index[usize::from(id)] = 0;
                local.ack_inflight &= !(1_u64 << slot);
                local.rx_totals[slot] = Snapshot::default();
                local.rx_dirty &= !(1_u64 << slot);
                let index = (session * self.shared.workers() + self.id) * LANES + slot;
                self.shared.receive_counters[index].replace(0, 0, &Snapshot::default());
            }
        }
        Ok(())
    }

    /// Worker 0, under daemon.rotate_lanes: when one worker read nearly all
    /// of a session's TAP frames since the last look, rotates the session's
    /// receive lanes so that worker owns the peer's control lane.
    fn choose_rotation(&mut self, now: Duration) {
        let shared = Arc::clone(&self.shared);
        let config = shared.config.config();
        let workers = shared.workers();
        for session in 0..self.sessions.len() {
            let mut reads = [0_u64; 64];
            for (worker, read) in reads.iter_mut().enumerate().take(workers) {
                let counters = &shared.session_counters[session * workers + worker];
                let total = counters
                    .tap_ring_frames
                    .get()
                    .wrapping_add(counters.tap_read_calls.get());
                let seen = &mut self.tap_seen[session * workers + worker];
                *read = total.wrapping_sub(*seen);
                *seen = total;
            }
            let Some(endpoint) = rotatable(&shared.config, session, workers) else {
                continue;
            };
            if now < self.rotated[session] + ROTATE_HOLD {
                continue;
            }
            let [.., a, b, c, d] = *config.sessions[session].cookie.as_bytes();
            if let Some(rotation) =
                reader_rotation(&reads[..workers], u32::from_be_bytes([a, b, c, d]))
                && rotation != shared.rotation[session].load(Ordering::Relaxed)
            {
                self.rotate(session, endpoint, rotation, now);
            }
        }
    }

    /// Worker 0 publishes a session's new rotation and tells the others.
    /// Steering follows at the next look, once the lanes have moved.
    fn rotate(&mut self, session: usize, endpoint: usize, rotation: u8, now: Duration) {
        self.shared.rotation[session].store(rotation, Ordering::Relaxed);
        self.rotated[session] = now;
        self.steer_due[endpoint] = Some(rotation);
        for worker in 1..self.shared.workers() {
            // A full queue only delays that worker to its own next look.
            let _ = self.push(worker, Event::Rotate);
        }
    }

    fn matches(&self, session: usize, tag: u128) -> bool {
        self.sessions[session]
            .connection
            .is_some_and(|c| c.local_tag().get() == tag)
    }

    fn receive_interest(&mut self, more: bool) -> io::Result<()> {
        let enabled = self.rx_retained < RECEIVE_BUFFERS && !self.free.is_empty();
        // Only suppress readiness when waiting for foreign buffers; local work already yields.
        if enabled == self.receive_enabled || (!enabled && more) {
            return Ok(());
        }
        for (index, socket) in self.receive.iter().enumerate() {
            if let Some(socket) = socket {
                self.reactor.modify(
                    socket.as_fd(),
                    index as u64 + 2,
                    if enabled { libc::EPOLLIN as u32 } else { 0 },
                )?;
            }
        }
        self.receive_enabled = enabled;
        Ok(())
    }

    // FAILED(2026-11-27): judging a turn by the bytes it read alone -> a socket read takes at
    //   most RECEIVE_BUFFERS units, so a worker with a queue behind a full read still held,
    //   received 8 units per hold, and ACKs lagged until both windows filled. Now: a read that
    //   comes back full counts the turn as large.
    fn read_full(&mut self) {
        self.moved = self.moved.saturating_add(HOLD_BYTES);
    }

    fn read_socket(&mut self, endpoint: usize, now: Duration) -> io::Result<()> {
        let mut clock = self.io_clock(now);
        let available = (RECEIVE_BUFFERS - self.rx_retained).min(self.free.len());
        let mut buffers: [Option<Box<Buffer>>; RECEIVE_BUFFERS] = std::array::from_fn(|index| {
            if index >= available {
                return None;
            }
            let mut buffer = self.free.pop()?;
            buffer.rx_reserved = true;
            self.rx_retained += 1;
            Some(buffer)
        });
        let available = buffers.iter().take_while(|b| b.is_some()).count();
        if available == 0 {
            return Ok(());
        }
        let mut received: [ReceiveDatagram<'_>; RECEIVE_BUFFERS] =
            std::array::from_fn(|_| ReceiveDatagram::new(&mut []));
        for (output, buffer) in received.iter_mut().zip(buffers.iter_mut().flatten()) {
            output.buffer = &mut buffer.bytes;
        }
        // Without a socket nothing is received, and every reserved buffer is released below.
        let result = self.receive[endpoint].as_ref().map_or(Ok(0), |socket| {
            socket.recv_batch(&mut received[..available])
        });
        let received_at = if result.as_ref().is_ok_and(|&count| count != 0) {
            clock()?
        } else {
            now
        };
        let lengths: [usize; RECEIVE_BUFFERS] = std::array::from_fn(|i| received[i].length);
        let truncated: [bool; RECEIVE_BUFFERS] = std::array::from_fn(|i| received[i].truncated);
        let segments: [usize; RECEIVE_BUFFERS] = std::array::from_fn(|i| received[i].segment_size);
        let overflows: [Option<u32>; RECEIVE_BUFFERS] =
            std::array::from_fn(|i| received[i].overflow);
        let count = match result {
            Ok(count) => count,
            Err(error) => {
                if !transient(&error) {
                    self.counters.socket_errors = self.counters.socket_errors.wrapping_add(1);
                }
                0
            }
        };
        if count == available {
            self.read_full();
        }
        for (index, buffer) in buffers.iter_mut().enumerate().take(available) {
            let Some(mut buffer) = buffer.take() else {
                continue;
            };
            if index < count
                && let Some(total) = overflows[index]
            {
                self.counters.socket_overflow = self.counters.socket_overflow.wrapping_add(
                    advance_overflow(&mut self.receive_overflow[endpoint], total),
                );
            }
            if index < count && !truncated[index] {
                buffer.length = lengths[index];
                buffer.rx_counted = false;
                buffer.offset = 0;
                buffer.segment_size = segments[index];
                buffer.deadline = received_at;
                let packets = if buffer.segment_size == 0 {
                    1
                } else {
                    buffer.length.div_ceil(buffer.segment_size).max(1)
                };
                self.moved += buffer.length;
                self.counters.rx_outer_bytes = self
                    .counters
                    .rx_outer_bytes
                    .wrapping_add((buffer.length + 48 * packets) as u64);
                self.received.push_back(buffer);
            } else {
                if index < count {
                    self.counters.malformed_packets =
                        self.counters.malformed_packets.wrapping_add(1);
                }
                self.release(buffer);
            }
        }
        Ok(())
    }

    fn drain_packets(&mut self, now: Duration) -> io::Result<bool> {
        let mut budget = ReceiveBudget::default();
        while !budget.exhausted() {
            let Some(buffer) = self.received.pop_front() else {
                break;
            };
            if let Some(mut buffer) = self.packet_one(buffer, now, &mut budget)? {
                if buffer.advance() {
                    self.received.push_front(buffer);
                } else {
                    self.release(buffer);
                }
            }
        }
        Ok(!self.received.is_empty())
    }

    fn packet_one(
        &mut self,
        mut buffer: Box<Buffer>,
        now: Duration,
        budget: &mut ReceiveBudget,
    ) -> io::Result<Option<Box<Buffer>>> {
        let end = if buffer.segment_size == 0 {
            buffer.length
        } else {
            (buffer.offset + buffer.segment_size).min(buffer.length)
        };
        let length = end - buffer.offset;
        budget.datagrams += 1;
        budget.bytes += length;
        if length > crate::socket::MAX_UDP_PAYLOAD {
            self.counters.malformed_packets = self.counters.malformed_packets.wrapping_add(1);
            return Ok(Some(buffer));
        }
        let Ok(datagram) = Datagram::decode(&buffer.bytes[buffer.offset..end]) else {
            budget.records += wire::MAX_RECORDS;
            self.counters.malformed_packets = self.counters.malformed_packets.wrapping_add(1);
            return Ok(Some(buffer));
        };
        budget.records += datagram.record_count;
        let header = datagram.header();
        let Some(session) = self.shared.config.session_for_cookie(header.cookie) else {
            self.counters.unknown_cookie_packets =
                self.counters.unknown_cookie_packets.wrapping_add(1);
            return Ok(Some(buffer));
        };
        buffer.session = session;
        if !buffer.rx_counted {
            let total = &mut self.sessions[session].totals.rx_outer_bytes;
            *total = total.wrapping_add((length + 48) as u64);
            buffer.rx_counted = true;
        }
        buffer.tag = header.receive_tag;
        if header.lane == 0 {
            if self.id != 0 {
                if let Err(Event::Packet(buffer)) = self.push(0, Event::Packet(buffer)) {
                    self.queue_drop(session, true, false);
                    return Ok(Some(buffer));
                }
                return Ok(None);
            }
            let peer = self
                .shared
                .config
                .peer_for_session(session)
                .ok_or(io::ErrorKind::InvalidInput)?;
            if !self.controls[session].barrier.is_active() && self.shared.peer_bound(peer) {
                let record = datagram
                    .records()
                    .next()
                    .ok_or(io::ErrorKind::InvalidData)?;
                if self.peer_controls[peer].change.is_some()
                    && !active_flight(self.sessions[session].connection, record)
                {
                    return Ok(Some(buffer));
                }
                if let Ok(mut effects) = self.controls[session].state.on_record(record, now, None) {
                    if effects.needs_tag {
                        effects = self.controls[session]
                            .state
                            .on_record(record, now, Tag::generate()?)
                            .unwrap_or_default();
                    }
                    self.effects(session, effects, now)?;
                }
            }
            return Ok(Some(buffer));
        }
        if !self.matches(session, header.receive_tag) {
            return Ok(Some(buffer));
        }
        let lane_id = usize::from(header.lane);
        let owner = self.shared.owners[session][lane_id].load(Ordering::Acquire);
        if owner == 255 {
            return Ok(Some(buffer));
        }
        if owner == 0 {
            if self.id != 0 {
                if let Err(Event::Packet(buffer)) = self.push(0, Event::Packet(buffer)) {
                    self.queue_drop(session, true, false);
                    return Ok(Some(buffer));
                }
                return Ok(None);
            }
            let Some(mut lane) = self.sessions[session].free.pop() else {
                self.counters.queue_drops = self.counters.queue_drops.wrapping_add(1);
                self.sessions[session].totals.queue_drops =
                    self.sessions[session].totals.queue_drops.wrapping_add(1);
                return Ok(Some(buffer));
            };
            let connection = self.sessions[session]
                .connection
                .ok_or(io::ErrorKind::InvalidData)?;
            lane.reset(header.lane, connection.max_frame_len)
                .map_err(io::Error::other)?;
            lane.accept_offload_frames(connection.offload_frames());
            lane.accept_partial_checksums(connection.partial_checksums());
            // Every worker has striped-flow state when the daemon does.
            lane.accept_striped_flows(
                connection.striped_flows() && self.sessions[session].stripes.is_some(),
            );
            let owner = self.rx_owner(session, header.lane);
            // Publication may precede installation; an early packet is dropped without ACK.
            self.shared.owners[session][lane_id].store(owner as u8 + 1, Ordering::Release);
            if owner != self.id {
                if let Err(Event::Register { buffer, lane }) =
                    self.push(owner, Event::Register { buffer, lane })
                {
                    self.shared.owners[session][lane_id].store(0, Ordering::Release);
                    self.sessions[session].free.push(lane);
                    self.queue_drop(session, true, false);
                    return Ok(Some(buffer));
                }
                return Ok(None);
            }
            let slot = self.sessions[session].put_rx(lane)?;
            self.sessions[session].rx_index[lane_id] = slot as u8 + 1;
            self.install_rx_counters(session, slot);
        } else if usize::from(owner - 1) != self.id {
            if let Err(Event::Packet(buffer)) =
                self.push(usize::from(owner - 1), Event::Packet(buffer))
            {
                self.queue_drop(session, true, false);
                return Ok(Some(buffer));
            }
            return Ok(None);
        }
        let slot = self.sessions[session].rx_index[lane_id];
        if slot == 0 {
            return Ok(Some(buffer));
        }
        let slot = usize::from(slot - 1);
        let local = &mut self.sessions[session];
        local.rx_totals[slot].rx_outer_bytes = local.rx_totals[slot]
            .rx_outer_bytes
            .wrapping_add((length + 48) as u64);
        local.ack_received[slot] = local.ack_received[slot].saturating_add((length + 48) as u64);
        local.rx_dirty |= 1_u64 << slot;
        let lane = local.rx[slot].as_mut().ok_or(io::ErrorKind::InvalidData)?;
        let mut admission = lane.admit(&datagram, now);
        if admission == Admission::Pressure {
            let retained = lane.retained_frames();
            self.flush_rx(session, slot, now);
            if let Some(lane) = self.sessions[session].rx[slot].as_mut()
                && lane.retained_frames() < retained
            {
                admission = lane.admit(&datagram, now);
            }
        }
        match admission {
            // Admission dealt with DATA and FRAME_ABANDON; most datagrams
            // carry nothing else.
            Admission::Fresh if !datagram.controls() => {}
            Admission::Fresh => {
                for record in datagram.records() {
                    match record {
                        Record::Probe => {
                            let event = Event::Reply {
                                session,
                                tag: header.receive_tag,
                                lane: header.lane,
                                packet: header.packet_number,
                                length: length as u16,
                            };
                            if self.id == 0 {
                                self.queue_reply(
                                    session,
                                    header.receive_tag,
                                    header.lane,
                                    header.packet_number,
                                    length as u16,
                                    now,
                                );
                            } else {
                                let _ = self.push(0, event);
                            }
                        }
                        Record::ProbeReply {
                            lane,
                            packet_number,
                            payload_len,
                        } if lane != 0 && usize::from(lane) <= self.sessions[session].tx.len() => {
                            let owner = (usize::from(lane) - 1) % self.shared.workers();
                            if self.id == owner {
                                self.feedback(session, lane, packet_number, payload_len, now);
                            } else {
                                // Carry the exact proof; arbitrary valid DATA cannot refresh liveness.
                                let _ = self.push(
                                    owner,
                                    Event::ProbeFeedback {
                                        session,
                                        tag: header.receive_tag,
                                        lane,
                                        packet: packet_number,
                                        length: payload_len,
                                    },
                                );
                            }
                        }
                        Record::Ack {
                            lane,
                            delay_us,
                            ranges,
                        } if self.sender_enabled() => {
                            self.incoming_ack(
                                session,
                                header.receive_tag,
                                lane,
                                delay_us,
                                ranges,
                                buffer.deadline,
                            )?;
                        }
                        Record::LaneRetire { lane } => {
                            if self.id == 0 {
                                self.shared.owners[session][usize::from(lane)]
                                    .store(255, Ordering::Release);
                            } else {
                                let local = &mut self.sessions[session];
                                let bit = 1_u64 << (lane % 64);
                                let word = &mut local.retirements[usize::from(lane / 64)];
                                if *word & bit == 0 {
                                    *word |= bit;
                                    local.retire_pending += 1;
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Admission::Duplicate => {
                self.counters.duplicate_packets = self.counters.duplicate_packets.wrapping_add(1);
                self.sessions[session].totals.duplicate_packets = self.sessions[session]
                    .totals
                    .duplicate_packets
                    .wrapping_add(1);
                self.sessions[session].rx_totals[slot].duplicate_packets = self.sessions[session]
                    .rx_totals[slot]
                    .duplicate_packets
                    .wrapping_add(1);
            }
            Admission::Pressure => {
                self.counters.admission_pressure = self.counters.admission_pressure.wrapping_add(1);
                self.sessions[session].totals.admission_pressure = self.sessions[session]
                    .totals
                    .admission_pressure
                    .wrapping_add(1);
                self.sessions[session].rx_totals[slot].admission_pressure = self.sessions[session]
                    .rx_totals[slot]
                    .admission_pressure
                    .wrapping_add(1);
            }
            Admission::Invalid => {
                self.counters.malformed_packets = self.counters.malformed_packets.wrapping_add(1);
                self.sessions[session].totals.malformed_packets = self.sessions[session]
                    .totals
                    .malformed_packets
                    .wrapping_add(1);
                self.sessions[session].rx_totals[slot].malformed_packets = self.sessions[session]
                    .rx_totals[slot]
                    .malformed_packets
                    .wrapping_add(1);
            }
        }
        if self.sessions[session].rx[slot]
            .as_ref()
            .is_some_and(|lane| lane.ready_count() >= 32)
        {
            self.flush_rx(session, slot, now);
        }
        // The lane's counters are refreshed once a turn, in the TAP flush.
        Ok(Some(buffer))
    }

    fn frame_quota(&self, workers: usize) -> usize {
        frame_quota(workers, self.shared.frame_scale)
    }

    fn tap_capacity(&self, session: usize) -> usize {
        let local = &self.sessions[session];
        // Only this worker's own unexpanded reads hold its TAP back. Frames other
        // readers hand over use their buffers, and gating on them let a busy
        // owner leave its own TAP ring unread, and its frames aging, for seconds.
        if local.tap_inputs.iter().any(|&source| {
            self.frames
                .source(source)
                .is_some_and(|input| !input.handed)
        }) {
            return 0;
        }
        let workers = local.tx_workers;
        // Leave a slab, a frame view and byte credit so queued inputs can progress.
        self.free
            .len()
            .saturating_sub(RECEIVE_BUFFERS - self.rx_retained + 1 + owner_reserve(workers))
            .min(
                self.frame_quota(workers)
                    .saturating_sub(local.tx_retained + 2),
            )
            .min(self.frames.available().saturating_sub(1))
            .min(
                (64 * 1024 * 1024 / workers).saturating_sub(local.tx_bytes + MAX_FRAME_LEN) / 65535,
            )
    }

    fn read_tap(&mut self, session: usize, now: Duration) -> io::Result<()> {
        const _: () = assert!(BATCH_SIZE <= 64);
        let checksums = self.sessions[session]
            .tap
            .as_ref()
            .ok_or(io::ErrorKind::InvalidData)?
            .completed_checksums;
        if self.tap_reader.as_ref().is_some_and(|r| r.enabled) {
            let count = self.sessions[session]
                .tap_read_limit
                .min(self.tap_capacity(session));
            if count == 0 {
                return Ok(());
            }
            let mut buffers: [Option<Box<Buffer>>; BATCH_SIZE] =
                std::array::from_fn(|i| if i < count { self.free.pop() } else { None });
            let mut slices: [&mut [u8]; BATCH_SIZE] = std::array::from_fn(|_| &mut [][..]);
            for (slice, buffer) in slices.iter_mut().zip(buffers.iter_mut().flatten()) {
                *slice = &mut buffer.bytes;
            }
            let reader = self.tap_reader.as_mut().ok_or(io::ErrorKind::InvalidData)?;
            let tap = self.sessions[session]
                .tap
                .as_mut()
                .ok_or(io::ErrorKind::InvalidData)?;
            let batch = reader.read(tap, &mut slices[..count]);
            let frames = batch.results[..count].iter().filter(|r| r.is_ok()).count() as u64;
            let limit = &mut self.sessions[session].tap_read_limit;
            // A full read limited by pool availability says nothing about TAP occupancy.
            let maximum = if batch.segments.iter().any(Option::is_some) {
                4
            } else {
                BATCH_SIZE
            };
            *limit = if frames as usize == count {
                (*limit * 2).min(maximum)
            } else {
                (frames as usize * 2).clamp(1, maximum)
            };
            for totals in [&mut self.counters, &mut self.sessions[session].totals] {
                totals.tap_read_calls = totals.tap_read_calls.wrapping_add(batch.calls);
                totals.tap_read_requests = totals.tap_read_requests.wrapping_add(batch.requests);
                totals.tap_read_batches = totals.tap_read_batches.wrapping_add(1);
                totals.tap_ring_frames = totals.tap_ring_frames.wrapping_add(frames);
                totals.tap_read_fallbacks = totals
                    .tap_read_fallbacks
                    .wrapping_add(u64::from(!reader.enabled));
            }
            if frames as usize == count {
                self.read_full();
            }
            for ((buffer, result), segments) in buffers
                .into_iter()
                .zip(batch.results)
                .zip(batch.segments)
                .take(count)
            {
                let Some(mut buffer) = buffer else {
                    continue;
                };
                buffer.segments = segments;
                self.read_tap_result(session, now, buffer, result)?;
            }
            if maximum == 4 && !self.sessions[session].tap_inputs.is_empty() {
                self.sessions[session].tap_read_limit = 1;
            }
        } else {
            // This path reads until the TAP is empty or it runs out of room,
            // and only the first is a reason to hold the turn.
            let mut drained = false;
            for _ in 0..BATCH_SIZE {
                if self.tap_capacity(session) == 0 {
                    break;
                }
                let Some(mut buffer) = self.free.pop() else {
                    break;
                };
                self.counters.tap_read_calls = self.counters.tap_read_calls.wrapping_add(1);
                self.counters.tap_read_requests = self.counters.tap_read_requests.wrapping_add(1);
                self.sessions[session].totals.tap_read_requests = self.sessions[session]
                    .totals
                    .tap_read_requests
                    .wrapping_add(1);
                self.sessions[session].totals.tap_read_calls =
                    self.sessions[session].totals.tap_read_calls.wrapping_add(1);
                let result = self.sessions[session]
                    .tap
                    .as_mut()
                    .ok_or(io::ErrorKind::InvalidData)?
                    .read_input(&mut buffer.bytes)
                    .map(|(length, segments)| {
                        buffer.segments = segments;
                        length
                    });
                if self.read_tap_result(session, now, buffer, result)? {
                    drained = true;
                    break;
                }
            }
            if !drained {
                self.read_full();
            }
        }
        let completed = self.sessions[session]
            .tap
            .as_ref()
            .ok_or(io::ErrorKind::InvalidData)?
            .completed_checksums
            .wrapping_sub(checksums);
        self.counters.tap_checksums = self.counters.tap_checksums.wrapping_add(completed);
        self.sessions[session].totals.tap_checksums = self.sessions[session]
            .totals
            .tap_checksums
            .wrapping_add(completed);
        Ok(())
    }

    fn read_tap_result(
        &mut self,
        session: usize,
        now: Duration,
        mut buffer: Box<Buffer>,
        result: io::Result<usize>,
    ) -> io::Result<bool> {
        match result {
            Ok(length) => {
                buffer.length = length;
                self.moved += length;
                buffer.session = session;
                let Some(connection) = self.sessions[session].connection else {
                    self.release(buffer);
                    return Ok(false);
                };
                let local = &self.sessions[session];
                let workers = local.tx_workers;
                if local.tx_retained >= self.frame_quota(workers)
                    || local.tx_bytes + length > 64 * 1024 * 1024 / workers
                {
                    trace_event!(
                        self.id,
                        ADMIT_DROP,
                        if local.tx_retained >= self.frame_quota(workers) {
                            1
                        } else {
                            2
                        },
                        [session, local.tx_retained, local.tx_bytes, self.free.len()]
                    );
                    self.queue_drop(session, false, true);
                    self.release(buffer);
                    return Ok(false);
                }
                let local = &mut self.sessions[session];
                local.tx_retained += 1;
                local.tx_bytes += length;
                buffer.tx_reserved = true;
                buffer.tag = connection.local_tag().get();
                let frames = buffer.segments.map_or(1, |s| s.remaining(length));
                (buffer.lane, buffer.stripe) = self.route(
                    session,
                    connection.striped_flows(),
                    &buffer.bytes[..length],
                    frames,
                    now,
                );
                buffer.deadline = now + reassembly::FRAME_LIFETIME;
                if buffer.segments.is_some() {
                    self.counters.tap_gso_reads = self.counters.tap_gso_reads.wrapping_add(1);
                    self.sessions[session].totals.tap_gso_reads =
                        self.sessions[session].totals.tap_gso_reads.wrapping_add(1);
                }
                self.dispatch_frame(buffer, now)?;
            }
            Err(error) => {
                self.release(buffer);
                if !transient(&error) {
                    self.counters.tap_errors = self.counters.tap_errors.wrapping_add(1);
                    self.sessions[session].totals.tap_errors =
                        self.sessions[session].totals.tap_errors.wrapping_add(1);
                    let code = error.raw_os_error().unwrap_or(0) as u64;
                    self.counters.tap_error_code = code;
                    self.sessions[session].totals.tap_error_code = code;
                    let local = &mut self.sessions[session];
                    if local.tap_registered
                        && let Some(tap) = &local.tap
                    {
                        self.reactor.remove(tap.as_fd())?;
                    }
                    local.tap_registered = false;
                    local.tap_retry = now + Duration::from_secs(1);
                }
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Counts the rest that ended at `now` toward the window's sleep.
    fn woke(&mut self, now: Duration) {
        if let Some(rested) = self.rested.take() {
            self.slept = self.slept.saturating_add(now.saturating_sub(rested));
        }
    }

    /// Once a FOLD_WINDOW: publishes how busy this worker was, and for each
    /// session whose first data lane it owns opens or closes a lane.
    fn fold_tick(&mut self, now: Duration) {
        let elapsed = now.saturating_sub(self.busy_since);
        if elapsed < FOLD_WINDOW {
            return;
        }
        let Some(mine) = self.shared.busy.get(self.id) else {
            return;
        };
        let asleep = std::mem::take(&mut self.slept).min(elapsed);
        let awake = 1000 - (asleep.as_nanos() * 1000 / elapsed.as_nanos().max(1)) as u64;
        self.busy_since = now;
        // Smoothed over about four windows: one busy window opens no lane.
        // After a long rest the old value says nothing, so the new one stands.
        let busy = if elapsed >= 4 * FOLD_WINDOW {
            awake
        } else {
            (3 * mine.load(Ordering::Relaxed) + awake) / 4
        };
        mine.store(busy, Ordering::Relaxed);
        self.counters.busy_permille = busy;
        // DECISION(2026-11-27): a worker awake BUSY_HOLD_ON of the time holds its small turns for
        //   busy_hold, and goes back to the quiet hold below BUSY_HOLD_OFF. Why: 1000 us in
        //   place of 300 costs a third less CPU at 0.25-0.5 Gbit/s each way and loses no more
        //   frames on a lossy path, for 0.7 ms more delay; a quiet tunnel has no CPU to save and
        //   a ping across it shows the hold. Rejected: 1000 at every load (that delay on every
        //   quiet tunnel); 300 at every load (the CPU is the user's priority).
        let mark = if self.turn_hold > self.quiet_hold {
            BUSY_HOLD_OFF
        } else {
            BUSY_HOLD_ON
        };
        self.turn_hold = if busy >= mark {
            self.busy_hold
        } else {
            self.quiet_hold
        };
        let workers = self.shared.workers();
        let control = self.shared.config.config().daemon.control_lane;
        for session in 0..self.sessions.len() {
            let lanes = self.sessions[session].tx.len();
            let first = first_data_lane(control, lanes);
            let data = lanes - first;
            let (Some(open), Some(pressed), Some(state)) = (
                self.shared.open_lanes.get(session),
                self.shared.lane_pressed.get(session),
                self.fold.get_mut(session),
            ) else {
                continue;
            };
            let stored = open.load(Ordering::Relaxed);
            if data < 2 || first % workers != self.id || stored == LANES_ALWAYS {
                continue;
            }
            // A session that has not folded yet has every data lane open.
            let data = data.min(usize::from(LANES_UNFOLDED) - 1) as u8;
            // A failed lane's flows use the next lane whose path answers, open
            // or not, and a look sees open lanes only: every lane stays open
            // until all of them answer again.
            let failed = self
                .shared
                .failed_lanes
                .get(session)
                .map_or(0, |mask| mask.load(Ordering::Relaxed));
            if failed != 0 {
                if stored != LANES_UNFOLDED {
                    open.store(LANES_UNFOLDED, Ordering::Relaxed);
                }
                *state = Fold::NEW;
                self.sessions[session].totals.tx_open_lanes = u64::from(data);
                continue;
            }
            let now_open = stored.min(data);
            let pressed = pressed.swap(false, Ordering::Relaxed);
            // Each owner once: with more lanes than workers they repeat.
            let busy = (0..usize::from(now_open).min(workers)).map(|lane| {
                self.shared
                    .busy
                    .get((first + lane) % workers)
                    .map_or(0, |busy| busy.load(Ordering::Relaxed))
            });
            let (next, next_state) = fold_step(now_open, data, busy, pressed, *state);
            *state = next_state;
            if next != stored {
                open.store(next, Ordering::Relaxed);
            }
            self.sessions[session].totals.tx_open_lanes = u64::from(next);
        }
    }

    /// Says that one of a session's open lanes is behind: its owner still
    /// holds frames after sending, refused one, could not be handed one, or
    /// let one expire.
    // FAILED(2026-11-27): folding by CPU and backlog alone -> with 1% loss at 1 Gbit/s one lane
    //   lost 1.9% of the frames where three lost 0.5%, because its repairs were three lanes'
    //   worth. Now: a frame that expires on an open lane opens the next, and with every lane
    //   open it keeps them open.
    fn press_lane(&self, session: usize, lane: usize) {
        let lanes = self.sessions.get(session).map_or(0, |local| local.tx.len());
        let first = first_data_lane(self.shared.config.config().daemon.control_lane, lanes);
        let open = self
            .shared
            .open_lanes
            .get(session)
            .map_or(LANES_ALWAYS, |open| open.load(Ordering::Relaxed));
        // A closed lane still sending what it held says nothing of the open
        // ones. With every lane open the word still counts: none closes then.
        if open != LANES_ALWAYS
            && lane >= first
            && lane - first < usize::from(open)
            && let Some(pressed) = self.shared.lane_pressed.get(session)
        {
            pressed.store(true, Ordering::Relaxed);
        }
    }

    /// Chooses a TAP read's transmit lane and, for a striped flow, its stripe
    /// number and first sequence; `frames` is how many frames the read holds.
    fn route(
        &self,
        session: usize,
        striped: bool,
        frame: &[u8],
        frames: usize,
        now: Duration,
    ) -> (usize, Option<(u16, u64)>) {
        let (workers, lanes) = (self.shared.workers(), self.sessions[session].tx.len());
        let queues = self.shared.config.config().sessions[session].queue_count;
        let first = first_data_lane(self.shared.config.config().daemon.control_lane, lanes);
        let ms = now.as_millis() as u64;
        // Striping needs the peer's writer and a second data lane.
        let stripes = self
            .shared
            .stripes
            .get(session)
            .filter(|_| striped && lanes - first > 1);
        let backlog = self.shared.backlog.get(session);
        // The flow's hash, where choosing the lane already took it.
        let mut known = None;
        let lane = if let Some(cursor) = self.shared.flow_cursors.get(session)
            && !self.shared.flows.is_empty()
            && strict_lane(frame, self.id, workers, queues, lanes)
        {
            let hash = pack::flow_hash(frame);
            known = Some(hash);
            balanced_lane(
                &self.shared.flows,
                || next_lane(cursor, first..lanes, |lane| lane % workers == self.id),
                hash ^ (session as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15),
                hash,
                first..lanes,
                ms,
                |lane| {
                    backlog
                        .and_then(|marks| marks.get(lane))
                        .filter(|mark| backlogged(mark, ms))
                        .and(stripes)
                        .and_then(|stripes| claim_stripe(stripes, ms))
                },
            )
        } else {
            tap_lane(frame, self.id, workers, queues, lanes)
        };
        // Zero unless a path of this session failed its baseline.
        let failed = self
            .shared
            .failed_lanes
            .get(session)
            .map_or(0, |mask| mask.load(Ordering::Relaxed));
        // How many data lanes the session uses just now (daemon.fold_lanes).
        let open = self
            .shared
            .open_lanes
            .get(session)
            .map_or(usize::MAX, |open| usize::from(open.load(Ordering::Relaxed)));
        let hash = || known.unwrap_or_else(|| pack::flow_hash(frame));
        if lane & STRIPED == 0 {
            let lane = data_lane(lane, first, lanes, hash);
            let lane = fold_lane(lane, first..lanes, open, hash);
            return (open_lane(failed, lane, first..lanes), None);
        }
        let number = lane & !STRIPED;
        match stripes.and_then(|s| s.get(number)) {
            Some(stripe) => {
                let (lane, sequence) = stripe_read(stripe, frames, first..lanes, ms, |lane| {
                    lane % workers == self.id
                });
                (lane, Some((number as u16, sequence)))
            }
            // The connection that striped this flow was replaced.
            None => {
                let hash = pack::flow_hash(frame);
                let lane = data_lane(hash as usize % lanes, first, lanes, || hash);
                let lane = fold_lane(lane, first..lanes, open, || hash);
                (open_lane(failed, lane, first..lanes), None)
            }
        }
    }

    fn dispatch_frame(&mut self, buffer: Box<Buffer>, now: Duration) -> io::Result<()> {
        let session = buffer.session;
        let lane = buffer.lane;
        let owner = lane % self.shared.workers();
        if owner == self.id {
            self.input_frame(buffer, now)?;
        } else if let Err(Event::Frame(buffer)) = self.push(owner, Event::Frame(buffer)) {
            self.queue_drop(session, true, false);
            self.press_lane(session, lane);
            self.release(buffer);
        }
        Ok(())
    }

    /// Records for TAP readers that this lane's owner refused a frame.
    fn mark_refusal(&self, session: usize, lane: usize, now: Duration) {
        self.press_lane(session, lane);
        if let Some(mark) = self.shared.backlog.get(session).and_then(|m| m.get(lane)) {
            mark_refusal(mark, now.as_millis() as u64);
        }
    }

    /// After the turn's sends: a lane that has held more than
    /// FOLD_PRESS_BYTES unsent for FOLD_PRESS_TIME on end is behind, whatever
    /// holds it back. A burst that pacing lets out over the next turns is not.
    // FAILED(2026-11-27): pressing on any turn that left 128 KiB unsent -> two trains read in
    //   one turn and paced out over the next looked like a lane behind, and a session carrying
    //   1 Gbit/s of trains at a tenth of a core opened every lane. Now: only a backlog that
    //   lasts FOLD_PRESS_TIME counts.
    fn press_backlogs(&mut self, now: Duration) {
        if !self.sender_enabled() {
            return;
        }
        for index in 0..self.sender.lanes.len() {
            let lane = &mut self.sender.lanes[index];
            if lane.unsent_bytes <= FOLD_PRESS_BYTES {
                lane.behind = None;
                continue;
            }
            let since = *lane.behind.get_or_insert(now);
            let (session, wire) = (lane.session, usize::from(lane.lane));
            if now.saturating_sub(since) >= FOLD_PRESS_TIME && wire != 0 {
                self.press_lane(session, wire - 1);
            }
        }
    }

    /// Counts one queue drop and, when known, its handoff or transmit-admission subset.
    fn queue_drop(&mut self, session: usize, handoff: bool, admission: bool) {
        for totals in [&mut self.counters, &mut self.sessions[session].totals] {
            totals.queue_drops = totals.queue_drops.wrapping_add(1);
            totals.handoff_drops = totals.handoff_drops.wrapping_add(u64::from(handoff));
            totals.tx_admission_drops =
                totals.tx_admission_drops.wrapping_add(u64::from(admission));
        }
    }

    fn input_frame(&mut self, mut buffer: Box<Buffer>, now: Duration) -> io::Result<()> {
        let session = buffer.session;
        let lane = buffer.lane;
        let lifetime = self
            .sender_index(session, buffer.lane)
            .ok()
            .map(|index| self.sender.lanes[index].rtt.frame_lifetime())
            .unwrap_or(reassembly::FRAME_LIFETIME);
        // Freeze the owner's lifetime before admitting or expanding this source.
        buffer.deadline = buffer.deadline.min(
            buffer
                .deadline
                .saturating_sub(reassembly::FRAME_LIFETIME)
                .saturating_add(lifetime),
        );
        if !self.matches(session, buffer.tag) || self.expired(&buffer, now) {
            self.release(buffer);
            return Ok(());
        }
        let local = &self.sessions[session];
        let foreign = buffer.origin != self.id;
        if local.tap_inputs.len() == BUFFERS
            || (foreign
                && (self.free.len() <= RECEIVE_BUFFERS - self.rx_retained + 1
                    || local.tx_retained + 3 > self.frame_quota(local.tx_workers)
                    || local.tx_bytes + buffer.length + MAX_FRAME_LEN
                        > 64 * 1024 * 1024 / local.tx_workers))
        {
            trace_event!(
                self.id,
                ADMIT_DROP,
                if local.tap_inputs.len() == BUFFERS {
                    3
                } else if self.free.len() <= RECEIVE_BUFFERS - self.rx_retained + 1 {
                    4
                } else if local.tx_retained + 3 > self.frame_quota(local.tx_workers) {
                    5
                } else {
                    6
                },
                [
                    session << 16 | (buffer.lane + 1),
                    local.tx_retained,
                    self.frames.trace_sources(),
                    self.free.len(),
                    local.tap_inputs.len(),
                    self.returns.iter().map(Vec::len).sum::<usize>() << 16 | self.rx_retained
                ]
            );
            #[cfg(feature = "profile")]
            crate::profile::ADMISSION[if local.tap_inputs.len() == BUFFERS {
                0
            } else if self.free.len() <= RECEIVE_BUFFERS - self.rx_retained + 1 {
                1
            } else if local.tx_retained + 3 > self.frame_quota(local.tx_workers) {
                2
            } else {
                3
            }]
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.queue_drop(session, false, true);
            self.mark_refusal(session, lane, now);
            if self.sender_enabled()
                && let Ok(index) = self.sender_index(session, lane)
            {
                self.pressed_unsent(index);
            }
            self.release(buffer);
            return Ok(());
        }
        let fresh = buffer.fresh_bytes()?;
        let index = if self.sender_enabled() {
            let index = self.sender_index(session, buffer.lane)?;
            let queued = self.sender.lanes[index].unsent_bytes;
            if queued != 0 && fresh > FRESH_BYTES.saturating_sub(queued) {
                let local = &mut self.sessions[session];
                for totals in [
                    &mut self.counters,
                    &mut local.totals,
                    &mut local.tx_totals[buffer.lane],
                ] {
                    totals.queue_drops = totals.queue_drops.wrapping_add(1);
                    totals.tx_backlog_drops = totals.tx_backlog_drops.wrapping_add(1);
                }
                local.tx_dirty |= 1_u64 << buffer.lane;
                self.release(buffer);
                self.mark_refusal(session, lane, now);
                return Ok(());
            }
            Some(index)
        } else {
            None
        };
        if foreign {
            let mut replacement = self
                .free
                .pop()
                .ok_or_else(|| io::Error::other("missing exchange buffer"))?;
            // Return the reader's buffer credit without moving the retained payload.
            std::mem::swap(&mut buffer.origin, &mut replacement.origin);
            replacement.session = session;
            replacement.lane = buffer.lane;
            replacement.tag = buffer.tag;
            replacement.length = buffer.length;
            replacement.tx_reserved = buffer.tx_reserved;
            replacement.rx_reserved = buffer.rx_reserved;
            buffer.tx_reserved = true;
            buffer.rx_reserved = false;
            buffer.handed = true;
            self.sessions[session].tx_retained += 1;
            self.sessions[session].tx_bytes += buffer.length;
            self.release(replacement);
        }
        let plain = buffer.segments.is_none();
        let source = match self.frames.insert_source(buffer) {
            Ok(source) => source,
            Err(buffer) => {
                self.release(buffer);
                return Err(io::Error::other("transmit source capacity exhausted"));
            }
        };
        if let Some(index) = index {
            self.add_unsent(index, fresh)?;
            self.sessions[session].unexpanded_bytes[lane] = self.sessions[session].unexpanded_bytes
                [lane]
                .checked_add(fresh)
                .ok_or(io::ErrorKind::InvalidData)?;
        }
        if plain
            && self.sessions[session].tap_inputs.is_empty()
            && self.materialize(source)?.is_some()
        {
            return Ok(());
        }
        self.sessions[session].tap_inputs.push_back(source);
        Ok(())
    }

    fn slab_space(&self, session: usize, length: usize) -> bool {
        self.sessions[session]
            .slab
            .and_then(|id| self.frames.source(id))
            .is_some_and(|b| b.length + length <= b.bytes.len())
    }

    fn can_materialize(&self, source: usize) -> bool {
        let Some(input) = self.frames.source(source) else {
            return false;
        };
        let local = &self.sessions[input.session];
        let remaining = self
            .frame_quota(local.tx_workers)
            .saturating_sub(local.tx_retained);
        if remaining == 0
            || self.frames.available() == 0
            || self.fresh_full(input.session, input.lane)
        {
            return false;
        }
        if input
            .segments
            .is_some_and(|s| s.header_len() <= frames::HEADER_BYTES)
        {
            return true;
        }
        let length = input
            .segments
            .map_or(input.length, |s| s.next_len(input.length));
        local.tx_bytes + length <= 64 * 1024 * 1024 / local.tx_workers
            && (self.slab_space(input.session, length)
                || (remaining >= 2 && self.free.len() > RECEIVE_BUFFERS - self.rx_retained))
    }

    fn tap_can_expand(&self, session: usize) -> bool {
        let mut lanes = 0_u64;
        self.sessions[session].tap_inputs.iter().any(|&source| {
            let Some(input) = self.frames.source(source) else {
                return false;
            };
            let bit = 1_u64 << input.lane;
            if lanes & bit != 0 {
                return false;
            }
            lanes |= bit;
            self.can_materialize(source)
        })
    }

    fn fresh_full(&self, session: usize, lane: usize) -> bool {
        if !self.sender_enabled() {
            return false;
        }
        let Ok(index) = self.sender_index(session, lane) else {
            return false;
        };
        let local = &self.sessions[session];
        let fresh = self.sender.lanes[index]
            .unsent_bytes
            .saturating_sub(local.unexpanded_bytes[lane]);
        let Some(peer) = self.shared.config.peer_for_session(session) else {
            return false;
        };
        let payload = self.transmit[peer].paths[local.path].lanes[lane]
            .mtu
            .payload_limit();
        fresh != 0 && fresh >= BATCH_SIZE * payload
    }

    fn hold_tx_credit(&self, buffer: &Buffer) -> bool {
        buffer.tx_reserved
            && !buffer.rx_reserved
            && self.matches(buffer.session, buffer.tag)
            && self.fresh_full(buffer.session, buffer.lane)
    }

    fn close_source(&mut self, source: usize) {
        if let Some(buffer) = self.frames.unpin(source) {
            self.release(buffer);
        }
    }

    fn release_unsent(&mut self, session: usize, lane: usize, bytes: usize) -> io::Result<()> {
        if self.sender_enabled() {
            let index = self.sender_index(session, lane)?;
            self.remove_unsent(index, bytes)?;
        }
        Ok(())
    }

    fn discard_input(&mut self, source: usize) -> io::Result<()> {
        let input = self
            .frames
            .source(source)
            .ok_or(io::ErrorKind::InvalidData)?;
        let (session, lane, bytes) = (input.session, input.lane, input.fresh_bytes()?);
        self.release_unsent(session, lane, bytes)?;
        if self.sender_enabled() {
            self.sessions[session].unexpanded_bytes[lane] = self.sessions[session].unexpanded_bytes
                [lane]
                .checked_sub(bytes)
                .ok_or(io::ErrorKind::InvalidData)?;
        }
        self.close_source(source);
        Ok(())
    }

    fn close_slab(&mut self, session: usize) {
        if let Some(source) = self.sessions[session].slab.take() {
            self.close_source(source);
        }
    }

    fn slab(&mut self, session: usize, tag: u128, length: usize) -> io::Result<usize> {
        if self.slab_space(session, length) {
            return self.sessions[session]
                .slab
                .ok_or_else(|| io::Error::other("missing transmit slab"));
        }
        self.close_slab(session);
        let mut buffer = self
            .free
            .pop()
            .ok_or_else(|| io::Error::other("missing transmit buffer"))?;
        buffer.session = session;
        buffer.tag = tag;
        buffer.length = 0;
        buffer.segments = None;
        buffer.tx_reserved = true;
        self.sessions[session].tx_retained += 1;
        let source = match self.frames.insert_source(buffer) {
            Ok(source) => source,
            Err(buffer) => {
                self.release(buffer);
                return Err(io::Error::other("transmit source capacity exhausted"));
            }
        };
        self.sessions[session].slab = Some(source);
        Ok(source)
    }

    fn materialize(&mut self, source: usize) -> io::Result<Option<usize>> {
        if !self.can_materialize(source) {
            return Ok(None);
        }
        let input = self
            .frames
            .source(source)
            .ok_or_else(|| io::Error::other("missing transmit input"))?;
        let (session, lane, tag, deadline, mut segments, input_length, stripe) = (
            input.session,
            input.lane,
            input.tag,
            input.deadline,
            input.segments,
            input.length,
            input.stripe,
        );
        let Some(sender) = self.sessions[session].tx[lane].as_mut() else {
            self.discard_input(source)?;
            return Ok(Some(0));
        };
        // A striped input's frames carry its stripe tag where the lane negotiated it.
        let tagging = stripe.filter(|_| sender.striped_flows());
        let tag_len = if tagging.is_some() {
            wire::STRIPE_TAG_LEN
        } else {
            0
        };
        // A run of whole segments travels as one offload frame when the
        // connection negotiated them and the store's allowance of coverage
        // planes has one free for it.
        let before = segments;
        let mut header = [0; frames::HEADER_BYTES];
        let run = match segments.as_mut() {
            Some(cursor)
                if tagging.is_none()
                    && sender.offload_frames()
                    && cursor.next_len(input_length) <= sender.frame_limit()
                    && self.frames.wide_available() != 0 =>
            {
                let input = self
                    .frames
                    .source(source)
                    .ok_or_else(|| io::Error::other("missing transmit input"))?;
                cursor.write_offload(&input.bytes[..input_length], &mut header, WIDE_FRAME_LEN)
            }
            _ => None,
        };
        let header_len = wire::DESCRIPTOR_LEN + segments.map_or(0, |s| s.header_len());
        let length = match &run {
            Some(range) => header_len + range.len(),
            None => segments.map_or(input_length, |s| s.next_len(input_length)),
        };
        let started = if run.is_some() {
            sender.start_offload_frame(length)
        } else if tagging.is_some() {
            sender.start_striped_frame(length + tag_len)
        } else {
            sender.start_frame(length)
        };
        let Ok(id) = started else {
            self.discard_input(source)?;
            return Ok(Some(0));
        };
        let partial = sender.partial_checksums();

        let mut frame = frames::Frame {
            id,
            deadline,
            source,
            range: 0..0,
            offset: 0,
            lane,
            header_len: 0,
            header: [0; frames::HEADER_BYTES],
            offload: run.is_some(),
            partial: false,
            striped: tagging.is_some(),
        };
        if let Some((number, sequence)) = tagging {
            frame.header[..tag_len]
                .copy_from_slice(&((u64::from(number) << 48) | sequence).to_be_bytes());
        }
        if let Some(range) = run.clone() {
            frame.header = header;
            frame.header_len = header_len;
            frame.range = range;
        } else if let Some(cursor) = segments
            .as_mut()
            .filter(|s| s.header_len() + tag_len <= frames::HEADER_BYTES)
        {
            let input = self
                .frames
                .source(source)
                .ok_or_else(|| io::Error::other("missing transmit input"))?;
            let bytes = &input.bytes[..input.length];
            frame.header_len = tag_len + cursor.header_len();
            frame.partial = partial;
            let output = &mut frame.header[tag_len..];
            frame.range = if partial {
                cursor.write_seed_header(bytes, output)
            } else {
                cursor.write_header(bytes, output)
            }
            .ok_or_else(|| io::Error::other("invalid transmit header"))?;
        } else {
            let slab = self.slab(session, tag, length)?;
            frame.range = self
                .frames
                .append(slab, source, segments.as_mut())
                .ok_or_else(|| io::Error::other("invalid transmit slab range"))?;
            frame.source = slab;
            frame.header_len = tag_len;
            self.sessions[session].tx_bytes += frame.range.len();
        }
        if let Some(input) = self.frames.source_mut(source) {
            input.segments = segments;
            if let Some((number, sequence)) = tagging {
                input.stripe = Some((number, sequence + 1));
            }
        }
        let seeded = frame.partial;
        let frame = self
            .frames
            .insert_frame(frame)
            .ok_or_else(|| io::Error::other("transmit frame capacity exhausted"))?;
        self.sessions[session].tx_retained += 1;
        if self.sender_enabled() {
            // Input counted the super-frame as its segments; an offload run is shorter.
            let counted = match (run.is_some(), before, segments) {
                (true, Some(before), Some(after)) => before
                    .remaining_bytes(input_length)
                    .zip(after.remaining_bytes(input_length))
                    .and_then(|(before, after)| before.checked_sub(after))
                    .ok_or(io::ErrorKind::InvalidData)?,
                _ => length,
            };
            self.sessions[session].unexpanded_bytes[lane] = self.sessions[session].unexpanded_bytes
                [lane]
                .checked_sub(counted)
                .ok_or(io::ErrorKind::InvalidData)?;
            let saved = counted
                .checked_sub(length)
                .ok_or(io::ErrorKind::InvalidData)?;
            self.release_unsent(session, lane, saved)?;
            // Sends and abandons remove the whole frame, tag included.
            if tag_len != 0 {
                let index = self.sender_index(session, lane)?;
                self.add_unsent(index, tag_len)?;
            }
            self.recovery.bind(
                frame,
                self.frames.frame(frame).ok_or(io::ErrorKind::InvalidData)?,
            )?;
        }
        let local = &mut self.sessions[session];
        local.batches[lane]
            .as_mut()
            .ok_or_else(|| io::Error::other("missing transmit batch"))?
            .pending
            .push_back(&mut self.frames, frame)?;
        if local.tx_ready & (1_u64 << lane) == 0 {
            local.tx_ready |= 1_u64 << lane;
            self.ready.push_back((session, lane));
        }
        if let Some(cursor) = segments {
            for totals in [&mut self.counters, &mut self.sessions[session].totals] {
                if run.is_some() {
                    totals.tx_offload_frames = totals.tx_offload_frames.wrapping_add(1);
                } else if seeded {
                    totals.tap_gso_frames = totals.tap_gso_frames.wrapping_add(1);
                    totals.tx_partial_frames = totals.tx_partial_frames.wrapping_add(1);
                } else {
                    totals.tap_gso_frames = totals.tap_gso_frames.wrapping_add(1);
                    totals.tap_checksums = totals.tap_checksums.wrapping_add(1);
                }
            }
            if cursor.done(input_length) {
                self.close_source(source);
            }
        } else {
            self.close_source(source);
        }
        Ok(Some(length))
    }

    /// Expands consecutive segments of one TAP super-frame into ordinary
    /// frames as materialize does, but looks up the source and lane, pushes
    /// the ready lane and counts once per run. Ordinary frames free no
    /// unsent bytes, so that accounting is skipped. Returns None, having
    /// changed nothing, where materialize must decide instead: another kind
    /// of input, a lane that may send offload frames, or a first frame that
    /// cannot start.
    fn materialize_segments(
        &mut self,
        source: usize,
        frame_budget: usize,
        byte_budget: usize,
    ) -> io::Result<Option<(usize, usize)>> {
        let input = self
            .frames
            .source(source)
            .ok_or_else(|| io::Error::other("missing transmit input"))?;
        let (session, lane, deadline, input_length, stripe) = (
            input.session,
            input.lane,
            input.deadline,
            input.length,
            input.stripe,
        );
        let Some(tx) = self.sessions[session].tx[lane].as_ref() else {
            return Ok(None);
        };
        let mut tagging = stripe.filter(|_| tx.striped_flows());
        let tag_len = if tagging.is_some() {
            wire::STRIPE_TAG_LEN
        } else {
            0
        };
        let Some(mut cursor) = input
            .segments
            .filter(|s| s.header_len() + tag_len <= frames::HEADER_BYTES)
        else {
            return Ok(None);
        };
        if tx.offload_frames() && tagging.is_none() {
            return Ok(None);
        }
        let partial = tx.partial_checksums();
        let enabled = self.sender_enabled();
        let (mut count, mut bytes) = (0, 0);
        while count < frame_budget
            && bytes < byte_budget
            && !cursor.done(input_length)
            && self.can_materialize(source)
        {
            let length = cursor.next_len(input_length);
            let Some(Ok(id)) = self.sessions[session].tx[lane].as_mut().map(|tx| {
                if tagging.is_some() {
                    tx.start_striped_frame(length + tag_len)
                } else {
                    tx.start_frame(length)
                }
            }) else {
                if count == 0 {
                    return Ok(None);
                }
                break;
            };
            let mut frame = frames::Frame {
                id,
                deadline,
                source,
                range: 0..0,
                offset: 0,
                lane,
                header_len: tag_len + cursor.header_len(),
                header: [0; frames::HEADER_BYTES],
                offload: false,
                partial,
                striped: tagging.is_some(),
            };
            if let Some((number, sequence)) = tagging {
                frame.header[..tag_len]
                    .copy_from_slice(&((u64::from(number) << 48) | sequence).to_be_bytes());
                tagging = Some((number, sequence + 1));
            }
            let input = self
                .frames
                .source(source)
                .ok_or_else(|| io::Error::other("missing transmit input"))?;
            let input_bytes = input
                .bytes
                .get(..input_length)
                .ok_or(io::ErrorKind::InvalidData)?;
            let output = &mut frame.header[tag_len..];
            frame.range = if partial {
                cursor.write_seed_header(input_bytes, output)
            } else {
                cursor.write_header(input_bytes, output)
            }
            .ok_or_else(|| io::Error::other("invalid transmit header"))?;
            if let Some(input) = self.frames.source_mut(source) {
                input.segments = Some(cursor);
                if tagging.is_some() {
                    input.stripe = tagging;
                }
            }
            let index = self
                .frames
                .insert_frame(frame)
                .ok_or_else(|| io::Error::other("transmit frame capacity exhausted"))?;
            self.sessions[session].tx_retained += 1;
            if enabled {
                let unexpanded = &mut self.sessions[session].unexpanded_bytes[lane];
                *unexpanded = unexpanded
                    .checked_sub(length)
                    .ok_or(io::ErrorKind::InvalidData)?;
                // Sends and abandons remove the whole frame, tag included.
                if tag_len != 0 {
                    let index = self.sender_index(session, lane)?;
                    self.add_unsent(index, tag_len)?;
                }
                self.recovery.bind(
                    index,
                    self.frames.frame(index).ok_or(io::ErrorKind::InvalidData)?,
                )?;
            }
            self.sessions[session].batches[lane]
                .as_mut()
                .ok_or_else(|| io::Error::other("missing transmit batch"))?
                .pending
                .push_back(&mut self.frames, index)?;
            count += 1;
            bytes += length;
        }
        if count != 0 {
            let local = &mut self.sessions[session];
            if local.tx_ready & (1_u64 << lane) == 0 {
                local.tx_ready |= 1_u64 << lane;
                self.ready.push_back((session, lane));
            }
            let frames = count as u64;
            for totals in [&mut self.counters, &mut self.sessions[session].totals] {
                totals.tap_gso_frames = totals.tap_gso_frames.wrapping_add(frames);
                let checksums = if partial {
                    &mut totals.tx_partial_frames
                } else {
                    &mut totals.tap_checksums
                };
                *checksums = checksums.wrapping_add(frames);
            }
            if cursor.done(input_length) {
                self.close_source(source);
            }
        }
        Ok(Some((count, bytes)))
    }

    fn drain_tap_inputs(&mut self, now: Duration) -> io::Result<bool> {
        let mut frames = 0;
        let mut bytes = 0;
        let count = self.sessions.len();
        if count == 0 {
            return Ok(false);
        }
        let start = self.tap_start;
        self.tap_start = (start + 1) % count;
        for index in 0..count {
            let session = (start + index) % count;
            let mut blocked = 0_u64;
            for _ in 0..self.sessions[session].tap_inputs.len() {
                let source = self.sessions[session]
                    .tap_inputs
                    .pop_front()
                    .ok_or(io::ErrorKind::InvalidData)?;
                let input = self
                    .frames
                    .source(source)
                    .ok_or_else(|| io::Error::other("missing transmit input"))?;
                let (tag, lane, deadline, remaining) = (
                    input.tag,
                    input.lane,
                    input.deadline,
                    input.segments.map_or(1, |s| s.remaining(input.length)) as u64,
                );
                let bit = 1_u64 << lane;
                if frames == BATCH_SIZE || bytes >= 64 * 1024 {
                    self.sessions[session].tap_inputs.push_back(source);
                    continue;
                }
                if !self.matches(session, tag)
                    || self.expired_at(session, lane, deadline, remaining, now)
                {
                    self.discard_input(source)?;
                    frames += 1;
                    continue;
                }
                if blocked & bit != 0 {
                    self.sessions[session].tap_inputs.push_back(source);
                    continue;
                }
                while frames < BATCH_SIZE && bytes < 64 * 1024 {
                    if let Some((count, length)) =
                        self.materialize_segments(source, BATCH_SIZE - frames, 64 * 1024 - bytes)?
                    {
                        frames += count;
                        bytes += length;
                        if count == 0 || !self.frames.producing(source) {
                            break;
                        }
                        continue;
                    }
                    let Some(length) = self.materialize(source)? else {
                        break;
                    };
                    frames += 1;
                    bytes += length;
                    if !self.frames.producing(source) {
                        break;
                    }
                }
                if self.frames.producing(source) {
                    // Finish the pass so later sources in this lane cannot overtake it.
                    self.sessions[session].tap_inputs.push_back(source);
                    blocked |= bit;
                }
            }
        }
        Ok((0..count).any(|session| self.tap_can_expand(session)))
    }

    fn record_tx_expiry(&mut self, session: usize, lane: usize, count: u64, kind: TxExpiry) {
        let local = &mut self.sessions[session];
        for totals in [
            &mut self.counters,
            &mut local.totals,
            &mut local.tx_totals[lane],
        ] {
            totals.expired_frames = totals.expired_frames.wrapping_add(count);
            let classified = match kind {
                TxExpiry::Input => &mut totals.tx_expired_input_frames,
                TxExpiry::Unsent => &mut totals.tx_expired_unsent_frames,
                TxExpiry::Partial => &mut totals.tx_expired_partial_frames,
                TxExpiry::Sent => &mut totals.tx_expired_sent_frames,
            };
            *classified = classified.wrapping_add(count);
        }
        local.tx_dirty |= 1_u64 << lane;
    }

    fn expired_at(
        &mut self,
        session: usize,
        lane: usize,
        deadline: Duration,
        count: u64,
        now: Duration,
    ) -> bool {
        if now < deadline {
            return false;
        }
        trace_event!(
            self.id,
            EXPIRE,
            0,
            [count, deadline.as_nanos(), session << 16 | (lane + 1)]
        );
        self.record_tx_expiry(session, lane, count, TxExpiry::Input);
        true
    }

    fn expired(&mut self, buffer: &Buffer, now: Duration) -> bool {
        self.expired_at(
            buffer.session,
            buffer.lane,
            buffer.deadline,
            buffer.segments.map_or(1, |s| s.remaining(buffer.length)) as u64,
            now,
        )
    }

    fn frame_expired(&mut self, index: usize, now: Duration) -> bool {
        let Some(frame) = self.frames.frame(index) else {
            return true;
        };
        let Some(source) = self.frames.source(frame.source) else {
            return true;
        };
        if now < frame.deadline {
            return false;
        }
        let submitted = self
            .frames
            .recovery(index)
            .map_or(frame.offset, |state| state.sent());
        let kind = if submitted == 0 {
            TxExpiry::Unsent
        } else if submitted < frame.length() {
            TxExpiry::Partial
        } else {
            TxExpiry::Sent
        };
        // Bytes may sit incomplete at the receiver until its own, later,
        // deadline: announce the abandonment so it frees their slots now.
        let unacknowledged = self
            .frames
            .recovery(index)
            .is_some_and(|state| state.remaining() != 0);
        if self.sender_enabled()
            && submitted != 0
            && unacknowledged
            && self.sender.abandons.len() < sender::ABANDONS
            && let Some(installed) = self.sessions[source.session].installed
        {
            self.sender.abandons.push(sender::Abandon {
                session: source.session,
                lane: frame.lane,
                generation: installed.generation,
                frame_id: frame.id,
            });
        }
        trace_event!(
            self.id,
            EXPIRE,
            match kind {
                TxExpiry::Input => 0,
                TxExpiry::Unsent => 1,
                TxExpiry::Partial => 2,
                TxExpiry::Sent => 3,
            },
            [
                1,
                frame.deadline.as_nanos(),
                source.session << 16 | (frame.lane + 1)
            ]
        );
        self.record_tx_expiry(source.session, frame.lane, 1, kind);
        true
    }

    fn release_frame_storage(&mut self, index: usize) {
        let owner = self
            .frames
            .frame(index)
            .and_then(|f| self.frames.source(f.source).map(|b| (b.session, f.source)));
        if let Some((session, _)) = owner {
            self.sessions[session].tx_retained -= 1;
        }
        if let Some(buffer) = self.frames.release(index) {
            self.release(buffer);
        }
        if let Some((session, source)) = owner
            && self.sessions[session].slab == Some(source)
            && self.frames.unused(source)
        {
            self.close_slab(session);
        }
    }

    fn discard_batch(&mut self, session: usize, lane: usize, batch: &mut TxBatch) {
        let index = self.sender_index(session, lane).ok();
        batch.discard(index.map(|index| &mut self.sender.lanes[index].history));
    }

    fn clear_batch(&mut self, session: usize, lane: usize, batch: &mut TxBatch) -> io::Result<()> {
        for frame in &mut batch.frames[..batch.len] {
            if let Some(buffer) = frame.take() {
                self.release_frame(buffer)?;
            }
        }
        self.discard_batch(session, lane, batch);
        Ok(())
    }

    fn expire_frames(&mut self, now: Duration) -> io::Result<bool> {
        for _ in 0..BATCH_SIZE {
            let Some(index) = self.frames.pop_expired(now)? else {
                break;
            };
            if self.sender_enabled() && self.recovery.place(index)? == Place::Cleanup {
                continue;
            }
            let (session, lane) = self
                .frames
                .frame(index)
                .and_then(|frame| {
                    self.frames
                        .source(frame.source)
                        .map(|source| (source.session, frame.lane))
                })
                .ok_or_else(|| io::Error::other("missing expiring transmit frame"))?;
            if !self.frame_expired(index, now) {
                return Err(io::Error::other("early transmit expiry"));
            }
            // A frame that ran out of time on an open lane says the lanes in
            // use do not carry the session, as on a lossy path, where one
            // lane's repairs would have to do for all of them.
            self.press_lane(session, lane);
            let mut batch = self
                .sessions
                .get_mut(session)
                .and_then(|session| session.batches.get_mut(lane))
                .and_then(Option::take)
                .ok_or_else(|| io::Error::other("missing expiring transmit batch"))?;
            let queue = if self.sender_enabled() && self.recovery.place(index)? == Place::Repair {
                &mut batch.repairs
            } else {
                &mut batch.pending
            };
            let queued = if self.sender_enabled()
                && matches!(
                    self.recovery.place(index)?,
                    Place::Retained | Place::Cleanup
                ) {
                false
            } else {
                self.frames.unqueue(queue, index)?
            };
            if !queued {
                if let Some(slot) = batch.frames[..batch.len]
                    .iter_mut()
                    .find(|slot| **slot == Some(index))
                {
                    *slot = None;
                    self.discard_batch(session, lane, &mut batch);
                } else if !self.sender_enabled()
                    || !matches!(
                        self.recovery.place(index)?,
                        Place::Retained | Place::Cleanup
                    )
                {
                    return Err(io::Error::other("unowned expiring transmit frame"));
                }
            }
            self.sessions[session].batches[lane] = Some(batch);
            self.release_frame(index)?;
        }
        Ok(self
            .frames
            .deadline()
            .is_some_and(|deadline| deadline <= now))
    }

    fn flush_frames(&mut self, now: Duration) -> io::Result<bool> {
        let more = self.expire_frames(now)? | self.cleanup_frames()?;
        self.release_holds(now);
        let mut visited = 0;
        for _ in 0..self.ready.len().min(BATCH_SIZE) {
            let Some((session, lane)) = self.ready.pop_front() else {
                break;
            };
            let mut batch = self.sessions[session].batches[lane]
                .take()
                .ok_or_else(|| io::Error::other("missing transmit batch"))?;
            if self.hold_lane(session, lane, &mut batch, now) {
                let local = &mut self.sessions[session];
                local.batches[lane] = Some(batch);
                local.tx_ready &= !(1_u64 << lane);
                if local.tx_held & (1_u64 << lane) == 0 {
                    local.tx_held |= 1_u64 << lane;
                    self.held.push((session, lane));
                }
                continue;
            }
            let refill = self.sender_enabled() && self.sender.job.is_none();
            if refill && !batch.plan.is_empty() {
                batch.compact().map_err(io::Error::other)?;
            }
            if batch.len == 0 {
                batch.repair = !batch.repairs.is_empty()
                    && (batch.pending.is_empty()
                        || batch.repair_next
                        || !self.recovery.fresh_capacity());
                batch.repair_next = !batch.repair;
            }

            // Stop refill so a waiting opposite class reaches the empty-batch switch.
            let fill = batch.len == 0
                || if batch.repair {
                    batch.pending.is_empty()
                } else {
                    batch.repairs.is_empty()
                };
            while fill && visited < BATCH_SIZE {
                let queue = if batch.repair {
                    &mut batch.repairs
                } else {
                    &mut batch.pending
                };
                let Some(index) = queue.front() else {
                    break;
                };
                let tag = self
                    .frames
                    .frame(index)
                    .and_then(|frame| self.frames.source(frame.source))
                    .ok_or_else(|| io::Error::other("missing transmit source"))?
                    .tag;
                if !self.matches(session, tag) {
                    queue.pop_front(&mut self.frames)?;
                    self.release_frame(index)?;
                    visited += 1;
                    continue;
                }
                if (!batch.plan.is_empty() && !refill)
                    || batch.len == pack::BATCH_CAPACITY
                    || self
                        .frames
                        .frame(index)
                        .is_none_or(|frame| frame.deadline <= now)
                {
                    if batch.len == 0 {
                        trace_hold!(self.id, HOLD_FRONT_EXPIRED, [session << 16 | (lane + 1)]);
                    } else if !batch.plan.is_empty() && !refill {
                        trace_hold!(
                            self.id,
                            HOLD_RETAINED,
                            [session << 16 | (lane + 1), batch.len, batch.plan.len()]
                        );
                    }
                    break;
                }
                let selected = if batch.repair {
                    self.frames
                        .recovery(index)
                        .and_then(|state| state.next_repair(crate::MAX_FRAME_LEN))
                        .map(|(range, attempt)| Selection {
                            start: range.start as u16,
                            end: range.end as u16,
                            attempt,
                        })
                } else {
                    Some(Selection::default())
                };
                queue.pop_front(&mut self.frames)?;
                if let Some(selected) = selected {
                    batch.frames[batch.len] = Some(index);
                    batch.selection[batch.len] = selected;
                    batch.len += 1;
                    if self.sender_enabled() {
                        self.recovery.set(index, Place::Batch)?;
                    }
                } else {
                    self.recovery.set(index, Place::Retained)?;
                    self.sessions[session].batches[lane] = Some(batch);
                    self.queue_recovery(index)?;
                    batch = self.sessions[session].batches[lane]
                        .take()
                        .ok_or(io::ErrorKind::InvalidData)?;
                }
                visited += 1;
            }
            let result = if batch.len == 0 {
                Ok(())
            } else {
                self.flush_batch(session, lane, &mut batch, now)
            };
            if batch.len != 0 || !batch.pending.is_empty() || !batch.repairs.is_empty() {
                self.ready.push_back((session, lane));
            } else {
                self.sessions[session].tx_ready &= !(1_u64 << lane);
            }
            self.sessions[session].batches[lane] = Some(batch);
            result?;
            if visited == BATCH_SIZE {
                break;
            }
        }
        Ok(more)
    }

    /// True keeps an idle lane with under two datagrams of fresh frames waiting,
    /// for at most daemon.tx_hold_us, so later frames can share its datagrams.
    fn hold_lane(&self, session: usize, lane: usize, batch: &mut TxBatch, now: Duration) -> bool {
        let limit = self
            .shared
            .config
            .peer_for_session(session)
            .and_then(|peer| self.transmit.get(peer))
            .and_then(|peer| peer.paths.get(self.sessions[session].path))
            .and_then(|path| path.lanes.get(lane))
            .map_or(0, |tx| tx.mtu.payload_limit());
        let idle = !self.hold.is_zero()
            && limit != 0
            && batch.len == 0
            && batch.plan.is_empty()
            && batch.repairs.is_empty()
            && !batch.pending.is_empty()
            && self
                .sender
                .job
                .is_none_or(|job| job.session != session || job.lane != lane);
        if !idle || self.frames.queued_bytes(&batch.pending, 2 * limit) >= 2 * limit {
            batch.hold_since = None;
            return false;
        }
        let since = *batch.hold_since.get_or_insert(now);
        if now >= since.saturating_add(self.hold) {
            batch.hold_since = None;
            return false;
        }
        true
    }

    /// Returns lanes whose hold has run out to the ready queue.
    fn release_holds(&mut self, now: Duration) {
        let mut index = 0;
        while let Some(&(session, lane)) = self.held.get(index) {
            let due = self.sessions[session].batches[lane]
                .as_ref()
                .and_then(|batch| batch.hold_since)
                .is_none_or(|since| now >= since.saturating_add(self.hold));
            if due {
                self.held.swap_remove(index);
                self.sessions[session].tx_held &= !(1_u64 << lane);
                self.ready_lane(session, lane);
            } else {
                index += 1;
            }
        }
    }

    /// Earliest end of a lane's hold.
    fn hold_deadline(&self) -> Option<Duration> {
        self.held
            .iter()
            .filter_map(|&(session, lane)| {
                self.sessions[session].batches[lane]
                    .as_ref()?
                    .hold_since
                    .map(|since| since.saturating_add(self.hold))
            })
            .min()
    }

    fn flush_batch(
        &mut self,
        session: usize,
        lane: usize,
        batch: &mut TxBatch,
        now: Duration,
    ) -> io::Result<()> {
        let tag = batch.frames[..batch.len]
            .iter()
            .flatten()
            .next()
            .and_then(|&id| self.frames.frame(id))
            .and_then(|frame| self.frames.source(frame.source))
            .ok_or_else(|| io::Error::other("missing transmit batch source"))?
            .tag;
        if !self.matches(session, tag) {
            self.clear_batch(session, lane, batch)?;
            return Ok(());
        }
        // Cleanup belongs to the bounded expiry pass; never submit a stale plan.
        let deadline =
            batch.frames[..batch.len]
                .iter()
                .flatten()
                .try_fold(Duration::MAX, |due, &index| {
                    self.frames
                        .frame(index)
                        .map(|frame| due.min(frame.deadline))
                });
        let Some(deadline) = deadline.filter(|&due| due > now) else {
            trace_hold!(
                self.id,
                HOLD_BATCH_EXPIRED,
                [session << 16 | (lane + 1), batch.len, batch.plan.len()]
            );
            return Ok(());
        };
        let mut clock = self.io_clock(now);
        let mut expired = false;
        if batch.len == 0 {
            return Ok(());
        }
        let peer = self
            .shared
            .config
            .peer_for_session(session)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let path = self.sessions[session].path;
        let tx = &self.transmit[peer].paths[path].lanes[lane];
        let limit = tx.mtu.payload_limit();
        if tx.socket.is_none() {
            self.clear_batch(session, lane, batch)?;
            return Ok(());
        }
        if tx.blocked {
            trace_hold!(
                self.id,
                HOLD_SOCKET_BLOCKED,
                [session << 16 | (lane + 1), batch.len]
            );
            return Ok(());
        }
        if limit == 0 {
            trace_hold!(
                self.id,
                HOLD_NO_MTU,
                [session << 16 | (lane + 1), batch.len]
            );
            return Ok(());
        }
        if self.sender_enabled()
            && self.sender.job.is_some()
            && !(self.sender.permitted
                && self
                    .sender
                    .job
                    .is_some_and(|job| job.session == session && job.lane == lane))
        {
            return Ok(());
        }
        if self.sender_enabled() && !self.sender.permitted {
            let index = self.sender_index(session, lane)?;
            let history = &self.sender.lanes[index].history;
            if (0..batch.plan.len()).any(|ordinal| {
                batch.plan.packet(ordinal).is_some_and(|packet| {
                    packet.number <= history.highest_allocated()
                        && !history.is_reserved(packet.number)
                })
            }) {
                self.discard_batch(session, lane, batch);
            }
        }
        if (batch.plan.is_empty() || (self.sender_enabled() && !self.sender.permitted))
            && batch
                .prepare(
                    self.sessions[session].tx[lane]
                        .as_mut()
                        .ok_or(io::ErrorKind::InvalidData)?,
                    &self.frames,
                    limit,
                )
                .is_err()
        {
            trace_hold!(
                self.id,
                HOLD_PREPARE,
                [session << 16 | (lane + 1), batch.len]
            );
            self.clear_batch(session, lane, batch)?;
            return Ok(());
        }
        let claimed = self.sender_enabled();
        if claimed
            && (!self.sender.permitted
                || self
                    .sender
                    .job
                    .is_none_or(|job| job.session != session || job.lane != lane))
        {
            let keep = self.request_batch(session, lane, batch, deadline, limit)?;
            if self.sender.job.is_none() {
                if !keep {
                    self.discard_batch(session, lane, batch);
                }
                return Ok(());
            }
            // Claim immediately before the syscall; a refused plan waits for its retry.
            match self.claim_sender(now)? {
                sender::Claimed::Ready => {
                    // A retained plan overtaken by a later send is renumbered by the
                    // permit path before submission, never sent with stale numbers.
                    let first = self.sender.job.map_or(0, |job| job.first);
                    let index = self.sender_index(session, lane)?;
                    if first <= self.sender.lanes[index].history.highest_sent() {
                        return Ok(());
                    }
                }
                sender::Claimed::Waiting => return Ok(()),
                sender::Claimed::Abandoned => {
                    self.discard_batch(session, lane, batch);
                    return Ok(());
                }
            }
        }
        let count = if claimed {
            self.sender.flight.packets().len()
        } else {
            batch.plan.len()
        };
        if claimed && !self.reserve_pieces(batch, count)? {
            self.finish_sender_send(0, None, true)?;
            self.yield_batch(session, lane, batch)?;
            return Ok(());
        }
        let result = {
            let frames = std::array::from_fn::<_, { pack::BATCH_CAPACITY }, _>(|index| {
                batch.frames[index]
                    .and_then(|id| self.frames.input(id))
                    .unwrap_or(pack::FrameInput {
                        id: 0,
                        header: &[],
                        bytes: &[],
                        offset: 0,
                        end: 0,
                        offload: false,
                        partial: false,
                        striped: false,
                    })
            });
            let mut slices = [&[][..]; pack::BATCH_SLICES];
            let mut starts = [0; BATCH_SIZE + 1];

            for index in 0..count {
                let length = batch
                    .plan
                    .slices(index, &frames, &mut slices[starts[index]..])
                    .map_err(|_| io::Error::other("invalid transmit frame spans"))?
                    .len();
                starts[index + 1] = starts[index] + length;
            }
            let packets: [SendDatagram<'_>; BATCH_SIZE] =
                std::array::from_fn(|index| SendDatagram {
                    parts: if index < count {
                        &slices[starts[index]..starts[index + 1]]
                    } else {
                        &[]
                    },
                });
            self.transmit[peer].paths[path].lanes[lane]
                .socket
                .as_ref()
                .ok_or(io::ErrorKind::InvalidData)?
                .send_batch_checked(&packets[..count], limit, || {
                    let at = clock()?;
                    if at >= deadline {
                        expired = true;
                        return Err(io::ErrorKind::WouldBlock.into());
                    }
                    Ok(at)
                })
        };
        if claimed {
            let submitted = result.as_ref().ok().copied();
            self.finish_sender_send(
                submitted.map_or(0, |(count, _)| count),
                submitted.and_then(|(count, at)| (count != 0).then_some(at)),
                !expired
                    && result
                        .as_ref()
                        .is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock),
            )?;
        }
        if expired {
            if claimed {
                self.rejected_sender_grant(session, lane, true);
                self.discard_batch(session, lane, batch);
            }
            return Ok(());
        }
        match result {
            Ok((sent, _)) => {
                self.submitted_batch(session, lane, batch, sent, claimed && sent == count)?
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                let tx = &mut self.transmit[peer].paths[path].lanes[lane];
                let token = TX_TOKEN | ((peer as u64) << 7) | ((path as u64) << 6) | lane as u64;
                self.reactor.modify(
                    tx.socket
                        .as_ref()
                        .ok_or(io::ErrorKind::InvalidData)?
                        .as_fd(),
                    token,
                    libc::EPOLLOUT as u32,
                )?;
                tx.blocked = true;
                self.discard_batch(session, lane, batch);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                self.discard_batch(session, lane, batch)
            }
            Err(error) if error.raw_os_error() == Some(libc::EMSGSIZE) => {
                let attempted = (0..batch.plan.len())
                    .filter_map(|index| batch.plan.packet(index))
                    .map(|packet| packet.length)
                    .max()
                    .ok_or(io::ErrorKind::InvalidData)?;
                self.mtu_send_error(peer, path, lane, attempted, now)?;
                self.discard_batch(session, lane, batch);
            }
            Err(_) => {
                self.counters.socket_errors = self.counters.socket_errors.wrapping_add(1);
                let local = &mut self.sessions[session];
                local.totals.socket_errors = local.totals.socket_errors.wrapping_add(1);
                local.tx_totals[lane].socket_errors =
                    local.tx_totals[lane].socket_errors.wrapping_add(1);
                local.tx_dirty |= 1_u64 << lane;
                self.clear_batch(session, lane, batch)?;
            }
        }
        Ok(())
    }

    fn submitted_batch(
        &mut self,
        session: usize,
        lane: usize,
        batch: &mut TxBatch,
        sent: usize,
        retain_suffix: bool,
    ) -> io::Result<()> {
        let mut bytes = 0;
        let mut fresh = 0;
        let mut repairs = 0;
        for packet in 0..sent {
            let length = batch
                .plan
                .packet(packet)
                .ok_or(io::ErrorKind::InvalidData)?
                .length;
            bytes += (length + 48) as u64;
            for (slot, range) in batch
                .plan
                .pieces(packet)
                .ok_or(io::ErrorKind::InvalidData)?
            {
                if batch.repair {
                    repairs += 1;
                    batch.selection[slot].start = range.end as u16;
                } else if let Some(frame) =
                    batch.frames[slot].and_then(|id| self.frames.frame_mut(id))
                {
                    fresh += range.len();
                    frame.offset = range.end;
                }
            }
        }
        self.release_unsent(session, lane, fresh)?;
        self.counters.tx_outer_bytes = self.counters.tx_outer_bytes.wrapping_add(bytes);
        self.counters.repairs = self.counters.repairs.wrapping_add(repairs);
        let local = &mut self.sessions[session];
        local.totals.repairs = local.totals.repairs.wrapping_add(repairs);
        local.tx_totals[lane].repairs = local.tx_totals[lane].repairs.wrapping_add(repairs);

        local.totals.tx_outer_bytes = local.totals.tx_outer_bytes.wrapping_add(bytes);
        local.tx_totals[lane].tx_outer_bytes =
            local.tx_totals[lane].tx_outer_bytes.wrapping_add(bytes);
        local.tx_dirty |= 1_u64 << lane;
        for slot in 0..batch.len {
            let complete = if batch.repair {
                batch.selection[slot].start == batch.selection[slot].end
            } else {
                batch.frames[slot]
                    .and_then(|id| self.frames.frame(id))
                    .is_some_and(|frame| frame.offset == frame.length())
            };
            if complete && let Some(index) = batch.frames[slot].take() {
                if self.sender_enabled() {
                    self.recovery.set(index, Place::Retained)?;
                    self.queue_recovery_in(batch, index)?;
                } else {
                    self.release_frame(index)?;
                }
            }
        }
        if retain_suffix {
            batch.plan.consume(sent).map_err(io::Error::other)?;
        }
        if !retain_suffix || batch.plan.is_empty() {
            self.discard_batch(session, lane, batch);
        }
        Ok(())
    }

    fn return_lane(&mut self, session: usize, mut lane: Box<reassembly::Lane>) -> io::Result<()> {
        lane.retire();
        if self.id == 0 {
            self.sessions[session].free.push(lane);
        } else if let Err(Event::LaneFree { session, lane }) =
            self.push(0, Event::LaneFree { session, lane })
        {
            let local = &mut self.sessions[session];
            let slot = local.put_rx(lane)?;
            local.returning |= 1_u64 << slot;
        }
        Ok(())
    }

    fn flush_taps(&mut self, now: Duration) -> io::Result<()> {
        for session in 0..self.sessions.len() {
            let readable = self.tap_capacity(session) != 0;
            let mut writable = false;
            // Only slots that hold a lane; one returned below drops out of the
            // session's mask, not out of this copy, which has passed it by then.
            let mut occupied = self.sessions[session].rx_occupied;
            while occupied != 0 {
                let slot = occupied.trailing_zeros() as usize;
                occupied &= occupied - 1;
                let local = &mut self.sessions[session];
                let Some(lane) = &mut local.rx[slot] else {
                    continue;
                };
                if local.connection.is_none()
                    || local.returning & (1_u64 << slot) != 0
                    || self.shared.owners[session][usize::from(lane.id())].load(Ordering::Acquire)
                        == 255
                {
                    let Some(lane) = local.take_rx(slot) else {
                        continue;
                    };
                    local.rx_index[usize::from(lane.id())] = 0;
                    local.returning &= !(1_u64 << slot);
                    local.ack_inflight &= !(1_u64 << slot);
                    local.rx_totals[slot] = Snapshot::default();
                    local.rx_dirty &= !(1_u64 << slot);
                    let index = (session * self.shared.workers() + self.id) * LANES + slot;
                    self.shared.receive_counters[index].replace(0, 0, &Snapshot::default());
                    self.return_lane(session, lane)?;
                    continue;
                }
                lane.expire(now);
                if lane.ready_count() != 0 {
                    // Ordinary frames go to the TAP, striped ones toward their writer.
                    loop {
                        writable |= self.flush_rx(session, slot, now);
                        if !self.forward_striped(session, slot, now) {
                            break;
                        }
                    }
                }
                self.refresh_rx_counters(session, slot);
            }
            if self.sessions[session].stripes.is_some() {
                self.flush_stripes(session, now);
                writable |= self.run_writer(session, None, now);
            }
            let local = &mut self.sessions[session];
            // An empty slot's totals are zero: they start so, and returning a
            // lane resets them.
            let (mut frames, mut bytes) = (0_u64, 0_u64);
            let mut occupied = local.rx_occupied;
            while occupied != 0 {
                let totals = &local.rx_totals[occupied.trailing_zeros() as usize];
                occupied &= occupied - 1;
                frames = frames.wrapping_add(totals.reassembly_frames);
                bytes = bytes.wrapping_add(totals.reassembly_bytes);
            }
            local.totals.reassembly_frames = frames;
            local.totals.reassembly_bytes = bytes;
            if !writable {
                local.tap_blocked = false;
            }
            if local.tap_registered
                && (local.tap_writable != writable || local.tap_readable != readable)
                && let Some(tap) = &local.tap
            {
                self.reactor.modify(
                    tap.as_fd(),
                    TAP_TOKEN | session as u64,
                    (if readable { libc::EPOLLIN } else { 0 }
                        | if writable { libc::EPOLLOUT } else { 0 }) as u32,
                )?;
                local.tap_writable = writable;
                local.tap_readable = readable;
            }
        }
        Ok(())
    }

    fn flush_rx(&mut self, session: usize, slot: usize, now: Duration) -> bool {
        let local = &mut self.sessions[session];
        if local.tap_blocked {
            return true;
        }
        let Some(lane) = local.rx[slot].as_mut() else {
            return false;
        };
        let mut writable = false;
        if let Some(tap) = &mut local.tap {
            let mut budget = BATCH_SIZE;
            while budget != 0 {
                let (uso, tso) = tap.write_offloads();
                let offload = if lane.accepts_offload_frames() {
                    lane.front(now).filter(|frame| frame.offload)
                } else {
                    None
                };
                let (mask, tcp, result) = if let Some(frame) = offload {
                    (1, false, tap.write_offload(frame.bytes))
                } else {
                    let partial = lane.ready_partial(now);
                    tap.write_batch_partial(lane.ready_frames(now).take(budget), partial)
                };
                if mask == 0 {
                    break;
                }
                let attempted = mask.count_ones() as usize;
                debug_assert!(attempted <= budget);
                let offloads = tap.write_offloads();
                let uso_fallback = u64::from(uso && !offloads.0);
                let tso_fallback = u64::from(tso && !offloads.1);
                for totals in [
                    &mut self.counters,
                    &mut local.totals,
                    &mut local.rx_totals[slot],
                ] {
                    totals.tap_write_calls = totals
                        .tap_write_calls
                        .wrapping_add(1 + uso_fallback + tso_fallback);
                    totals.tap_uso_fallbacks = totals.tap_uso_fallbacks.wrapping_add(uso_fallback);
                    totals.tap_tso_fallbacks = totals.tap_tso_fallbacks.wrapping_add(tso_fallback);
                    if attempted > 1 && result.is_ok() && tcp {
                        totals.tap_tso_batches = totals.tap_tso_batches.wrapping_add(1);
                        totals.tap_tso_frames =
                            totals.tap_tso_frames.wrapping_add(attempted as u64);
                    } else if attempted > 1 && result.is_ok() {
                        totals.tap_uso_batches = totals.tap_uso_batches.wrapping_add(1);
                        totals.tap_uso_frames =
                            totals.tap_uso_frames.wrapping_add(attempted as u64);
                    }
                }
                local.rx_dirty |= 1_u64 << slot;
                match result {
                    Ok(length) => {
                        self.counters.delivered_frame_bytes = self
                            .counters
                            .delivered_frame_bytes
                            .wrapping_add(length as u64);
                        local.totals.delivered_frame_bytes = local
                            .totals
                            .delivered_frame_bytes
                            .wrapping_add(length as u64);
                        local.rx_totals[slot].delivered_frame_bytes = local.rx_totals[slot]
                            .delivered_frame_bytes
                            .wrapping_add(length as u64);
                        local.rx_dirty |= 1_u64 << slot;
                    }
                    Err(error) if transient(&error) => {
                        local.tap_blocked = true;
                        writable = true;
                        break;
                    }
                    Err(error) => {
                        self.counters.tap_errors =
                            self.counters.tap_errors.wrapping_add(attempted as u64);
                        local.totals.tap_errors =
                            local.totals.tap_errors.wrapping_add(attempted as u64);
                        local.rx_totals[slot].tap_errors = local.rx_totals[slot]
                            .tap_errors
                            .wrapping_add(attempted as u64);
                        let code = error.raw_os_error().unwrap_or(0) as u64;
                        self.counters.tap_error_code = code;
                        local.totals.tap_error_code = code;
                        local.rx_totals[slot].tap_error_code = code;
                        local.rx_dirty |= 1_u64 << slot;
                    }
                }
                lane.finish_ready(mask);
                budget -= attempted;
            }
        }
        writable
    }

    /// Moves the lane's leading striped frames into transfer buffers for
    /// their stripes' writers. True when it moved any. A frame stays in its
    /// slot while no transfer buffer is free or its writer's queue is full.
    fn forward_striped(&mut self, session: usize, slot: usize, now: Duration) -> bool {
        let workers = self.shared.workers();
        let mut moved = false;
        loop {
            let local = &mut self.sessions[session];
            let (Some(lane), Some(stripes)) = (local.rx[slot].as_mut(), local.stripes.as_mut())
            else {
                break;
            };
            if !lane.accepts_striped_flows() {
                break;
            }
            let Some(frame) = lane.front(now).filter(|frame| frame.striped) else {
                break;
            };
            let Some((number, _)) = wire::stripe_tag(frame.bytes) else {
                lane.finish_front();
                for totals in [&mut self.counters, &mut local.totals] {
                    totals.stripe_drops = totals.stripe_drops.wrapping_add(1);
                }
                continue;
            };
            let writer = usize::from(number) % workers;
            let Some(out) = stripes.out.get_mut(writer) else {
                break;
            };
            if out.is_none() {
                let Some(buffer) = self.free.pop() else {
                    break;
                };
                *out = Some((buffer, 0));
            }
            let Some((buffer, used)) = out.as_mut() else {
                break;
            };
            let source = (frame.id >> 48) as u16;
            if stripe::pack(&mut buffer.bytes, used, frame.bytes, frame.partial, source) {
                lane.finish_front();
                for totals in [&mut self.counters, &mut local.totals] {
                    totals.rx_striped_frames = totals.rx_striped_frames.wrapping_add(1);
                }
                moved = true;
                continue;
            }
            // Full: hand it over and continue with a fresh buffer.
            if !self.send_stripes(session, writer, now) {
                break;
            }
        }
        moved
    }

    /// Hands the session's filled transfer buffer for `writer` to it, or
    /// writes it here when this worker is the writer. False when the
    /// writer's queue is full; the buffer then waits for the next turn.
    fn send_stripes(&mut self, session: usize, writer: usize, now: Duration) -> bool {
        let Some(out) = self.sessions[session]
            .stripes
            .as_mut()
            .and_then(|stripes| stripes.out.get_mut(writer))
        else {
            return true;
        };
        let Some((mut buffer, used)) = out.take() else {
            return true;
        };
        buffer.session = session;
        buffer.length = used;
        if writer == self.id {
            self.accept_stripes(buffer, now);
            return true;
        }
        match self.push(writer, Event::Stripe(buffer)) {
            Ok(()) => true,
            Err(Event::Stripe(buffer)) => {
                if let Some(stripes) = self.sessions[session].stripes.as_mut() {
                    stripes.out[writer] = Some((buffer, used));
                }
                false
            }
            Err(_) => false,
        }
    }

    /// Hands every partly filled transfer buffer of the session to its writer.
    fn flush_stripes(&mut self, session: usize, now: Duration) {
        let writers = self.sessions[session]
            .stripes
            .as_ref()
            .map_or(0, |stripes| stripes.out.len());
        for writer in 0..writers {
            let filled = self.sessions[session]
                .stripes
                .as_ref()
                .and_then(|stripes| stripes.out.get(writer))
                .is_some_and(|out| out.as_ref().is_some_and(|(_, used)| *used != 0));
            if filled {
                self.send_stripes(session, writer, now);
            }
        }
    }

    /// Takes a transfer buffer of striped frames into this worker's writer.
    fn accept_stripes(&mut self, buffer: Box<Buffer>, now: Duration) {
        let session = buffer.session;
        let holder = self
            .sessions
            .get(session)
            .and_then(|local| local.stripes.as_ref())
            .and_then(|stripes| stripes.held.iter().position(Option::is_none));
        let Some(holder) = holder else {
            // No writer state or no free holder: its frames are lost.
            let frames = stripe::entries(&buffer.bytes[..buffer.length.min(RECEIVE_BYTES)]).count();
            if let Some(local) = self.sessions.get_mut(session) {
                for totals in [&mut self.counters, &mut local.totals] {
                    totals.stripe_drops = totals.stripe_drops.wrapping_add(frames as u64);
                }
            }
            self.release(buffer);
            return;
        };
        let length = buffer.length.min(RECEIVE_BYTES);
        if let Some(stripes) = self.sessions[session].stripes.as_mut() {
            stripes.held[holder] = Some(buffer);
        }
        self.run_writer(session, Some((holder as u8, length)), now);
    }

    /// Accepts a held transfer buffer into the session's writer, or with
    /// `None` only expires its gaps. Frames the writer releases queue in the
    /// outbox and go to the TAP in batches, as ordinary frames do; emptied
    /// buffers return to their pools once the outbox no longer needs them.
    /// True when frames still wait for a blocked TAP to become writable.
    fn run_writer(&mut self, session: usize, accept: Option<(u8, usize)>, now: Duration) -> bool {
        let mut emptied: [Option<Box<Buffer>>; stripe::HOLDERS] = std::array::from_fn(|_| None);
        let (mut delivered, mut dropped, mut calls) = (0_u64, 0_u64, 0_u64);
        let (before, waiting) = {
            let Session {
                tap,
                stripes,
                tap_blocked,
                ..
            } = &mut self.sessions[session];
            let Some(stripes) = stripes.as_mut() else {
                return false;
            };
            let Stripes {
                held,
                writer,
                due,
                outbox,
                queued,
                released,
                ..
            } = &mut **stripes;
            let before = writer.totals();
            {
                let held: &[Option<Box<Buffer>>; stripe::HOLDERS] = held;
                let mut deliver = |holder: u8, range: Range<usize>, partial: bool| {
                    if outbox.len() < STRIPE_OUTBOX {
                        outbox.push_back((holder, range.start as u32, range.end as u32, partial));
                        queued[usize::from(holder)] += 1;
                    } else {
                        dropped += 1;
                    }
                };
                let mut release = |holder: u8| *released |= 1_u64 << holder;
                if let Some((holder, length)) = accept {
                    let bytes = held[usize::from(holder)]
                        .as_ref()
                        .and_then(|buffer| buffer.bytes.get(..length))
                        .unwrap_or_default();
                    // Held slots mirror the writer's, so this only fails if they diverge.
                    if !writer.accept(holder, bytes, now, &mut deliver, &mut release) {
                        release(holder);
                    }
                }
                *due = writer.expire(now, STRIPE_HOLD, &mut deliver, &mut release);
            }
            while !*tap_blocked && !outbox.is_empty() {
                let Some(tap) = tap.as_mut() else {
                    // No TAP to write to: the frames are lost.
                    dropped += outbox.len() as u64;
                    for (holder, ..) in outbox.drain(..) {
                        queued[usize::from(holder)] -= 1;
                    }
                    break;
                };
                let batch = outbox.len().min(BATCH_SIZE);
                let partial = outbox
                    .iter()
                    .take(batch)
                    .enumerate()
                    .fold(0, |mask, (index, entry)| mask | u64::from(entry.3) << index);
                let frames = outbox.iter().take(batch).map(|&(holder, start, end, _)| {
                    held[usize::from(holder)]
                        .as_ref()
                        .and_then(|buffer| buffer.bytes.get(start as usize..end as usize))
                        .and_then(|frame| frame.get(wire::STRIPE_TAG_LEN..))
                        .unwrap_or_default()
                });
                let (mask, _, result) = tap.write_batch_partial(frames, partial);
                if mask == 0 {
                    break;
                }
                calls += 1;
                match result {
                    Ok(length) => delivered += length as u64,
                    Err(error) if transient(&error) => {
                        *tap_blocked = true;
                        break;
                    }
                    Err(_) => dropped += u64::from(mask.count_ones()),
                }
                // The mask names the batch's frames that this write covered.
                let mut index = 0;
                outbox.retain(|&(holder, ..)| {
                    let written = index < 64 && mask & (1 << index) != 0;
                    index += 1;
                    if written {
                        queued[usize::from(holder)] -= 1;
                    }
                    !written
                });
            }
            let mut count = 0;
            for holder in 0..stripe::HOLDERS {
                if *released & (1_u64 << holder) != 0 && queued[holder] == 0 {
                    *released &= !(1_u64 << holder);
                    emptied[count] = held[holder].take();
                    count += 1;
                }
            }
            (before, !outbox.is_empty())
        };
        for buffer in emptied.into_iter().flatten() {
            self.release(buffer);
        }
        let Some(stripes) = self.sessions[session].stripes.as_ref() else {
            return waiting;
        };
        let after = stripes.writer.totals();
        let local = &mut self.sessions[session];
        for totals in [&mut self.counters, &mut local.totals] {
            totals.delivered_frame_bytes = totals.delivered_frame_bytes.wrapping_add(delivered);
            totals.tap_write_calls = totals.tap_write_calls.wrapping_add(calls);
            totals.stripe_unordered = totals
                .stripe_unordered
                .wrapping_add(after.unordered - before.unordered);
            totals.stripe_drops = totals
                .stripe_drops
                .wrapping_add(after.dropped - before.dropped + dropped);
        }
        waiting
    }

    // DECISION(2026-11-27): padded probes share one pace across workers, held in one atomic time.
    //   Why: the static slots it replaces gave each worker one slot in `workers`, so a worker
    //   probing alone waited that many slots for every probe. Rejected: no pace beyond the
    //   sender's grant (a path whose controller allows gigabits would let every lane of every
    //   session probe at once).
    /// Claims the shared pace: true when this worker may send a padded probe
    /// now, at most 9000 bytes every PROBE_SPACING_MS across all workers.
    fn claim_probe(&self, now: Duration) -> bool {
        let ms = now.as_millis().min(u128::from(u64::MAX)) as u64;
        let next = self.shared.probe_next.load(Ordering::Relaxed);
        // A worker that loses the exchange lost this turn to the winner.
        next <= ms
            && self
                .shared
                .probe_next
                .compare_exchange(
                    next,
                    ms.saturating_add(PROBE_SPACING_MS),
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                )
                .is_ok()
    }

    /// The earliest time a padded probe may be tried again.
    fn probe_time(&self, now: Duration) -> Duration {
        now.max(Duration::from_millis(
            self.shared.probe_next.load(Ordering::Relaxed),
        ))
    }

    fn mtu_timers(&mut self, now: Duration) -> io::Result<bool> {
        if now < self.mtu_due || self.mtu_jobs.is_empty() {
            return Ok(false);
        }
        if self.mtu_cursor == 0 {
            self.mtu_next = Duration::MAX;
        }
        let end = (self.mtu_cursor + BATCH_SIZE).min(self.mtu_jobs.len());
        while self.mtu_cursor < end {
            let (peer, path, lane) =
                self.mtu_jobs[(self.mtu_start + self.mtu_cursor) % self.mtu_jobs.len()];
            self.mtu_cursor += 1;
            let Some(session) = self.transmit[peer].paths[path].probe_session else {
                continue;
            };
            let tx = &mut self.transmit[peer].paths[path].lanes[lane];
            if tx.socket.is_none() {
                continue;
            }
            let before = (tx.mtu.payload_limit(), tx.mtu.state());
            let length = tx.mtu.poll(now);
            if let Some(length) = length
                && self.claim_probe(now)
            {
                self.send_mtu_probe(session, peer, path, lane, length, now)?;
            }
            self.mtu_changed(peer, path, lane, before, now);
            let due = self.transmit[peer].paths[path].lanes[lane].mtu.deadline();
            self.mtu_next = self.mtu_next.min(due.max(self.probe_time(now)));
        }
        if self.mtu_cursor == self.mtu_jobs.len() {
            self.mtu_cursor = 0;
            self.mtu_start = (self.mtu_start + 1) % self.mtu_jobs.len();
            self.mtu_due = self.mtu_next;
            Ok(false)
        } else {
            Ok(true)
        }
    }

    fn send_mtu_probe(
        &mut self,
        session: usize,
        peer: usize,
        path: usize,
        lane: usize,
        length: usize,
        now: Duration,
    ) -> io::Result<()> {
        if self.sender_enabled() {
            self.request_probe(session, lane, length, true, None, now)?;
            if !self
                .sender
                .job
                .is_some_and(|job| matches!(job.kind, sender::JobKind::Probe { pmtu: true, .. }))
            {
                self.transmit[peer].paths[path].lanes[lane].mtu.defer(now);
            }
            return Ok(());
        }
        let clock = self.io_clock(now);
        let mut prefix = [0; wire::PROBE_PREFIX_LEN];
        let Ok(piece) = self.sessions[session].tx[lane]
            .as_mut()
            .ok_or(io::ErrorKind::InvalidData)?
            .probe(length, &mut prefix)
        else {
            self.transmit[peer].paths[path].lanes[lane].mtu.defer(now);
            return Ok(());
        };
        let parts = [&prefix[..], piece.bytes];
        let tx = &mut self.transmit[peer].paths[path].lanes[lane];
        match tx
            .socket
            .as_ref()
            .ok_or(io::ErrorKind::InvalidData)?
            .send_batch_checked(&[SendDatagram { parts: &parts }], length, clock)
        {
            Ok((1, started)) => {
                let local = &mut self.sessions[session];
                if !tx.mtu.submitted(
                    pmtu::ProbeId {
                        session,
                        tag: local
                            .connection
                            .ok_or(io::ErrorKind::InvalidData)?
                            .local_tag()
                            .get(),
                        lane: lane as u16 + 1,
                        packet: piece.packet.number,
                    },
                    length,
                    started,
                ) {
                    tx.mtu.defer(started);
                }
                for totals in [
                    &mut self.counters,
                    &mut local.totals,
                    &mut local.tx_totals[lane],
                ] {
                    totals.tx_outer_bytes =
                        totals.tx_outer_bytes.wrapping_add((length + 48) as u64);
                }
                local.tx_dirty |= 1_u64 << lane;
            }
            Err(error) if error.raw_os_error() == Some(libc::EMSGSIZE) => {
                self.mtu_send_error(peer, path, lane, length, now)?;
            }
            result => {
                tx.mtu.defer(now);
                if result.is_err_and(|error| !transient(&error)) {
                    self.counters.socket_errors = self.counters.socket_errors.wrapping_add(1);
                }
            }
        }
        Ok(())
    }

    fn mtu_send_error(
        &mut self,
        peer: usize,
        path: usize,
        lane: usize,
        attempted: usize,
        now: Duration,
    ) -> io::Result<()> {
        self.transmit[peer].paths[path].lanes[lane].failed_payload = attempted;
        let remote = self.mtu_error(peer, path, lane, now)?;
        let tx = &mut self.transmit[peer].paths[path].lanes[lane];
        if !remote && tx.failed_payload != 0 {
            // An error without a usable hint still cannot justify this DATA size.
            let before = (tx.mtu.payload_limit(), tx.mtu.state());
            tx.mtu
                .local_too_big(attempted, (attempted + 47) as u32, now);
            self.mtu_changed(peer, path, lane, before, now);
        }
        Ok(())
    }

    fn sent_mtu_quote(
        &self,
        peer: usize,
        path: usize,
        lane: usize,
        quote: &[u8],
    ) -> Option<(usize, Duration)> {
        let quote: &[u8; wire::HEADER_LEN] = quote.try_into().ok()?;
        let cookie = crate::UnquicUuid::from_bytes(quote.get(4..20)?.try_into().ok()?);
        let session = self.shared.config.session_for_cookie(cookie)?;
        if self.shared.config.peer_for_session(session) != Some(peer) {
            return None;
        }
        let local = self.sessions.get(session)?;
        let connection = local.connection?;
        let history = self
            .sender
            .lanes
            .get(self.sender_index(session, lane).ok()?)?;
        if local.path != path || local.installed?.generation != history.generation {
            return None;
        }
        let number = u64::from_be_bytes(quote.get(40..48)?.try_into().ok()?);
        let sent = history.history.packet(number)?;
        let payload = usize::from(sent.outer_bytes).checked_sub(48)?;
        let mut expected = [0; wire::HEADER_LEN];
        Header {
            cookie,
            receive_tag: connection.remote_tag().get(),
            lane: u16::try_from(lane).ok()?.checked_add(1)?,
            packet_number: number,
            record_area_len: u16::try_from(payload.checked_sub(wire::HEADER_LEN)?).ok()?,
        }
        .encode(&mut expected);
        (*quote == expected).then_some((payload, sent.sent_at))
    }

    // Return whether a remote error could have caused EMSGSIZE; it is not a local size proof.
    fn mtu_error(
        &mut self,
        peer: usize,
        path: usize,
        lane: usize,
        now: Duration,
    ) -> io::Result<bool> {
        let tx = &self.transmit[peer].paths[path].lanes[lane];
        let error = match tx
            .socket
            .as_ref()
            .ok_or(io::ErrorKind::InvalidData)?
            .recv_mtu_error()
        {
            Ok(Some(error)) => error,
            Ok(None) => return Ok(false),
            Err(error) if transient(&error) => return Ok(false),
            Err(error) => return Err(error),
        };
        let address = self.transmit[peer].paths[path]
            .address
            .ok_or(io::ErrorKind::InvalidData)?;
        if error.destination.ip() != address.ip() || error.destination.port() != address.port() {
            return Ok(!error.local);
        }
        // Successful sends in this turn can postdate its original timestamp.
        let now = self.io_clock(now)()?;
        let before = (tx.mtu.payload_limit(), tx.mtu.state());
        let proof = if error.local {
            None
        } else {
            tx.mtu.probes(now).find_map(|(id, length)| {
                let local = &self.sessions[id.session];
                let connection = local.connection?;
                if local.path != path || connection.local_tag().get() != id.tag {
                    return None;
                }
                let mut header = [0; wire::HEADER_LEN];
                Header {
                    cookie: self.shared.config.config().sessions[id.session].cookie,
                    receive_tag: connection.remote_tag().get(),
                    lane: id.lane,
                    packet_number: id.packet,
                    record_area_len: (length - wire::HEADER_LEN) as u16,
                }
                .encode(&mut header);
                (error.quoted_payload() == header).then_some(id)
            })
        };
        let sent = (!error.local && proof.is_none())
            .then(|| self.sent_mtu_quote(peer, path, lane, error.quoted_payload()))
            .flatten();
        let tx = &mut self.transmit[peer].paths[path].lanes[lane];
        if error.local {
            let attempted = std::mem::take(&mut tx.failed_payload);
            tx.mtu.local_too_big(attempted, error.mtu, now);
        } else if let Some(id) = proof {
            tx.mtu.packet_too_big(id, error.mtu, now);
        } else if let Some((length, sent_at)) = sent {
            tx.mtu.sent_too_big(length, sent_at, error.mtu, now);
        }
        self.mtu_changed(peer, path, lane, before, now);
        Ok(!error.local)
    }

    /// Restarts discovery on the path of every lane whose ACKs and losses
    /// showed a black hole above the baseline (pmtu::BlackHole).
    fn mtu_black_holes(&mut self, now: Duration) {
        self.sender.black_holes = false;
        for index in 0..self.sender.lanes.len() {
            let state = &mut self.sender.lanes[index];
            if !std::mem::take(&mut state.black_holed) {
                continue;
            }
            let (session, lane) = (state.session, usize::from(state.lane).wrapping_sub(1));
            let Some(peer) = self.shared.config.peer_for_session(session) else {
                continue;
            };
            let path = self.sessions[session].path;
            let Some(tx) = self.transmit[peer].paths[path].lanes.get_mut(lane) else {
                continue;
            };
            let before = (tx.mtu.payload_limit(), tx.mtu.state());
            // At the baseline no larger datagram was sent, so none was lost.
            if before.0 <= BASE_UDP_PAYLOAD {
                continue;
            }
            tx.mtu.black_hole(now);
            self.counters.path_mtu_black_holes = self.counters.path_mtu_black_holes.wrapping_add(1);
            let totals = &mut self.sessions[session].totals;
            totals.path_mtu_black_holes = totals.path_mtu_black_holes.wrapping_add(1);
            self.mtu_changed(peer, path, lane, before, now);
        }
    }

    fn mtu_changed(
        &mut self,
        peer: usize,
        path: usize,
        lane: usize,
        before: (usize, crate::counters::PathMtuState),
        now: Duration,
    ) {
        let mtu = &self.transmit[peer].paths[path].lanes[lane].mtu;
        let limit = mtu.payload_limit();
        let state = mtu.state();
        let due = mtu.deadline().max(self.probe_time(now));
        self.mtu_due = self.mtu_due.min(due);
        self.mtu_next = self.mtu_next.min(due);
        if before == (limit, state) {
            return;
        }
        for session in 0..self.sessions.len() {
            let history = self.sender_index(session, lane).ok();
            let local = &mut self.sessions[session];
            if self.shared.config.peer_for_session(session) != Some(peer) || local.path != path {
                continue;
            }
            mark_lane(&self.shared, session, lane, limit == 0);
            // FAILED(2026-11-27): leaving a failed lane's flight to the timers -> its packets kept
            //   the path's probe timeout expiring, three unanswered expiries stop every grant,
            //   and the flows that had just moved to the next lane lost frames for a second.
            //   Now: the lane's flight is written off at once, and the silence, which was this
            //   lane's, ends as an answered probe ends it.
            if limit == 0
                && before.0 != 0
                && let Some(index) = history
                && let Some(failed) = self.sender.lanes.get_mut(index)
            {
                failed.force_loss(now);
                if let Some(fresh) = self.sender.fresh.get_mut(failed.group) {
                    *fresh = true;
                }
            }
            if local.connection.is_none() {
                continue;
            }
            if limit < before.0
                && let Some(batch) = &mut local.batches[lane]
            {
                batch.discard(history.map(|index| &mut self.sender.lanes[index].history));
            }
            local.tx_totals[lane].path_mtu_bytes = if limit == 0 { 0 } else { (limit + 48) as u64 };
            local.tx_totals[lane].path_mtu_state = state as u64;
            local.tx_dirty |= 1_u64 << lane;
            Self::session_mtu(local);
        }
    }

    fn session_mtu(local: &mut Session) {
        let mut total = Snapshot::default();
        for (lane, tx) in local.tx.iter().enumerate() {
            if tx.is_some() {
                total.merge(Snapshot {
                    path_mtu_bytes: local.tx_totals[lane].path_mtu_bytes,
                    path_mtu_state: local.tx_totals[lane].path_mtu_state,
                    ..Snapshot::default()
                });
            }
        }
        local.totals.path_mtu_bytes = total.path_mtu_bytes;
        local.totals.path_mtu_state = total.path_mtu_state;
    }

    fn feedback(&mut self, session: usize, lane: u16, packet: u64, length: u16, now: Duration) {
        let Some(connection) = self.sessions[session].connection else {
            return;
        };
        if self.sender_enabled()
            && let Ok(index) = self.sender_index(session, usize::from(lane) - 1)
        {
            let state = &mut self.sender.lanes[index];
            if let Some(proof) = state
                .probes
                .iter_mut()
                .find(|proof| **proof == Some((packet, length)))
            {
                *proof = None;
                self.sender.fresh[state.group] = true;
            }
        }
        let Some(peer) = self.shared.config.peer_for_session(session) else {
            return;
        };
        let path = self.sessions[session].path;
        let index = usize::from(lane) - 1;
        let mtu = &mut self.transmit[peer].paths[path].lanes[index].mtu;
        let before = (mtu.payload_limit(), mtu.state());
        if mtu.reply(
            pmtu::ProbeId {
                session,
                tag: connection.local_tag().get(),
                lane,
                packet,
            },
            usize::from(length),
            now,
        ) {
            self.mtu_changed(peer, path, index, before, now);
        }
        if self.id == 0 && lane == 1 && self.controls[session].probe == Some((packet, length)) {
            self.controls[session].probe = None;
            if let Some(connection) = self.sessions[session].connection {
                let _ = self.controls[session]
                    .state
                    .on_feedback(connection.local_tag(), now);
            }
        }
    }

    fn send_record(
        &mut self,
        session: usize,
        record: Record<'_>,
        now: Duration,
    ) -> io::Result<Option<(u64, u16, Duration)>> {
        self.send_records(session, &[record], now)
    }

    /// Sends control records as one datagram on the session's lane 0. More
    /// than one is for records of one kind that travel alike, such as several
    /// lanes' ACKs; the first decides how the datagram is treated.
    fn send_records(
        &mut self,
        session: usize,
        records: &[Record<'_>],
        now: Duration,
    ) -> io::Result<Option<(u64, u16, Duration)>> {
        let Some(&record) = records.first() else {
            return Ok(None);
        };
        if self.sender_enabled() && matches!(record, Record::Probe) {
            self.request_probe(session, 0, BASE_UDP_PAYLOAD, false, None, now)?;
            return Ok(None);
        }
        let history = if self.sender_enabled() && !record.is_handshake() {
            Some(self.sender_index(session, 0)?)
        } else {
            None
        };
        let mut clock = self.io_clock(now);
        let prepared = clock()?;
        let peer = self
            .shared
            .config
            .peer_for_session(session)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let path =
            if record.is_handshake() && !active_flight(self.sessions[session].connection, record) {
                self.controls[session].handshake_path
            } else {
                self.sessions[session].path
            };
        let Some(socket) = &self.transmit[peer].paths[path].lanes[0].socket else {
            return Ok(None);
        };
        let limit = BASE_UDP_PAYLOAD;
        let mut storage = [0; BASE_UDP_PAYLOAD];
        let bytes = &mut storage[..];
        let packet = if record.is_handshake() {
            let header = Header {
                cookie: self.shared.config.config().sessions[session].cookie,
                receive_tag: 0,
                lane: 0,
                record_area_len: 0,
                packet_number: 0,
            };
            wire::encode_datagram(header, &[record], bytes)
                .ok()
                .map(|length| pack::Packet { number: 0, length })
        } else {
            // Check first: a refused number would become a hole on every retry.
            // Control leaves the last numbers to probes that can expose a stuck tail.
            if let Some(index) = history
                && self.sessions[session].tx[0].as_ref().is_some_and(|lane| {
                    !self.sender.lanes[index]
                        .history
                        .can_reserve(lane.next_packet().saturating_add(sender::PROBE_HEADROOM))
                })
            {
                return Ok(None);
            }
            self.sessions[session].tx[0]
                .as_mut()
                .and_then(|lane| lane.records(records, bytes).ok())
        };
        let Some(packet) = packet else {
            return Ok(None);
        };
        if let Some(index) = history {
            match self.sender.lanes[index].history.reserve(
                packet.number,
                (packet.length + 48) as u16,
                false,
                false,
            ) {
                Ok(()) => {}
                Err(crate::ack::HistoryError::Full) => return Ok(None),
                Err(error) => return Err(io::Error::other(error)),
            }
        }
        let mut handshake = record
            .is_handshake()
            .then(|| &mut self.controls[session].state);
        let mut send = || {
            let at = clock()?;
            if let Some(state) = handshake.as_mut()
                && !state.prepare_send(record, at).map_err(io::Error::other)?
            {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            let mut start = wire::HEADER_LEN;
            for &record in records {
                let end = start + record.encoded_len();
                if let Record::Ack {
                    lane,
                    delay_us,
                    ranges,
                } = record
                {
                    // Finalize queue delay using the same clock as successful-send bookkeeping.
                    Record::Ack {
                        lane,
                        ranges,
                        delay_us: delay_us
                            .saturating_add(at.saturating_sub(now).as_micros().min(1000) as u32)
                            .min(1000),
                    }
                    .encode(
                        bytes
                            .get_mut(start..end)
                            .ok_or(io::ErrorKind::InvalidData)?,
                    )
                    .map_err(io::Error::other)?;
                }
                start = end;
            }
            socket.send(&bytes[..packet.length], limit)?;
            Ok(at)
        };
        let result = if record.ack_eliciting() {
            send()
        } else {
            let group = self
                .shared
                .config
                .path_group_for_peer(peer)
                .ok_or_else(|| io::Error::other("missing control path group"))?;
            let budget = self
                .control_budgets
                .get_mut(group)
                .ok_or_else(|| io::Error::other("control transmission on a non-owner worker"))?;
            budget.send(packet.length + 48, prepared, send)
        };
        if let Some(index) = history {
            match &result {
                Ok(started)
                    if !self.sender.lanes[index].submitted(packet.number, *started, None) =>
                {
                    return Err(io::Error::other(
                        "control packet has no history reservation",
                    ));
                }
                Ok(_) => {}
                Err(_) => {
                    self.sender.lanes[index].history.cancel(packet.number);
                }
            }
        }
        match result {
            Ok(started) => {
                self.counters.tx_outer_bytes = self
                    .counters
                    .tx_outer_bytes
                    .wrapping_add((packet.length + 48) as u64);
                let local = &mut self.sessions[session];
                local.totals.tx_outer_bytes = local
                    .totals
                    .tx_outer_bytes
                    .wrapping_add((packet.length + 48) as u64);
                if !record.is_handshake() {
                    local.tx_totals[0].tx_outer_bytes = local.tx_totals[0]
                        .tx_outer_bytes
                        .wrapping_add((packet.length + 48) as u64);
                    local.tx_dirty |= 1;
                }
                Ok(Some((packet.number, packet.length as u16, started)))
            }
            Err(error) => {
                if !transient(&error) {
                    self.counters.socket_errors = self.counters.socket_errors.wrapping_add(1);
                    let local = &mut self.sessions[session];
                    local.totals.socket_errors = local.totals.socket_errors.wrapping_add(1);
                    if !record.is_handshake() {
                        local.tx_totals[0].socket_errors =
                            local.tx_totals[0].socket_errors.wrapping_add(1);
                        local.tx_dirty |= 1;
                    }
                }
                Ok(None)
            }
        }
    }

    fn effects(&mut self, session: usize, effects: Effects, now: Duration) -> io::Result<()> {
        if effects.commit.is_some() || effects.retire {
            self.controls[session].pending_send = None;
            self.controls[session]
                .barrier
                .begin(effects.commit)
                .map_err(|_| io::ErrorKind::Other)?;
            self.controls[session].effects = effects;
            self.controls[session].install_path = self.controls[session].handshake_path;
        } else {
            self.apply_effects(session, effects, now)?;
        }
        Ok(())
    }

    fn apply_effects(&mut self, session: usize, effects: Effects, now: Duration) -> io::Result<()> {
        if let Some(carrier) = effects.carrier {
            self.sessions[session]
                .tap
                .as_ref()
                .ok_or(io::ErrorKind::InvalidData)?
                .set_carrier(carrier)?;
            self.controls[session].carrier = carrier;
        }
        if let Some(record) = effects.send {
            self.controls[session].pending_send = Some(record);
            self.queue_handshake(session, now);
        }
        self.controls[session].retry = now + Duration::from_millis(100);
        self.shared.publish_state(
            session,
            self.controls[session].state.state(),
            self.controls[session].carrier,
        );
        Ok(())
    }

    fn command(&mut self, session: usize, command: Command, path: usize) -> io::Result<()> {
        let peer = self
            .shared
            .config
            .peer_for_session(session)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let probes = self.transmit[peer].paths.each_ref().map(|path| {
            let session = path.probe_session?;
            Some((session, self.sessions[session].connection?.local_tag()))
        });
        let local = &mut self.sessions[session];
        if local.installed.is_some_and(|old| {
            old.generation > command.generation
                || (old.generation == command.generation
                    && old.phase == Phase::Install
                    && command.phase == Phase::Quiesce)
        }) {
            return Ok(());
        }
        if local.installed == Some(command) {
            local.acknowledged = Some(command);
            return Ok(());
        }
        if command.phase == Phase::Install {
            self.install_sender(session, command.generation, command.connection.is_some())?;
        }
        if command.phase == Phase::Quiesce {
            self.close_slab(session);
            if self.sender_enabled() {
                self.recovery.begin_quiesce(&self.frames);
            }
        }

        let local = &mut self.sessions[session];
        match command.phase {
            Phase::Quiesce => {
                local.connection = None;
                local.retirements.fill(0);
                local.retire_pending = 0;
                local.command = Some(command);
            }
            Phase::Install => {
                local.rx_index.fill(0);
                local.ack_inflight = 0;
                local.connection = command.connection;
                local.path = path;
                let config = self.shared.config.config();
                let cookie = config.sessions[session].cookie;
                // A new connection may begin under any load, so it has every
                // lane until it has been quiet (daemon.fold_lanes).
                let first = first_data_lane(config.daemon.control_lane, local.tx.len());
                if first % self.shared.workers() == self.id
                    && let Some(open) = self.shared.open_lanes.get(session)
                    && open.load(Ordering::Relaxed) != LANES_ALWAYS
                {
                    open.store(LANES_UNFOLDED, Ordering::Relaxed);
                    self.fold[session] = Fold::NEW;
                }
                for (index, lane) in local.tx.iter_mut().enumerate() {
                    *lane = command
                        .connection
                        .filter(|_| index % self.shared.workers() == self.id)
                        .map(|c| pack::Lane::new(cookie, c, index as u16 + 1))
                        .transpose()
                        .map_err(io::Error::other)?;
                    if index % self.shared.workers() == self.id {
                        let mtu = &self.transmit[peer].paths[path].lanes[index].mtu;
                        let limit = mtu.payload_limit();
                        // The session may have come from another path.
                        mark_lane(&self.shared, session, index, lane.is_some() && limit == 0);
                        local.tx_totals[index] = Snapshot {
                            path_mtu_bytes: if lane.is_none() || limit == 0 {
                                0
                            } else {
                                (limit + 48) as u64
                            },
                            path_mtu_state: if lane.is_none() {
                                0
                            } else {
                                mtu.state() as u64
                            },
                            ..Snapshot::default()
                        };
                        self.shared.transmit_counters[session][index].replace(
                            if lane.is_some() { index as u16 + 1 } else { 0 },
                            command.generation,
                            &local.tx_totals[index],
                        );
                    }
                }
                local.tx_dirty = 0;
                Self::session_mtu(local);
                local.installed = Some(command);
                local.acknowledged = Some(command);
            }
        }
        for (path, previous) in probes.into_iter().enumerate() {
            self.transmit[peer].paths[path].probe_session = self
                .sessions
                .iter()
                .enumerate()
                .find(|(index, local)| {
                    self.shared.config.peer_for_session(*index) == Some(peer)
                        && local.path == path
                        && local.connection.is_some()
                })
                .map(|(index, _)| index);
            let selected = self.transmit[peer].paths[path]
                .probe_session
                .and_then(|session| {
                    Some((session, self.sessions[session].connection?.local_tag()))
                });
            if selected.is_some() && selected != previous {
                for tx in &mut self.transmit[peer].paths[path].lanes {
                    tx.mtu.reconnect();
                }
            }
        }
        self.mtu_due = Duration::ZERO;
        self.mtu_next = Duration::ZERO;
        Ok(())
    }

    fn acknowledge(
        &mut self,
        session: usize,
        worker: usize,
        command: Command,
        now: Duration,
    ) -> io::Result<()> {
        match self.controls[session].barrier.acknowledge(worker, command) {
            Progress::Quiesced => {
                self.quiesced_sender(session)?;
                for owner in &self.shared.owners[session] {
                    owner.store(0, Ordering::Release);
                }
                self.controls[session].probe = None;
            }
            Progress::Complete => {
                self.shared.generations[session].store(command.generation, Ordering::Release);
                let effects = std::mem::take(&mut self.controls[session].effects);
                self.apply_effects(session, effects, now)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn progress_barriers(&mut self, now: Duration) -> io::Result<()> {
        for session in 0..self.sessions.len() {
            if self.sessions[session].retire_pending == 0 {
                continue;
            }
            let tag = self.sessions[session]
                .connection
                .ok_or(io::ErrorKind::InvalidData)?
                .local_tag()
                .get();
            for word in 0..1024 {
                while self.sessions[session].retirements[word] != 0 {
                    let bit = self.sessions[session].retirements[word].trailing_zeros();
                    let lane = (word * 64 + bit as usize) as u16;
                    if self.push(0, Event::Retire { session, tag, lane }).is_err() {
                        break;
                    }
                    self.sessions[session].retirements[word] &= !(1_u64 << bit);
                    self.sessions[session].retire_pending -= 1;
                }
            }
        }
        for session in 0..self.controls.len() {
            if !self.controls[session].barrier.is_active() {
                continue;
            }
            for worker in 0..self.shared.workers() {
                if let Some(command) = self.controls[session].barrier.pending(worker) {
                    if worker == self.id {
                        self.controls[session].barrier.sent(worker, command);
                        self.command(session, command, self.controls[session].install_path)?;
                    } else if self
                        .push(
                            worker,
                            Event::Barrier {
                                session,
                                command,
                                path: self.controls[session].install_path,
                            },
                        )
                        .is_ok()
                    {
                        self.controls[session].barrier.sent(worker, command);
                    }
                }
            }
        }
        for session in 0..self.sessions.len() {
            let sender_idle = self.sender_idle(session);
            let local = &mut self.sessions[session];
            if let Some(command) = local.command
                && sender_idle
                && local.rx.iter().all(Option::is_none)
                && local.tx_ready == 0
                && local.tx_held == 0
                && local.tap_inputs.is_empty()
            {
                local.command = None;
                local.installed = Some(command);
                local.acknowledged = Some(command);
            }
            if let Some(command) = local.acknowledged {
                if self.id == 0 {
                    local.acknowledged = None;
                    self.acknowledge(session, 0, command, now)?;
                } else if self
                    .push(
                        0,
                        Event::Acknowledge {
                            session,
                            worker: self.id,
                            command,
                        },
                    )
                    .is_ok()
                {
                    self.sessions[session].acknowledged = None;
                }
            }
        }
        Ok(())
    }

    fn flush_handshake(&mut self, session: usize, now: Duration) -> io::Result<()> {
        let Some(record) = self.controls[session].pending_send else {
            return Ok(());
        };
        if !self.controls[session]
            .state
            .prepare_send(record, now)
            .map_err(io::Error::other)?
        {
            self.controls[session].pending_send = None;
            return Ok(());
        }
        if let Some((_, _, started)) = self.send_record(session, record, now)? {
            self.controls[session].pending_send = None;
            self.controls[session]
                .state
                .transmitted(record, started)
                .map_err(io::Error::other)?;
        } else {
            let peer = self
                .shared
                .config
                .peer_for_session(session)
                .ok_or(io::ErrorKind::InvalidInput)?;
            let group = self
                .shared
                .config
                .path_group_for_peer(peer)
                .ok_or(io::ErrorKind::InvalidInput)?;
            self.controls[session].send_due = self.control_budgets[group]
                .deadline()
                .filter(|&due| due > now)
                .unwrap_or_else(|| now.saturating_add(RETRY));
        }
        Ok(())
    }

    fn timers(&mut self, now: Duration) -> io::Result<()> {
        for session in 0..self.controls.len() {
            let peer = self
                .shared
                .config
                .peer_for_session(session)
                .ok_or(io::ErrorKind::InvalidInput)?;
            if !self.shared.peer_bound(peer)
                || self.transmit[peer].paths[self.controls[session].handshake_path].lanes[0]
                    .socket
                    .is_none()
                || self.controls[session].barrier.is_active()
            {
                continue;
            }
            let due = self.controls[session]
                .state
                .deadline()
                .unwrap_or(Duration::MAX)
                .max(self.controls[session].retry);
            if now >= due {
                let mut effects = self.controls[session]
                    .state
                    .on_timer(now, None)
                    .map_err(io::Error::other)?;
                if effects.needs_tag && self.peer_controls[peer].change.is_none() {
                    let next = self.controls[session]
                        .state
                        .on_timer(now, Tag::generate()?)
                        .map_err(io::Error::other)?;
                    effects.send = next.send;
                    effects.commit = next.commit;
                    effects.needs_tag = next.needs_tag;
                }
                self.effects(session, effects, now)?;
            }
            if !self.sender_enabled()
                && self.sessions[session].connection.is_some()
                && now >= self.controls[session].probe_due
            {
                self.controls[session].probe_due = now + Duration::from_secs(1);
                self.controls[session].probe = self.send_record(session, Record::Probe, now)?.map(
                    |(number, length, started)| {
                        self.controls[session].probe_due =
                            started.saturating_add(Duration::from_secs(1));
                        (number, length)
                    },
                );
            }
            self.shared.publish_state(
                session,
                self.controls[session].state.state(),
                self.controls[session].carrier,
            );
        }
        Ok(())
    }

    fn deadline(&self, now: Duration) -> Option<Duration> {
        let mut due = self.setup_due;
        if !self.mtu_jobs.is_empty() {
            due = due.min(self.mtu_due);
        }
        if let Some(at) = self.sender.owner.as_ref().and_then(|owner| owner.due) {
            due = due.min(at);
        }
        if let Some(at) = self.sender.feedback_deadline() {
            due = due.min(at);
        }
        if let Some(at) = self.sender.retry {
            due = due.min(at);
        }
        // Claimed credit is spent by the next sender service, never slept on.
        if self.sender.permitted {
            due = due.min(now);
        }
        if let Some(feedback) = self.feedback_deadline() {
            due = due.min(feedback);
        }
        if let Some(hold) = self.hold_deadline() {
            due = due.min(hold);
        }
        for (index, control) in self.controls.iter().enumerate() {
            let Some(peer) = self.shared.config.peer_for_session(index) else {
                continue;
            };
            if self.shared.peer_bound(peer)
                && self.transmit[peer].paths[control.handshake_path].lanes[0]
                    .socket
                    .is_some()
                && !control.barrier.is_active()
            {
                if control.pending_send.is_some() {
                    due = due.min(control.send_due);
                }
                if let Some(deadline) = control.state.deadline() {
                    due = due.min(deadline.max(control.retry));
                }
                if control.state.connection().is_some()
                    && (!self.sender_enabled() || self.sender.job.is_none())
                {
                    due = due.min(control.probe_due);
                }
            }
        }
        for session in &self.sessions {
            for &input in &session.tap_inputs {
                if let Some(input) = self.frames.source(input) {
                    due = due.min(input.deadline);
                }
            }
            let mut occupied = session.rx_occupied;
            while occupied != 0 {
                let slot = occupied.trailing_zeros() as usize;
                occupied &= occupied - 1;
                let Some(lane) = session.rx[slot].as_ref() else {
                    continue;
                };
                if let feedback::AckWait::Timer(deadline) = self.ack_wait(session, slot, now) {
                    due = due.min(deadline);
                }
                if let Some(deadline) = lane.deadline() {
                    due = due.min(deadline);
                }
            }
            // A stripe writer's held frames must leave by their hold limit.
            if let Some(deadline) = session.stripes.as_ref().and_then(|stripes| stripes.due) {
                due = due.min(deadline);
            }
        }
        if let Some(deadline) = self.frames.deadline() {
            due = due.min(deadline);
        }
        if self.recovery.has_cleanup() || self.recovery.staged.is_some() {
            due = due.min(now);
        }

        Some(due.max(now))
    }
}

/// Input below which a turn counts as small: sixteen full frames.
const HOLD_BYTES: usize = 16 * 1500;
/// Milliseconds between two padded path-MTU probes of any worker.
const PROBE_SPACING_MS: u64 = 3;

/// When a turn that started at `now` and took in `moved` bytes should poll
/// again, if it should wait at all: `hold` after its start, or at the next
/// deadline if that comes first. A turn that took in nothing was woken by a
/// timer or another worker and blocks as usual; one that took in a batch
/// has more coming and must not wait.
fn hold_until(
    moved: usize,
    hold: Duration,
    now: Duration,
    deadline: Option<Duration>,
) -> Option<Duration> {
    if hold.is_zero() || moved == 0 || moved >= HOLD_BYTES {
        return None;
    }
    let until = now.saturating_add(hold);
    Some(deadline.map_or(until, |due| due.min(until)))
}

/// Sleeps until the monotonic time `until`, or until a signal arrives.
fn sleep_until(until: Duration) {
    let Ok(seconds) = until.as_secs().try_into() else {
        return;
    };
    let value = libc::timespec {
        tv_sec: seconds,
        tv_nsec: until.subsec_nanos().into(),
    };
    // SAFETY: value is initialized, and an absolute sleep takes no remainder pointer.
    unsafe {
        libc::clock_nanosleep(
            libc::CLOCK_MONOTONIC,
            libc::TIMER_ABSTIME,
            &value,
            std::ptr::null_mut(),
        );
    }
}

/// Whether a turn may block in epoll and therefore needs its timer armed.
///
/// Pending work, or a deadline already due at the turn's start, runs on the
/// next turn without a timer round trip; the timer only matters while blocked.
fn should_block(pending: bool, deadline: Option<Duration>, now: Duration) -> bool {
    !pending && deadline.is_none_or(|due| due > now)
}

fn advance_overflow(previous: &mut u32, total: u32) -> u64 {
    let delta = total.wrapping_sub(*previous);
    // Per-producer samples can arrive stale; accept only forward serial deltas.
    if delta <= i32::MAX as u32 {
        *previous = total;
        u64::from(delta)
    } else {
        0
    }
}

fn active_flight(connection: Option<Connection>, record: Record<'_>) -> bool {
    let Some(connection) = connection else {
        return false;
    };
    match record {
        Record::Hello { initiator, .. } => initiator == connection.initiator.get(),
        Record::Challenge {
            initiator,
            responder,
            ..
        }
        | Record::Confirm {
            initiator,
            responder,
        }
        | Record::Ready {
            initiator,
            responder,
        } => initiator == connection.initiator.get() && responder == connection.responder.get(),
        _ => false,
    }
}

fn transient(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn coalesced_address_requests_continue_after_a_full_drain() {
        use crate::spsc;
        for count in [
            0,
            BATCH_SIZE - 1,
            BATCH_SIZE,
            BATCH_SIZE + 1,
            spsc::CAPACITY,
        ] {
            let (mut producer, mut consumer) = spsc::channel();
            let mut controls: Vec<_> = (0..count).map(|_| PeerControl::default()).collect();
            let address = "[::1]:40001".parse().unwrap();
            for peer in 0..count {
                assert!(producer.try_push(AddressRequest { peer, address }).is_ok());
            }
            // One initial wake; further turns depend only on the continuation.
            let mut more = true;
            let mut turns = 0;
            while more {
                more = receive_address_requests(&mut consumer, &mut controls);
                turns += 1;
                assert!(turns <= count / BATCH_SIZE + 1);
                let received = controls
                    .iter()
                    .filter(|control| control.pending.is_some())
                    .count();
                assert_eq!(received, count.min(turns * BATCH_SIZE));
            }
            assert_eq!(turns, count / BATCH_SIZE + 1);
            assert!(consumer.try_pop().is_none());
            for (peer, control) in controls.iter().enumerate() {
                let request = control.pending.unwrap();
                assert_eq!(request.peer, peer);
                assert_eq!(request.address, address);
            }
        }
    }

    #[test]
    fn socket_overflow_ignores_stale_samples_and_counts_forward_wrap() {
        let mut total = 10;
        for (sample, delta, watermark) in [
            (8, 0, 10),
            (10, 0, 10),
            (12, 2, 12),
            (12 + (1 << 31), 0, 12),
        ] {
            assert_eq!(advance_overflow(&mut total, sample), delta);
            assert_eq!(total, watermark);
        }
        total = u32::MAX - 1;
        assert_eq!(advance_overflow(&mut total, 1), 3);
        assert_eq!(advance_overflow(&mut total, u32::MAX), 0);
        assert_eq!(advance_overflow(&mut total, 4), 3);
        assert_eq!(total, 4);
    }
    fn pending(worker: &super::Worker) -> Vec<usize> {
        worker
            .sessions
            .iter()
            .flat_map(|s| s.batches.iter().flatten())
            .flat_map(|b| b.pending.iter(&worker.frames))
            .collect()
    }

    fn pop_pending(worker: &mut super::Worker) -> Option<usize> {
        worker
            .sessions
            .iter_mut()
            .flat_map(|s| s.batches.iter_mut().flatten())
            .find(|b| !b.pending.is_empty())
            .and_then(|b| b.pending.pop_front(&mut worker.frames).unwrap())
    }

    fn deadline_input(worker: &mut Worker, gso: bool) -> Box<Buffer> {
        use crate::tap::test_common::udp;
        use std::os::unix::net::UnixDatagram;
        let mut buffer = worker.free.pop().unwrap();
        let mut input = udp::frame(false, 42, &vec![7; if gso { 12800 } else { 60 }]);
        let mut header = udp::partial(&mut input, false);
        if gso {
            header[1] = 5;
            header[4..6].copy_from_slice(&100u16.to_ne_bytes());
        }
        let (fd, sender) = UnixDatagram::pair().unwrap();
        sender
            .send(&[header.as_slice(), input.as_slice()].concat())
            .unwrap();
        let mut tap = TapQueue::test_fd(fd.into(), true);
        (buffer.length, buffer.segments) = tap.read_input(&mut buffer.bytes).unwrap();
        buffer.session = 0;
        buffer.lane = 0;
        buffer.tag = 1;
        buffer.deadline = reassembly::FRAME_LIFETIME;
        buffer.tx_reserved = true;
        worker.sessions[0].tx_retained += 1;
        worker.sessions[0].tx_bytes += buffer.length;
        buffer
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn owner_rejects_overdue_plain_and_gso_sources_before_admission() {
        for foreign in [false, true] {
            for gso in [false, true] {
                let (mut worker, _) = receive_worker();
                let (_, [_, mut reader]) = test_workers();
                let (tx, mut returned) = crate::spsc::channel();
                worker.outgoing[1] = Some(tx);
                let lane = worker.sender_index(0, 0).unwrap();
                assert!(worker.sender.lanes[lane].rtt.sample(
                    Duration::ZERO,
                    Duration::from_millis(1),
                    0
                ));
                let buffer = deadline_input(if foreign { &mut reader } else { &mut worker }, gso);
                worker
                    .input_frame(buffer, Duration::from_millis(21))
                    .unwrap();
                assert!(worker.sessions[0].tap_inputs.is_empty());
                assert!(pending(&worker).is_empty());
                assert_eq!(worker.frames.available(), frames::CAPACITY);
                assert_eq!(worker.counters.tap_gso_frames, 0);
                assert_eq!(worker.counters.expired_frames, if gso { 128 } else { 1 });
                assert_eq!(
                    worker.counters.tx_expired_input_frames,
                    worker.counters.expired_frames
                );
                assert_eq!(
                    worker.sessions[0].totals.tx_expired_input_frames,
                    worker.counters.expired_frames
                );
                assert_eq!(
                    worker.sessions[0].tx_totals[0].tx_expired_input_frames,
                    worker.counters.expired_frames
                );
                if foreign {
                    let Some(Event::Free(buffer)) = returned.try_pop() else {
                        panic!("overdue foreign source was not returned");
                    };
                    assert_eq!(buffer.origin, 1);
                    reader.release(buffer);
                    assert_eq!(reader.free.len(), BUFFERS);
                    assert_eq!(reader.sessions[0].tx_retained, 0);
                    assert_eq!(reader.sessions[0].tx_bytes, 0);
                }
                assert_eq!(worker.free.len(), BUFFERS);
                assert_eq!(worker.sessions[0].tx_retained, 0);
                assert_eq!(worker.sessions[0].tx_bytes, 0);
                assert_eq!(worker.counters.queue_drops, 0);
            }
        }
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn queued_gso_source_keeps_its_deadline_and_expires_children_in_bulk() {
        for expand in [false, true] {
            let (mut worker, _) = receive_worker();
            let lane = worker.sender_index(0, 0).unwrap();
            assert!(worker.sender.lanes[lane].rtt.sample(
                Duration::ZERO,
                Duration::from_millis(1),
                0
            ));
            let buffer = deadline_input(&mut worker, true);
            worker.input_frame(buffer, Duration::ZERO).unwrap();
            let source = *worker.sessions[0].tap_inputs.front().unwrap();
            assert_eq!(
                worker.frames.source(source).unwrap().deadline,
                Duration::from_millis(20)
            );
            // A later, larger RTT cannot extend this admitted source or its children.
            worker.sender.lanes[lane].rtt = crate::loss::Rtt::new();
            if expand {
                worker.drain_tap_inputs(Duration::from_millis(10)).unwrap();
                assert_eq!(pending(&worker).len(), BATCH_SIZE);
                for index in pending(&worker) {
                    assert_eq!(
                        worker.frames.frame(index).unwrap().deadline,
                        Duration::from_millis(20)
                    );
                }
            }
            let materialized = if expand { BATCH_SIZE } else { 0 };
            worker.drain_tap_inputs(Duration::from_millis(21)).unwrap();
            assert!(worker.sessions[0].tap_inputs.is_empty());
            assert_eq!(worker.counters.tap_gso_frames, materialized as u64);
            assert_eq!(worker.counters.expired_frames, (128 - materialized) as u64);
            worker.flush_frames(Duration::from_millis(21)).unwrap();
            assert_eq!(worker.counters.expired_frames, 128);
            assert_eq!(
                worker.counters.tx_expired_input_frames,
                (128 - materialized) as u64
            );
            assert_eq!(
                worker.counters.tx_expired_unsent_frames,
                materialized as u64
            );
            worker.flush_frames(Duration::from_millis(22)).unwrap();
            assert_eq!(worker.counters.expired_frames, 128);
            assert_eq!(worker.frames.available(), frames::CAPACITY);
            assert_eq!(worker.free.len(), BUFFERS);
            assert_eq!(worker.sessions[0].tx_retained, 0);
            assert_eq!(worker.sessions[0].tx_bytes, 0);
            assert_eq!(worker.counters.queue_drops, 0);
        }
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn striped_inputs_tag_their_frames_only_where_the_lane_negotiated_stripes() {
        for (negotiated, gso) in [(false, true), (true, true), (false, false), (true, false)] {
            let (mut worker, _) = receive_worker();
            let lane = worker.sender_index(0, 0).unwrap();
            assert!(worker.sender.lanes[lane].rtt.sample(
                Duration::ZERO,
                Duration::from_millis(1),
                0
            ));
            let mut connection = worker.sessions[0].connection.unwrap();
            if negotiated {
                connection.local.optional_features = wire::STRIPED_FLOWS;
                connection.peer.optional_features = wire::STRIPED_FLOWS;
            }
            worker.sessions[0].tx[0] = Some(
                pack::Lane::new(crate::UnquicUuid::from_bytes([1; 16]), connection, 1).unwrap(),
            );
            let mut buffer = deadline_input(&mut worker, gso);
            buffer.stripe = Some((2, 10));
            worker.input_frame(buffer, Duration::ZERO).unwrap();
            // A plain input expands on admission; a GSO input waits for the drain.
            let source = worker.sessions[0].tap_inputs.front().copied();
            assert_eq!(source.is_some(), gso);
            worker.drain_tap_inputs(Duration::ZERO).unwrap();
            let frames = pending(&worker);
            assert_eq!(frames.len(), if gso { BATCH_SIZE } else { 1 });
            let tag_len = if negotiated { wire::STRIPE_TAG_LEN } else { 0 };
            for (index, frame) in frames.into_iter().enumerate() {
                let frame = worker.frames.frame(frame).unwrap();
                let tag = ((2_u64 << 48) | (10 + index as u64)).to_be_bytes();
                assert_eq!(frame.striped, negotiated);
                assert_eq!(frame.header[..8] == tag, negotiated);
                // A GSO child carries its rewritten Ethernet, IPv4 and UDP headers after the tag.
                assert_eq!(frame.header_len, tag_len + if gso { 42 } else { 0 });
            }
            if let Some(source) = source {
                let next = if negotiated {
                    10 + BATCH_SIZE as u64
                } else {
                    10
                };
                assert_eq!(
                    worker.frames.source(source).unwrap().stripe,
                    Some((2, next))
                );
            }
        }
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn borrowed_views_stop_at_the_session_quota_and_expire_without_stranding_sources() {
        use crate::tap::test_common::udp;
        use std::os::unix::net::UnixDatagram;
        let (mut worker, _) = receive_worker();
        // The read limits asserted here are the ring's (io_uring, Linux 5.1).
        if worker.tap_reader.is_none() {
            return;
        }
        worker.sessions[0].tx.truncate(1);
        let (fd, sender) = UnixDatagram::pair().unwrap();
        fd.set_nonblocking(true).unwrap();
        worker
            .reactor
            .remove(worker.sessions[0].tap.as_ref().unwrap().as_fd())
            .unwrap();
        worker
            .attach_tap(0, TapQueue::test_fd(fd.into(), true))
            .unwrap();
        let mut input = udp::frame(false, 65530, &[7; 10000]);
        let mut header = udp::partial(&mut input, false);
        header[1] = 5;
        header[4..6].copy_from_slice(&1u16.to_ne_bytes());
        sender
            .send(&[header.as_slice(), input.as_slice()].concat())
            .unwrap();
        worker.read_tap(0, Duration::ZERO).unwrap();
        assert_eq!(worker.sessions[0].tap_read_limit, 1);
        let source = *worker.sessions[0].tap_inputs.front().unwrap();
        let pointer = worker.frames.source(source).unwrap().bytes.as_ptr();
        for _ in 0..frames::CAPACITY / BATCH_SIZE {
            if !worker.drain_tap_inputs(Duration::ZERO).unwrap() {
                break;
            }
        }
        let quota = worker.frame_quota(worker.sessions[0].tx_workers);
        assert_eq!(pending(&worker).len(), quota - 1);
        assert_eq!(worker.sessions[0].tx_retained, quota);
        assert_eq!(worker.sessions[0].tx_bytes, input.len());
        assert_eq!(worker.free.len(), BUFFERS - 1);
        assert!(!worker.drain_tap_inputs(Duration::ZERO).unwrap());
        for sequence in 0..64 {
            let index = pop_pending(&mut worker).unwrap();
            let frame = worker.frames.frame(index).unwrap();
            assert_eq!(frame.id, (1 << 48) | (sequence + 1));
            let spans = worker.frames.input(index).unwrap();
            assert_eq!(
                spans.bytes.as_ptr(),
                pointer.wrapping_add(42 + sequence as usize)
            );
            assert_eq!(
                frame_bytes(&worker, index),
                udp::frame(false, 65530u16.wrapping_add(sequence as u16), &[7])
            );
            worker.release_frame(index).unwrap();
        }
        worker.drain_tap_inputs(Duration::ZERO).unwrap();
        assert_eq!(pending(&worker).len(), quota - 1);
        assert_eq!(worker.free.len(), BUFFERS - 1);
        worker.drain_tap_inputs(reassembly::FRAME_LIFETIME).unwrap();
        assert!(worker.sessions[0].tap_inputs.is_empty());
        while !pending(&worker).is_empty() {
            worker.flush_frames(reassembly::FRAME_LIFETIME).unwrap();
        }
        assert_eq!(worker.counters.expired_frames, 10000 - 64);
        assert_eq!(worker.sessions[0].tx_retained, 0);
        assert_eq!(worker.sessions[0].tx_bytes, 0);
        assert_eq!(worker.frames.available(), frames::CAPACITY);
        assert_eq!(worker.free.len(), BUFFERS);
        assert_eq!(worker.counters.queue_drops, 0);
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn blocked_transmit_expiry_is_bounded_and_cancels_prepared_references() {
        let (mut worker, _) = receive_worker();
        let rx = ReceiveSocket::bind("[::1]:40001".parse().unwrap(), None).unwrap();
        worker.transmit[0].paths[0].lanes[0].socket =
            Some(TransmitSocket::connect(&rx, rx.local_addr()).unwrap());
        worker.transmit[0].paths[0].lanes[0].blocked = true;
        for index in 0..193 {
            let mut buffer = worker.free.pop().unwrap();
            buffer.session = 0;
            buffer.lane = 0;
            buffer.tag = 1;
            buffer.length = 60;
            buffer.deadline = Duration::from_millis(if index % 2 == 0 { 100 } else { 200 });
            buffer.tx_reserved = true;
            worker.sessions[0].tx_retained += 1;
            worker.sessions[0].tx_bytes += buffer.length;
            worker.input_frame(buffer, Duration::ZERO).unwrap();
        }
        worker.flush_frames(Duration::ZERO).unwrap();
        let mut batch = worker.sessions[0].batches[0].take().unwrap();
        assert_eq!(batch.len, BATCH_SIZE);
        batch
            .prepare(
                worker.sessions[0].tx[0].as_mut().unwrap(),
                &worker.frames,
                BASE_UDP_PAYLOAD,
            )
            .unwrap();
        assert!(!batch.plan.is_empty());
        worker.sessions[0].batches[0] = Some(batch);
        let early = Duration::from_millis(100) - Duration::from_nanos(1);
        assert!(!worker.expire_frames(early).unwrap());
        assert_eq!(worker.counters.expired_frames, 0);
        assert!(worker.expire_frames(Duration::from_millis(100)).unwrap());
        assert_eq!(worker.counters.expired_frames, BATCH_SIZE as u64);
        assert!(
            worker.sessions[0].batches[0]
                .as_ref()
                .unwrap()
                .plan
                .is_empty()
        );
        assert!(!worker.expire_frames(Duration::from_millis(100)).unwrap());
        assert_eq!(worker.counters.expired_frames, 97);
        let batch = worker.sessions[0].batches[0].as_ref().unwrap();
        let remaining: Vec<_> = batch.frames[..batch.len]
            .iter()
            .flatten()
            .copied()
            .chain(batch.pending.iter(&worker.frames))
            .map(|index| worker.frames.frame(index).unwrap().id & ((1 << 48) - 1))
            .collect();
        assert_eq!(remaining, (2..=192).step_by(2).collect::<Vec<_>>());
        assert_eq!(worker.frames.deadline(), Some(Duration::from_millis(200)));
        assert!(worker.expire_frames(Duration::from_millis(200)).unwrap());
        assert!(!worker.expire_frames(Duration::from_millis(200)).unwrap());
        worker.flush_frames(Duration::from_millis(200)).unwrap();
        assert!(worker.ready.is_empty());
        assert_eq!(worker.sessions[0].tx_ready, 0);
        assert_eq!(worker.frames.deadline(), None);
        assert_eq!(worker.counters.expired_frames, 193);
        assert_eq!(worker.sessions[0].tx_retained, 0);
        assert_eq!(worker.sessions[0].tx_bytes, 0);
        assert_eq!(worker.free.len(), BUFFERS);
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn full_expired_batches_share_one_cleanup_budget() {
        let (mut worker, _) = receive_worker();
        worker
            .command(1, worker.sessions[0].installed.unwrap(), 0)
            .unwrap();
        let rx = ReceiveSocket::bind("[::1]:40001".parse().unwrap(), None).unwrap();
        worker.transmit[0].paths[0].lanes[0].socket =
            Some(TransmitSocket::connect(&rx, rx.local_addr()).unwrap());
        worker.transmit[0].paths[0].lanes[0].blocked = true;
        for session in 0..2 {
            for _ in 0..BATCH_SIZE {
                let mut buffer = worker.free.pop().unwrap();
                buffer.session = session;
                buffer.lane = 0;
                buffer.tag = 1;
                buffer.length = 60;
                buffer.deadline = Duration::from_millis(100);
                buffer.tx_reserved = true;
                worker.sessions[session].tx_retained += 1;
                worker.sessions[session].tx_bytes += buffer.length;
                worker.input_frame(buffer, Duration::ZERO).unwrap();
            }
            assert!(!worker.flush_frames(Duration::ZERO).unwrap());
        }
        for session in &worker.sessions {
            let batch = session.batches[0].as_ref().unwrap();
            assert_eq!(batch.len, BATCH_SIZE);
            assert!(batch.pending.is_empty());
        }
        worker.transmit[0].paths[0].lanes[0].blocked = false;
        assert!(worker.flush_frames(Duration::from_millis(100)).unwrap());
        assert_eq!(worker.counters.expired_frames, BATCH_SIZE as u64);
        let mut bytes = [0; BASE_UDP_PAYLOAD];
        assert_eq!(
            rx.recv(&mut bytes).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(!worker.flush_frames(Duration::from_millis(100)).unwrap());
        assert_eq!(worker.counters.expired_frames, (2 * BATCH_SIZE) as u64);
        assert!(worker.ready.is_empty());
        assert_eq!(worker.free.len(), BUFFERS);
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn transmit_fifo_survives_arrivals_between_bounded_turns() {
        for expired in [0, 65, 97] {
            let (mut worker, _) = receive_worker();
            let rx = ReceiveSocket::bind("[::1]:40001".parse().unwrap(), None).unwrap();
            worker.transmit[0].paths[0].lanes[0].socket =
                Some(TransmitSocket::connect(&rx, rx.local_addr()).unwrap());
            worker.transmit[0].paths[0].lanes[0].blocked = true;
            for _ in 0..120 {
                let mut frame = worker.free.pop().unwrap();
                frame.tag = 1;
                frame.length = 60;
                frame.deadline = Duration::from_secs(1);
                worker.input_frame(frame, Duration::ZERO).unwrap();
            }
            for index in 0..32 {
                let frame = pop_pending(&mut worker);
                worker.sessions[0].batches[0].as_mut().unwrap().frames[index] = frame;
            }
            worker.sessions[0].batches[0].as_mut().unwrap().len = 32;
            worker.flush_frames(Duration::ZERO).unwrap();
            assert_eq!(worker.sessions[0].batches[0].as_ref().unwrap().len, 64);
            worker.transmit[0].paths[0].lanes[0].blocked = false;
            let mut batch = worker.sessions[0].batches[0].take().unwrap();
            worker
                .flush_batch(0, 0, &mut batch, Duration::ZERO)
                .unwrap();
            assert_eq!(batch.len, 0);
            worker.sessions[0].batches[0] = Some(batch);
            for _ in 0..43 {
                let mut frame = worker.free.pop().unwrap();
                frame.tag = 1;
                frame.length = 60;
                frame.deadline = Duration::from_secs(1);
                worker.input_frame(frame, Duration::ZERO).unwrap();
            }
            let now = Duration::from_millis(10);
            if expired != 0 {
                let index = pending(&worker)
                    .into_iter()
                    .find(|&index| worker.frames.frame(index).unwrap().id == (1 << 48) | expired)
                    .unwrap();
                worker.frames.set_deadline(index, now);
            }
            let mut received = Vec::new();
            let mut bytes = [0; BASE_UDP_PAYLOAD];
            for _ in 0..12 {
                worker.flush_frames(now).unwrap();
                while let Ok((length, _)) = rx.recv(&mut bytes) {
                    for record in Datagram::decode(&bytes[..length]).unwrap().records() {
                        if let Record::Data {
                            frame_id,
                            offset: 0,
                            ..
                        } = record
                        {
                            received.push(frame_id & ((1 << 48) - 1));
                        }
                    }
                }
            }
            assert_eq!(
                received,
                (1..=163).filter(|id| *id != expired).collect::<Vec<_>>()
            );
            assert!(worker.ready.is_empty());
            assert_eq!(worker.sessions[0].tx_retained, 0);
            assert_eq!(worker.free.len(), BUFFERS);
        }
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn transmit_frame_budget_rotates_between_backlogged_lanes() {
        let (mut worker, _) = receive_worker();
        worker
            .command(1, worker.sessions[0].installed.unwrap(), 0)
            .unwrap();
        for (session, count) in [(0, 128), (1, 64)] {
            for _ in 0..count {
                let mut frame = worker.free.pop().unwrap();
                frame.session = session;
                frame.tag = 1;
                frame.length = 60;
                frame.deadline = Duration::from_secs(1);
                worker.input_frame(frame, Duration::ZERO).unwrap();
            }
        }
        worker.flush_frames(Duration::ZERO).unwrap();
        assert_eq!(
            worker.sessions[0].batches[0]
                .as_ref()
                .unwrap()
                .pending
                .len(),
            64
        );
        assert_eq!(
            worker.sessions[1].batches[0]
                .as_ref()
                .unwrap()
                .pending
                .len(),
            64
        );
        worker.flush_frames(Duration::ZERO).unwrap();
        assert_eq!(
            worker.sessions[0].batches[0]
                .as_ref()
                .unwrap()
                .pending
                .len(),
            64
        );
        assert!(
            worker.sessions[1].batches[0]
                .as_ref()
                .unwrap()
                .pending
                .is_empty()
        );
        worker.flush_frames(Duration::ZERO).unwrap();
        assert!(worker.ready.is_empty());
        assert_eq!(worker.free.len(), BUFFERS);
    }

    fn frame_bytes(worker: &super::Worker, id: usize) -> Vec<u8> {
        let input = worker.frames.input(id).unwrap();
        [input.header, input.bytes].concat()
    }
    use super::*;

    // Datagram sockets give deterministic full-write/WouldBlock behavior without
    // depending on the kernel's TAP ingress drop policy.
    pub(super) fn receive_worker() -> (Worker, std::os::unix::net::UnixDatagram) {
        let (shared, [mut worker, _]) = test_workers();
        let params = wire::Params {
            port: 40000,
            max_frame_len: 9022,
            mandatory_features: 0,
            optional_features: 0,
        };
        let connection = Connection {
            role: handshake::Role::Initiator,
            initiator: Tag::new(1).unwrap(),
            responder: Tag::new(2).unwrap(),
            local: params,
            peer: wire::Params {
                port: 40001,
                ..params
            },
            max_frame_len: 9022,
        };
        worker
            .command(
                0,
                Command {
                    generation: 1,
                    phase: Phase::Install,
                    connection: Some(connection),
                },
                0,
            )
            .unwrap();
        let mut lane = worker.sessions[0].free.pop().unwrap();
        lane.reset(7, 9022).unwrap();
        worker.sessions[0].put_rx_at(0, lane).unwrap();
        worker.sessions[0].rx_index[7] = 1;
        shared.owners[0][7].store(1, Ordering::Release);
        worker.install_rx_counters(0, 0);
        let (tx, rx) = std::os::unix::net::UnixDatagram::pair().unwrap();
        tx.set_nonblocking(true).unwrap();
        rx.set_nonblocking(true).unwrap();
        worker
            .attach_tap(0, TapQueue::test_fd(tx.into(), false))
            .unwrap();
        (worker, rx)
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn io_boundary_time_rejects_expired_frames_and_dates_probe_proofs() {
        let (mut worker, _tap) = receive_worker();
        let rx = ReceiveSocket::bind("[::1]:40001".parse().unwrap(), None).unwrap();
        worker.transmit[0].paths[0].lanes[0].socket =
            Some(TransmitSocket::connect(&rx, rx.local_addr()).unwrap());
        worker.io_time = Some(|_| Ok(Duration::from_millis(10)));
        let mut frame = worker.free.pop().unwrap();
        frame.session = 0;
        frame.lane = 0;
        frame.tag = 1;
        frame.length = 60;
        frame.deadline = Duration::from_millis(10);
        frame.tx_reserved = true;
        worker.sessions[0].tx_retained += 1;
        worker.sessions[0].tx_bytes += frame.length;
        worker.input_frame(frame, Duration::ZERO).unwrap();
        worker.flush_frames(Duration::ZERO).unwrap();
        let mut bytes = [0; BASE_UDP_PAYLOAD];
        assert_eq!(
            rx.recv(&mut bytes).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(!worker.transmit[0].paths[0].lanes[0].blocked);
        assert_eq!(worker.counters.socket_errors, 0);
        assert_eq!(worker.counters.tx_outer_bytes, 0);
        worker.expire_frames(Duration::from_millis(10)).unwrap();
        assert_eq!(worker.sessions[0].totals.expired_frames, 1);
        assert_eq!(worker.sessions[0].tx_retained, 0);

        let size = worker.transmit[0].paths[0].lanes[0]
            .mtu
            .poll(Duration::ZERO)
            .unwrap();
        worker
            .send_mtu_probe(0, 0, 0, 0, size, Duration::ZERO)
            .unwrap();
        let length = rx.recv(&mut bytes).unwrap().0;
        assert_eq!(length, size);
        let mtu = &worker.transmit[0].paths[0].lanes[0].mtu;
        assert_eq!(mtu.probes(Duration::ZERO).count(), 0);
        assert_eq!(mtu.probes(Duration::from_millis(10)).count(), 1);
        // An early duplicate probe cannot panic or create an invalid proof.
        worker
            .send_mtu_probe(0, 0, 0, 0, size, Duration::ZERO)
            .unwrap();
        assert_eq!(
            worker.transmit[0].paths[0].lanes[0]
                .mtu
                .probes(Duration::from_millis(10))
                .count(),
            1
        );
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn delayed_handshake_uses_submission_time_and_rechecks_expiry() {
        let (_, [mut worker, _]) = test_workers();
        let rx = ReceiveSocket::bind("[::1]:40001".parse().unwrap(), None).unwrap();
        worker.transmit[0].paths[0].lanes[0].socket =
            Some(TransmitSocket::connect(&rx, rx.local_addr()).unwrap());
        worker.shared.bound[0].store(3, Ordering::Release);
        let effects = worker.controls[0]
            .state
            .on_timer(Duration::ZERO, Tag::new(9))
            .unwrap();
        worker.effects(0, effects, Duration::ZERO).unwrap();
        worker.io_time = Some(|_| Ok(Duration::from_millis(50)));
        worker.flush_handshake(0, Duration::ZERO).unwrap();
        assert_eq!(
            worker.controls[0].state.deadline(),
            Some(Duration::from_millis(1050))
        );
        let mut bytes = [0; BASE_UDP_PAYLOAD];
        rx.recv(&mut bytes).unwrap();
        let effects = worker.controls[0]
            .state
            .on_timer(Duration::from_secs(2), None)
            .unwrap();
        worker.effects(0, effects, Duration::from_secs(2)).unwrap();
        assert!(worker.controls[0].pending_send.is_some());
        worker.io_time = Some(|_| Ok(Duration::from_secs(10)));
        worker.flush_handshake(0, Duration::from_secs(2)).unwrap();
        assert_eq!(
            rx.recv(&mut bytes).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(worker.counters.socket_errors, 0);
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn shared_control_budget_defers_handshakes_and_counts_only_successful_sends() {
        let (mut worker, _) = receive_worker();
        worker
            .command(1, worker.sessions[0].installed.unwrap(), 0)
            .unwrap();
        let rx = ReceiveSocket::bind("[::1]:40001".parse().unwrap(), None).unwrap();
        worker.transmit[0].paths[0].lanes[0].socket =
            Some(TransmitSocket::connect(&rx, rx.local_addr()).unwrap());
        worker.shared.bound[0].store(3, Ordering::Release);
        worker.setup_due = Duration::MAX;
        worker.mtu_due = Duration::MAX;
        for control in &mut worker.controls {
            control.retry = Duration::MAX;
            control.probe_due = Duration::MAX;
        }
        let now = Duration::ZERO;
        let reply = Record::ProbeReply {
            lane: 7,
            packet_number: 1,
            payload_len: 52,
        };
        let mut charged = 0;
        let mut bytes = [0; BASE_UDP_PAYLOAD];
        for session in (0..16).map(|index| index % 2) {
            let (_, length, _) = worker.send_record(session, reply, now).unwrap().unwrap();
            charged += u64::from(length) + 48;
            assert_eq!(rx.recv(&mut bytes).unwrap().0, usize::from(length));
        }
        assert!(worker.send_record(1, reply, now).unwrap().is_none());
        assert_eq!(worker.counters.tx_outer_bytes, charged);
        assert_eq!(worker.counters.socket_errors, 0);
        assert_eq!(
            rx.recv(&mut bytes).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );

        let effects = worker.controls[0].state.on_timer(now, Tag::new(9)).unwrap();
        worker.effects(0, effects, now).unwrap();
        worker.flush_control(now).unwrap();
        assert!(worker.controls[0].pending_send.is_some());
        let due = worker.control_budgets[0].deadline().unwrap();
        assert_eq!(worker.deadline(now), Some(due));
        worker.timers(due - Duration::from_nanos(1)).unwrap();
        worker.flush_control(due - Duration::from_nanos(1)).unwrap();
        assert!(worker.controls[0].pending_send.is_some());
        assert_eq!(worker.counters.tx_outer_bytes, charged);
        worker.timers(due).unwrap();
        worker.flush_control(due).unwrap();
        assert!(worker.controls[0].pending_send.is_none());
        let length = rx.recv(&mut bytes).unwrap().0;
        assert!(matches!(
            Datagram::decode(&bytes[..length]).unwrap().records().next(),
            Some(Record::Hello { initiator: 9, .. })
        ));
        assert_eq!(worker.counters.tx_outer_bytes, charged + length as u64 + 48);
        assert_eq!(
            worker.controls[0].state.deadline(),
            Some(due + Duration::from_secs(1))
        );
        assert_eq!(
            rx.recv(&mut bytes).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(worker.counters.socket_errors, 0);
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn queued_handshakes_expire_and_socket_retry_preserves_the_flight() {
        let (_, [mut worker, other]) = test_workers();
        assert!(other.control_budgets.is_empty());
        worker.shared.bound[0].store(3, Ordering::Release);
        let now = Duration::ZERO;
        let effects = worker.controls[0].state.on_timer(now, Tag::new(9)).unwrap();
        worker.effects(0, effects, now).unwrap();
        worker.flush_control(now).unwrap();
        assert!(worker.controls[0].pending_send.is_some());
        assert_eq!(worker.controls[0].send_due, RETRY);
        let rx = ReceiveSocket::bind("[::1]:40001".parse().unwrap(), None).unwrap();
        worker.transmit[0].paths[0].lanes[0].socket =
            Some(TransmitSocket::connect(&rx, rx.local_addr()).unwrap());
        worker.flush_control(Duration::from_secs(10)).unwrap();
        assert!(worker.controls[0].pending_send.is_none());
        let mut bytes = [0; BASE_UDP_PAYLOAD];
        assert_eq!(
            rx.recv(&mut bytes).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(worker.counters.tx_outer_bytes, 0);

        let now = Duration::from_secs(11);
        let effects = worker.controls[0]
            .state
            .on_timer(now, Tag::new(10))
            .unwrap();
        worker.effects(0, effects, now).unwrap();
        worker.flush_control(now).unwrap();
        assert!(worker.controls[0].pending_send.is_none());
        let length = rx.recv(&mut bytes).unwrap().0;
        assert!(matches!(
            Datagram::decode(&bytes[..length]).unwrap().records().next(),
            Some(Record::Hello { initiator: 10, .. })
        ));
        assert_eq!(worker.counters.tx_outer_bytes, length as u64 + 48);
    }

    pub(super) fn receive_bytes(number: u64, records: &[Record<'_>], output: &mut [u8]) -> usize {
        wire::encode_datagram(
            Header {
                cookie: crate::UnquicUuid::from_bytes([1; 16]),
                receive_tag: 1,
                lane: 7,
                record_area_len: 0,
                packet_number: number,
            },
            records,
            output,
        )
        .unwrap()
    }

    pub(super) fn receive_piece(sequence: u64, offset: u32, bytes: &[u8]) -> Record<'_> {
        Record::Data {
            frame_id: (7 << 48) | sequence,
            total_len: 60,
            offset,
            bytes,
            offload: false,
            partial: false,
            striped: false,
        }
    }

    #[test]
    fn striped_frames_reach_the_tap_in_stripe_order_through_their_writer() {
        let (mut worker, tap) = receive_worker();
        worker.sessions[0].stripes = Some(Box::new(Stripes::new(2)));
        worker.sessions[0].rx[0]
            .as_mut()
            .unwrap()
            .accept_striped_flows(true);
        // Stripe 2's writer is worker 0 of two, this one.
        let frame = |number: u16, sequence: u64, fill: u8| {
            let mut frame = ((u64::from(number) << 48) | sequence)
                .to_be_bytes()
                .to_vec();
            frame.extend_from_slice(&[fill; 60]);
            frame
        };
        let striped = |id: u64, frame: &[u8]| -> Vec<u8> {
            let mut bytes = vec![0; BASE_UDP_PAYLOAD];
            let length = receive_bytes(
                id,
                &[Record::Data {
                    frame_id: (7 << 48) | id,
                    total_len: frame.len() as u32,
                    offset: 0,
                    bytes: frame,
                    offload: false,
                    partial: false,
                    striped: true,
                }],
                &mut bytes,
            );
            bytes.truncate(length);
            bytes
        };
        let admit = |worker: &mut Worker, datagram: &[u8]| {
            let datagram = Datagram::decode(datagram).unwrap();
            let lane = worker.sessions[0].rx[0].as_mut().unwrap();
            assert_eq!(lane.admit(&datagram, Duration::ZERO), Admission::Fresh);
        };
        let mut bytes = [0; BASE_UDP_PAYLOAD];
        // Stripe sequences 2, then an ordinary frame, then 1 and 3.
        admit(&mut worker, &striped(1, &frame(2, 2, 2)));
        let length = receive_bytes(2, &[receive_piece(2, 0, &[9; 60])], &mut bytes);
        admit(&mut worker, &bytes[..length]);
        admit(&mut worker, &striped(3, &frame(2, 1, 1)));
        worker.flush_taps(Duration::ZERO).unwrap();
        // Sequence 3 completed on lane 9, which another worker owns: it
        // arrives as a transfer.
        let mut transfer = worker.free.pop().unwrap();
        let mut used = 0;
        assert!(stripe::pack(
            &mut transfer.bytes,
            &mut used,
            &frame(2, 3, 3),
            false,
            9
        ));
        transfer.session = 0;
        transfer.length = used;
        worker.accept_stripes(transfer, Duration::ZERO);
        worker.flush_taps(Duration::ZERO).unwrap();
        let mut output = [0; 2048];
        let mut read = || tap.recv(&mut output).ok().map(|n| output[..n].to_vec());
        assert_eq!(read(), Some(vec![9; 60]));
        for fill in [1, 2, 3] {
            assert_eq!(read(), Some(vec![fill; 60]), "stripe sequence {fill}");
        }
        assert_eq!(read(), None);
        assert_eq!(worker.counters.rx_striped_frames, 2);
        // Lane 9 has only reached 3, so sequence 5 waits behind the missing
        // 4 until the hold limit.
        admit(&mut worker, &striped(5, &frame(2, 5, 5)));
        worker.flush_taps(Duration::from_millis(1)).unwrap();
        assert_eq!(read(), None);
        let due = worker.sessions[0].stripes.as_ref().unwrap().due;
        assert_eq!(due, Some(Duration::from_millis(1) + STRIPE_HOLD));
        worker.flush_taps(due.unwrap()).unwrap();
        assert_eq!(read(), Some(vec![5; 60]));
        // Every transfer buffer went back to the pool.
        assert_eq!(worker.free.len(), BUFFERS);
        // Stripe 1 belongs to worker 1: its frame waits in a transfer buffer
        // for that worker's queue, which this fixture does not connect.
        admit(&mut worker, &striped(6, &frame(1, 1, 7)));
        worker.flush_taps(due.unwrap()).unwrap();
        assert_eq!(read(), None);
        let stripes = worker.sessions[0].stripes.as_ref().unwrap();
        assert!(stripes.out[1].as_ref().is_some_and(|(_, used)| *used != 0));
        // Once the queue exists the buffer goes to worker 1 as one event.
        let (outgoing, mut incoming) = crate::spsc::channel();
        worker.outgoing[1] = Some(outgoing);
        worker.flush_taps(due.unwrap()).unwrap();
        let Some(Event::Stripe(buffer)) = incoming.try_pop() else {
            panic!("missing stripe transfer");
        };
        assert_eq!(buffer.session, 0);
        let entries: Vec<_> = stripe::entries(&buffer.bytes[..buffer.length]).collect();
        assert_eq!(entries.len(), 1);
        assert_eq!(
            wire::stripe_tag(&buffer.bytes[entries[0].0.clone()]),
            Some((1, 1))
        );
        assert!(worker.sessions[0].stripes.as_ref().unwrap().out[1].is_none());
        assert_eq!(worker.counters.stripe_unordered, 0);
        assert_eq!(worker.counters.rx_striped_frames, 4);
    }

    #[test]
    fn a_blocked_tap_keeps_striped_frames_queued_until_it_is_writable() {
        let (mut worker, tap) = receive_worker();
        worker.sessions[0].stripes = Some(Box::new(Stripes::new(2)));
        // Fill the simulated TAP's send queue.
        let queue = worker.sessions[0].tap.as_mut().unwrap();
        while queue.write_frame(&[0; 60]).is_ok() {}
        let mut transfer = worker.free.pop().unwrap();
        let mut used = 0;
        for sequence in 1..=3_u64 {
            let mut frame = ((2_u64 << 48) | sequence).to_be_bytes().to_vec();
            frame.extend_from_slice(&[sequence as u8; 60]);
            assert!(stripe::pack(
                &mut transfer.bytes,
                &mut used,
                &frame,
                false,
                7
            ));
        }
        transfer.session = 0;
        transfer.length = used;
        worker.accept_stripes(transfer, Duration::ZERO);
        // Nothing is dropped: the frames wait in the outbox with their buffer.
        let outbox = |worker: &Worker| worker.sessions[0].stripes.as_ref().unwrap().outbox.len();
        assert!(worker.sessions[0].tap_blocked);
        assert_eq!(outbox(&worker), 3);
        assert_eq!(worker.free.len(), BUFFERS - 1);
        worker.flush_taps(Duration::ZERO).unwrap();
        assert!(worker.sessions[0].tap_writable);
        assert_eq!(outbox(&worker), 3);
        // Once the queue drains and EPOLLOUT clears the block, they go out in order.
        let mut bytes = [0; 2048];
        while tap.recv(&mut bytes).is_ok() {}
        worker.sessions[0].tap_blocked = false;
        worker.flush_taps(Duration::ZERO).unwrap();
        for fill in 1..=3 {
            assert_eq!(tap.recv(&mut bytes).unwrap(), 60);
            assert_eq!(&bytes[..60], &[fill; 60]);
        }
        assert_eq!(outbox(&worker), 0);
        assert_eq!(worker.free.len(), BUFFERS);
        assert_eq!(worker.counters.stripe_drops, 0);
        assert_eq!(worker.counters.delivered_frame_bytes, 180);
    }

    #[test]
    fn stray_transfers_and_untagged_striped_frames_are_dropped_and_counted() {
        let (mut worker, tap) = receive_worker();
        // A transfer for a worker without striped-flow state returns its buffer.
        let mut buffer = worker.free.pop().unwrap();
        let mut used = 0;
        let mut frame = ((2_u64 << 48) | 1).to_be_bytes().to_vec();
        frame.extend_from_slice(&[1; 60]);
        assert!(stripe::pack(&mut buffer.bytes, &mut used, &frame, false, 7));
        buffer.session = 0;
        buffer.length = used;
        worker.accept_stripes(buffer, Duration::ZERO);
        assert_eq!(worker.counters.stripe_drops, 1);
        assert_eq!(worker.free.len(), BUFFERS);
        // A striped frame whose tag has sequence zero cannot be ordered.
        worker.sessions[0].stripes = Some(Box::new(Stripes::new(2)));
        let lane = worker.sessions[0].rx[0].as_mut().unwrap();
        lane.accept_striped_flows(true);
        let untagged = [&(2_u64 << 48).to_be_bytes()[..], &[3; 60]].concat();
        let mut bytes = [0; BASE_UDP_PAYLOAD];
        let length = receive_bytes(
            1,
            &[Record::Data {
                frame_id: (7 << 48) | 1,
                total_len: untagged.len() as u32,
                offset: 0,
                bytes: &untagged,
                offload: false,
                partial: false,
                striped: true,
            }],
            &mut bytes,
        );
        let datagram = Datagram::decode(&bytes[..length]).unwrap();
        assert_eq!(lane.admit(&datagram, Duration::ZERO), Admission::Fresh);
        worker.flush_taps(Duration::ZERO).unwrap();
        assert_eq!(worker.counters.stripe_drops, 2);
        assert_eq!(
            worker.sessions[0].rx[0].as_ref().unwrap().retained_frames(),
            0
        );
        let mut output = [0; 256];
        assert!(tap.recv(&mut output).is_err());
    }

    #[test]
    fn flush_and_totals_reach_a_lane_in_the_last_slot() {
        let (mut worker, tap) = receive_worker();
        let last = LANES - 1;
        let lane = worker.sessions[0].take_rx(0).unwrap();
        worker.sessions[0].put_rx_at(last, lane).unwrap();
        assert_eq!(worker.sessions[0].rx_occupied, 1 << last);
        // One whole frame and the first half of another.
        let mut bytes = [0; BASE_UDP_PAYLOAD];
        for (number, record) in [receive_piece(1, 0, &[1; 60]), receive_piece(2, 0, &[2; 30])]
            .into_iter()
            .enumerate()
        {
            let length = receive_bytes(number as u64 + 1, &[record], &mut bytes);
            let datagram = Datagram::decode(&bytes[..length]).unwrap();
            let lane = worker.sessions[0].rx[last].as_mut().unwrap();
            assert_eq!(lane.admit(&datagram, Duration::ZERO), Admission::Fresh);
        }
        // The fixture has other timers due at once, so the lane's ACK shows
        // only as an upper bound on the worker's deadline.
        assert!(worker.deadline(Duration::ZERO) <= Some(crate::ack::DELAY));
        worker.flush_taps(Duration::ZERO).unwrap();
        let mut output = [0; 256];
        assert_eq!(tap.recv(&mut output).unwrap(), 60);
        // The half frame stays and is counted, until it expires.
        assert_eq!(worker.sessions[0].totals.reassembly_frames, 1);
        assert_eq!(worker.sessions[0].totals.reassembly_bytes, 60);
        worker.flush_taps(reassembly::FRAME_LIFETIME).unwrap();
        assert_eq!(worker.sessions[0].totals.reassembly_frames, 0);
        assert_eq!(worker.sessions[0].totals.reassembly_bytes, 0);
        assert_eq!(worker.sessions[0].totals.expired_frames, 1);
    }

    #[test]
    fn offload_frames_reach_the_tap_in_order_between_ordinary_frames() {
        use crate::tap::test_common::udp;
        let (mut worker, tap) = receive_worker();
        let expected = udp::frame(false, 5, &[9; 200]);
        let mut inner = expected.clone();
        let mut descriptor = udp::partial(&mut inner, false);
        for at in [2, 4, 6, 8] {
            let value = u16::from_ne_bytes([descriptor[at], descriptor[at + 1]]);
            descriptor[at..at + 2].copy_from_slice(&value.to_be_bytes());
        }
        let frame = [&descriptor[..], &inner].concat();
        let mut bad = frame.clone();
        bad[0] = 2;
        let offload = |sequence: u64, bytes| Record::Data {
            frame_id: (7 << 48) | sequence,
            total_len: frame.len() as u32,
            offset: 0,
            bytes,
            offload: true,
            partial: false,
            striped: false,
        };
        let mut bytes = [0; BASE_UDP_PAYLOAD];
        let lane = worker.sessions[0].rx[0].as_mut().unwrap();
        let length = receive_bytes(1, &[offload(2, &frame)], &mut bytes);
        let datagram = Datagram::decode(&bytes[..length]).unwrap();
        assert_eq!(lane.admit(&datagram, Duration::ZERO), Admission::Invalid);
        lane.accept_offload_frames(true);
        for (number, record) in [
            receive_piece(1, 0, &[1; 60]),
            offload(2, &frame),
            offload(3, &bad),
            receive_piece(4, 0, &[4; 60]),
        ]
        .into_iter()
        .enumerate()
        {
            let length = receive_bytes(number as u64 + 1, &[record], &mut bytes);
            let datagram = Datagram::decode(&bytes[..length]).unwrap();
            assert_eq!(lane.admit(&datagram, Duration::ZERO), Admission::Fresh);
        }
        assert!(!worker.flush_rx(0, 0, Duration::ZERO));
        let mut output = [0; 2048];
        // This queue has no virtio headers, so the partial checksum completes here.
        for want in [&[1; 60][..], &expected, &[4; 60]] {
            let n = tap.recv(&mut output).unwrap();
            assert_eq!(&output[..n], want);
        }
        assert_eq!(
            tap.recv(&mut output).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(worker.counters.tap_errors, 1);
        // The bad frame failed this daemon's own check, so no errno goes with it.
        assert_eq!(worker.counters.tap_error_code, 0);
        assert_eq!(
            worker.sessions[0].rx[0].as_ref().unwrap().retained_frames(),
            0
        );
        // A write the kernel refuses leaves its errno beside the count.
        drop(tap);
        let length = receive_bytes(5, &[receive_piece(5, 0, &[5; 60])], &mut bytes);
        let datagram = Datagram::decode(&bytes[..length]).unwrap();
        let lane = worker.sessions[0].rx[0].as_mut().unwrap();
        assert_eq!(lane.admit(&datagram, Duration::ZERO), Admission::Fresh);
        worker.flush_rx(0, 0, Duration::ZERO);
        assert_eq!(worker.counters.tap_errors, 2);
        let code = worker.counters.tap_error_code;
        assert!(
            [libc::ECONNREFUSED, libc::EPIPE, libc::ENOTCONN].contains(&(code as i32)),
            "{code}"
        );
        assert_eq!(worker.sessions[0].totals.tap_error_code, code);
        assert_eq!(worker.sessions[0].rx_totals[0].tap_error_code, code);
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn receive_group_retries_binds_and_retains_sockets_when_handoff_is_full() {
        let (shared, mut workers) = test_workers();
        let (tx, rx) = crate::spsc::channel();
        workers[0].outgoing[1] = Some(tx);
        workers[1].incoming[0] = Some(rx);
        let occupied = std::net::UdpSocket::bind("[::1]:40000").unwrap();
        workers[0].setup(Duration::ZERO).unwrap();
        assert!(workers[0].receive[0].is_none());
        assert!(workers[0].pending_receive.is_empty());
        assert_eq!(shared.bound[0].load(Ordering::Acquire), 0);
        drop(occupied);
        for _ in 0..crate::spsc::CAPACITY {
            assert!(
                workers[0]
                    .push(
                        1,
                        Event::ProbeFeedback {
                            session: 0,
                            tag: 0,
                            lane: 1,
                            packet: 0,
                            length: 0,
                        }
                    )
                    .is_ok()
            );
        }
        workers[0].setup(Duration::from_secs(1)).unwrap();
        assert!(workers[0].receive[0].is_some());
        assert_eq!(workers[0].pending_receive.len(), 1);
        assert!(!shared.peer_bound(0));
        assert!(workers[0].distribute_receivers());
        assert_eq!(workers[0].pending_receive.len(), 1);
        for _ in 0..32 {
            workers[1].drain_queues(Duration::from_secs(1)).unwrap();
            workers[0].distribute_receivers();
        }
        assert!(workers[0].pending_receive.is_empty());
        assert!(workers[1].receive[0].is_some());
        assert!(shared.peer_bound(0));
        assert_eq!(workers[0].counters.queue_drops, 0);
        assert_eq!(workers[1].counters.queue_drops, 0);
        let descriptors: Vec<_> = workers
            .iter()
            .map(|w| w.receive[0].as_ref().unwrap().as_fd().as_raw_fd())
            .collect();
        for worker in &mut workers {
            worker.setup(Duration::from_secs(2)).unwrap();
        }
        assert_eq!(
            descriptors,
            workers
                .iter()
                .map(|w| w.receive[0].as_ref().unwrap().as_fd().as_raw_fd())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn registration_precedes_already_queued_direct_packets() {
        let (first, _tap) = receive_worker();
        let mut second = Worker::new(1, Arc::clone(&first.shared), Control::new()).unwrap();
        second.io_time = Some(Ok);
        second.unpaced_fixture = true;
        second
            .command(
                0,
                Command {
                    generation: 1,
                    phase: Phase::Install,
                    connection: first.sessions[0].connection,
                },
                0,
            )
            .unwrap();
        let mut workers = [first, second];
        for from in 0..2 {
            let (tx, rx) = crate::spsc::channel();
            workers[from].outgoing[1 - from] = Some(tx);
            workers[1 - from].incoming[from] = Some(rx);
        }
        let lane = 9_u16;
        let packet = |worker: &mut Worker, sequence: u64| {
            let mut buffer = worker.free.pop().unwrap();
            buffer.length = wire::encode_datagram(
                Header {
                    cookie: crate::UnquicUuid::from_bytes([1; 16]),
                    receive_tag: 1,
                    lane,
                    packet_number: sequence,
                    record_area_len: 0,
                },
                &[Record::Data {
                    frame_id: (u64::from(lane) << 48) | sequence,
                    total_len: 60,
                    offset: 0,
                    bytes: &[sequence as u8; 60],
                    offload: false,
                    partial: false,
                    striped: false,
                }],
                &mut buffer.bytes,
            )
            .unwrap();
            buffer
        };
        // The socket owner forwards the first packet while its lane is unregistered.
        let first = packet(&mut workers[1], 1);
        workers[1].received.push_back(first);
        workers[1].drain_packets(Duration::ZERO).unwrap();
        workers[0].drain_queues(Duration::ZERO).unwrap();
        workers[0].drain_packets(Duration::ZERO).unwrap();
        assert_eq!(
            workers[0].shared.owners[0][usize::from(lane)].load(Ordering::Acquire),
            2
        );
        assert_eq!(workers[1].sessions[0].rx_index[usize::from(lane)], 0);
        // A direct receive can already be queued when Register arrives from worker zero.
        let second = packet(&mut workers[1], 2);
        workers[1].received.push_back(second);
        workers[1].drain_queues(Duration::ZERO).unwrap();
        workers[1].drain_packets(Duration::ZERO).unwrap();
        let slot = usize::from(workers[1].sessions[0].rx_index[usize::from(lane)] - 1);
        let receiver = workers[1].sessions[0].rx[slot].as_mut().unwrap();
        for sequence in [1_u64, 2] {
            let frame = receiver.front(Duration::ZERO).unwrap();
            assert_eq!(frame.id, (u64::from(lane) << 48) | sequence);
            assert_eq!(frame.bytes, &[sequence as u8; 60]);
            assert!(receiver.finish_front());
        }
        assert!(receiver.front(Duration::ZERO).is_none());
        assert_eq!(workers[1].counters.queue_drops, 0);
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn a_rotated_receive_lane_moves_to_its_new_owner_with_its_frames() {
        let (first, _tap) = receive_worker();
        let mut second = Worker::new(1, Arc::clone(&first.shared), Control::new()).unwrap();
        second.io_time = Some(Ok);
        second.unpaced_fixture = true;
        second
            .command(
                0,
                Command {
                    generation: 1,
                    phase: Phase::Install,
                    connection: first.sessions[0].connection,
                },
                0,
            )
            .unwrap();
        let mut workers = [first, second];
        for from in 0..2 {
            let (tx, rx) = crate::spsc::channel();
            workers[from].outgoing[1 - from] = Some(tx);
            workers[1 - from].incoming[from] = Some(rx);
        }
        let lane = 9_u16;
        let id = usize::from(lane);
        let packet = |worker: &mut Worker, number: u64, sequence: u64| {
            let mut buffer = worker.free.pop().unwrap();
            buffer.length = wire::encode_datagram(
                Header {
                    cookie: crate::UnquicUuid::from_bytes([1; 16]),
                    receive_tag: 1,
                    lane,
                    packet_number: number,
                    record_area_len: 0,
                },
                &[Record::Data {
                    frame_id: (u64::from(lane) << 48) | sequence,
                    total_len: 60,
                    offset: 0,
                    bytes: &[sequence as u8; 60],
                    offload: false,
                    partial: false,
                    striped: false,
                }],
                &mut buffer.bytes,
            )
            .unwrap();
            buffer
        };
        let turn = |workers: &mut [Worker; 2]| {
            for worker in workers.iter_mut() {
                worker.drain_queues(Duration::ZERO).unwrap();
                worker.drain_packets(Duration::ZERO).unwrap();
            }
        };
        // Lane 9 registers on worker 1 and holds its first frame, which a
        // second packet then repeats.
        let first = packet(&mut workers[1], 1, 1);
        workers[1].received.push_back(first);
        workers[1].drain_packets(Duration::ZERO).unwrap();
        turn(&mut workers);
        turn(&mut workers);
        let repeat = packet(&mut workers[1], 2, 1);
        workers[1].received.push_back(repeat);
        workers[1].drain_packets(Duration::ZERO).unwrap();
        let slot = usize::from(workers[1].sessions[0].rx_index[id] - 1);
        let repeated = workers[1].sessions[0].rx[slot]
            .as_ref()
            .unwrap()
            .duplicate_pieces();
        assert_eq!(repeated, 1);
        let shared = Arc::clone(&workers[0].shared);
        let owner = &shared.owners[0][id];
        assert_eq!(owner.load(Ordering::Acquire), 2);
        assert_ne!(workers[1].sessions[0].rx_index[id], 0);
        // Without a rotation it stays.
        workers[1].hand_over().unwrap();
        assert_ne!(workers[1].sessions[0].rx_index[id], 0);
        // Rotated by one it is worker 0's, but a full queue keeps it here.
        shared.rotation[0].store(1, Ordering::Relaxed);
        let queue = workers[1].outgoing[0].take();
        workers[1].hand_over().unwrap();
        assert_ne!(workers[1].sessions[0].rx_index[id], 0);
        assert_eq!(owner.load(Ordering::Acquire), 2);
        workers[1].outgoing[0] = queue;
        workers[1].hand_over().unwrap();
        assert_eq!(workers[1].sessions[0].rx_index[id], 0);
        assert_eq!(workers[1].sessions[0].rx_occupied, 0);
        assert_eq!(owner.load(Ordering::Acquire), 1);
        // What the lane had counted stays with the old owner's totals.
        assert_eq!(workers[1].sessions[0].totals.duplicate_pieces, repeated);
        // A packet that still reaches the old owner follows the lane.
        let second = packet(&mut workers[1], 3, 2);
        workers[1].received.push_back(second);
        workers[1].drain_packets(Duration::ZERO).unwrap();
        turn(&mut workers);
        // Worker 0 keeps what is its own, lane 7 of the fixture included.
        workers[0].hand_over().unwrap();
        assert_eq!(workers[0].sessions[0].rx_occupied.count_ones(), 2);
        let slot = usize::from(workers[0].sessions[0].rx_index[id] - 1);
        // The new owner does not count the lane's history again.
        workers[0].refresh_rx_counters(0, slot);
        assert_eq!(workers[0].sessions[0].totals.duplicate_pieces, 0);
        assert_eq!(
            workers[0].sessions[0].rx_totals[slot].duplicate_pieces,
            repeated
        );
        let receiver = workers[0].sessions[0].rx[slot].as_mut().unwrap();
        for sequence in [1_u64, 2] {
            let frame = receiver.front(Duration::ZERO).unwrap();
            assert_eq!(frame.id, (u64::from(lane) << 48) | sequence);
            assert_eq!(frame.bytes, &[sequence as u8; 60]);
            assert!(receiver.finish_front());
        }
        assert!(receiver.front(Duration::ZERO).is_none());
        for worker in &workers {
            assert_eq!(worker.counters.queue_drops, 0);
        }
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn colliding_receive_flows_register_on_distinct_owners() {
        let (first, _tap) = receive_worker();
        let mut second = Worker::new(1, Arc::clone(&first.shared), Control::new()).unwrap();
        second.io_time = Some(Ok);
        second.unpaced_fixture = true;
        second
            .command(
                0,
                Command {
                    generation: 1,
                    phase: Phase::Install,
                    connection: first.sessions[0].connection,
                },
                0,
            )
            .unwrap();
        let mut workers = [first, second];
        for from in 0..2 {
            let (tx, rx) = crate::spsc::channel();
            workers[from].outgoing[1 - from] = Some(tx);
            workers[1 - from].incoming[from] = Some(rx);
        }
        // Both new lanes arrive on the same socket owner, as with reuseport collisions.
        for lane in [8_u16, 9] {
            let mut buffer = workers[0].free.pop().unwrap();
            buffer.length = wire::encode_datagram(
                Header {
                    cookie: crate::UnquicUuid::from_bytes([1; 16]),
                    receive_tag: 1,
                    lane,
                    packet_number: 1,
                    record_area_len: 0,
                },
                &[Record::Data {
                    frame_id: (u64::from(lane) << 48) | 1,
                    total_len: 60,
                    offset: 0,
                    bytes: &[5; 30],
                    offload: false,
                    partial: false,
                    striped: false,
                }],
                &mut buffer.bytes,
            )
            .unwrap();
            workers[0].received.push_back(buffer);
        }
        for _ in 0..4 {
            for worker in &mut workers {
                worker.drain_queues(Duration::ZERO).unwrap();
                worker.drain_packets(Duration::ZERO).unwrap();
                worker.flush_returns();
            }
        }
        for (lane, owner) in [(8, 0), (9, 1)] {
            assert_eq!(
                workers[0].shared.owners[0][lane].load(Ordering::Acquire),
                owner as u8 + 1
            );
            let slot = workers[owner].sessions[0].rx_index[lane];
            assert_ne!(slot, 0);
            assert_eq!(
                workers[owner].sessions[0].rx[usize::from(slot - 1)]
                    .as_ref()
                    .unwrap()
                    .retained_frames(),
                1
            );
        }
        assert_eq!(workers[0].free.len(), BUFFERS);
        assert_eq!(workers[1].free.len(), BUFFERS);
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn receive_and_transmit_cannot_exhaust_each_others_buffers() {
        let (mut worker, tap) = receive_worker();
        worker.sessions[0].tx.truncate(1);
        let socket = ReceiveSocket::bind("[::1]:40002".parse().unwrap(), None).unwrap();
        let sender = std::net::UdpSocket::bind("[::1]:0").unwrap();
        let mut bytes = [0; BASE_UDP_PAYLOAD];
        for number in 1..=32 {
            let length = receive_bytes(number, &[receive_piece(number, 0, &[9; 60])], &mut bytes);
            sender
                .send_to(&bytes[..length], socket.local_addr())
                .unwrap();
        }
        worker
            .reactor
            .add(socket.as_fd(), 2, libc::EPOLLIN as u32)
            .unwrap();
        worker.receive[0] = Some(socket);
        worker.io_time = Some(|_| Ok(Duration::from_millis(2)));
        worker.read_socket(0, Duration::ZERO).unwrap();
        assert!(
            worker
                .received
                .iter()
                .all(|buffer| buffer.deadline == Duration::from_millis(2))
        );
        assert_eq!(worker.rx_retained, RECEIVE_BUFFERS);
        // The read came back full with more queued: no turn hold may follow it.
        assert!(worker.moved >= HOLD_BYTES);
        assert_eq!(
            hold_until(
                worker.moved,
                Duration::from_micros(200),
                Duration::ZERO,
                None
            ),
            None
        );
        worker.read_socket(0, Duration::ZERO).unwrap();
        assert_eq!(worker.received.len(), RECEIVE_BUFFERS);
        let mut events = [libc::epoll_event { events: 0, u64: 0 }; 4];
        worker.receive_interest(true).unwrap();
        assert_eq!(worker.reactor.wait(&mut events, 0).unwrap(), 1);
        worker.receive_interest(false).unwrap();
        assert_eq!(worker.reactor.wait(&mut events, 0).unwrap(), 0);
        worker.shared.wakes[0].notify().unwrap();
        assert_eq!(worker.reactor.wait(&mut events, 0).unwrap(), 1);
        assert_eq!({ events[0].u64 }, WAKE_TOKEN);
        worker.reactor.drain(WAKE_TOKEN).unwrap();

        let mut sent = 0;
        while worker.tap_capacity(0) != 0 {
            let count = worker.tap_capacity(0).min(BATCH_SIZE);
            for _ in 0..count {
                tap.send(&[0; 60]).unwrap();
                sent += 1;
            }
            worker.read_tap(0, Duration::ZERO).unwrap();
        }
        tap.send(&[0; 60]).unwrap();
        let queued = sent + 1 - pending(&worker).len();
        assert!(pending(&worker).len() > 1000);
        assert!(worker.free.len() > RECEIVE_BUFFERS);
        let free = worker.free.len();
        worker.flush_taps(Duration::ZERO).unwrap();
        assert!(!worker.sessions[0].tap_readable);
        assert_eq!(worker.reactor.wait(&mut events, 0).unwrap(), 0);

        worker.drain_packets(Duration::ZERO).unwrap();
        assert_eq!(worker.rx_retained, 0);
        worker.receive_interest(true).unwrap();
        let count = worker.reactor.wait(&mut events, 0).unwrap();
        assert!(events[..count].iter().any(|event| event.u64 == 2));
        assert!(!events[..count].iter().any(|event| event.u64 == TAP_TOKEN));
        assert_eq!(worker.free.len(), free + RECEIVE_BUFFERS);
        worker.read_tap(0, Duration::ZERO).unwrap();
        assert_eq!(worker.free.len(), free + RECEIVE_BUFFERS);
        for _ in 0..3 {
            worker.read_socket(0, Duration::ZERO).unwrap();
            assert_eq!(worker.rx_retained, RECEIVE_BUFFERS);
            worker.drain_packets(Duration::ZERO).unwrap();
        }
        assert_eq!(worker.rx_retained, 0);
        while let Some(buffer) = pop_pending(&mut worker) {
            worker.release_frame(buffer).unwrap();
        }
        assert_eq!(worker.free.len(), BUFFERS);
        worker.flush_taps(Duration::ZERO).unwrap();
        assert!(worker.sessions[0].tap_readable);
        let count = worker.reactor.wait(&mut events, 0).unwrap();
        assert!(events[..count].iter().any(|event| event.u64 == TAP_TOKEN));
        while pending(&worker).len() < queued {
            worker.read_tap(0, Duration::ZERO).unwrap();
        }
        assert_eq!(pending(&worker).len(), queued);
        assert_eq!(worker.counters.admission_pressure, 0);
        assert_eq!(worker.counters.expired_frames, 0);
    }

    #[test]
    #[ignore = "kernel seccomp test; run in a disposable container"]
    fn denied_read_ring_setup_keeps_plain_tap_reads() {
        let mut filter = [
            libc::sock_filter {
                code: 0x20,
                jt: 0,
                jf: 0,
                k: 0,
            },
            libc::sock_filter {
                code: 0x15,
                jt: 0,
                jf: 1,
                k: libc::SYS_io_uring_setup as u32,
            },
            libc::sock_filter {
                code: 0x06,
                jt: 0,
                jf: 0,
                k: libc::SECCOMP_RET_ERRNO | libc::EPERM as u32,
            },
            libc::sock_filter {
                code: 0x06,
                jt: 0,
                jf: 0,
                k: libc::SECCOMP_RET_ALLOW,
            },
        ];
        let program = libc::sock_fprog {
            len: filter.len() as _,
            filter: filter.as_mut_ptr(),
        };
        // SAFETY: restricts only this test thread; the initialized BPF program denies one syscall.
        unsafe {
            assert_eq!(libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0), 0);
            assert_eq!(
                libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &program),
                0
            );
        }
        let (mut worker, tap) = receive_worker();
        assert!(worker.tap_reader.is_none());
        assert_eq!(worker.counters.tap_read_fallbacks, 1);
        worker.sessions[0].tx.truncate(1);
        tap.send(&[0; 60]).unwrap();
        worker.read_tap(0, Duration::ZERO).unwrap();
        assert_eq!(pending(&worker).len(), 1);
        assert_eq!(worker.counters.tap_read_batches, 0);
        assert_eq!(worker.counters.tap_ring_frames, 0);
        assert_eq!(worker.counters.tap_read_calls, 2);
        assert_eq!(worker.counters.tap_read_requests, 2);
    }

    /// `balanced_lane` for a reader that transmits none of the data lanes.
    fn balanced_flow(
        slots: &[AtomicU64],
        cursor: &std::sync::atomic::AtomicUsize,
        key: u64,
        hash: u64,
        data: Range<usize>,
        ms: u64,
        stripe: impl FnMut(usize) -> Option<usize>,
    ) -> usize {
        let turn = || next_lane(cursor, data.clone(), |_| false);
        balanced_lane(slots, turn, key, hash, data.clone(), ms, stripe)
    }

    #[test]
    fn a_reader_spares_its_own_lanes_only_with_enough_others() {
        use std::sync::atomic::AtomicUsize;
        // Fifteen data lanes: the reader's lane 7 gets no new flow and the
        // others share them evenly.
        let cursor = AtomicUsize::new(0);
        let mut flows = [0_usize; 16];
        for _ in 0..28 {
            flows[next_lane(&cursor, 1..16, |lane| lane == 7)] += 1;
        }
        assert_eq!((flows[0], flows[7]), (0, 0));
        assert!(
            (1..16)
                .filter(|&lane| lane != 7)
                .all(|lane| flows[lane] == 2)
        );
        // Exactly SPARE_LANES others still spare it: eight workers and a control lane.
        let cursor = AtomicUsize::new(0);
        let lanes: Vec<_> = (0..7)
            .map(|_| next_lane(&cursor, 1..8, |lane| lane == 3))
            .collect();
        assert_eq!(lanes, [1, 2, 4, 5, 6, 7, 1]);
        // Fewer others: lanes in turn, the reader's included, as with four workers.
        let cursor = AtomicUsize::new(0);
        let lanes: Vec<_> = (0..4)
            .map(|_| next_lane(&cursor, 1..4, |lane| lane == 2))
            .collect();
        assert_eq!(lanes, [1, 2, 3, 1]);
        // A worker that transmits no data lane, or every one, changes nothing.
        for own in [false, true] {
            let cursor = AtomicUsize::new(5);
            let lanes: Vec<_> = (0..3).map(|_| next_lane(&cursor, 1..9, |_| own)).collect();
            assert_eq!(lanes, [6, 7, 8]);
        }
        // More lanes than workers: every lane of the reader is spared.
        let cursor = AtomicUsize::new(0);
        assert!((0..64).all(|_| next_lane(&cursor, 1..32, |lane| lane % 16 == 7) % 16 != 7));
    }

    #[test]
    fn balanced_flows_take_lanes_in_turn_and_keep_them_while_active() {
        use std::sync::atomic::AtomicUsize;
        let table = || {
            (0..FLOW_SLOTS)
                .map(|_| AtomicU64::new(0))
                .collect::<Vec<_>>()
        };
        let slots = table();
        let cursor = AtomicUsize::new(0);
        // Four new flows spread across four lanes whatever their hashes.
        let lanes: Vec<_> = (1..=4)
            .map(|key| balanced_flow(&slots, &cursor, key, 0, 0..4, 10, |_| None))
            .collect();
        assert_eq!(lanes, [0, 1, 2, 3]);
        // An active flow keeps its lane.
        assert_eq!(balanced_flow(&slots, &cursor, 2, 0, 0..4, 900, |_| None), 1);
        // After a full idle period a flow may move: none of its frames remain.
        assert_eq!(
            balanced_flow(&slots, &cursor, 2, 0, 0..4, 900 + FLOW_IDLE_MS, |_| None),
            0
        );
        // A flow whose entry another active flow holds takes its hash lane and
        // leaves that flow's lane alone.
        let slots = table();
        let cursor = AtomicUsize::new(3);
        assert_eq!(balanced_flow(&slots, &cursor, 7, 0, 0..4, 0, |_| None), 3);
        let other = 7 + (2 << 32);
        assert_eq!(
            balanced_flow(&slots, &cursor, other, 6, 0..4, 5, |_| None),
            2
        );
        assert_eq!(balanced_flow(&slots, &cursor, 7, 0, 0..4, 10, |_| None), 3);
        // Once the holder goes idle the other flow takes the entry.
        assert_eq!(
            balanced_flow(&slots, &cursor, other, 6, 0..4, 10 + FLOW_IDLE_MS, |_| None),
            0
        );
        // A lane that no longer exists is reassigned.
        let slots = table();
        let cursor = AtomicUsize::new(3);
        assert_eq!(balanced_flow(&slots, &cursor, 9, 0, 0..4, 0, |_| None), 3);
        assert!(balanced_flow(&slots, &cursor, 9, 0, 0..2, 1, |_| None) < 2);
        // The 24-bit stamp wraps without making an active flow look idle.
        let slots = table();
        let cursor = AtomicUsize::new(1);
        let wrap = FLOW_MS_MASK + 1;
        assert_eq!(
            balanced_flow(&slots, &cursor, 4, 0, 0..4, wrap - 10, |_| None),
            1
        );
        assert_eq!(
            balanced_flow(&slots, &cursor, 4, 0, 0..4, wrap + 5, |_| None),
            1
        );
        assert_eq!(balanced_flow(&[], &cursor, 1, 5, 0..4, 0, |_| None), 1);
    }

    #[test]
    fn backlogged_flows_claim_a_stripe_and_take_lanes_and_sequences_in_turn() {
        use std::sync::atomic::AtomicUsize;
        let mark = AtomicU64::new(0);
        assert!(!backlogged(&mark, 0));
        // A refusal episode starting at millisecond zero still counts.
        mark_refusal(&mark, 0);
        assert!(!backlogged(&mark, 5));
        mark_refusal(&mark, STRIPE_PRESS_MS - 1);
        assert!(!backlogged(&mark, STRIPE_PRESS_MS));
        // Refusals that last STRIPE_PRESS_MS stripe until they stop.
        mark_refusal(&mark, STRIPE_PRESS_MS);
        mark_refusal(&mark, STRIPE_PRESS_MS);
        assert!(backlogged(&mark, STRIPE_PRESS_MS));
        assert!(backlogged(&mark, STRIPE_PRESS_MS + STRIPE_EPISODE_MS - 1));
        assert!(!backlogged(&mark, STRIPE_PRESS_MS + STRIPE_EPISODE_MS));
        // A refusal after a quiet spell starts a new episode.
        mark_refusal(&mark, 500);
        assert!(!backlogged(&mark, 501));
        mark_refusal(&mark, 500 + STRIPE_EPISODE_MS - 1);
        assert!(backlogged(&mark, 500 + STRIPE_EPISODE_MS));

        // A stamp slightly ahead of the reader's clock is fresh, not hours old.
        assert_eq!((stamp_age(12, 10), stamp_age(10, 12)), (2, 0));
        assert_eq!(stamp_age(5, FLOW_MS_MASK - 3), 9);
        assert!(stamp_age(0, 1500) > FLOW_IDLE_MS);

        let stripes: Vec<Stripe> = (0..2).map(|_| Stripe::default()).collect();
        assert_eq!(claim_stripe(&stripes, 5), Some(0));
        assert_eq!(claim_stripe(&stripes, 5), Some(1));
        assert_eq!(claim_stripe(&stripes, 6), None);
        // A reader whose turn began earlier cannot take a slot just claimed.
        assert_eq!(claim_stripe(&stripes, 3), None);
        // Reads take data lanes 1..4 in turn and consecutive sequences from 1.
        assert_eq!(stripe_read(&stripes[0], 3, 1..4, 7, |_| false), (1, 1));
        assert_eq!(stripe_read(&stripes[0], 1, 1..4, 8, |_| false), (2, 4));
        assert_eq!(stripe_read(&stripes[0], 2, 1..4, 9, |_| false), (3, 5));
        assert_eq!(stripe_read(&stripes[0], 1, 1..4, 9, |_| false), (1, 7));
        // Only a silent stripe is claimed again, and it starts afresh.
        assert_eq!(claim_stripe(&stripes, 5 + STRIPE_IDLE_MS), Some(1));
        assert_eq!(claim_stripe(&stripes, 8 + STRIPE_IDLE_MS), None);
        assert_eq!(claim_stripe(&stripes, 9 + STRIPE_IDLE_MS), Some(0));
        assert_eq!(
            stripe_read(&stripes[0], 1, 1..4, 9 + STRIPE_IDLE_MS, |_| false),
            (1, 1)
        );
        // A reader that transmits lane 2 itself leaves it out of the turn
        // while two other data lanes remain, and not otherwise.
        let late = 9 + STRIPE_IDLE_MS;
        let lanes: Vec<_> = (0..3)
            .map(|_| stripe_read(&stripes[0], 1, 1..4, late, |lane| lane == 2).0)
            .collect();
        assert_eq!(lanes, [3, 1, 3]);
        let lanes: Vec<_> = (0..2)
            .map(|_| stripe_read(&stripes[0], 1, 1..3, late, |lane| lane == 2).0)
            .collect();
        assert_eq!(lanes, [1, 2]);

        let slots: Vec<_> = (0..FLOW_SLOTS).map(|_| AtomicU64::new(0)).collect();
        let cursor = AtomicUsize::new(0);
        // A new flow takes a lane without asking to stripe.
        let lane = balanced_flow(&slots, &cursor, 9, 0, 1..4, 10, |_| unreachable!());
        assert_eq!(lane, 1);
        let lane = balanced_flow(&slots, &cursor, 9, 0, 1..4, 11, |lane| {
            assert_eq!(lane, 1);
            Some(3)
        });
        assert_eq!(lane, STRIPED | 3);
        // The entry keeps its stripe without asking again, until it goes idle.
        let lane = balanced_flow(&slots, &cursor, 9, 0, 1..4, 12, |_| unreachable!());
        assert_eq!(lane, STRIPED | 3);
        let lane = balanced_flow(&slots, &cursor, 9, 0, 1..4, 12 + FLOW_IDLE_MS, |_| None);
        assert_eq!(lane, 2);
        // Declining keeps the lane.
        let lane = balanced_flow(&slots, &cursor, 9, 0, 1..4, 13 + FLOW_IDLE_MS, |_| None);
        assert_eq!(lane, 2);
        // So does a reader whose turn began before the entry's last stamp.
        let lane = balanced_flow(&slots, &cursor, 9, 0, 1..4, 11 + FLOW_IDLE_MS, |_| None);
        assert_eq!(lane, 2);
    }

    #[test]
    fn backlogged_flows_stripe_across_data_lanes_only_where_negotiated() {
        let ms = Duration::from_millis;
        for negotiated in [false, true] {
            let (_, [worker, _]) = test_workers_with(3, true);
            let frame = crate::tap::test_common::tcp::frame(false, 1, 1, 0x10, &[], &[7; 100]);
            // Lane 0 carries control, so the flow takes data lane 1.
            assert_eq!(worker.route(0, negotiated, &frame, 1, ms(0)), (1, None));
            // Lane 1's owner refused frames from 0 to 9 ms, then from 10.
            worker.mark_refusal(0, 1, ms(0));
            worker.mark_refusal(0, 1, ms(9));
            assert_eq!(worker.route(0, negotiated, &frame, 1, ms(9)), (1, None));
            worker.mark_refusal(0, 1, ms(10));
            let routes: Vec<_> = [3, 1, 2]
                .into_iter()
                .zip(11..)
                .map(|(frames, at)| worker.route(0, negotiated, &frame, frames, ms(at)))
                .collect();
            if negotiated {
                assert_eq!(
                    routes,
                    [(1, Some((0, 1))), (2, Some((0, 4))), (1, Some((0, 5)))]
                );
            } else {
                assert_eq!(routes, [(1, None); 3]);
            }
        }
    }

    #[test]
    fn new_frames_leave_a_lane_whose_path_failed_and_return_when_it_recovers() {
        // The choice stands for an open lane, a control lane and a lone lane.
        assert_eq!(open_lane(0, 2, 1..4), 2);
        assert_eq!(open_lane(0b100, 0, 1..4), 0);
        assert_eq!(open_lane(0b1, 0, 0..1), 0);
        // A failed lane gives way to the next open data lane, wrapping round.
        assert_eq!(open_lane(0b0100, 2, 1..4), 3);
        assert_eq!(open_lane(0b1000, 3, 1..4), 1);
        assert_eq!(open_lane(0b1100, 2, 1..4), 1);
        assert_eq!(open_lane(0b1110, 2, 1..4), 2);

        let (shared, [worker, _]) = test_workers_with(3, true);
        let frame = crate::tap::test_common::tcp::frame(false, 1, 1, 0x10, &[], &[7; 100]);
        let ms = Duration::from_millis;
        assert_eq!(worker.route(0, false, &frame, 1, ms(0)), (1, None));
        shared.failed_lanes[0].store(0b10, Ordering::Relaxed);
        assert_eq!(worker.route(0, false, &frame, 1, ms(1)), (2, None));
        // The other session's lanes are its own.
        assert_eq!(worker.route(1, false, &frame, 1, ms(1)).0, 1);
        shared.failed_lanes[0].store(0, Ordering::Relaxed);
        assert_eq!(worker.route(0, false, &frame, 1, ms(2)), (1, None));

        // The lane's owner sets the mark when the baseline fails and clears it
        // when a baseline probe is answered.
        let (shared, [mut worker, _]) = test_workers_with(3, true);
        let state = |worker: &Worker| {
            let mtu = &worker.transmit[0].paths[0].lanes[1].mtu;
            (mtu.payload_limit(), mtu.state())
        };
        let before = state(&worker);
        let mtu = &mut worker.transmit[0].paths[0].lanes[1].mtu;
        assert!(mtu.local_too_big(BASE_UDP_PAYLOAD, 1279, Duration::ZERO));
        worker.mtu_changed(0, 0, 1, before, Duration::ZERO);
        assert_eq!(state(&worker).0, 0);
        assert_eq!(shared.failed_lanes[0].load(Ordering::Relaxed), 0b10);
        // A lane this worker sends on has its flight written off when it
        // fails, and the path's silence ends with it.
        let index = worker.sender_index(0, 2).unwrap();
        let group = worker.sender.lanes[index].group;
        assert!(!worker.sender.fresh[group]);
        let mtu = &mut worker.transmit[0].paths[0].lanes[2].mtu;
        let own = (mtu.payload_limit(), mtu.state());
        assert!(mtu.local_too_big(BASE_UDP_PAYLOAD, 1279, Duration::ZERO));
        worker.mtu_changed(0, 0, 2, own, ms(5));
        assert_eq!(worker.sender.lanes[index].forced_before, Some(ms(5)));
        assert!(worker.sender.fresh[group]);
        assert_eq!(shared.failed_lanes[0].load(Ordering::Relaxed), 0b110);
        shared.failed_lanes[0].store(0b10, Ordering::Relaxed);
        let before = state(&worker);
        let now = Duration::from_secs(20);
        let probe = pmtu::ProbeId {
            session: 0,
            tag: 1,
            lane: 2,
            packet: 1,
        };
        let mtu = &mut worker.transmit[0].paths[0].lanes[1].mtu;
        assert_eq!(mtu.poll(now), Some(BASE_UDP_PAYLOAD));
        assert!(mtu.submitted(probe, BASE_UDP_PAYLOAD, now));
        assert!(mtu.reply(probe, BASE_UDP_PAYLOAD, now + ms(1)));
        worker.mtu_changed(0, 0, 1, before, now + ms(1));
        assert_eq!(state(&worker).0, BASE_UDP_PAYLOAD);
        assert_eq!(shared.failed_lanes[0].load(Ordering::Relaxed), 0);

        // An install reads the marks of the lanes this worker owns afresh:
        // the session may have come from another path.
        shared.failed_lanes[1].store(u64::MAX, Ordering::Relaxed);
        let install = Command {
            generation: 1,
            phase: Phase::Install,
            connection: worker.sessions[0].connection,
        };
        worker.command(1, install, 0).unwrap();
        assert_eq!(shared.failed_lanes[1].load(Ordering::Relaxed), !0b101);
    }

    #[test]
    fn a_light_session_folds_onto_its_first_data_lane_and_opens_more_under_load() {
        // Every lane open, a control lane or a lone data lane: nothing moves.
        for home in 1..6 {
            assert_eq!(fold_lane(home, 1..6, 5, || unreachable!()), home);
            assert_eq!(fold_lane(home, 1..6, 255, || unreachable!()), home);
        }
        assert_eq!(fold_lane(0, 1..6, 1, || unreachable!()), 0);
        assert_eq!(fold_lane(0, 0..1, 1, || unreachable!()), 0);
        // A flow on an open lane stays; the others land on open lanes, evenly.
        for open in 1..5 {
            let mut landed = [0_u32; 6];
            for hash in 0..6000_u64 {
                for home in 1..6 {
                    let lane = fold_lane(home, 1..6, open, || hash);
                    assert!((1..1 + open).contains(&lane), "{home} {open} {hash}");
                    if home - 1 < open {
                        assert_eq!(lane, home);
                    }
                    landed[lane] += 1;
                    // Opening one more lane moves only the flows that lane takes.
                    let wider = fold_lane(home, 1..6, open + 1, || hash);
                    assert!(wider == lane || wider == open + 1, "{home} {open} {hash}");
                }
            }
            let (least, most) = (1..1 + open).fold((u32::MAX, 0), |(least, most), lane| {
                (least.min(landed[lane]), most.max(landed[lane]))
            });
            assert!(most - least <= most / 20, "{open}: {landed:?}");
        }

        let quiet = Fold::NEW;
        let busy = |values: &'static [u64]| values.iter().copied();
        // A busy owner or a lane that fell behind opens the next lane at once.
        assert_eq!(fold_step(1, 3, busy(&[UNFOLD_BUSY]), false, quiet).0, 2);
        assert_eq!(fold_step(1, 3, busy(&[0]), true, quiet).0, 2);
        assert_eq!(fold_step(3, 3, busy(&[999, 999, 999]), true, quiet).0, 3);
        assert_eq!(fold_step(1, 3, busy(&[UNFOLD_BUSY - 1]), false, quiet).0, 1);
        // Lanes close only after FOLD_QUIET quiet looks in a row, and down to
        // as many as would carry what the open ones carry now.
        let mut state = quiet;
        let mut open = 3;
        for look in 1..=2 * FOLD_QUIET {
            (open, state) = fold_step(open, 3, busy(&[400, 300, 300]), false, state);
            assert_eq!(open, if look < FOLD_QUIET { 3 } else { 2 }, "{look}");
        }
        // What the three carried does not fit one, so the second stays open.
        assert_eq!((open, state.quiet), (2, 0));
        // A light session closes all but one together.
        let mut state = quiet;
        let mut open = 3;
        for _ in 0..FOLD_QUIET {
            (open, state) = fold_step(open, 3, busy(&[100, 100, 100]), false, state);
        }
        assert_eq!(open, 1);
        // A busy look or a pressed one starts the count again.
        let counted = fold_step(2, 3, busy(&[100, 100]), false, quiet).1;
        assert_eq!(counted.quiet, 1);
        assert_eq!(
            fold_step(2, 3, busy(&[400, 300]), false, counted).1.quiet,
            0
        );
        assert_eq!(fold_step(3, 3, busy(&[0, 0, 0]), true, counted).1.quiet, 0);
        // A lane that opens again soon after a close, pressed or by this
        // end's own load, doubles the wait, up to its ceiling.
        let mut state = quiet;
        let mut open = 2;
        for _ in 0..FOLD_QUIET {
            (open, state) = fold_step(open, 2, busy(&[0, 0]), false, state);
        }
        assert_eq!((open, state.need), (1, FOLD_QUIET));
        let (open, state) = fold_step(open, 2, busy(&[0]), true, state);
        assert_eq!((open, state.need), (2, 2 * FOLD_QUIET));
        let closed = Fold { closed: 0, ..quiet };
        let (_, loaded) = fold_step(1, 2, busy(&[UNFOLD_BUSY]), false, closed);
        assert_eq!(loaded.need, 2 * FOLD_QUIET);
        let fresh = fold_step(1, 2, busy(&[UNFOLD_BUSY]), false, quiet).1;
        assert_eq!(fresh.need, FOLD_QUIET, "nothing had closed");
        let most = Fold {
            need: FOLD_QUIET_MOST,
            ..closed
        };
        assert_eq!(
            fold_step(1, 2, busy(&[0]), true, most).1.need,
            FOLD_QUIET_MOST
        );
        // A close that holds for its whole wait halves the wait again.
        let mut state = Fold {
            need: 4 * FOLD_QUIET,
            ..closed
        };
        for _ in 0..4 * FOLD_QUIET {
            (_, state) = fold_step(1, 2, busy(&[0]), false, state);
        }
        assert_eq!(state.need, 2 * FOLD_QUIET);
        // One that did not hold keeps the doubled wait: two lanes opened by
        // one burst double it once, and it does not halve at the doubled
        // count.
        let (open, state) = fold_step(1, 3, busy(&[0]), true, closed);
        let (mut open, mut state) = fold_step(open, 3, busy(&[0, 0]), true, state);
        assert_eq!((open, state.need), (3, 2 * FOLD_QUIET));
        for look in 1..=2 * FOLD_QUIET {
            (open, state) = fold_step(open, 3, busy(&[0, 0, 0]), false, state);
            assert_eq!(open, if look < 2 * FOLD_QUIET { 3 } else { 1 }, "{look}");
        }
        assert_eq!(state.need, 2 * FOLD_QUIET);

        // TAP readers route by the count, and failed lanes still give way.
        let (shared, [worker, _]) = test_workers_with(3, true);
        let frame = crate::tap::test_common::tcp::frame(false, 1, 1, 0x10, &[], &[7; 100]);
        // Another source port: another flow, which takes the next lane.
        let mut other = frame.clone();
        other[35] ^= 1;
        let ms = Duration::from_millis;
        assert_eq!(worker.route(0, false, &frame, 1, ms(0)).0, 1);
        assert_eq!(worker.route(0, false, &other, 1, ms(0)).0, 2);
        shared.open_lanes[0].store(1, Ordering::Relaxed);
        assert_eq!(worker.route(0, false, &frame, 1, ms(1)).0, 1);
        assert_eq!(worker.route(0, false, &other, 1, ms(1)).0, 1);
        shared.failed_lanes[0].store(0b10, Ordering::Relaxed);
        assert_eq!(worker.route(0, false, &other, 1, ms(2)).0, 2);
        shared.failed_lanes[0].store(0, Ordering::Relaxed);
        shared.open_lanes[0].store(2, Ordering::Relaxed);
        assert_eq!(worker.route(0, false, &other, 1, ms(3)).0, 2);

        // A worker says an open lane is behind, also with every lane open,
        // where it keeps them open. A closed lane's leftovers, the control
        // lane and a session that never folds say nothing.
        let pressed = |session: usize| shared.lane_pressed[session].swap(false, Ordering::Relaxed);
        worker.press_lane(0, 2);
        assert!(pressed(0));
        shared.open_lanes[0].store(LANES_UNFOLDED, Ordering::Relaxed);
        worker.press_lane(0, 2);
        assert!(pressed(0));
        shared.open_lanes[0].store(1, Ordering::Relaxed);
        worker.press_lane(0, 2);
        worker.press_lane(0, 0);
        worker.press_lane(1, 1);
        assert!(!pressed(0) && !pressed(1));
        worker.press_lane(0, 1);
        assert!(pressed(0));
    }

    #[test]
    fn a_busy_worker_holds_small_turns_longer_until_it_is_quiet_again() {
        let (_shared, [mut zero, _one]) = test_workers_with(3, true);
        let (ms, us) = (Duration::from_millis, Duration::from_micros);
        assert_eq!(
            (zero.turn_hold, zero.quiet_hold, zero.busy_hold),
            (us(300), us(300), us(1000))
        );
        // A window that rests `rest` of its ten milliseconds, ending at `at`.
        let window = |worker: &mut Worker, at: u64, rest: u64| {
            worker.rested = Some(ms(at - rest));
            worker.woke(ms(at));
            worker.fold_tick(ms(at));
            worker.turn_hold
        };
        // A long rest leaves the worker quiet.
        zero.fold_tick(ms(100));
        assert_eq!(window(&mut zero, 150, 50), us(300));
        // Awake a tenth of each window, its smoothed share passes BUSY_HOLD_ON
        // at the third: 25, 43, 57.
        assert_eq!(window(&mut zero, 160, 9), us(300));
        assert_eq!(window(&mut zero, 170, 9), us(300));
        assert_eq!(window(&mut zero, 180, 9), us(1000));
        // It keeps the busy hold down to BUSY_HOLD_OFF: 42, 31, 23, then 17.
        for at in [190, 200, 210] {
            assert_eq!(window(&mut zero, at, 10), us(1000));
        }
        assert_eq!(window(&mut zero, 220, 10), us(300));
        // With the busy hold no longer than the quiet one nothing changes.
        zero.busy_hold = zero.quiet_hold;
        zero.rested = None;
        zero.fold_tick(ms(230));
        zero.fold_tick(ms(240));
        assert_eq!(zero.turn_hold, us(300));
    }

    #[test]
    fn the_first_data_lanes_owner_counts_rest_and_opens_and_closes_lanes() {
        let (shared, [mut zero, mut one]) = test_workers_with(3, true);
        let ms = Duration::from_millis;
        let open = || shared.open_lanes[0].load(Ordering::Relaxed);
        let busy = |worker: usize| shared.busy[worker].load(Ordering::Relaxed);
        // A first look starts each worker's window. A session that has not
        // folded yet has both its data lanes open, and its owner says so.
        shared.open_lanes[0].store(LANES_UNFOLDED, Ordering::Relaxed);
        for worker in [&mut zero, &mut one] {
            worker.fold_tick(ms(100));
        }
        assert_eq!(open(), 2);
        // Then fold session 0.
        shared.open_lanes[0].store(1, Ordering::Relaxed);
        shared.busy[0].store(0, Ordering::Relaxed);
        shared.busy[1].store(0, Ordering::Relaxed);
        // A worker that rested 5 ms of a 20 ms window was 750 busy, which
        // counts a quarter against what it reported before.
        for worker in [&mut zero, &mut one] {
            worker.rested = Some(ms(100));
            worker.woke(ms(105));
            assert_eq!(worker.slept, ms(5));
            worker.fold_tick(ms(109));
            assert_eq!(worker.slept, ms(5), "the window is not over");
            worker.fold_tick(ms(120));
            assert_eq!(worker.slept, Duration::ZERO);
        }
        assert_eq!((busy(0), busy(1), open()), (187, 187, 1));
        // Worker 1 owns lane 1, the first data lane. Four windows without rest
        // take it past UNFOLD_BUSY, and it opens the second data lane.
        for (at, figure) in [(130, 390), (140, 542), (150, 656)] {
            one.fold_tick(ms(at));
            assert_eq!((busy(1), open()), (figure, 1));
        }
        one.fold_tick(ms(160));
        assert_eq!((busy(1), open()), (742, 2));
        // Session 1 has folding off and keeps every lane.
        assert_eq!(shared.open_lanes[1].load(Ordering::Relaxed), u8::MAX);
        // With every data lane open a pressed lane changes nothing.
        shared.lane_pressed[0].store(true, Ordering::Relaxed);
        one.fold_tick(ms(170));
        assert_eq!(open(), 2);
        assert!(!shared.lane_pressed[0].load(Ordering::Relaxed));
        // Resting windows bring the figure down, and FOLD_QUIET of them in a
        // row with both owners light close the second lane again.
        let mut at = 170;
        let mut windows = 0;
        while open() == 2 {
            one.rested = Some(ms(at));
            at += 10;
            one.woke(ms(at));
            one.fold_tick(ms(at));
            windows += 1;
            assert!(windows < 2 * FOLD_QUIET, "{}", busy(1));
        }
        assert!(
            (FOLD_QUIET..FOLD_QUIET + 20).contains(&windows),
            "{windows}"
        );
        // A lane is behind once it has held a backlog for FOLD_PRESS_TIME on
        // end; a burst that the next turns send out is not one.
        let pressed = || shared.lane_pressed[0].swap(false, Ordering::Relaxed);
        let index = one.sender_index(0, 1).unwrap();
        one.unpaced_fixture = false;
        one.sender.lanes[index].unsent_bytes = FOLD_PRESS_BYTES + 1;
        one.press_backlogs(ms(1000));
        one.press_backlogs(ms(1004));
        assert!(!pressed());
        one.press_backlogs(ms(1005));
        assert!(pressed());
        one.sender.lanes[index].unsent_bytes = FOLD_PRESS_BYTES;
        one.press_backlogs(ms(1006));
        one.sender.lanes[index].unsent_bytes = FOLD_PRESS_BYTES + 1;
        one.press_backlogs(ms(1007));
        one.press_backlogs(ms(1011));
        assert!(!pressed());
        one.sender.lanes[index].unsent_bytes = 0;
        // While a lane's path has failed nothing folds: its flows may be on a
        // closed lane, which a look does not see.
        assert_eq!(open(), 1);
        shared.failed_lanes[0].store(0b100, Ordering::Relaxed);
        one.fold_tick(ms(at + 10));
        assert_eq!(open(), LANES_UNFOLDED);
        assert_eq!(one.sessions[0].totals.tx_open_lanes, 2);
        shared.failed_lanes[0].store(0, Ordering::Relaxed);
        one.fold_tick(ms(at + 20));
        assert_eq!(open(), 2);
        // A new connection has every lane again until it has been quiet; a
        // session that never folds is left alone.
        for session in 0..2 {
            let install = Command {
                generation: 2,
                phase: Phase::Install,
                connection: one.sessions[session].connection,
            };
            one.command(session, install, 0).unwrap();
        }
        assert_eq!(open(), LANES_UNFOLDED);
        assert_eq!(shared.open_lanes[1].load(Ordering::Relaxed), LANES_ALWAYS);
        // A worker back from a long rest reports that window alone.
        shared.busy[0].store(900, Ordering::Relaxed);
        zero.rested = Some(ms(120));
        zero.woke(ms(at));
        zero.fold_tick(ms(at));
        assert_eq!(busy(0), 0);
    }

    #[test]
    fn padded_probes_share_one_pace_across_workers() {
        let (_, [a, b]) = test_workers();
        let ms = Duration::from_millis;
        assert!(a.claim_probe(ms(10)));
        // Neither worker may probe again before the spacing has passed.
        assert!(!b.claim_probe(ms(10)));
        assert!(!a.claim_probe(ms(12)));
        assert_eq!(b.probe_time(ms(11)), ms(13));
        // A worker probing alone takes every turn, and so does the other later.
        assert!(a.claim_probe(ms(13)));
        assert!(a.claim_probe(ms(16)));
        assert!(b.claim_probe(ms(40)));
        assert_eq!(a.probe_time(ms(50)), ms(50));
    }

    #[test]
    fn the_tap_reader_is_given_the_peers_control_lane() {
        // With cookie 3 and four workers the control lane starts on worker 3.
        assert_eq!(reader_rotation(&[2, 5000, 0, 4], 3), Some(2));
        assert_eq!(reader_rotation(&[5000, 0, 0, 0], 3), Some(1));
        assert_eq!(reader_rotation(&[0, 0, 0, 5000], 3), Some(0));
        assert_eq!(reader_rotation(&[0, 5000, 0], u32::MAX), Some(1));
        // Too few reads name no reader, nor does a share under nine tenths.
        assert_eq!(reader_rotation(&[0, ROTATE_READS - 1, 0, 0], 3), None);
        assert_eq!(reader_rotation(&[0, ROTATE_READS, 0, 0], 3), Some(2));
        assert_eq!(reader_rotation(&[1000, 9000, 0, 0], 3), Some(2));
        assert_eq!(reader_rotation(&[1001, 9000, 0, 0], 3), None);
        assert_eq!(reader_rotation(&[u64::MAX, u64::MAX, 0], 0), None);
        assert_eq!(reader_rotation(&[], 3), None);
        // Two workers: the peer's data lane, wire lane 2, goes to worker 0,
        // which transmits no data, whoever reads the TAP and however little.
        for (reads, cookie) in [([0, 0], 0), ([5000, 0], 3), ([0, 5000], u32::MAX)] {
            let rotation = u32::from(reader_rotation(&reads, cookie).unwrap());
            assert_eq!(cookie.wrapping_add(1).wrapping_add(rotation) % 2, 0);
        }

        let (shared, [mut first, mut second]) = test_workers();
        for from in 0..2 {
            let (tx, rx) = crate::spsc::channel();
            let (sender, receiver) = if from == 0 {
                (&mut first, &mut second)
            } else {
                (&mut second, &mut first)
            };
            sender.outgoing[1 - from] = Some(tx);
            receiver.incoming[from] = Some(rx);
        }
        // The fixture's two sessions share an endpoint, and one steering
        // program cannot rotate them apart.
        assert_eq!(rotatable(&shared.config, 0, 2), None);
        let mut alone = shared.config.config().clone();
        alone.sessions.truncate(1);
        let alone = alone.validate().unwrap();
        assert_eq!(rotatable(&alone, 0, 2), Some(0));
        // Nor does a session rotate without a TAP queue for each worker.
        assert_eq!(rotatable(&alone, 0, 4), None);
        assert_eq!(rotatable(&alone, 1, 2), None);
        let now = Duration::from_secs(100);
        shared.session_counters[1].tap_ring_frames.set(5000);
        first.choose_rotation(now);
        assert_eq!(shared.rotation[0].load(Ordering::Relaxed), 0);
        assert_eq!(first.steer_due, [None]);

        // The fixture's cookie is odd: wire lane 1 is worker 1's until the
        // session rotates by one.
        assert_eq!(first.rx_owner(0, 1), 1);
        assert_eq!(first.rx_owner(0, 2), 0);
        first.rotate(0, 0, 1, now);
        assert_eq!(first.rx_owner(0, 1), 0);
        assert_eq!(first.rx_owner(0, 2), 1);
        assert_eq!(first.rx_owner(1, 1), 0);
        assert_eq!((first.rotated[0], first.steer_due[0]), (now, Some(1)));
        // The other worker is told, and holds nothing to hand over.
        assert!(!second.incoming[0].as_mut().unwrap().is_empty());
        second.drain_queues(now).unwrap();
        assert!(second.incoming[0].as_mut().unwrap().is_empty());

        // A lane that arrives for a connection since replaced is retired.
        let free = first.sessions[0].free.len();
        let lane = first.sessions[0].free.pop().unwrap();
        second
            .push(
                0,
                Event::Adopt {
                    session: 0,
                    tag: 5,
                    lane,
                },
            )
            .ok()
            .unwrap();
        first.drain_queues(now).unwrap();
        assert_eq!(first.sessions[0].free.len(), free);
        assert_eq!(first.sessions[0].rx_occupied, 0);
    }

    #[test]
    fn control_lane_keeps_data_off_lane_zero() {
        use std::sync::atomic::AtomicUsize;
        assert_eq!(first_data_lane(false, 4), 0);
        assert_eq!(first_data_lane(true, 1), 0);
        assert_eq!(first_data_lane(true, 4), 1);
        // Round-robin starts at the first data lane and never returns to lane 0.
        let slots: Vec<_> = (0..FLOW_SLOTS).map(|_| AtomicU64::new(0)).collect();
        let cursor = AtomicUsize::new(0);
        let lanes: Vec<_> = (1..=4)
            .map(|key| balanced_flow(&slots, &cursor, key, 0, 1..4, 10, |_| None))
            .collect();
        assert_eq!(lanes, [1, 2, 3, 1]);
        // A lane-0 choice moves to a data lane by hash; others and single lanes stay.
        assert_eq!(data_lane(0, 1, 4, || 0), 1);
        assert_eq!(data_lane(0, 1, 4, || 5), 3);
        assert_eq!(data_lane(2, 1, 4, || unreachable!()), 2);
        assert_eq!(data_lane(0, 0, 1, || unreachable!()), 0);
        assert_eq!(data_lane(0, 0, 4, || unreachable!()), 0);
    }

    #[test]
    fn tap_lanes_stay_local_when_available_and_bound_every_configuration() {
        let frames = [
            crate::tap::test_common::udp::frame(false, 1, &[7; 22]),
            crate::tap::test_common::udp::frame(true, 1, &[9; 22]),
        ];
        let stacked: Vec<_> = frames
            .iter()
            .map(|frame| {
                let mut tagged = frame.clone();
                tagged.splice(12..12, [0x88, 0xa8, 0, 42, 0x81, 0, 0, 7]);
                tagged
            })
            .collect();
        for workers in 1..=64 {
            for lanes in 1..=64 {
                for worker in 0..workers {
                    for frame in &stacked {
                        assert_eq!(
                            tap_lane(frame, worker, workers, workers, lanes),
                            pack::flow_hash(frame) as usize % lanes
                        );
                    }
                    for frame in &frames {
                        let lane = tap_lane(frame, worker, workers, workers, lanes);
                        assert!(lane < lanes);
                        if worker < lanes {
                            assert_eq!(lane % workers, worker);
                        } else {
                            assert_eq!(lane, pack::flow_hash(frame) as usize % lanes);
                        }
                        assert_eq!(lane, tap_lane(frame, worker, workers, workers, lanes));
                        if workers > 1 && worker < workers - 1 {
                            assert_eq!(
                                tap_lane(frame, worker, workers, workers - 1, lanes),
                                pack::flow_hash(frame) as usize % lanes
                            );
                        }
                    }
                }
            }
        }
        for mut frame in frames {
            let at = if frame[12..14] == [8, 0] { 23 } else { 20 };
            frame[at] = 6;
            for worker in 0..2 {
                assert_eq!(
                    tap_lane(&frame, worker, 2, 2, 2),
                    pack::flow_hash(&frame) as usize % 2
                );
            }
        }
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn tap_expansion_yields_preserves_order_and_progresses_under_pressure() {
        use crate::tap::test_common::udp;
        use std::os::unix::net::UnixDatagram;
        for ring in [false, true] {
            for size in [22, 1472] {
                let (mut worker, _) = receive_worker();
                worker.sessions[0].tx.truncate(1);
                if !ring {
                    worker.tap_reader = None;
                }
                let (fd, sender) = UnixDatagram::pair().unwrap();
                fd.set_nonblocking(true).unwrap();
                worker
                    .reactor
                    .remove(worker.sessions[0].tap.as_ref().unwrap().as_fd())
                    .unwrap();
                worker
                    .attach_tap(0, TapQueue::test_fd(fd.into(), true))
                    .unwrap();
                let count = if size == 22 { 64 } else { 44 };
                let payload: Vec<_> = (0..size * count).map(|i| (i * 13) as u8).collect();
                let mut input = udp::frame(false, 65530, &payload);
                let mut header = udp::partial(&mut input, false);
                header[1] = 5;
                header[4..6].copy_from_slice(&(size as u16).to_ne_bytes());
                let input = [header.as_slice(), input.as_slice()].concat();
                let plain = udp::frame(false, 123, &[7; 60]);
                for _ in 0..3 {
                    sender.send(&input).unwrap();
                }
                sender
                    .send(&[[0u8; 10].as_slice(), plain.as_slice()].concat())
                    .unwrap();
                let mut seen = 0;
                for _ in 0..20 {
                    worker.read_tap(0, Duration::ZERO).unwrap();
                    let retained = worker.sessions[0].tap_inputs.len();
                    if retained != 0 {
                        assert_eq!(worker.tap_capacity(0), 0);
                        worker.read_tap(0, Duration::ZERO).unwrap();
                        assert_eq!(worker.sessions[0].tap_inputs.len(), retained);
                    }
                    worker.drain_tap_inputs(Duration::ZERO).unwrap();
                    assert!(pending(&worker).len() <= BATCH_SIZE + 1);
                    assert!(
                        pending(&worker)
                            .iter()
                            .map(|&id| worker.frames.frame(id).unwrap().length())
                            .sum::<usize>()
                            < 64 * 1024 + crate::MAX_FRAME_LEN
                    );
                    while let Some(buffer) = pop_pending(&mut worker) {
                        let expected = if seen == count * 3 {
                            plain.clone()
                        } else {
                            let part = seen % count;
                            udp::frame(
                                false,
                                65530u16.wrapping_add(part as u16),
                                &payload[part * size..(part + 1) * size],
                            )
                        };
                        assert_eq!(frame_bytes(&worker, buffer), expected);
                        assert_eq!(
                            worker.frames.frame(buffer).unwrap().deadline,
                            reassembly::FRAME_LIFETIME
                        );
                        seen += 1;
                        worker.release_frame(buffer).unwrap();
                    }
                    if seen == count * 3 + 1 {
                        break;
                    }
                }
                assert_eq!(seen, count * 3 + 1);
                assert_eq!(worker.free.len(), BUFFERS);
                assert_eq!(worker.sessions[0].tx_bytes, 0);
                assert_eq!(worker.sessions[0].tx_retained, 0);
                assert_eq!(worker.counters.tap_gso_frames, (count * 3) as u64);
                assert_eq!(worker.counters.queue_drops, 0);

                // Borrowed children need no output buffers and keep their source alive.
                let reserve = owner_reserve(worker.sessions[0].tx_workers);
                let held = worker.free.split_off(RECEIVE_BUFFERS + 2 + reserve);
                sender.send(&input).unwrap();
                worker.read_tap(0, Duration::ZERO).unwrap();
                assert!(!worker.drain_tap_inputs(Duration::ZERO).unwrap());
                assert_eq!(pending(&worker).len(), count);
                assert_eq!(worker.free.len(), RECEIVE_BUFFERS + 1 + reserve);
                for _ in 0..2 {
                    let output = pop_pending(&mut worker).unwrap();
                    worker.release_frame(output).unwrap();
                }
                assert_eq!(worker.free.len(), RECEIVE_BUFFERS + 1 + reserve);
                assert!(worker.sessions[0].tap_inputs.is_empty());
                worker.free.extend(held);
                let expiry = reassembly::FRAME_LIFETIME;
                while worker.flush_frames(expiry).unwrap() {}
                assert!(worker.sessions[0].tap_inputs.is_empty());
                assert_eq!(worker.sessions[0].tx_bytes, 0);
                assert_eq!(worker.free.len(), BUFFERS);
                assert_eq!(worker.counters.expired_frames, (count - 2) as u64);

                sender.send(&input).unwrap();
                worker.read_tap(0, expiry).unwrap();
                worker
                    .command(
                        0,
                        Command {
                            generation: 2,
                            phase: Phase::Quiesce,
                            connection: None,
                        },
                        0,
                    )
                    .unwrap();
                worker.drain_tap_inputs(expiry).unwrap();
                assert!(worker.sessions[0].tap_inputs.is_empty());
                assert_eq!(worker.sessions[0].tx_retained, 0);
                assert_eq!(worker.free.len(), BUFFERS);
            }
        }
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn super_frame_handoff_expands_only_on_its_owner_and_keeps_order() {
        use crate::tap::test_common::{tcp, udp};
        use std::os::unix::net::UnixDatagram;
        for (tcp_input, size, count) in [
            (false, 1472, 44),
            (false, 1, 10_000),
            (true, 1448, 44),
            (true, 1, 10_000),
        ] {
            let (_, mut workers) = test_workers();
            let params = wire::Params {
                port: 40000,
                max_frame_len: 9022,
                mandatory_features: 0,
                optional_features: 0,
            };
            for from in 0..2 {
                let (tx, rx) = crate::spsc::channel();
                workers[from].outgoing[1 - from] = Some(tx);
                workers[1 - from].incoming[from] = Some(rx);
                workers[from]
                    .command(
                        0,
                        Command {
                            generation: 1,
                            phase: Phase::Install,
                            connection: Some(Connection {
                                role: handshake::Role::Initiator,
                                initiator: Tag::new(1).unwrap(),
                                responder: Tag::new(2).unwrap(),
                                local: params,
                                peer: params,
                                max_frame_len: 9022,
                            }),
                        },
                        0,
                    )
                    .unwrap();
            }
            let tags = [0x88, 0xa8, 0, 7, 0x81, 0, 0, 42];
            let payload: Vec<_> = (0..size * count).map(|i| (i * 13) as u8).collect();
            let make_frame = |id, offset, payload: &[u8]| {
                if tcp_input {
                    tcp::frame(false, id, offset, 0x10, &[1; 12], payload)
                } else {
                    udp::frame(false, id, payload)
                }
            };
            let mut input = make_frame(65530, 0, &payload);
            let mut header = if tcp_input {
                tcp::partial(&mut input, false, size as u16)
            } else {
                udp::partial(&mut input, false)
            };
            input.splice(12..12, tags);
            if !tcp_input {
                header[1] = 5;
            }
            header[4..6].copy_from_slice(&(size as u16).to_ne_bytes());
            header[6..8].copy_from_slice(&42u16.to_ne_bytes());
            input[11] = (0..=255)
                .find(|&mac| {
                    input[11] = mac;
                    pack::flow_hash(&input) % 2 == 1
                })
                .unwrap();
            let mut plain = make_frame(123, payload.len() as u32, &[7; 60]);
            plain[..12].copy_from_slice(&input[..12]);
            plain.splice(12..12, tags);
            let (fd, sender) = UnixDatagram::pair().unwrap();
            fd.set_nonblocking(true).unwrap();
            workers[0]
                .attach_tap(0, TapQueue::test_fd(fd.into(), true))
                .unwrap();
            sender
                .send(&[header.as_slice(), input.as_slice()].concat())
                .unwrap();
            workers[0].read_tap(0, Duration::ZERO).unwrap();
            assert!(workers[0].sessions[0].tap_inputs.is_empty());
            let incoming = workers[1].incoming[0].as_mut().unwrap();
            let Some(Event::Frame(source)) = incoming.try_pop() else {
                panic!("missing source handoff")
            };
            assert!(incoming.try_pop().is_none());
            assert_eq!(source.length, input.len());
            assert!(source.segments.is_some());
            assert_eq!(source.lane, 1);
            let segments = source.segments;
            let payload_pointer = source.bytes.as_ptr();
            workers[1].input_frame(source, Duration::ZERO).unwrap();
            let source = *workers[1].sessions[0].tap_inputs.front().unwrap();
            assert_eq!(
                workers[1].frames.source(source).unwrap().bytes.as_ptr(),
                payload_pointer
            );
            assert_eq!(workers[1].frames.source(source).unwrap().origin, 1);
            workers[0].drain_queues(Duration::ZERO).unwrap();
            assert_eq!(workers[0].free.len(), BUFFERS);
            assert_eq!(workers[0].sessions[0].tx_retained, 0);
            assert_eq!(workers[0].sessions[0].tx_bytes, 0);
            assert_eq!(workers[1].free.len(), BUFFERS - 1);
            sender
                .send(&[[0; 10].as_slice(), plain.as_slice()].concat())
                .unwrap();
            workers[0].read_tap(0, Duration::ZERO).unwrap();
            workers[1].drain_queues(Duration::ZERO).unwrap();
            assert_eq!(workers[1].sessions[0].tap_inputs.len(), 2);
            let mut seen = 0;
            while seen < count + 1 {
                workers[1].drain_tap_inputs(Duration::ZERO).unwrap();
                assert!(pending(&workers[1]).len() <= BATCH_SIZE);
                assert!(
                    pending(&workers[1])
                        .iter()
                        .map(|&id| workers[1].frames.frame(id).unwrap().length())
                        .sum::<usize>()
                        < 64 * 1024 + MAX_FRAME_LEN
                );
                assert!(!pending(&workers[1]).is_empty());
                while let Some(frame) = pop_pending(&mut workers[1]) {
                    let expected = if seen == count {
                        plain.clone()
                    } else {
                        let mut expected = make_frame(
                            65530u16.wrapping_add(seen as u16),
                            (seen * size) as u32,
                            &payload[seen * size..(seen + 1) * size],
                        );
                        expected[..12].copy_from_slice(&input[..12]);
                        expected.splice(12..12, tags);
                        expected
                    };
                    assert_eq!(frame_bytes(&workers[1], frame), expected);
                    assert_eq!(
                        workers[1].frames.frame(frame).unwrap().id,
                        (2 << 48) | (seen as u64 + 1)
                    );
                    assert_eq!(
                        workers[1].frames.frame(frame).unwrap().deadline,
                        reassembly::FRAME_LIFETIME
                    );
                    let source = workers[1].frames.frame(frame).unwrap().source;
                    assert_eq!(workers[1].frames.source(source).unwrap().origin, 1);
                    workers[1].release_frame(frame).unwrap();
                    seen += 1;
                }
                workers[0].drain_queues(Duration::ZERO).unwrap();
            }
            assert_eq!(workers[0].counters.tap_gso_reads, 1);
            assert_eq!(workers[0].counters.tap_gso_frames, 0);
            assert_eq!(workers[1].counters.tap_gso_frames, count as u64);
            for worker in &workers {
                assert_eq!(worker.free.len(), BUFFERS);
                assert_eq!(worker.sessions[0].tx_retained, 0);
                assert_eq!(worker.sessions[0].tx_bytes, 0);
                assert_eq!(worker.counters.queue_drops, 0);
            }

            let quota = workers[1].frame_quota(workers[1].sessions[0].tx_workers);
            let bytes = 64 * 1024 * 1024 / workers[1].sessions[0].tx_workers;
            for (reserved_frames, reserved_bytes) in
                [(quota - 2, 0), (0, bytes - MAX_FRAME_LEN - 59)]
            {
                workers[1].sessions[0].tx_retained = reserved_frames;
                workers[1].sessions[0].tx_bytes = reserved_bytes;
                let mut source = workers[0].free.pop().unwrap();
                source.session = 0;
                source.tag = 1;
                source.lane = 1;
                source.length = 60;
                source.deadline = reassembly::FRAME_LIFETIME;
                source.tx_reserved = true;
                workers[0].sessions[0].tx_retained += 1;
                workers[0].sessions[0].tx_bytes += 60;
                workers[1].input_frame(source, Duration::ZERO).unwrap();
                assert!(workers[1].sessions[0].tap_inputs.is_empty());
                assert_eq!(workers[1].free.len(), BUFFERS);
                assert_eq!(workers[1].sessions[0].tx_retained, reserved_frames);
                assert_eq!(workers[1].sessions[0].tx_bytes, reserved_bytes);
                workers[0].drain_queues(Duration::ZERO).unwrap();
                assert_eq!(workers[0].free.len(), BUFFERS);
                assert_eq!(workers[0].sessions[0].tx_retained, 0);
                assert_eq!(workers[0].sessions[0].tx_bytes, 0);
            }
            workers[1].sessions[0].tx_retained = 0;
            workers[1].sessions[0].tx_bytes = 0;

            // Even with blocked returns, adoption leaves RX and slab progress buffers.
            for _ in 0..crate::spsc::CAPACITY {
                assert!(
                    workers[1]
                        .push(
                            0,
                            Event::ProbeFeedback {
                                session: 0,
                                tag: 0,
                                lane: 1,
                                packet: 0,
                                length: 0,
                            }
                        )
                        .is_ok()
                );
            }
            for _ in 0..BUFFERS {
                let mut source = workers[0].free.pop().unwrap();
                source.session = 0;
                source.tag = 1;
                source.lane = 1;
                source.length = input.len();
                source.segments = segments;
                source.deadline = reassembly::FRAME_LIFETIME;
                source.tx_reserved = true;
                workers[0].sessions[0].tx_retained += 1;
                workers[0].sessions[0].tx_bytes += source.length;
                workers[1].input_frame(source, Duration::ZERO).unwrap();
            }
            assert_eq!(workers[1].free.len(), RECEIVE_BUFFERS + 1);
            assert_eq!(
                workers[1].sessions[0].tap_inputs.len(),
                BUFFERS - RECEIVE_BUFFERS - 1
            );
            assert_eq!(workers[1].sessions[0].tap_inputs.capacity(), BUFFERS);
            assert_eq!(
                workers[1].counters.queue_drops,
                (RECEIVE_BUFFERS + 3) as u64
            );
            assert_eq!(
                workers[1].counters.tx_admission_drops,
                workers[1].counters.queue_drops
            );
            assert_eq!(workers[1].counters.handoff_drops, 0);
            assert_eq!(workers[1].returns[0].len(), BUFFERS);
            workers[1]
                .command(
                    0,
                    Command {
                        generation: 2,
                        phase: Phase::Quiesce,
                        connection: None,
                    },
                    0,
                )
                .unwrap();
            for _ in 0..BUFFERS / BATCH_SIZE {
                workers[1].drain_tap_inputs(Duration::ZERO).unwrap();
            }
            assert!(workers[1].sessions[0].tap_inputs.is_empty());
            assert_eq!(workers[1].returns[0].len(), BUFFERS);
            for _ in 0..32 {
                workers[0].drain_queues(Duration::ZERO).unwrap();
                workers[1].flush_returns();
            }
            for worker in &workers {
                assert_eq!(worker.free.len(), BUFFERS);
                assert_eq!(worker.sessions[0].tx_retained, 0);
                assert_eq!(worker.sessions[0].tx_bytes, 0);
            }
        }
    }

    #[test]
    #[ignore = "kernel ring test; run in a disposable container"]
    fn foreign_super_frame_reads_batch_without_expanding_on_the_reader() {
        use crate::tap::test_common::udp;
        use std::os::unix::net::UnixDatagram;
        let (mut worker, _) = receive_worker();
        // A ring test: without io_uring (before Linux 5.1) there is no batch.
        if worker.tap_reader.is_none() {
            return;
        }
        worker.sessions[0].tap_read_limit = 1;
        let (tx, mut incoming) = crate::spsc::channel();
        worker.outgoing[1] = Some(tx);
        let (fd, sender) = UnixDatagram::pair().unwrap();
        fd.set_nonblocking(true).unwrap();
        worker
            .reactor
            .remove(worker.sessions[0].tap.as_ref().unwrap().as_fd())
            .unwrap();
        worker
            .attach_tap(0, TapQueue::test_fd(fd.into(), true))
            .unwrap();
        let mut sources = Vec::new();
        for source in 0..11 {
            let mut input = udp::frame(false, source * 70, &[7; 7000]);
            let mut header = udp::partial(&mut input, false);
            input.splice(12..12, [0x88, 0xa8, 0, 7, 0x81, 0, 0, 42]);
            input[11] = (0..=255)
                .find(|&mac| {
                    input[11] = mac;
                    pack::flow_hash(&input) % 2 == 1
                })
                .unwrap();
            header[1] = 5;
            header[4..6].copy_from_slice(&100u16.to_ne_bytes());
            header[6..8].copy_from_slice(&42u16.to_ne_bytes());
            sender
                .send(&[header.as_slice(), input.as_slice()].concat())
                .unwrap();
            sources.push(input);
        }
        let mut seen = 0;
        let mut reads = 0;
        for (count, next) in [(1, 2), (2, 4), (4, 4), (4, 4)] {
            worker.read_tap(0, Duration::ZERO).unwrap();
            reads += count;
            assert_eq!(worker.sessions[0].tap_read_limit, next);
            assert_eq!(worker.counters.tap_read_requests, reads);
            assert!(worker.sessions[0].tap_inputs.is_empty());
            for _ in 0..count {
                let Some(Event::Frame(source)) = incoming.try_pop() else {
                    panic!("missing source");
                };
                assert_eq!(source.lane, 1);
                assert_eq!(&source.bytes[..source.length], sources[seen]);
                seen += 1;
                worker.release(source);
            }
            assert!(incoming.try_pop().is_none());
        }
        assert_eq!(seen, 11);
        assert_eq!(worker.counters.tap_gso_frames, 0);
        assert_eq!(worker.free.len(), BUFFERS);
        assert_eq!(worker.counters.queue_drops, 0);
    }

    #[test]
    #[ignore = "kernel ring test; run in a disposable container"]
    fn pool_pressure_does_not_shrink_the_tap_read_budget() {
        let (mut worker, tap) = receive_worker();
        // A ring test: without io_uring (before Linux 5.1) there is no batch.
        if worker.tap_reader.is_none() {
            return;
        }
        assert!(worker.tap_reader.as_ref().unwrap().enabled);
        worker.sessions[0].tx.truncate(1);
        worker.sessions[0].tap_read_limit = BATCH_SIZE;
        let reserve = owner_reserve(worker.sessions[0].tx_workers);
        let held = worker.free.split_off(RECEIVE_BUFFERS + 2 + reserve);
        tap.send(&[0; 60]).unwrap();
        worker.read_tap(0, Duration::ZERO).unwrap();
        assert_eq!(worker.sessions[0].tap_read_limit, BATCH_SIZE);
        assert_eq!(pending(&worker).len(), 1);
        assert_eq!(worker.free.len(), RECEIVE_BUFFERS + 1 + reserve);
        worker.free.extend(held);
        for _ in 0..BATCH_SIZE {
            tap.send(&[0; 60]).unwrap();
        }
        worker.read_tap(0, Duration::ZERO).unwrap();
        assert_eq!(pending(&worker).len(), BATCH_SIZE + 1);
        assert_eq!(worker.counters.tap_read_requests, (BATCH_SIZE + 1) as u64);
        assert_eq!(worker.counters.tap_ring_frames, (BATCH_SIZE + 1) as u64);
        assert_eq!(worker.counters.tap_read_calls, 2);
        worker.read_tap(0, Duration::ZERO).unwrap();
        assert_eq!(worker.sessions[0].tap_read_limit, 1);
        for _ in 0..2 {
            tap.send(&[0; 60]).unwrap();
        }
        worker.read_tap(0, Duration::ZERO).unwrap();
        assert_eq!(worker.sessions[0].tap_read_limit, 2);
        worker.read_tap(0, Duration::ZERO).unwrap();
        assert_eq!(pending(&worker).len(), BATCH_SIZE + 3);
        assert_eq!(worker.counters.queue_drops, 0);
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn receive_bursts_budget_expanded_datagrams_records_and_bytes() {
        // Exercise ordinary bursts, GRO bursts and record-heavy packed datagrams.
        for (segments, records) in [(1, 1), (100, 1), (20, 16)] {
            let (mut worker, rx) = receive_worker();
            let mut number = 1;
            for _ in 0..if segments == 1 { 100 } else { 2 } {
                let mut buffer = worker.free.pop().unwrap();
                for _ in 0..segments {
                    let data: Vec<_> = (0..records)
                        .map(|r| receive_piece((number - 1) * records + r + 1, 0, &[5; 60]))
                        .collect();
                    let length = receive_bytes(number, &data, &mut buffer.bytes[buffer.length..]);
                    if segments != 1 {
                        buffer.segment_size = length;
                    }
                    buffer.length += length;
                    number += 1;
                }
                worker.received.push_back(buffer);
            }
            assert!(worker.drain_packets(Duration::ZERO).unwrap());
            let first_bytes = worker.counters.delivered_frame_bytes;
            assert_eq!(first_bytes, 64 * 60);
            // Remaining work must yield to the caller, even inside one aggregate.
            assert!(!worker.received.is_empty());
            let mut delivered = 0;
            loop {
                let mut bytes = [0; 60];
                while let Ok(n) = rx.recv(&mut bytes) {
                    assert_eq!(n, 60);
                    assert_eq!(bytes, [5; 60]);
                    delivered += 1;
                }
                if !worker.drain_packets(Duration::ZERO).unwrap() {
                    worker.flush_taps(Duration::ZERO).unwrap();
                    while rx.recv(&mut bytes).is_ok() {
                        delivered += 1;
                    }
                    break;
                }
            }
            assert_eq!(delivered, (number - 1) * records);
            assert_eq!(worker.counters.admission_pressure, 0);
            assert_eq!(worker.counters.expired_frames, 0);
            assert_eq!(worker.free.len(), BUFFERS);
        }

        // The byte budget must yield before the datagram or record budgets.
        let (mut worker, _) = receive_worker();
        let mut number = 1;
        for _ in 0..2 {
            let mut buffer = worker.free.pop().unwrap();
            for _ in 0..30 {
                let length = receive_bytes(
                    number,
                    &[Record::Data {
                        frame_id: (7 << 48) | number,
                        total_len: 1514,
                        offset: 0,
                        bytes: &[3; 1164],
                        offload: false,
                        partial: false,
                        striped: false,
                    }],
                    &mut buffer.bytes[buffer.length..],
                );
                assert_eq!(length, 1232);
                buffer.segment_size = length;
                buffer.length += length;
                number += 1;
            }
            worker.received.push_back(buffer);
        }
        assert!(worker.drain_packets(Duration::ZERO).unwrap());
        assert_eq!(
            worker.sessions[0].rx[0].as_ref().unwrap().retained_frames(),
            54
        );
        assert_eq!(worker.received.front().unwrap().offset, 24 * 1232);
        assert!(!worker.drain_packets(Duration::ZERO).unwrap());
        assert_eq!(worker.counters.admission_pressure, 0);
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn blocked_tap_keeps_tails_but_never_acks_an_unretained_head() {
        use wire::{AckRange, MAX_ACK_RANGES};
        let full = reassembly::FRAME_CAPACITY as u64;
        for blocked in [false, true] {
            let (mut worker, rx) = receive_worker();
            let now = Duration::ZERO;
            let mut bytes = [0; 256];
            for number in 1..=full {
                let length =
                    receive_bytes(number, &[receive_piece(number, 0, &[7; 30])], &mut bytes);
                assert_eq!(
                    worker.sessions[0].rx[0]
                        .as_mut()
                        .unwrap()
                        .admit(&Datagram::decode(&bytes[..length]).unwrap(), now),
                    Admission::Fresh
                );
            }
            // Fill the simulated TAP's send queue before the completing piece arrives.
            let tap = worker.sessions[0].tap.as_mut().unwrap();
            if blocked {
                while tap.write_frame(&[0; 60]).is_ok() {}
            }
            let records = [
                receive_piece(1, 30, &[7; 30]),
                receive_piece(full + 1, 0, &[9; 30]),
            ];
            for _ in 0..2 {
                let mut buffer = worker.free.pop().unwrap();
                buffer.length = receive_bytes(full + 1, &records, &mut buffer.bytes);
                worker.received.push_back(buffer);
                worker.drain_packets(now).unwrap();
            }
            assert_eq!(
                worker.counters.admission_pressure,
                if blocked { 2 } else { 0 }
            );
            let lane = worker.sessions[0].rx[0].as_mut().unwrap();
            assert_eq!(lane.retained_frames(), reassembly::FRAME_CAPACITY);
            if blocked {
                assert_eq!(lane.front(now).unwrap().bytes, &[7; 60]);
            }
            let mut ranges = [AckRange { start: 0, end: 0 }; MAX_ACK_RANGES];
            let Some(Record::Ack {
                ranges: accepted, ..
            }) = lane.take_ack(now, &mut ranges)
            else {
                panic!()
            };
            assert_eq!(
                accepted.iter().collect::<Vec<_>>(),
                [AckRange {
                    start: 1,
                    end: if blocked { full } else { full + 1 }
                }]
            );
            if blocked {
                let retained = std::mem::take(&mut worker.free);
                worker.flush_taps(now).unwrap();
                assert!(!worker.sessions[0].tap_readable);
                assert!(worker.sessions[0].tap_writable);
                let mut events = [libc::epoll_event { events: 0, u64: 0 }; 4];
                assert_eq!(worker.reactor.wait(&mut events, 0).unwrap(), 0);
                while rx.recv(&mut bytes).is_ok() {}
                assert_eq!(worker.reactor.wait(&mut events, 0).unwrap(), 1);
                assert_eq!({ events[0].u64 }, TAP_TOKEN);
                assert_ne!(events[0].events & libc::EPOLLOUT as u32, 0);
                assert_eq!(events[0].events & libc::EPOLLIN as u32, 0);
                worker.free = retained;
            }
            worker.sessions[0].tap_blocked = false; // Simulate EPOLLOUT after draining.
            worker.flush_taps(now).unwrap();
            assert_eq!(rx.recv(&mut bytes).unwrap(), 60);
            assert_eq!(&bytes[..60], &[7; 60]);
            // Retry identical bytes and packet number: only the new head is retained.
            let mut buffer = worker.free.pop().unwrap();
            buffer.length = receive_bytes(full + 1, &records, &mut buffer.bytes);
            worker.received.push_back(buffer);
            worker.drain_packets(now).unwrap();
            let mut buffer = worker.free.pop().unwrap();
            buffer.length = receive_bytes(
                full + 2,
                &[receive_piece(full + 1, 30, &[9; 30])],
                &mut buffer.bytes,
            );
            worker.received.push_back(buffer);
            worker.drain_packets(now).unwrap();
            worker.flush_taps(now).unwrap();
            assert_eq!(rx.recv(&mut bytes).unwrap(), 60);
            assert_eq!(&bytes[..60], &[9; 60]);
            assert_eq!(
                rx.recv(&mut bytes).unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
            assert_eq!(worker.counters.delivered_frame_bytes, 120);
            assert_eq!(worker.free.len(), BUFFERS);
            let lane = worker.sessions[0].rx[0].as_mut().unwrap();
            let Some(Record::Ack {
                ranges: accepted, ..
            }) = lane.take_ack(Duration::from_millis(1), &mut ranges)
            else {
                panic!()
            };
            assert_eq!(
                accepted.iter().collect::<Vec<_>>(),
                [AckRange {
                    start: 1,
                    end: full + 2
                }]
            );
        }
    }

    #[test]
    fn offload_planes_follow_the_frame_slots() {
        use crate::config::{Peer, Session};
        let mut config = crate::config::Config::default();
        assert!(config.daemon.offload_frames);
        // Wide: an eighth of the slots, at least WIDE_MIN and never more than the slots.
        assert_eq!(
            offload_slots(&config, frames::CAPACITY, true),
            frames::CAPACITY / 8
        );
        assert_eq!(offload_slots(&config, 4096, true), 512);
        assert_eq!(offload_slots(&config, 512, true), frames::Store::WIDE_MIN);
        assert_eq!(offload_slots(&config, 100, true), frames::Store::WIDE_MIN);
        // Otherwise WIDE_MIN whatever the slots.
        assert_eq!(offload_slots(&config, 4096, false), frames::Store::WIDE_MIN);
        for wide in [false, true] {
            assert_eq!(offload_slots(&config, 32, wide), 32);
            assert_eq!(offload_slots(&config, 0, wide), 0);
        }
        // The surplus is what the wide pools hold beyond the least, over all workers.
        config.peers.push(Peer {
            name: "peer".into(),
            endpoint: "ep".into(),
            address: None,
            peer_port: 40000,
            scope_id: 0,
            tx_lanes: 4,
            outer_payload_limit: 8952,
            path_group: None,
        });
        config.sessions.push(Session {
            name: "tap".into(),
            peer: "peer".into(),
            cookie: crate::UnquicUuid::from_bytes([1; 16]),
            tap_name: None,
            inner_mtu: 1500,
            mac: None,
            queue_count: 4,
        });
        let plane = frames::Store::WIDE_BYTES;
        assert_eq!(wide_surplus(&config, 4, 2), Some(4 * (512 - 64) * plane));
        assert_eq!(wide_surplus(&config, 4, 4), Some(4 * (1024 - 64) * plane));
        assert_eq!(wide_surplus(&config, 4, 1), Some(4 * (256 - 64) * plane));
        assert_eq!(wide_surplus(&config, 0, 1), Some(0));
        config.daemon.offload_frames = false;
        assert_eq!(offload_slots(&config, 4096, true), 0);
        assert_eq!(wide_surplus(&config, 4, 2), Some(0));
    }

    #[test]
    fn frame_storage_follows_each_sessions_actual_owners() {
        use crate::config::{Config, Peer, Session};
        let mut config = Config::default();
        assert_eq!(frame_capacity(&config, 8, 0, 1), Some(0));
        assert_eq!(frame_capacity(&config, 0, 0, 1), None);
        assert_eq!(frame_capacity(&config, 8, 8, 1), None);
        config.peers.push(Peer {
            name: "peer".into(),
            endpoint: "ep".into(),
            address: None,
            peer_port: 40000,
            scope_id: 0,
            tx_lanes: 1,
            outer_payload_limit: 8952,
            path_group: None,
        });
        config.sessions.push(Session {
            name: "tap".into(),
            peer: "peer".into(),
            cookie: crate::UnquicUuid::from_bytes([1; 16]),
            tap_name: None,
            inner_mtu: 1500,
            mac: None,
            queue_count: 1,
        });
        for workers in [1, 2, 8, 64] {
            for queues in [1, workers] {
                for lanes in [1, 3, 64] {
                    config.peers[0].tx_lanes = lanes;
                    config.sessions[0].queue_count = queues;
                    let owners = queues.max(lanes.min(workers));
                    let expected = frames::CAPACITY / owners;
                    for id in 0..workers {
                        assert_eq!(
                            frame_capacity(&config, workers, id, 1),
                            Some(if id < owners { expected } else { 0 })
                        );
                        assert_eq!(
                            frame_capacity(&config, workers, id, 4),
                            Some(if id < owners {
                                (4 * expected).min(frames::CAPACITY)
                            } else {
                                0
                            })
                        );
                    }
                    // Another session contributes only its own quota, up to the pool cap.
                    let mut second = config.sessions[0].clone();
                    second.queue_count = workers;
                    config.sessions.push(second);
                    for id in 0..workers {
                        let first = if id < owners { expected } else { 0 };
                        assert_eq!(
                            frame_capacity(&config, workers, id, 1),
                            Some((first + frames::CAPACITY / workers).min(frames::CAPACITY))
                        );
                        // Four times as much only where both sessions still fit.
                        let first = (4 * first).min(frames::CAPACITY);
                        let second = frame_quota(workers, 4);
                        assert_eq!(
                            frame_capacity(&config, workers, id, 4),
                            (first + second <= frames::CAPACITY).then_some(first + second)
                        );
                    }
                    config.sessions.pop();
                }
            }
        }
        config.peers.clear();
        assert_eq!(frame_capacity(&config, 8, 0, 1), None);
    }

    #[test]
    fn origin_reservations_bound_every_session_direction() {
        for workers in 1..=64 {
            for scale in FRAME_SCALES {
                assert!(frame_quota(workers, scale) * workers <= scale * 8192);
                assert!(frame_quota(workers, scale) <= frames::CAPACITY);
            }
            assert!((64 * 1024 * 1024 / workers) * workers <= 64 * 1024 * 1024);
        }
        assert_eq!(frame_quota(1, 1), frames::CAPACITY);
        assert_eq!(frame_quota(64, 1), 128);
        // A larger scale gives each owner more, up to one whole store.
        assert_eq!(frame_quota(16, 4), 2048);
        assert_eq!(frame_quota(4, 4), frames::CAPACITY);
        assert_eq!(frame_quota(2, 4), frames::CAPACITY);
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn mtu_probes_route_to_lane_owners_and_survive_silent_size_filters() {
        let (first, _tap) = receive_worker();
        let mut second = Worker::new(1, Arc::clone(&first.shared), Control::new()).unwrap();
        second.io_time = Some(Ok);
        second.unpaced_fixture = true;
        let mut workers = [first, second];
        let connection = workers[0].sessions[0].connection;
        let remote = ReceiveSocket::bind("[::1]:40101".parse().unwrap(), None).unwrap();
        let mut payload = [0; crate::socket::MAX_UDP_PAYLOAD];
        for (index, worker) in workers.iter_mut().enumerate() {
            for session in 0..2 {
                worker
                    .command(
                        session,
                        Command {
                            generation: 1,
                            phase: Phase::Install,
                            connection,
                        },
                        0,
                    )
                    .unwrap();
                worker.sessions[session].acknowledged = None;
            }
            let path = &mut worker.transmit[0].paths[0];
            path.address = Some(remote.local_addr());
            let tx = &mut path.lanes[index];
            tx.mtu = pmtu::Path::new(crate::socket::MAX_UDP_PAYLOAD, Duration::ZERO).unwrap();
            tx.socket = Some(TransmitSocket::connect(&remote, remote.local_addr()).unwrap());
        }
        let (tx, rx) = crate::spsc::channel();
        workers[0].outgoing[1] = Some(tx);
        workers[1].incoming[0] = Some(rx);
        let mut reply_number = 0;
        let mut sent = [0; 2];
        let mut now = Duration::ZERO;
        // The reverse path remains usable; oversized forward probes disappear without ICMP.
        for capacity in [
            [1452, 4096],
            [BASE_UDP_PAYLOAD, crate::socket::MAX_UDP_PAYLOAD],
        ] {
            let end = now + Duration::from_secs(650);
            loop {
                for worker in &mut workers {
                    assert!(!worker.mtu_timers(now).unwrap());
                }
                while let Ok((length, _)) = remote.recv(&mut payload) {
                    let datagram = Datagram::decode(&payload[..length]).unwrap();
                    assert!(matches!(datagram.records().next(), Some(Record::Probe)));
                    let header = datagram.header();
                    let index = usize::from(header.lane) - 1;
                    sent[index] += 1;
                    if length > capacity[index] {
                        continue;
                    }
                    reply_number += 1;
                    let mut reply = workers[0].free.pop().unwrap();
                    reply.length = receive_bytes(
                        reply_number,
                        &[Record::ProbeReply {
                            lane: header.lane,
                            packet_number: header.packet_number,
                            payload_len: length as u16,
                        }],
                        &mut reply.bytes,
                    );
                    workers[0].received.push_back(reply);
                    workers[0]
                        .drain_packets(now + Duration::from_millis(1))
                        .unwrap();
                }
                workers[1]
                    .drain_queues(now + Duration::from_millis(1))
                    .unwrap();
                if workers.iter().enumerate().all(|(index, worker)| {
                    let mtu = &worker.transmit[0].paths[0].lanes[index].mtu;
                    mtu.payload_limit() == capacity[index]
                        && matches!(
                            mtu.state(),
                            crate::counters::PathMtuState::Baseline
                                | crate::counters::PathMtuState::Confirmed
                        )
                }) {
                    break;
                }
                assert!(now < end, "silent size filter did not converge");
                let due = workers.iter().map(|w| w.mtu_due).min().unwrap();
                now = due.max(now + Duration::from_millis(2));
            }
            for (index, worker) in workers.iter().enumerate() {
                assert!(sent[index] > 1);
                // One physical path is shared by both sessions, with independent lane limits.
                for session in &worker.sessions {
                    assert_eq!(
                        session.tx_totals[index].path_mtu_bytes,
                        (capacity[index] + 48) as u64
                    );
                }
            }
            now += Duration::from_secs(1);
        }
        assert_eq!(workers[0].free.len(), BUFFERS);
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn reconnect_rearms_failed_mtu_only_when_the_probe_connection_changes() {
        let (mut worker, _tap) = receive_worker();
        let connection = worker.sessions[0].connection.unwrap();
        let now = Duration::from_secs(20);
        let old = pmtu::ProbeId {
            session: 0,
            tag: connection.local_tag().get(),
            lane: 1,
            packet: 1,
        };
        let mtu = &mut worker.transmit[0].paths[0].lanes[0].mtu;
        assert!(mtu.local_too_big(BASE_UDP_PAYLOAD, 1279, Duration::ZERO));
        assert_eq!(mtu.poll(now), Some(BASE_UDP_PAYLOAD));
        assert!(mtu.submitted(old, BASE_UDP_PAYLOAD, now));
        let deadline = mtu.deadline();
        worker
            .command(
                1,
                Command {
                    generation: 1,
                    phase: Phase::Install,
                    connection: Some(connection),
                },
                0,
            )
            .unwrap();
        let mtu = &worker.transmit[0].paths[0].lanes[0].mtu;
        assert_eq!(mtu.deadline(), deadline);
        assert_eq!(mtu.probes(now).next(), Some((old, BASE_UDP_PAYLOAD)));
        worker
            .command(
                0,
                Command {
                    generation: 2,
                    phase: Phase::Quiesce,
                    connection: None,
                },
                0,
            )
            .unwrap();
        assert_eq!(worker.transmit[0].paths[0].probe_session, Some(1));
        let mtu = &mut worker.transmit[0].paths[0].lanes[0].mtu;
        assert_eq!(mtu.payload_limit(), 0);
        assert_eq!(mtu.poll(now), Some(BASE_UDP_PAYLOAD));
        assert!(!mtu.reply(old, BASE_UDP_PAYLOAD, now));
        let shared = pmtu::ProbeId { session: 1, ..old };
        assert!(mtu.submitted(shared, BASE_UDP_PAYLOAD, now));
        let install = Command {
            generation: 2,
            phase: Phase::Install,
            connection: Some(Connection {
                initiator: Tag::new(3).unwrap(),
                ..connection
            }),
        };
        worker.command(0, install, 0).unwrap();
        let mtu = &mut worker.transmit[0].paths[0].lanes[0].mtu;
        assert_eq!(mtu.payload_limit(), 0);
        assert!(!mtu.reply(shared, BASE_UDP_PAYLOAD, now));
        assert_eq!(mtu.poll(now), Some(BASE_UDP_PAYLOAD));
        let fresh = pmtu::ProbeId { tag: 3, ..old };
        assert!(mtu.submitted(fresh, BASE_UDP_PAYLOAD, now));
        worker.command(0, install, 0).unwrap();
        let mtu = &mut worker.transmit[0].paths[0].lanes[0].mtu;
        assert!(mtu.reply(fresh, BASE_UDP_PAYLOAD, now + Duration::from_millis(1)));
        assert_eq!(mtu.payload_limit(), BASE_UDP_PAYLOAD);
    }

    #[test]
    fn only_own_unexpanded_reads_hold_back_tap_reading() {
        let (_, [mut worker, _]) = test_workers();
        assert_ne!(worker.tap_capacity(0), 0);
        let mut input = worker.free.pop().unwrap();
        input.session = 0;
        input.handed = true;
        let source = worker.frames.insert_source(input).ok().unwrap();
        worker.sessions[0].tap_inputs.push_back(source);
        // Another reader's handed-over frame leaves this worker's TAP readable.
        assert_ne!(worker.tap_capacity(0), 0);
        worker.frames.source_mut(source).unwrap().handed = false;
        assert_eq!(worker.tap_capacity(0), 0);
    }

    #[test]
    fn tap_reads_leave_owners_room_to_accept_handed_frames() {
        let (_, [mut worker, _]) = test_workers();
        assert!(worker.sessions[0].tx_workers > 1);
        let receive = RECEIVE_BUFFERS - worker.rx_retained + 1;
        assert_eq!(owner_reserve(worker.sessions[0].tx_workers), BUFFERS / 8);
        assert_eq!(owner_reserve(1), 0);
        let mut held = Vec::new();
        while worker.free.len() > receive + BUFFERS / 8 + 1 {
            held.push(worker.free.pop().unwrap());
        }
        assert_eq!(worker.tap_capacity(0), 1);
        held.push(worker.free.pop().unwrap());
        // Reading stops here, while admission of handed-over frames, which
        // only keeps the receive reserve, still has buffers to exchange.
        assert_eq!(worker.tap_capacity(0), 0);
        assert!(worker.free.len() > receive);
        // A session no other worker transmits for keeps only the receive reserve.
        worker.sessions[0].tx_workers = 1;
        assert_eq!(worker.tap_capacity(0), BUFFERS / 8);
    }

    #[test]
    fn tx_hold_waits_for_a_second_datagram_and_releases_on_time() {
        let (_, [mut worker, _]) = test_workers();
        let params = wire::Params {
            port: 40000,
            max_frame_len: 9022,
            mandatory_features: 0,
            optional_features: 0,
        };
        let connection = Connection {
            role: handshake::Role::Initiator,
            initiator: Tag::new(1).unwrap(),
            responder: Tag::new(2).unwrap(),
            local: params,
            peer: wire::Params {
                port: 40001,
                ..params
            },
            max_frame_len: 9022,
        };
        let install = Command {
            generation: 1,
            phase: Phase::Install,
            connection: Some(connection),
        };
        worker.command(0, install, 0).unwrap();
        let mtu = &mut worker.transmit[0].paths[0].lanes[0].mtu;
        *mtu = pmtu::Path::new(1452, Duration::ZERO).unwrap();
        let length = mtu.poll(Duration::ZERO).unwrap();
        let id = pmtu::ProbeId {
            session: 0,
            tag: 1,
            lane: 1,
            packet: 1,
        };
        assert!(mtu.submitted(id, length, Duration::ZERO));
        assert!(mtu.reply(id, length, Duration::from_millis(1)));
        let limit = mtu.payload_limit();
        assert!(limit != 0);
        let hold = Duration::from_micros(200);
        worker.hold = hold;
        let input = |worker: &mut Worker, now: Duration| {
            let mut frame = worker.free.pop().unwrap();
            frame.length = 1522;
            frame.session = 0;
            frame.lane = 0;
            frame.tag = 1;
            frame.deadline = now + Duration::from_millis(100);
            worker.input_frame(frame, now).unwrap();
        };
        let pending = |worker: &Worker| {
            let batch = worker.sessions[0].batches[0].as_ref().unwrap();
            worker.frames.queued_bytes(&batch.pending, usize::MAX)
        };

        // One frame is under two datagrams: the lane waits, off the ready queue.
        let now = Duration::from_millis(2);
        input(&mut worker, now);
        worker.flush_frames(now).unwrap();
        assert_eq!(pending(&worker), 1522);
        assert_eq!(worker.sessions[0].tx_held, 1);
        assert_eq!(worker.sessions[0].tx_ready, 0);
        assert!(worker.ready.is_empty());
        assert_eq!(worker.hold_deadline(), Some(now + hold));
        assert!(worker.deadline(now).is_some_and(|due| due <= now + hold));
        // Short of the deadline it keeps waiting; at the deadline it is sent.
        worker.flush_frames(now + hold / 2).unwrap();
        assert_eq!(pending(&worker), 1522);
        worker.flush_frames(now + hold).unwrap();
        assert_eq!(pending(&worker), 0);
        assert_eq!(worker.sessions[0].tx_held, 0);
        assert_eq!(worker.hold_deadline(), None);

        // A second frame fills two datagrams and goes at once.
        let now = Duration::from_millis(3);
        input(&mut worker, now);
        worker.flush_frames(now).unwrap();
        assert_eq!(pending(&worker), 1522);
        input(&mut worker, now);
        worker.flush_frames(now).unwrap();
        assert!(3044 >= 2 * limit);
        assert_eq!(pending(&worker), 0);
        assert_eq!(
            worker.sessions[0].batches[0].as_ref().unwrap().hold_since,
            None
        );

        // Without the switch nothing waits.
        worker.hold = Duration::ZERO;
        let now = Duration::from_millis(4);
        worker.flush_frames(now).unwrap();
        input(&mut worker, now);
        worker.flush_frames(now).unwrap();
        assert_eq!(pending(&worker), 0);
        assert_eq!(worker.sessions[0].tx_held, 0);
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn mtu_reduction_repacks_unsent_ranges_in_every_shared_session() {
        let (mut worker, _tap) = receive_worker();
        let now = Duration::from_millis(10);
        let connection = worker.sessions[0].connection;
        worker
            .command(
                1,
                Command {
                    generation: 1,
                    phase: Phase::Install,
                    connection,
                },
                0,
            )
            .unwrap();
        let mtu = &mut worker.transmit[0].paths[0].lanes[0].mtu;
        *mtu = pmtu::Path::new(1452, Duration::ZERO).unwrap();
        for (number, at) in [(1, Duration::ZERO), (2, now)] {
            let length = mtu.poll(at).unwrap();
            let id = pmtu::ProbeId {
                session: 0,
                tag: 1,
                lane: 1,
                packet: number,
            };
            assert!(mtu.submitted(id, length, at));
            assert!(mtu.reply(id, length, at + Duration::from_millis(1)));
        }
        let old_limit = mtu.payload_limit();
        assert!(old_limit > BASE_UDP_PAYLOAD);
        let mut expected = [(0, 0, 0); 2];
        for (session, expected) in expected.iter_mut().enumerate() {
            let mut frame = worker.free.pop().unwrap();
            frame.length = 9022;
            frame.session = session;
            frame.lane = 0;
            frame.tag = 1;
            frame.deadline = now + Duration::from_millis(100);
            worker.input_frame(frame, now).unwrap();
            let batch = worker.sessions[session].batches[0].as_mut().unwrap();
            batch.frames[0] = batch.pending.pop_front(&mut worker.frames).unwrap();
            batch.len = 1;
            let mut batch = worker.sessions[session].batches[0].take().unwrap();
            batch
                .prepare(
                    worker.sessions[session].tx[0].as_mut().unwrap(),
                    &worker.frames,
                    old_limit,
                )
                .unwrap();
            let last = batch.plan.packet(batch.plan.len() - 1).unwrap().number;
            worker
                .submitted_batch(session, 0, &mut batch, 1, false)
                .unwrap();
            let frame = worker.frames.frame(batch.frames[0].unwrap()).unwrap();
            *expected = (frame.id, frame.offset, last);
            worker.sessions[session].batches[0] = Some(batch);
        }
        let mtu = &mut worker.transmit[0].paths[0].lanes[0].mtu;
        let before = (mtu.payload_limit(), mtu.state());
        assert!(mtu.local_too_big(old_limit, 1280, now));
        worker.mtu_changed(0, 0, 0, before, now);
        for (session, (id, offset, last)) in expected.into_iter().enumerate() {
            let local = &mut worker.sessions[session];
            let batch = local.batches[0].as_mut().unwrap();
            assert!(batch.plan.is_empty());
            assert_eq!(
                worker.frames.frame(batch.frames[0].unwrap()).unwrap().id,
                id
            );
            assert_eq!(
                worker
                    .frames
                    .frame(batch.frames[0].unwrap())
                    .unwrap()
                    .offset,
                offset
            );
            batch
                .prepare(
                    local.tx[0].as_mut().unwrap(),
                    &worker.frames,
                    BASE_UDP_PAYLOAD,
                )
                .unwrap();
            assert!(batch.plan.packet(0).unwrap().number > last);
            assert_eq!(
                batch.plan.pieces(0).unwrap().next().unwrap().1.start,
                offset
            );
            assert!(
                (0..batch.plan.len())
                    .all(|i| batch.plan.packet(i).unwrap().length <= BASE_UDP_PAYLOAD)
            );
        }
    }

    pub(super) fn inject_ptb(
        source: std::net::SocketAddrV6,
        remote: std::net::SocketAddrV6,
        bytes: &[u8],
        mtu: u32,
    ) {
        let length = bytes.len();
        // SAFETY: socket returns a new descriptor transferred to its sole owner.
        let icmp = unsafe {
            std::net::UdpSocket::from_raw_fd(
                cvt(libc::socket(
                    libc::AF_INET6,
                    libc::SOCK_RAW | libc::SOCK_CLOEXEC,
                    libc::IPPROTO_ICMPV6,
                ))
                .unwrap(),
            )
        };
        let mut message = [0; 8 + 40 + 8 + wire::HEADER_LEN];
        message[0] = 2;
        message[4..8].copy_from_slice(&mtu.to_be_bytes());
        let quoted = &mut message[8..];
        quoted[0] = 0x60;
        quoted[4..6].copy_from_slice(&((length + 8) as u16).to_be_bytes());
        quoted[6] = libc::IPPROTO_UDP as u8;
        quoted[7] = 64;
        quoted[8..24].copy_from_slice(&source.ip().octets());
        quoted[24..40].copy_from_slice(&remote.ip().octets());
        quoted[40..42].copy_from_slice(&source.port().to_be_bytes());
        quoted[42..44].copy_from_slice(&remote.port().to_be_bytes());
        quoted[44..46].copy_from_slice(&((length + 8) as u16).to_be_bytes());
        quoted[48..].copy_from_slice(&bytes[..wire::HEADER_LEN]);
        let destination = std::net::SocketAddrV6::new(*source.ip(), 0, 0, 0);
        assert_eq!(icmp.send_to(&message, destination).unwrap(), message.len());
    }

    #[test]
    #[ignore = "requires a disposable container and network namespace capabilities"]
    fn mtu_error_queue_rejects_forged_quotes_and_accepts_live_probe_ptb() {
        use std::process::Command;
        // SAFETY: only this test thread and its children enter the disposable namespace.
        cvt(unsafe { libc::unshare(libc::CLONE_NEWNET) }).unwrap();
        assert!(
            Command::new("ip")
                .args(["link", "set", "lo", "mtu", "9000", "up"])
                .status()
                .unwrap()
                .success()
        );
        let (mut worker, _tap) = receive_worker();
        let remote = ReceiveSocket::bind("[::1]:40101".parse().unwrap(), None).unwrap();
        let mut socket = TransmitSocket::connect(&remote, remote.local_addr()).unwrap();
        socket.enable_mtu_discovery().unwrap();
        worker.reactor.add(socket.as_fd(), TX_TOKEN, 0).unwrap();
        worker.transmit[0].paths[0].address = Some(remote.local_addr());
        worker.transmit[0].paths[0].lanes[0].socket = Some(socket);
        worker.transmit[0].paths[0].lanes[0].mtu =
            pmtu::Path::new(crate::socket::MAX_UDP_PAYLOAD, Duration::ZERO).unwrap();
        let mut bytes = [0; crate::socket::MAX_UDP_PAYLOAD];
        worker.mtu_timers(Duration::ZERO).unwrap();
        let (length, _) = remote.recv(&mut bytes).unwrap();
        let baseline = Header::decode(&bytes[..length]).unwrap();
        worker.feedback(
            0,
            1,
            baseline.packet_number,
            length as u16,
            Duration::from_millis(1),
        );
        let now = Duration::from_millis(6);
        worker.mtu_timers(now).unwrap();
        let (length, source) = remote.recv(&mut bytes).unwrap();
        assert!(length > 1452);
        let large = Header::decode(&bytes[..length]).unwrap();
        for forged in [true, false] {
            if forged {
                bytes[4] ^= 1;
            }
            inject_ptb(source, remote.local_addr(), &bytes[..length], 1500);
            let mut events = [libc::epoll_event { events: 0, u64: 0 }; 4];
            let count = worker.reactor.wait(&mut events, 100).unwrap();
            assert!(events[..count].iter().any(|event| event.u64 == TX_TOKEN
                && event.events & libc::EPOLLERR as u32 != 0));
            if forged {
                let socket = worker.transmit[0].paths[0].lanes[0]
                    .socket
                    .as_ref()
                    .unwrap();
                assert_eq!(
                    socket
                        .send(&bytes[..BASE_UDP_PAYLOAD], BASE_UDP_PAYLOAD)
                        .unwrap_err()
                        .raw_os_error(),
                    Some(libc::EMSGSIZE)
                );
                worker
                    .mtu_send_error(0, 0, 0, BASE_UDP_PAYLOAD, now)
                    .unwrap();
            } else {
                assert!(worker.mtu_error(0, 0, 0, now).unwrap());
            }
            let mtu = &worker.transmit[0].paths[0].lanes[0].mtu;
            assert_eq!(mtu.probes(now).count(), usize::from(forged));
            assert_eq!(mtu.payload_limit(), BASE_UDP_PAYLOAD);
            if forged {
                bytes[4] ^= 1;
            }
        }
        // An old success cannot undo an accepted reduction, and hints alone never raise DATA.
        worker.feedback(0, 1, large.packet_number, length as u16, now);
        assert_eq!(
            worker.transmit[0].paths[0].lanes[0].mtu.payload_limit(),
            BASE_UDP_PAYLOAD
        );
        worker.mtu_timers(Duration::from_millis(12)).unwrap();
        let (length, _) = remote.recv(&mut bytes).unwrap();
        assert_eq!(length, 1452);
        let packet = Header::decode(&bytes[..length]).unwrap();
        worker.feedback(
            0,
            1,
            packet.packet_number,
            length as u16,
            Duration::from_millis(13),
        );
        assert_eq!(
            worker.transmit[0].paths[0].lanes[0].mtu.payload_limit(),
            1452
        );
        assert!(
            worker.transmit[0].paths[0].lanes[0]
                .socket
                .as_ref()
                .unwrap()
                .gso_enabled()
        );
        assert!(
            Command::new("ip")
                .args(["link", "set", "lo", "mtu", "1400"])
                .status()
                .unwrap()
                .success()
        );
        let now = Duration::from_millis(20);
        let mut frame = worker.free.pop().unwrap();
        frame.session = 0;
        frame.tag = 1;
        frame.lane = 0;
        frame.length = 9022;
        frame.deadline = Duration::from_secs(1);
        worker.input_frame(frame, now).unwrap();
        worker.flush_frames(now).unwrap();
        let batch = worker.sessions[0].batches[0].as_ref().unwrap();
        assert_eq!(batch.len, 1);
        assert!(batch.plan.is_empty());
        assert_eq!(
            worker
                .frames
                .frame(batch.frames[0].unwrap())
                .unwrap()
                .offset,
            0
        );
        let tx = &worker.transmit[0].paths[0].lanes[0];
        assert_eq!(tx.mtu.payload_limit(), BASE_UDP_PAYLOAD);
        assert!(tx.socket.as_ref().unwrap().gso_enabled());
        worker.flush_frames(now).unwrap();
        let mut delivered = 0;
        while let Ok((length, _)) = remote.recv(&mut bytes) {
            assert!(length <= BASE_UDP_PAYLOAD);
            for record in Datagram::decode(&bytes[..length]).unwrap().records() {
                if let Record::Data { bytes, .. } = record {
                    delivered += bytes.len();
                }
            }
        }
        assert_eq!(delivered, 9022);
        assert!(worker.ready.is_empty());
        assert_eq!(worker.free.len(), BUFFERS);
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn transmit_pending_keeps_fifo_across_full_batches() {
        for expired in [0, 65, 66] {
            let (_, mut workers) = test_workers();
            let mut other = workers[1].free.pop().unwrap();
            let worker = &mut workers[0];
            let (tx, _rx) = crate::spsc::channel();
            worker.outgoing[1] = Some(tx);
            let params = wire::Params {
                port: 40000,
                max_frame_len: 1514,
                mandatory_features: 0,
                optional_features: 0,
            };
            for session in 0..2 {
                worker
                    .command(
                        session,
                        Command {
                            generation: 0,
                            phase: Phase::Install,
                            connection: Some(Connection {
                                role: handshake::Role::Initiator,
                                initiator: Tag::new(1).unwrap(),
                                responder: Tag::new(2).unwrap(),
                                local: params,
                                peer: params,
                                max_frame_len: 1514,
                            }),
                        },
                        0,
                    )
                    .unwrap();
            }
            let rx = ReceiveSocket::bind("[::1]:40001".parse().unwrap(), None).unwrap();
            worker.transmit[0].paths[0].lanes[0].socket =
                Some(TransmitSocket::connect(&rx, rx.local_addr()).unwrap());
            worker.transmit[0].paths[0].lanes[0].blocked = true;
            for _ in 0..128 {
                let mut buffer = worker.free.pop().unwrap();
                buffer.tag = 1;
                buffer.length = 60;
                buffer.deadline = Duration::from_secs(1);
                worker.input_frame(buffer, Duration::ZERO).unwrap();
            }
            // Leave one batch slot and one pending frame beyond this turn's budget.
            let batch = worker.sessions[0].batches[0].as_mut().unwrap();
            for frame in &mut batch.frames[..63] {
                *frame = batch.pending.pop_front(&mut worker.frames).unwrap();
            }
            batch.len = 63;
            other.session = 1;
            other.tag = 1;
            other.length = 60;
            other.deadline = Duration::from_secs(1);
            worker.input_frame(other, Duration::ZERO).unwrap();
            worker.flush_frames(Duration::ZERO).unwrap();
            let now = Duration::from_millis(10);
            if expired != 0 {
                let index = *pending(worker)
                    .iter()
                    .find(|&&id| {
                        let frame = worker.frames.frame(id).unwrap();
                        worker.frames.source(frame.source).unwrap().session == 0
                            && frame.id == (1 << 48) | expired
                    })
                    .unwrap();
                worker.frames.set_deadline(index, now);
            }
            for _ in 0..3 {
                worker.flush_frames(now).unwrap();
                assert_eq!(worker.sessions[0].batches[0].as_ref().unwrap().len, 64);
                assert_eq!(pending(worker).len(), 64 - usize::from(expired != 0));
                assert_eq!(worker.sessions[1].batches[0].as_ref().unwrap().len, 1);
            }
            worker.transmit[0].paths[0].lanes[0].blocked = false;
            let mut received = Vec::new();
            let mut bytes = [0; BASE_UDP_PAYLOAD];
            for _ in 0..4 {
                worker.flush_frames(now).unwrap();
                while let Ok((length, _)) = rx.recv(&mut bytes) {
                    let datagram = Datagram::decode(&bytes[..length]).unwrap();
                    if datagram.header().cookie != crate::UnquicUuid::from_bytes([1; 16]) {
                        continue;
                    }
                    for record in datagram.records() {
                        if let Record::Data {
                            frame_id,
                            offset: 0,
                            ..
                        } = record
                        {
                            received.push(frame_id);
                        }
                    }
                }
            }
            assert_eq!(
                received,
                (1..=128)
                    .filter(|id| *id != expired)
                    .map(|id| (1 << 48) | id)
                    .collect::<Vec<_>>()
            );
            assert!(pending(worker).is_empty());
            let command = worker.sessions[0].installed.unwrap();
            worker
                .command(
                    0,
                    Command {
                        generation: command.generation + 1,
                        ..command
                    },
                    0,
                )
                .unwrap();
            assert!(
                worker.sessions[0].batches[0]
                    .as_ref()
                    .unwrap()
                    .pending
                    .is_empty()
            );
        }
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn transmit_batches_retain_partial_sends_expire_frames_and_quiesce() {
        let (_, mut workers) = test_workers();
        let params = wire::Params {
            port: 40000,
            max_frame_len: 9022,
            mandatory_features: 0,
            optional_features: 0,
        };
        for session in 0..2 {
            workers[0]
                .command(
                    session,
                    Command {
                        generation: 0,
                        phase: Phase::Install,
                        connection: Some(Connection {
                            role: handshake::Role::Initiator,
                            initiator: Tag::new(1 + session as u128 * 10).unwrap(),
                            responder: Tag::new(2).unwrap(),
                            local: params,
                            peer: wire::Params {
                                port: 40001,
                                ..params
                            },
                            max_frame_len: 9022,
                        }),
                    },
                    0,
                )
                .unwrap();
            workers[0].sessions[session].acknowledged = None;
        }
        let rx = ReceiveSocket::bind("[::1]:40001".parse().unwrap(), None).unwrap();
        let tx = TransmitSocket::connect(&rx, rx.local_addr()).unwrap();
        workers[0].transmit[0].paths[0].lanes[0].socket = Some(tx);
        workers[0].transmit[0].paths[0].lanes[0].blocked = true;
        for index in 0..pack::BATCH_CAPACITY {
            let mut buffer = workers[0].free.pop().unwrap();
            buffer.session = 0;
            buffer.lane = 0;
            buffer.tag = 1;
            buffer.length = MAX_FRAME_LEN;
            buffer.bytes[..MAX_FRAME_LEN].fill(index as u8);
            buffer.deadline = Duration::from_millis(if index == 0 { 10 } else { 100 });
            buffer.tx_reserved = true;
            workers[0].sessions[0].tx_retained += 1;
            workers[0].sessions[0].tx_bytes += buffer.length;
            workers[0].input_frame(buffer, Duration::ZERO).unwrap();
        }
        workers[0].flush_frames(Duration::ZERO).unwrap();
        assert!(pending(&workers[0]).is_empty());
        assert_eq!(workers[0].ready.len(), 1);
        let mut batch = workers[0].sessions[0].batches[0].take().unwrap();
        batch
            .prepare(
                workers[0].sessions[0].tx[0].as_mut().unwrap(),
                &workers[0].frames,
                BASE_UDP_PAYLOAD,
            )
            .unwrap();
        assert!(batch.plan.len() > 1);
        let mut last_packet = batch.plan.packet(batch.plan.len() - 1).unwrap().number;
        // Feed a successful one-packet prefix, then hold the socket unwritable.
        workers[0]
            .submitted_batch(0, 0, &mut batch, 1, false)
            .unwrap();
        assert_eq!(
            workers[0]
                .frames
                .frame(batch.frames[0].unwrap())
                .unwrap()
                .offset,
            1164
        );
        workers[0]
            .flush_batch(0, 0, &mut batch, Duration::from_millis(1))
            .unwrap();
        assert!(batch.plan.is_empty());
        workers[0]
            .flush_batch(0, 0, &mut batch, Duration::from_millis(10))
            .unwrap();
        assert_eq!(batch.len, 64);
        workers[0].sessions[0].batches[0] = Some(batch);
        assert!(!workers[0].expire_frames(Duration::from_millis(10)).unwrap());
        let batch = workers[0].sessions[0].batches[0].take().unwrap();
        assert_eq!(batch.len, 63);
        assert!(batch.plan.is_empty());
        assert_eq!(
            workers[0]
                .frames
                .frame(batch.frames[0].unwrap())
                .unwrap()
                .id,
            (1 << 48) | 2
        );
        assert_eq!(
            workers[0]
                .frames
                .frame(batch.frames[0].unwrap())
                .unwrap()
                .offset,
            0
        );
        let slabs = pack::BATCH_CAPACITY.div_ceil(RECEIVE_BYTES / MAX_FRAME_LEN);
        assert_eq!(workers[0].sessions[0].tx_retained, 63 + slabs);
        assert_eq!(
            workers[0].sessions[0].tx_bytes,
            pack::BATCH_CAPACITY * MAX_FRAME_LEN
        );
        workers[0].sessions[0].batches[0] = Some(batch);
        workers[0].transmit[0].paths[0].lanes[0].blocked = false;
        let mut reassembly = reassembly::Lane::new(1, 9022).unwrap();
        let mut delivered = 0;
        let mut physical_bytes = 0;
        for _ in 0..32 {
            workers[0].flush_frames(Duration::from_millis(10)).unwrap();
            loop {
                let mut bytes = [0; BASE_UDP_PAYLOAD];
                let length = match rx.recv(&mut bytes) {
                    Ok((length, _)) => length,
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                    Err(error) => panic!("{error}"),
                };
                let datagram = Datagram::decode(&bytes[..length]).unwrap();
                assert!(datagram.header().packet_number > last_packet);
                last_packet = datagram.header().packet_number;
                physical_bytes += (length + 48) as u64;
                assert_eq!(
                    reassembly.admit(&datagram, Duration::from_millis(10)),
                    Admission::Fresh
                );
                while let Some(frame) = reassembly.front(Duration::from_millis(10)) {
                    delivered += 1;
                    assert_eq!(frame.bytes, &[delivered as u8; MAX_FRAME_LEN]);
                    reassembly.finish_front();
                }
            }
            if workers[0].ready.is_empty() {
                break;
            }
        }
        assert_eq!(delivered, 63);
        assert_eq!(workers[0].free.len(), BUFFERS);
        assert_eq!(workers[0].sessions[0].tx_retained, 0);
        assert_eq!(workers[0].sessions[0].totals.expired_frames, 1);
        assert_eq!(
            workers[0].sessions[0].totals.tx_outer_bytes,
            physical_bytes + 1280
        );

        // A partial send can free an early slot while a later packet still names another.
        workers[0].transmit[0].paths[0].lanes[0].blocked = true;
        for index in 0..2 {
            let mut buffer = workers[0].free.pop().unwrap();
            buffer.session = 0;
            buffer.lane = 0;
            buffer.tag = 1;
            buffer.length = 1514;
            buffer.bytes[..1514].fill(index as u8);
            buffer.deadline = Duration::from_millis(100);
            buffer.tx_reserved = true;
            workers[0].sessions[0].tx_retained += 1;
            workers[0].sessions[0].tx_bytes += buffer.length;
            workers[0].input_frame(buffer, Duration::ZERO).unwrap();
        }
        workers[0].flush_frames(Duration::ZERO).unwrap();
        let mut batch = workers[0].sessions[0].batches[0].take().unwrap();
        batch
            .prepare(
                workers[0].sessions[0].tx[0].as_mut().unwrap(),
                &workers[0].frames,
                BASE_UDP_PAYLOAD,
            )
            .unwrap();
        let tail = batch.plan.packet(2).unwrap();
        workers[0]
            .submitted_batch(0, 0, &mut batch, 2, false)
            .unwrap();
        assert_eq!(batch.len, 1);
        assert_eq!(
            workers[0]
                .frames
                .frame(batch.frames[0].unwrap())
                .unwrap()
                .offset,
            794
        );
        assert!(batch.plan.is_empty());
        batch
            .prepare(
                workers[0].sessions[0].tx[0].as_mut().unwrap(),
                &workers[0].frames,
                BASE_UDP_PAYLOAD,
            )
            .unwrap();
        let unused = batch.plan.packet(0).unwrap().number;
        assert!(unused > tail.number);
        let charged = workers[0].sessions[0].totals.tx_outer_bytes;
        workers[0]
            .submitted_batch(0, 0, &mut batch, 0, false)
            .unwrap();
        assert!(batch.plan.is_empty());
        assert_eq!(
            workers[0]
                .frames
                .frame(batch.frames[0].unwrap())
                .unwrap()
                .offset,
            794
        );
        assert_eq!(workers[0].sessions[0].totals.tx_outer_bytes, charged);
        // A control transmission may overtake the discarded packet-number suffix.
        let control = workers[0]
            .send_record(0, Record::Probe, Duration::ZERO)
            .unwrap()
            .unwrap();
        assert!(control.0 > unused);
        let mut bytes = [0; BASE_UDP_PAYLOAD];
        let length = rx.recv(&mut bytes).unwrap().0;
        assert_eq!(
            Datagram::decode(&bytes[..length])
                .unwrap()
                .header()
                .packet_number,
            control.0
        );
        workers[0].sessions[0].batches[0] = Some(batch);
        workers[0].transmit[0].paths[0].lanes[0].blocked = false;
        workers[0].flush_frames(Duration::ZERO).unwrap();
        let length = rx.recv(&mut bytes).unwrap().0;
        let datagram = Datagram::decode(&bytes[..length]).unwrap();
        assert!(datagram.header().packet_number > control.0);
        assert!(matches!(datagram.records().next(), Some(Record::Data {
            offset: 794, bytes, ..
        }) if bytes == [1; 720]));
        assert!(workers[0].ready.is_empty());
        assert_eq!(workers[0].free.len(), BUFFERS);
        assert_eq!(workers[0].sessions[0].tx_retained, 0);

        // Quiesce two sessions with queued batches and a full foreign return ring.
        let (tx, rx) = crate::spsc::channel();
        workers[0].outgoing[1] = Some(tx);
        workers[1].incoming[0] = Some(rx);
        for _ in 0..crate::spsc::CAPACITY {
            assert!(
                workers[0]
                    .push(
                        1,
                        Event::ProbeFeedback {
                            session: 0,
                            tag: 0,
                            lane: 1,
                            packet: 0,
                            length: 0,
                        }
                    )
                    .is_ok()
            );
        }
        workers[0].transmit[0].paths[0].lanes[0].blocked = true;
        for (origin, session) in [(0, 0), (1, 0), (0, 1)] {
            let mut buffer = workers[origin].free.pop().unwrap();
            buffer.session = session;
            buffer.lane = 0;
            buffer.tag = 1 + session as u128 * 10;
            buffer.length = 60;
            buffer.deadline = Duration::from_millis(100);
            buffer.tx_reserved = true;
            workers[origin].sessions[session].tx_retained += 1;
            workers[origin].sessions[session].tx_bytes += buffer.length;
            workers[0].input_frame(buffer, Duration::ZERO).unwrap();
        }
        workers[0].flush_frames(Duration::ZERO).unwrap();
        assert_eq!(workers[0].ready.len(), 2);
        for session in 0..2 {
            let local = &mut workers[0].sessions[session];
            local.batches[0]
                .as_mut()
                .unwrap()
                .prepare(
                    local.tx[0].as_mut().unwrap(),
                    &workers[0].frames,
                    BASE_UDP_PAYLOAD,
                )
                .unwrap();
            workers[0]
                .command(
                    session,
                    Command {
                        generation: 1,
                        phase: Phase::Quiesce,
                        connection: None,
                    },
                    0,
                )
                .unwrap();
        }
        workers[0].progress_barriers(Duration::ZERO).unwrap();
        assert!(workers[0].sessions.iter().all(|s| s.command.is_some()));
        workers[0].flush_frames(Duration::ZERO).unwrap();
        workers[0].progress_barriers(Duration::ZERO).unwrap();
        assert!(
            workers[0]
                .sessions
                .iter()
                .all(|s| s.command.is_none() && s.tx_ready == 0)
        );
        assert!(workers[0].ready.is_empty());
        assert_eq!(workers[0].returns[1].len(), 1);
        for _ in 0..32 {
            workers[1].drain_queues(Duration::ZERO).unwrap();
            workers[0].flush_returns();
        }
        assert!(workers[0].returns[1].is_empty());
        assert_eq!(workers[1].sessions[0].tx_retained, 0);
        assert_eq!(workers[1].free.len(), BUFFERS);
        assert_eq!(workers[0].free.len(), BUFFERS);
    }

    pub(super) fn test_workers() -> (Arc<Shared>, [Worker; 2]) {
        test_workers_with_lanes(2)
    }

    pub(super) fn test_workers_with_lanes(tx_lanes: usize) -> (Arc<Shared>, [Worker; 2]) {
        test_workers_with(tx_lanes, false)
    }

    /// Two workers; `flows` gives them the shared flow table.
    fn test_workers_with(tx_lanes: usize, flows: bool) -> (Arc<Shared>, [Worker; 2]) {
        use crate::config::{Config, Daemon, Endpoint, Peer, Session as ConfigSession};
        use std::{
            net::Ipv6Addr,
            sync::atomic::{AtomicU8, AtomicU64},
        };
        let mut config = Config {
            daemon: Daemon::default(),
            endpoints: vec![Endpoint {
                name: "rx".into(),
                listen_address: Ipv6Addr::LOCALHOST,
                listen_port: 40000,
                scope_id: 0,
                bind_device: None,
            }],
            peers: vec![Peer {
                name: "peer".into(),
                endpoint: "rx".into(),
                address: Some(Ipv6Addr::LOCALHOST),
                peer_port: 40001,
                scope_id: 0,
                tx_lanes,
                outer_payload_limit: BASE_UDP_PAYLOAD,
                path_group: None,
            }],
            sessions: vec![ConfigSession {
                name: "tap".into(),
                peer: "peer".into(),
                cookie: crate::UnquicUuid::from_bytes([1; 16]),
                tap_name: None,
                inner_mtu: 1500,
                mac: None,
                queue_count: 2,
            }],
        };
        let mut second = config.sessions[0].clone();
        second.name = "other".into();
        second.cookie = crate::UnquicUuid::from_bytes([2; 16]);
        config.sessions.push(second);
        let config = config.validate().unwrap();
        let shared = Arc::new(Shared {
            config,
            frame_scale: 1,
            wide_planes: false,
            wakes: (0..2).map(|_| Arc::new(Wake::new().unwrap())).collect(),
            owners: (0..2)
                .map(|_| (0..65_536).map(|_| AtomicU8::new(0)).collect())
                .collect(),
            status: (0..2).map(|_| AtomicU8::new(0)).collect(),
            generations: (0..2).map(|_| AtomicU64::new(0)).collect(),
            counters: (0..2).map(|_| crate::counters::Counters::new()).collect(),
            session_counters: (0..4).map(|_| crate::counters::Counters::new()).collect(),
            peer_counters: (0..2).map(|_| crate::counters::Counters::new()).collect(),
            receive_counters: (0..4 * LANES)
                .map(|_| crate::counters::LaneCounters::new())
                .collect(),
            transmit_counters: (0..2)
                .map(|_| {
                    (0..tx_lanes)
                        .map(|_| crate::counters::LaneCounters::new())
                        .collect()
                })
                .collect(),
            bound: vec![AtomicU64::new(0)],
            requests: std::sync::Mutex::new(crate::spsc::channel().0),
            address_pending: vec![std::sync::atomic::AtomicBool::new(false)],
            address_ready: (0..2).map(|_| AtomicU64::new(0)).collect(),
            flow_cursors: (0..2)
                .filter(|_| flows)
                .map(|_| std::sync::atomic::AtomicUsize::new(0))
                .collect(),
            flows: (0..FLOW_SLOTS)
                .filter(|_| flows)
                .map(|_| AtomicU64::new(0))
                .collect(),
            stripes: (0..2)
                .map(|_| (0..STRIPE_SLOTS).map(|_| Stripe::default()).collect())
                .collect(),
            backlog: (0..2)
                .map(|_| (0..tx_lanes).map(|_| AtomicU64::new(0)).collect())
                .collect(),
            rotation: (0..2).map(|_| AtomicU8::new(0)).collect(),
            failed_lanes: (0..2).map(|_| AtomicU64::new(0)).collect(),
            probe_next: AtomicU64::new(0),
            // Every lane is in use unless a test folds them itself.
            open_lanes: (0..2).map(|_| AtomicU8::new(LANES_ALWAYS)).collect(),
            lane_pressed: (0..2)
                .map(|_| std::sync::atomic::AtomicBool::new(false))
                .collect(),
            busy: (0..2).map(|_| AtomicU64::new(0)).collect(),
        });
        let workers: [Worker; 2] = std::array::from_fn(|id| {
            let mut worker = Worker::new(id, Arc::clone(&shared), Control::new()).unwrap();
            worker.io_time = Some(Ok);
            worker.unpaced_fixture = true;
            worker
        });

        (shared, workers)
    }

    // Two linked senders with both sessions installed. Packets 1..=200 are
    // submitted on each local lane, so ACKs can pass validation. Unlike the
    // ignored fixtures above, this opens no socket or TAP: only eventfd, epoll,
    // timerfd and io_uring descriptors, so ordinary test runs can use it.
    fn linked_workers() -> (Arc<Shared>, [Worker; 2]) {
        let (shared, mut workers) = test_workers();
        let params = wire::Params {
            port: 40000,
            max_frame_len: 9022,
            mandatory_features: 0,
            optional_features: 0,
        };
        let connection = Connection {
            role: handshake::Role::Initiator,
            initiator: Tag::new(1).unwrap(),
            responder: Tag::new(2).unwrap(),
            local: params,
            peer: wire::Params {
                port: 40001,
                ..params
            },
            max_frame_len: 9022,
        };
        for from in 0..2 {
            let (tx, rx) = crate::spsc::channel();
            workers[from].outgoing[1 - from] = Some(tx);
            workers[1 - from].incoming[from] = Some(rx);
        }
        let install = Command {
            generation: 1,
            phase: Phase::Install,
            connection: Some(connection),
        };
        for worker in &mut workers {
            for session in 0..2 {
                worker.command(session, install, 0).unwrap();
            }
            worker.unpaced_fixture = false;
        }
        Worker::init_senders(&mut workers).unwrap();
        let mut probe = [0; 64];
        for worker in &mut workers {
            let lane = worker.id;
            for session in 0..2 {
                worker.install_sender(session, 1, true).unwrap();
                let index = worker.sender_index(session, lane).unwrap();
                for _ in 0..200 {
                    let packet = worker.sessions[session].tx[lane]
                        .as_mut()
                        .unwrap()
                        .record(Record::Probe, &mut probe)
                        .unwrap();
                    let state = &mut worker.sender.lanes[index];
                    state
                        .history
                        .reserve(packet.number, (packet.length + 48) as u16, true, true)
                        .unwrap();
                    assert!(state.submitted(packet.number, Duration::ZERO, None));
                }
            }
        }
        (shared, workers)
    }

    // Worker 1 owns lane 7 of session 0, so its datagrams need no handoff.
    fn local_receive_lane(shared: &Shared, workers: &mut [Worker; 2]) {
        let mut lane = workers[0].sessions[0].free.pop().unwrap();
        lane.reset(7, 9022).unwrap();
        workers[1].sessions[0].put_rx_at(0, lane).unwrap();
        workers[1].sessions[0].rx_index[7] = 1;
        shared.owners[0][7].store(2, Ordering::Release);
    }

    fn receive(worker: &mut Worker, bytes: &[u8], segment: usize, now: Duration) -> io::Result<()> {
        let mut buffer = worker.free.pop().unwrap();
        buffer.length = bytes.len();
        buffer.bytes[..bytes.len()].copy_from_slice(bytes);
        buffer.segment_size = segment;
        buffer.deadline = now;
        worker.received.push_back(buffer);
        while worker.drain_packets(now)? {}
        Ok(())
    }

    #[test]
    fn ack_floods_behind_backed_up_sender_queues_keep_both_workers() {
        let (shared, mut workers) = linked_workers();
        local_receive_lane(&shared, &mut workers);
        let now = Duration::ZERO;
        // Neither worker drains the other, so sender messages stay queued.
        for (index, worker) in workers.iter_mut().enumerate() {
            let filler = || Event::ProbeFeedback {
                session: 0,
                tag: 0,
                lane: 1,
                packet: 0,
                length: 0,
            };
            while worker.push(1 - index, filler()).is_ok() {}
            // Sends and other gated messages fill the queue up to their limit.
            while sender::room(&worker.sender.outgoing, 2) {
                let message = if index == 0 {
                    // A stale round: worker 1 discards it.
                    sender::Message::Probe {
                        group: 0,
                        epoch: u64::MAX,
                        session: 0,
                        generation: 1,
                        lane: 2,
                        count: 1,
                    }
                } else {
                    sender::Message::ProbeReplied { group: 0 }
                };
                worker.sender.queue(1 - index, message).unwrap();
            }
        }
        // Every record names lane 1, owned by worker 0, and takes one ACK buffer.
        let ranges = [wire::AckRange { start: 1, end: 1 }];
        let ack = Record::Ack {
            lane: 1,
            delay_us: 0,
            ranges: wire::AckRanges::new(&ranges).unwrap(),
        };
        let mut bytes = [0; 4096];
        for number in 1..=2 {
            let length = receive_bytes(number, &[ack; wire::MAX_RECORDS], &mut bytes);
            receive(&mut workers[1], &bytes[..length], 0, now).unwrap();
        }
        assert!(workers[1].sender.ack_free.is_empty());
        assert_eq!(workers[1].counters.ack_buffer_drops, 2 * 64 - 32);
        // Worker 0 applies them and queues every buffer's return behind its own backlog.
        for _ in 0..64 {
            workers[0].drain_queues(now).unwrap();
            workers[0].service_sender(now).unwrap();
            workers[1].flush_sender_messages(now).unwrap();
        }
        let returns = workers[0]
            .sender
            .outgoing
            .iter()
            .filter(|(_, message)| matches!(message, sender::Message::AckReturn(_)))
            .count();
        assert_eq!(returns, 32);
        for _ in 0..64 {
            for worker in &mut workers {
                worker.drain_queues(now).unwrap();
                worker.service_sender(now).unwrap();
            }
        }
        for worker in &workers {
            assert_eq!(worker.sender.ack_free.len(), 32);
        }
    }

    #[test]
    fn random_and_mutated_datagrams_never_stop_the_workers() {
        use crate::tap::test_common::fuzz::{INPUTS, Rng};
        use wire::{AckRange, AckRanges};
        let (_, mut workers) = linked_workers();
        let turn = |workers: &mut [Worker; 2], now: Duration| {
            for worker in workers.iter_mut() {
                worker.drain_queues(now).unwrap();
                while worker.drain_packets(now).unwrap() {}
                worker.service_sender(now).unwrap();
                worker.progress_barriers(now).unwrap();
                worker.flush_taps(now).unwrap();
                worker.collect_acks(now).unwrap();
                worker.flush_control(now).unwrap();
                worker.flush_sender_messages(now).unwrap();
                worker.flush_returns();
            }
        };
        let mut rng = Rng::new(0x3075_0001);
        let payload = [0x5a; MAX_FRAME_LEN];
        let mut output = [0; crate::socket::MAX_UDP_PAYLOAD];
        let mut bytes = Vec::new();
        let mut storage = [[AckRange { start: 0, end: 0 }; 4]; 4];
        let (mut now, mut packet) = (Duration::ZERO, 1_u64);
        // Each input costs a full turn of both workers; a tenth keeps debug runs near a second.
        for _ in 0..INPUTS / 10 {
            // Mostly a few registered lanes, so packets reach admitted lanes.
            let lane = match rng.below(16) {
                0 => (rng.bits() as u16).max(1),
                1 => 60 + rng.below(8) as u16,
                _ => 1 + rng.below(8) as u16,
            };
            let mut counts = [0; 4];
            for (ranges, count) in storage.iter_mut().zip(&mut counts) {
                let mut top = 1 + rng.below(260) as u64;
                for range in ranges.iter_mut() {
                    let start = top.saturating_sub(rng.below(40) as u64).max(1);
                    *range = AckRange { start, end: top };
                    *count += 1;
                    if start < 3 || rng.below(2) == 0 {
                        break;
                    }
                    top = start - 2 - rng.below(start as usize - 2) as u64 / 4;
                }
            }
            let mut records = [Record::Probe; 4];
            let count = 1 + rng.below(records.len());
            for (slot, record) in records[..count].iter_mut().enumerate() {
                let sequence = 1 + rng.below(300) as u64;
                *record = match rng.below(8) {
                    0 | 1 => {
                        // Mostly one length per frame, so pieces can complete it.
                        let total = if rng.below(16) == 0 {
                            14 + rng.below(MAX_FRAME_LEN - 13)
                        } else {
                            60 + (sequence as usize * 131) % 3000
                        };
                        let offset = rng.below(total);
                        Record::Data {
                            frame_id: (u64::from(lane) << 48) | sequence,
                            total_len: total as u32,
                            offset: offset as u32,
                            bytes: &payload[..1 + rng.below((total - offset).min(1400))],
                            offload: false,
                            partial: false,
                            striped: false,
                        }
                    }
                    2 => match AckRanges::new(&storage[slot][..counts[slot]]) {
                        Ok(ranges) => Record::Ack {
                            lane: [1, 2, 3, rng.bits() as u16][rng.below(4)],
                            delay_us: rng.below(1001) as u32,
                            ranges,
                        },
                        Err(_) => Record::Probe,
                    },
                    3 => Record::Probe,
                    4 => Record::ProbeReply {
                        lane: [0, 1, 2, 3, rng.bits() as u16][rng.below(5)],
                        packet_number: [sequence, rng.bits()][rng.below(2)],
                        payload_len: 52 + rng.below(9000) as u16,
                    },
                    5 => Record::FrameAbandon {
                        lane,
                        origin: 0,
                        reason: 1 + rng.below(4) as u8,
                        frame_id: (u64::from(lane) << 48) | sequence,
                    },
                    // Mostly unused lanes, so a few registered lanes stay live.
                    6 if rng.below(16) == 0 => Record::LaneRetire {
                        lane: 1 + rng.below(8) as u16,
                    },
                    6 => Record::LaneRetire {
                        lane: 9 + rng.below(65_000) as u16,
                    },
                    _ => Record::Padding {
                        length: rng.below(64) as u16,
                    },
                };
            }
            packet += 1 + rng.below(2) as u64;
            let packet_number = match rng.below(10) {
                0 => packet.saturating_sub(rng.below(100_000) as u64).max(1),
                1 => {
                    packet += rng.below(70_000) as u64;
                    packet
                }
                2 => rng.bits().max(1),
                _ => packet,
            };
            let cookie = [[9; 16], [1; 16], [2; 16], [2; 16]][rng.below(4)];
            let header = Header {
                cookie: crate::UnquicUuid::from_bytes(cookie),
                receive_tag: if rng.below(16) == 0 { 2 } else { 1 },
                lane,
                record_area_len: 0,
                packet_number,
            };
            let Ok(length) = wire::encode_datagram(header, &records[..count], &mut output) else {
                continue;
            };
            bytes.clear();
            bytes.extend_from_slice(&output[..length]);
            if rng.below(4) == 0 {
                rng.mutate(&mut bytes);
                // Usually keep the session and tag, so mutations reach lane dispatch.
                if rng.below(2) == 0
                    && let Some(identity) = bytes.get_mut(4..36)
                {
                    identity.copy_from_slice(&output[4..36]);
                }
            }
            if rng.below(64) == 0 {
                now += Duration::from_millis(rng.below(200) as u64);
            }
            turn(&mut workers, now);
            let worker = &mut workers[rng.below(2)];
            // Some inputs arrive as a GRO aggregate cut at an arbitrary segment size.
            let segment = if rng.below(8) == 0 {
                1 + rng.below(bytes.len().max(1))
            } else {
                0
            };
            let before = worker.counters.malformed_packets;
            receive(worker, &bytes, segment, now).unwrap();
            let counted = worker.counters.malformed_packets - before;
            if segment == 0 {
                // Undecodable input counts once; so may an admission refusal.
                let invalid = bytes.len() > crate::socket::MAX_UDP_PAYLOAD
                    || Datagram::decode(&bytes).is_err();
                assert!(if invalid { counted == 1 } else { counted <= 1 });
            }
        }
        for _ in 0..64 {
            now += Duration::from_millis(50);
            turn(&mut workers, now);
        }
        for worker in &workers {
            assert_eq!(worker.free.len(), BUFFERS);
        }
        // Inputs reached admitted lanes and the ACK path, not only the decoder.
        let total = |field: fn(&Snapshot) -> u64| -> u64 {
            workers.iter().map(|w| field(&w.counters)).sum()
        };
        assert!(total(|c| c.malformed_packets) != 0);
        assert!(total(|c| c.duplicate_packets) != 0);
        assert!(
            workers
                .iter()
                .any(|w| w.sender.lanes.iter().any(|lane| lane.largest_ack != 0))
        );
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn receive_only_worker_ignores_empty_mtu_schedule_after_install() {
        let (_, mut workers) = test_workers_with_lanes(1);
        let worker = &mut workers[1];
        assert!(worker.mtu_jobs.is_empty());
        assert!(worker.sender.lanes.is_empty());
        let now = monotonic_now().unwrap();
        let setup = now + Duration::from_secs(1);
        worker.setup_due = setup;
        for generation in 0..3 {
            if generation != 0 {
                worker
                    .command(
                        0,
                        Command {
                            generation,
                            phase: Phase::Install,
                            connection: None,
                        },
                        0,
                    )
                    .unwrap();
            }
            assert_eq!(worker.mtu_due, Duration::ZERO);
            assert!(!worker.mtu_timers(now).unwrap());
            assert_eq!(worker.deadline(now), Some(setup));
            worker.reactor.arm(worker.deadline(now)).unwrap();
            let mut events = [libc::epoll_event { events: 0, u64: 0 }; 2];
            assert_eq!(worker.reactor.wait(&mut events, 1).unwrap(), 0);
        }
        let feedback = now + Duration::from_millis(500);
        worker.queue_reply(0, 1, 1, 1, 52, feedback);
        assert_eq!(worker.deadline(now), Some(feedback));
        worker.pending_control.clear();
        worker.setup_due = now;
        assert_eq!(worker.deadline(now), Some(now));

        let owner = &mut workers[0];
        assert!(!owner.mtu_jobs.is_empty());
        owner.setup_due = setup;
        assert_eq!(owner.deadline(now), Some(now));
        owner.mtu_due = feedback;
        assert_eq!(owner.deadline(now), Some(feedback));
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn full_frame_handoff_counts_a_handoff_drop() {
        let (_shared, mut workers) = test_workers();
        let (tx, rx) = crate::spsc::channel();
        workers[0].outgoing[1] = Some(tx);
        workers[1].incoming[0] = Some(rx);
        for _ in 0..crate::spsc::CAPACITY {
            let feedback = Event::ProbeFeedback {
                session: 0,
                tag: 0,
                lane: 1,
                packet: 0,
                length: 0,
            };
            assert!(workers[0].push(1, feedback).is_ok());
        }
        let mut buffer = workers[0].free.pop().unwrap();
        buffer.session = 0;
        buffer.lane = 1;
        buffer.tx_reserved = true;
        workers[0].sessions[0].tx_retained += 1;
        workers[0].sessions[0].tx_bytes += buffer.length;
        workers[0].dispatch_frame(buffer, Duration::ZERO).unwrap();
        let counters = &workers[0].counters;
        assert_eq!(
            (
                counters.queue_drops,
                counters.handoff_drops,
                counters.tx_admission_drops
            ),
            (1, 1, 0)
        );
        assert_eq!(workers[0].sessions[0].totals.handoff_drops, 1);
        assert_eq!(workers[0].sessions[0].tx_retained, 0);
    }

    #[test]
    #[ignore = "kernel descriptor test; run in a disposable container"]
    fn full_handoff_rings_return_buffers_and_finish_connection_barriers() {
        let (shared, mut workers) = test_workers();
        for from in 0..2 {
            let to = 1 - from;
            let (tx, rx) = crate::spsc::channel();
            workers[from].outgoing[to] = Some(tx);
            workers[to].incoming[from] = Some(rx);
            for _ in 0..crate::spsc::CAPACITY {
                assert!(
                    workers[from]
                        .push(
                            to,
                            Event::ProbeFeedback {
                                session: 0,
                                tag: 0,
                                lane: 1,
                                packet: 0,
                                length: 0,
                            }
                        )
                        .is_ok()
                );
            }
        }
        for _ in 0..BUFFERS {
            let mut buffer = workers[0].free.pop().unwrap();
            buffer.tx_reserved = true;
            workers[0].sessions[0].tx_retained += 1;
            workers[0].sessions[0].tx_bytes += buffer.length;
            workers[1].release(buffer);
        }
        assert!(workers[0].free.is_empty());
        assert_eq!(workers[1].returns[0].len(), BUFFERS);
        let params = wire::Params {
            port: 40000,
            max_frame_len: 9022,
            mandatory_features: 0,
            optional_features: 0,
        };
        let connection = Connection {
            role: handshake::Role::Initiator,
            initiator: Tag::new(1).unwrap(),
            responder: Tag::new(2).unwrap(),
            local: params,
            peer: wire::Params {
                port: 40001,
                ..params
            },
            max_frame_len: 9022,
        };
        let initial = Command {
            generation: 0,
            phase: Phase::Install,
            connection: Some(connection),
        };
        for worker in &mut workers {
            worker.command(0, initial, 0).unwrap();
            worker.sessions[0].acknowledged = None;
        }
        let mut lane = workers[0].sessions[0].free.pop().unwrap();
        lane.reset(7, 9022).unwrap();
        workers[1].sessions[0].put_rx_at(2, lane).unwrap();
        workers[1].sessions[0].rx_index[7] = 3;
        shared.owners[0][7].store(2, Ordering::Release);
        let replacement = Connection {
            initiator: Tag::new(3).unwrap(),
            ..connection
        };
        workers[0].controls[0]
            .barrier
            .begin(Some(replacement))
            .unwrap();
        for tick in 0..2000 {
            let now = Duration::from_millis(tick);
            for worker in &mut workers {
                worker.drain_queues(now).unwrap();
                worker.drain_packets(now).unwrap();
                worker.flush_returns();
                worker.progress_barriers(now).unwrap();
                worker.flush_frames(now).unwrap();
                worker.flush_taps(now).unwrap();
            }
            if !workers[0].controls[0].barrier.is_active()
                && workers[0].free.len() == BUFFERS
                && workers[0].sessions[0].free.len() == LANES
            {
                break;
            }
        }
        assert!(!workers[0].controls[0].barrier.is_active());
        assert_eq!(workers[0].free.len(), BUFFERS);
        assert_eq!(workers[0].sessions[0].tx_retained, 0);
        assert_eq!(workers[0].sessions[0].free.len(), LANES);
        assert_eq!(shared.owners[0][7].load(Ordering::Acquire), 0);
        for worker in &mut workers {
            assert_eq!(worker.sessions[0].connection, Some(replacement));
            let command = worker.sessions[0].installed.unwrap();
            let own_lane = worker.id;
            let mut bytes = [0; 128];
            assert_eq!(
                worker.sessions[0].tx[own_lane]
                    .as_mut()
                    .unwrap()
                    .record(Record::Probe, &mut bytes)
                    .unwrap()
                    .number,
                1
            );
            worker.command(0, command, 0).unwrap();
            worker
                .command(
                    0,
                    Command {
                        phase: Phase::Quiesce,
                        ..command
                    },
                    0,
                )
                .unwrap();
            assert_eq!(worker.sessions[0].connection, Some(replacement));
            assert_eq!(
                worker.sessions[0].tx[own_lane]
                    .as_mut()
                    .unwrap()
                    .record(Record::Probe, &mut bytes)
                    .unwrap()
                    .number,
                2
            );
        }
        let worker = &mut workers[0];
        let generation = worker.sessions[0].installed.unwrap().generation;
        for (number, admission_count) in [(1, 1), (1, 2), (2, 3)] {
            let mut buffer = worker.free.pop().unwrap();
            buffer.rx_counted = false;
            buffer.length = wire::encode_datagram(
                Header {
                    cookie: crate::UnquicUuid::from_bytes([1; 16]),
                    receive_tag: replacement.local_tag().get(),
                    lane: 8,
                    record_area_len: 0,
                    packet_number: number,
                },
                &[Record::Data {
                    frame_id: (8_u64 << 48) | 1,
                    total_len: 60,
                    offset: 0,
                    bytes: &[5; 30],
                    offload: false,
                    partial: false,
                    striped: false,
                }],
                &mut buffer.bytes,
            )
            .unwrap();
            worker.received.push_back(buffer);
            worker.drain_packets(Duration::ZERO).unwrap();
            worker.flush_taps(Duration::ZERO).unwrap();
            worker.publish_counters();
            let lane = shared
                .receive_counters
                .iter()
                .filter_map(|c| c.snapshot())
                .find(|c| c.lane == 8)
                .unwrap();
            assert_eq!(lane.generation, generation);
            assert_eq!(
                lane.counters.rx_outer_bytes,
                admission_count * (68 + 30 + 48)
            );
            assert_eq!(lane.counters.reassembly_frames, 1);
            assert_eq!(lane.counters.reassembly_bytes, 60);
        }
        worker.flush_taps(reassembly::FRAME_LIFETIME).unwrap();
        worker.publish_counters();
        let lane = shared
            .receive_counters
            .iter()
            .filter_map(|c| c.snapshot())
            .find(|c| c.lane == 8)
            .unwrap();
        let totals = shared.session_counters[0].snapshot();
        assert_eq!(totals.rx_outer_bytes, lane.counters.rx_outer_bytes);
        assert_eq!(totals.duplicate_packets, 1);
        assert_eq!(totals.duplicate_pieces, 1);
        assert_eq!(totals.expired_frames, 1);
        assert_eq!(totals.reassembly_frames, 0);
        assert_eq!(totals.reassembly_bytes, 0);
        assert_eq!(lane.counters.expired_frames, 1);
        assert_eq!(lane.counters.rx_expired_incomplete_frames, 1);
        assert_eq!(lane.counters.rx_expired_ready_frames, 0);
        assert_eq!(totals.rx_expired_incomplete_frames, 1);
        assert_eq!(totals.rx_expired_ready_frames, 0);
        assert_eq!(
            totals.rx_expired_incomplete_frames + totals.rx_expired_ready_frames,
            totals.expired_frames
        );
        worker.flush_taps(reassembly::FRAME_LIFETIME).unwrap();
        worker.publish_counters();
        assert_eq!(worker.counters.rx_expired_incomplete_frames, 1);
        assert_eq!(
            shared.session_counters[0]
                .snapshot()
                .rx_expired_incomplete_frames,
            1
        );
        assert_eq!(
            shared.transmit_counters[0][0]
                .snapshot()
                .unwrap()
                .generation,
            generation
        );
        worker
            .command(
                0,
                Command {
                    generation: generation + 1,
                    phase: Phase::Quiesce,
                    connection: None,
                },
                0,
            )
            .unwrap();
        worker.flush_taps(reassembly::FRAME_LIFETIME).unwrap();
        worker.publish_counters();
        assert!(
            shared
                .receive_counters
                .iter()
                .all(|c| c.snapshot().is_none())
        );
        assert_eq!(shared.session_counters[0].snapshot().expired_frames, 1);
        assert_eq!(
            shared.session_counters[0]
                .snapshot()
                .rx_expired_incomplete_frames,
            1
        );
        assert_eq!(
            shared.session_counters[0]
                .snapshot()
                .rx_expired_ready_frames,
            0
        );
        // One GRO aggregate crosses cookies and owners; invalid siblings cannot hide valid DATA.
        let connections = [
            replacement,
            Connection {
                initiator: Tag::new(11).unwrap(),
                ..replacement
            },
        ];
        for worker in &mut workers {
            for (session, connection) in connections.iter().enumerate() {
                worker
                    .command(
                        session,
                        Command {
                            generation: generation + 2,
                            phase: Phase::Install,
                            connection: Some(*connection),
                        },
                        0,
                    )
                    .unwrap();
                worker.sessions[session].acknowledged = None;
            }
        }
        for (session, id, owner, slot) in [(0, 7, 0, 0), (0, 8, 1, 0), (1, 7, 1, 0)] {
            let mut lane = workers[0].sessions[session].free.pop().unwrap();
            lane.reset(id, 9022).unwrap();
            workers[owner].sessions[session]
                .put_rx_at(slot, lane)
                .unwrap();
            workers[owner].sessions[session].rx_index[usize::from(id)] = slot as u8 + 1;
            shared.owners[session][usize::from(id)].store(owner as u8 + 1, Ordering::Release);
            workers[owner].install_rx_counters(session, slot);
        }
        let before: [u64; 2] = std::array::from_fn(|session| {
            workers
                .iter()
                .map(|w| w.sessions[session].totals.rx_outer_bytes)
                .sum()
        });
        let mut buffer = workers[0].free.pop().unwrap();
        buffer.length = 0;
        buffer.deadline = Duration::from_micros(13);
        buffer.segment_size = 98;
        for (index, (cookie, lane, tag, packet)) in [
            (1, 7, 3, 1),
            (2, 7, 11, 1),
            (1, 7, 3, 2),
            (9, 7, 3, 1),
            (1, 8, 3, 1),
            (2, 7, 999, 2),
            (1, 7, 3, 2),
            (2, 7, 11, 2),
        ]
        .into_iter()
        .enumerate()
        {
            let short = index == 7;
            let start = buffer.length;
            let length = wire::encode_datagram(
                Header {
                    cookie: crate::UnquicUuid::from_bytes([cookie; 16]),
                    receive_tag: tag,
                    lane,
                    packet_number: packet,
                    record_area_len: 0,
                },
                &[Record::Data {
                    frame_id: (u64::from(lane) << 48) | if short { 2 } else { 1 },
                    total_len: if short { 14 } else { 60 },
                    offset: 0,
                    bytes: if short { &[5; 14] } else { &[5; 30] },
                    offload: false,
                    partial: false,
                    striped: false,
                }],
                &mut buffer.bytes[start..],
            )
            .unwrap();
            assert_eq!(length, if short { 82 } else { 98 });
            if index == 2 {
                buffer.bytes[start] ^= 1;
            }
            buffer.length += length;
        }
        let pointer = (&*buffer as *const Buffer) as usize;
        let original = buffer.bytes[..buffer.length].to_vec();
        workers[0].received.push_back(buffer);
        workers[0].drain_packets(Duration::ZERO).unwrap();
        for _ in 0..8 {
            for worker in &mut workers {
                worker.drain_queues(Duration::ZERO).unwrap();
                worker.drain_packets(Duration::ZERO).unwrap();
                worker.flush_taps(Duration::ZERO).unwrap();
                worker.flush_returns();
            }
        }
        let returned = workers[0]
            .free
            .iter()
            .find(|b| (&***b as *const Buffer) as usize == pointer)
            .unwrap();
        assert_eq!(&returned.bytes[..original.len()], &original);
        assert_eq!(returned.deadline, Duration::from_micros(13));
        assert_eq!(workers[0].free.len(), BUFFERS);
        let after: [u64; 2] = std::array::from_fn(|session| {
            workers
                .iter()
                .map(|w| w.sessions[session].totals.rx_outer_bytes)
                .sum()
        });
        assert_eq!(after[0] - before[0], 3 * 146);
        assert_eq!(after[1] - before[1], 2 * 146 + 130);
        assert_eq!(
            workers
                .iter()
                .map(|w| w.counters.malformed_packets)
                .sum::<u64>(),
            1
        );
        assert_eq!(
            workers
                .iter()
                .map(|w| w.counters.unknown_cookie_packets)
                .sum::<u64>(),
            1
        );
        assert_eq!(
            workers[0].sessions[0].rx[0]
                .as_ref()
                .unwrap()
                .retained_frames(),
            1
        );
        assert_eq!(
            workers[1].sessions[0].rx[0]
                .as_ref()
                .unwrap()
                .retained_frames(),
            1
        );
        assert_eq!(
            workers[1].sessions[1].rx[0]
                .as_ref()
                .unwrap()
                .retained_frames(),
            2
        );
        assert_eq!(
            workers[1].sessions[1].rx_totals[0].rx_outer_bytes,
            146 + 130
        );
    }

    #[test]
    fn only_a_small_turn_holds_and_never_past_a_deadline() {
        let now = Duration::from_millis(10);
        let hold = Duration::from_micros(200);
        let small = 4 * 1500;
        assert_eq!(hold_until(small, hold, now, None), Some(now + hold));
        // A deadline before the hold's end is kept; one after it does not extend it.
        let soon = now + Duration::from_micros(50);
        assert_eq!(hold_until(small, hold, now, Some(soon)), Some(soon));
        let late = now + Duration::from_millis(5);
        assert_eq!(hold_until(small, hold, now, Some(late)), Some(now + hold));
        // No input, a batch, or the switch off: no wait.
        assert_eq!(hold_until(0, hold, now, None), None);
        assert_eq!(hold_until(HOLD_BYTES, hold, now, None), None);
        assert_eq!(
            hold_until(HOLD_BYTES - 1, hold, now, None),
            Some(now + hold)
        );
        assert_eq!(hold_until(small, Duration::ZERO, now, None), None);
        // The sleep itself returns at once for a time already past.
        let before = monotonic_now().unwrap();
        sleep_until(before);
        sleep_until(before + Duration::from_micros(300));
        let slept = monotonic_now().unwrap() - before;
        assert!(slept >= Duration::from_micros(300) && slept < Duration::from_millis(100));
    }

    #[test]
    fn turns_block_only_without_pending_work_or_a_due_deadline() {
        let now = Duration::from_millis(10);
        assert!(should_block(false, None, now));
        assert!(should_block(
            false,
            Some(now + Duration::from_nanos(1)),
            now
        ));
        assert!(!should_block(false, Some(now), now));
        assert!(!should_block(false, Some(Duration::ZERO), now));
        assert!(!should_block(true, None, now));
        assert!(!should_block(true, Some(now + Duration::from_secs(1)), now));
    }

    #[test]
    #[ignore = "kernel polling test; run in a disposable container"]
    fn queued_notifications_wake_only_a_sleeping_owner() {
        let wake = Arc::new(Wake::new().unwrap());
        let mut reactor = Reactor::new(Arc::clone(&wake)).unwrap();
        let mut events = [libc::epoll_event { events: 0, u64: 0 }; 4];
        // A busy owner drains its queues on its next turn without a write.
        wake.notify_queued().unwrap();
        assert_eq!(reactor.wait(&mut events, 0).unwrap(), 0);
        wake.sleep(false);
        wake.notify_queued().unwrap();
        assert_eq!(reactor.wait(&mut events, 0).unwrap(), 1);
        assert_eq!({ events[0].u64 }, WAKE_TOKEN);
        reactor.drain(WAKE_TOKEN).unwrap();
        wake.awake();
        wake.notify_queued().unwrap();
        assert_eq!(reactor.wait(&mut events, 0).unwrap(), 0);
        // Unconditional notifications still wake a busy owner.
        wake.notify().unwrap();
        assert_eq!(reactor.wait(&mut events, 0).unwrap(), 1);
        reactor.drain(WAKE_TOKEN).unwrap();
        // A returned box wakes only an owner that sleeps waiting for one.
        wake.notify_return().unwrap();
        wake.sleep(false);
        wake.notify_return().unwrap();
        assert_eq!(reactor.wait(&mut events, 0).unwrap(), 0);
        wake.notify_queued().unwrap();
        assert_eq!(reactor.wait(&mut events, 0).unwrap(), 1);
        reactor.drain(WAKE_TOKEN).unwrap();
        wake.awake();
        wake.sleep(true);
        wake.notify_return().unwrap();
        assert_eq!(reactor.wait(&mut events, 0).unwrap(), 1);
        reactor.drain(WAKE_TOKEN).unwrap();
        wake.awake();
        // The flag does not outlive the sleep it was set for.
        wake.sleep(false);
        wake.notify_return().unwrap();
        assert_eq!(reactor.wait(&mut events, 0).unwrap(), 0);
    }

    #[test]
    #[ignore = "kernel polling test; run in a disposable container"]
    fn queued_notifications_never_leave_published_work_asleep() {
        const ITEMS: u32 = 200_000;
        let wake = Arc::new(Wake::new().unwrap());
        let mut reactor = Reactor::new(Arc::clone(&wake)).unwrap();
        let (mut tx, mut rx) = crate::spsc::channel::<u32>();
        let producer = {
            let wake = Arc::clone(&wake);
            std::thread::spawn(move || {
                for value in 0..ITEMS {
                    let mut value = value;
                    while let Err(back) = tx.try_push(value) {
                        value = back;
                        std::hint::spin_loop();
                    }
                    wake.notify_queued().unwrap();
                }
            })
        };
        let mut events = [libc::epoll_event { events: 0, u64: 0 }; 4];
        let mut next = 0;
        let mut slept = 0;
        while next < ITEMS {
            while let Some(value) = rx.try_pop() {
                assert_eq!(value, next);
                next += 1;
            }
            if next == ITEMS {
                break;
            }
            wake.sleep(false);
            let block = rx.is_empty();
            // A lost wake would leave this wait to its one-second timeout.
            let count = reactor
                .wait(&mut events, if block { 1000 } else { 0 })
                .unwrap();
            wake.awake();
            assert!(!block || count != 0, "published work was left asleep");
            slept += usize::from(block);
            if count != 0 {
                reactor.drain(WAKE_TOKEN).unwrap();
            }
        }
        producer.join().unwrap();
        assert!(
            slept != 0,
            "the consumer never blocked, so the race went untested"
        );
    }

    #[test]
    fn workers_wait_with_the_least_timer_slack() {
        let slack = || {
            // SAFETY: PR_GET_TIMERSLACK only reads this thread's slack.
            unsafe { libc::prctl(libc::PR_GET_TIMERSLACK) }
        };
        let (before, after) = std::thread::spawn(move || {
            let before = slack();
            tighten_timer_slack();
            (before, slack())
        })
        .join()
        .unwrap();
        assert!(before > 1, "default slack {before}");
        assert_eq!(after, 1);
    }

    #[test]
    fn deadline_waits_return_at_the_deadline_with_or_without_epoll_pwait2() {
        let wake = Arc::new(Wake::new().unwrap());
        let mut reactor = Reactor::new(Arc::clone(&wake)).unwrap();
        let mut events = [libc::epoll_event { events: 0, u64: 0 }; 4];
        for pwait2 in [true, false] {
            reactor.pwait2 = pwait2;
            let started = monotonic_now().unwrap();
            let due = started + Duration::from_millis(5);
            let count = reactor.wait_until(&mut events, true, Some(due)).unwrap();
            assert!(monotonic_now().unwrap() >= due, "returned early");
            // Without epoll_pwait2 the armed timer reports the deadline.
            if pwait2 {
                assert_eq!(count, 0);
                assert_eq!(reactor.deadline, None, "the timer stays unset");
            } else {
                assert_eq!(count, 1);
                assert_eq!({ events[0].u64 }, TIMER_TOKEN);
                reactor.drain(TIMER_TOKEN).unwrap();
            }
            // A past deadline and a non-blocking poll both return at once.
            assert_eq!(
                reactor
                    .wait_until(&mut events, true, Some(started))
                    .unwrap(),
                if pwait2 { 0 } else { 1 }
            );
            if !pwait2 {
                reactor.drain(TIMER_TOKEN).unwrap();
            }
            assert_eq!(reactor.wait_until(&mut events, false, None).unwrap(), 0);
            wake.notify().unwrap();
            assert_eq!(reactor.wait_until(&mut events, true, None).unwrap(), 1);
            assert_eq!({ events[0].u64 }, WAKE_TOKEN);
            reactor.drain(WAKE_TOKEN).unwrap();
        }
    }

    #[test]
    #[ignore = "kernel polling test; run in a disposable container"]
    fn notifications_timers_and_fd_interests_remain_ready_until_consumed() {
        let wake = Arc::new(Wake::new().unwrap());
        let mut reactor = Reactor::new(Arc::clone(&wake)).unwrap();
        let mut events = [libc::epoll_event { events: 0, u64: 0 }; 4];
        assert_eq!(reactor.wait(&mut events, 0).unwrap(), 0);
        for _ in 0..100 {
            wake.notify().unwrap();
        }
        assert_eq!(reactor.wait(&mut events, 0).unwrap(), 1);
        assert_eq!({ events[0].u64 }, WAKE_TOKEN);
        reactor.drain(WAKE_TOKEN).unwrap();
        assert_eq!(reactor.wait(&mut events, 0).unwrap(), 0);
        // A notification sent after draining remains visible to the next wait.
        wake.notify().unwrap();
        assert_eq!(reactor.wait(&mut events, 1000).unwrap(), 1);
        reactor.drain(WAKE_TOKEN).unwrap();
        let now = monotonic_now().unwrap();
        reactor.arm(Some(now + Duration::from_secs(2))).unwrap();
        let armed = reactor.deadline.unwrap();
        assert_eq!(armed, now + Duration::from_secs(2));
        reactor.arm(Some(now + Duration::from_secs(3))).unwrap();
        assert_eq!(reactor.deadline, Some(armed));
        reactor.arm(Some(now + Duration::from_secs(1))).unwrap();
        assert!(reactor.deadline.unwrap() < armed);
        reactor.arm(None).unwrap();
        assert_eq!(reactor.deadline, None);
        assert_eq!(reactor.wait(&mut events, 0).unwrap(), 0);
        reactor
            .arm(Some(monotonic_now().unwrap() + Duration::from_millis(1)))
            .unwrap();
        assert_eq!(reactor.wait(&mut events, 1000).unwrap(), 1);
        assert_eq!({ events[0].u64 }, TIMER_TOKEN);
        reactor.drain(TIMER_TOKEN).unwrap();
        assert_eq!(reactor.deadline, None);
        // A fired timer must be armed again even when the next deadline is later.
        reactor
            .arm(Some(monotonic_now().unwrap() + Duration::from_millis(1)))
            .unwrap();
        assert_eq!(reactor.wait(&mut events, 1000).unwrap(), 1);
        assert_eq!({ events[0].u64 }, TIMER_TOKEN);
        reactor.drain(TIMER_TOKEN).unwrap();
        reactor.arm(None).unwrap();
        assert_eq!(reactor.wait(&mut events, 0).unwrap(), 0);
        let extra = Wake::new().unwrap();
        reactor
            .add(extra.fd.as_fd(), 2, libc::EPOLLIN as u32)
            .unwrap();
        reactor
            .modify(extra.fd.as_fd(), 3, libc::EPOLLIN as u32)
            .unwrap();
        extra.notify().unwrap();
        assert_eq!(reactor.wait(&mut events, 0).unwrap(), 1);
        assert_eq!({ events[0].u64 }, 3);
        reactor.remove(extra.fd.as_fd()).unwrap();
        assert_eq!(reactor.wait(&mut events, 0).unwrap(), 0);
        pin_to_allowed(usize::MAX).unwrap();
    }
}
