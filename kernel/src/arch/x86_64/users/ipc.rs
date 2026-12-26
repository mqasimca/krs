//! Single-CPU Echo adapter. IPC only runs with IF clear and stable private
//! text, scratch and stack mappings. No user reference crosses a switch.
#[cfg(feature = "r1-progress")]
use super::progress::trace as serial;
use super::{
    dispatch::{Frame, frame},
    time,
};
#[cfg(not(feature = "r1-progress"))]
use crate::serial;
#[path = "ipc/copy.rs"]
mod copy;
use copy::{publish, snapshot};
use krs_kernel::{
    ipc::{
        self,
        Client::{First, Second},
        Endpoint, Error, Operation,
    },
    memory::frames::Space::{self, Echo, Probe, Probe2},
};

pub(super) static mut MAP: Option<ipc::FrameMap> = None;
static mut PEAK: usize = 0;
pub(super) static mut ENDPOINT: Endpoint = Endpoint::new();

/// # Safety
/// Called between transactions with IF clear on the sole CPU.
pub(super) unsafe fn audit() -> ipc::Usage {
    // SAFETY: No live endpoint borrow or concurrent map/peak update.
    unsafe {
        let map = &raw const MAP;
        let endpoint = &raw const ENDPOINT;
        let map = (&*map).as_ref().unwrap_or_else(|| serial::exit(0x12));
        let usage = (*endpoint).usage(map).unwrap_or_else(|| serial::exit(0x12));
        PEAK = PEAK.max(usage.pinned().len());
        usage
    }
}

/// # Safety
/// The only CPU has stopped Probe and cannot be interrupted by IPC.
pub(super) unsafe fn retire() {
    let endpoint = &raw mut ENDPOINT;
    // SAFETY: No transaction can hold a reference after its syscall returns.
    unsafe {
        // Check before exit can mask a leaked call by cancelling it.
        let expected = if cfg!(any(
            feature = "r1-restart",
            feature = "i1-queue",
            feature = "i1-wait",
            feature = "i1-rxtime",
            feature = "i1-timeout"
        )) {
            1
        } else {
            2
        };
        if audit() != ipc::Usage::default() || PEAK != expected {
            serial::exit(0x12);
        }
        MAP = None;
        serial::emit(b"KRS_IPC_DRAINED\n");
        (*endpoint).exit(First);
        (*endpoint).exit(Second);
    }
}

pub(super) fn now() -> u64 {
    // SAFETY: Called only under interrupt exclusion in the q35 handler.
    unsafe { time::now() }.unwrap_or_else(|| serial::exit(0x12))
}

pub(super) fn result(saved: &mut Frame, status: u64, first: u64, second: u64) {
    saved.regs[0] = status;
    saved.regs[2] = first;
    saved.regs[10] = second;
}

/// # Safety
/// Authenticated current frame and root. IF is clear, and user mappings
/// stay fixed until completion. Each client owns a distinct kernel stack.
pub(super) unsafe fn invoke(owner: Space, saved: &mut Frame, roots: [u64; 4]) -> Space {
    let endpoint = &raw mut ENDPOINT;
    // SAFETY: Terminal exceptions do not touch this CPU-local state.
    let ep = unsafe { &mut *endpoint };
    let client = if owner == Probe2 { Second } else { First };
    let r = saved.regs;
    let (handle, src, len, dst) = (r[5], r[4], r[3], r[9]);
    let mut target = owner;
    let outcome = (|| {
        match ipc::authorize(owner, r[0])? {
            Operation::Call => {
                ipc::buffers(owner, src, len, dst)?;
                let request = snapshot(owner, src, len)?;
                ep.call(client, handle, request, dst, r[7], now())?;
                target = Echo;
                if let Some(wake) = ep.take_wake() {
                    if cfg!(feature = "i1-rxtime") {
                        super::dispatch::apic(0x380, 0);
                    }
                    // SAFETY: Only a client can submit a call. Echo's frame
                    // and validated destination are pinned while it waits.
                    unsafe {
                        let receiver = &mut *frame(Echo);
                        match wake {
                            Ok(d) => {
                                publish(roots[Echo as usize], d.dest, d.message.bytes());
                                result(receiver, 0, d.message.bytes().len() as u64, d.right);
                                serial::emit(b"KRS_RX_WOKEN\n");
                            }
                            Err(error) => result(receiver, error as u64, 0, 0),
                        }
                    }
                } else if cfg!(feature = "i1-queue") && owner == Probe {
                    serial::emit(b"KRS_FIRST_QUEUED\n");
                    target = Probe2;
                } else if owner == Probe2 {
                    serial::emit(b"KRS_SECOND_QUEUED\n");
                }
            }
            Operation::Receive => {
                let Some(d) = ep.wait(handle, src, len, now())? else {
                    serial::emit(b"KRS_RX_BLOCKED\n");
                    if cfg!(feature = "i1-rxtime") {
                        super::dispatch::arm_timer();
                    }
                    target = Probe;
                    return Ok((0, 0));
                };
                // SAFETY: Echo owns the checked destination under this root.
                unsafe {
                    publish(roots[Echo as usize], d.dest, d.message.bytes());
                }
                if cfg!(feature = "i1-death") {
                    serial::emit(b"KRS_FIRST_DELIVERED\n");
                    target = Probe2;
                }
                if cfg!(feature = "i1-timeout") {
                    super::dispatch::arm_timer();
                }
                return Ok((d.message.bytes().len() as u64, d.right));
            }
            Operation::Reply => {
                ep.check_reply(handle, dst, now())?;
                let message = snapshot(owner, src, len)?;
                let (caller, dest) = ep.reply(handle, dst, now())?;
                if cfg!(feature = "i1-timeout") {
                    super::dispatch::apic(0x380, 0);
                }
                target = caller.space();
                // SAFETY: The consumed right identifies a blocked client.
                // Echo's active frame is distinct from both caller frames.
                unsafe {
                    publish(roots[target as usize], dest, message.bytes());
                    result(&mut *frame(target), 0, len, 0);
                }
                match len {
                    0 => serial::emit(b"KRS_IPC_EMPTY\n"),
                    64 => serial::emit(b"KRS_IPC_64\n"),
                    8 if caller == First => serial::emit(b"KRS_REPLY_FIRST\n"),
                    8 => serial::emit(b"KRS_REPLY_SECOND\n"),
                    _ => {}
                }
            }
            Operation::Close => {
                ep.close(client, handle)?;
                serial::emit(b"KRS_IPC_CLOSED\n");
                if cfg!(feature = "i1-queue") {
                    target = if owner == Probe { Probe2 } else { Probe };
                }
            }
        }
        Ok::<_, Error>((0, 0))
    })();
    match outcome {
        Err(e) => {
            match (owner, e, r[0]) {
                (Echo, Error::StaleHandle, 18) => serial::emit(b"KRS_IPC_STALE\n"),
                (Probe2, Error::Busy, 16) if cfg!(feature = "i1-queue") => {
                    serial::emit(b"KRS_SECOND_BUSY\n");
                    target = Echo;
                }
                (Probe2, Error::StaleHandle, 19) if cfg!(feature = "i1-death") => {
                    serial::emit(b"KRS_SECOND_PEER_DIED\n");
                    target = Probe;
                }
                (Probe, Error::StaleHandle, 19) if cfg!(feature = "i1-death") => {
                    serial::emit(b"KRS_FIRST_PEER_DIED\n")
                }
                _ => {}
            }
            result(saved, e as u64, 0, 0);
        }
        Ok((a, b)) => result(saved, 0, a, b),
    }
    if owner == Echo {
        for caller in [First, Second] {
            if let Some(error) = ep.take_failure(caller) {
                // SAFETY: Only blocked callers have a pending completion.
                unsafe {
                    result(&mut *frame(caller.space()), error as u64, 0, 0);
                }
                target = caller.space();
            }
        }
    }
    target
}

/// # Safety
/// On an authenticated user interrupt frame, IF clear. Only the timer
/// fixtures and Echo's controlled guard fault enter here.
pub(super) unsafe fn interrupt(
    owner: Space,
    saved: &mut Frame,
    event: krs_kernel::process::entry::Event,
) -> Space {
    use super::dispatch::{apic, arm_timer};
    use krs_kernel::process::entry::Event;
    let endpoint = &raw mut ENDPOINT;
    // SAFETY: No syscall can overlap this entry on the only CPU.
    let ep = unsafe { &mut *endpoint };
    if event == Event::EchoGuard {
        ep.die(now());
        for client in [First, Second] {
            if ep.take_failure(client) != Some(Error::PeerDied) {
                serial::exit(0x12);
            }
            // SAFETY: Both callers are blocked on private stacks, Echo is current.
            unsafe {
                result(&mut *frame(client.space()), Error::PeerDied as u64, 0, 0);
            }
        }
        serial::emit(b"KRS_ECHO_GUARD\n");
        return Probe2;
    }
    apic(0xb0, 0);
    saved.trap.flags &= !(1 << 16);
    ep.expire(now());
    if owner == Probe && ep.take_wake() == Some(Err(Error::TimedOut)) {
        // SAFETY: Receiver was blocked and Probe is current.
        unsafe {
            result(&mut *frame(Echo), Error::TimedOut as u64, 0, 0);
        }
        serial::emit(b"KRS_RX_TIMER\n");
        return Echo;
    }
    if owner == Echo && ep.take_failure(First) == Some(Error::TimedOut) {
        // SAFETY: Echo is current and the caller's frame remains pinned.
        unsafe {
            result(&mut *frame(Probe), Error::TimedOut as u64, 0, 0);
        }
        serial::emit(b"KRS_CALL_TIMER\n");
        return Probe;
    }
    // A one-shot IRQ can already be pending when a reply disarms it.
    if ep.waiting() || (owner == Echo && cfg!(feature = "i1-timeout")) {
        arm_timer();
    }
    owner
}
