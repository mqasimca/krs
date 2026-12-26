//! R1-REUSE. Four private, prevalidated templates. Only the supervisor
//! is initially runnable. Its fourth slot replaces I1's second client.
#[cfg(feature = "r1-progress")]
use super::progress::trace as serial;
use super::{
    dispatch::{self, Frame, frame},
    ipc::{self, now, result},
    top,
};
#[cfg(not(feature = "r1-progress"))]
use crate::serial;
use krs_kernel::{
    ipc::{
        Client::First,
        Error::{self, *},
        Usage,
    },
    memory::frames::Space::{self, Echo, Heartbeat, Probe},
    process::entry::{Event, Trap, event},
    restart::{Control, Role, echo_fault},
};
pub(super) const SUPERVISOR: Space = Space::Probe2;

struct Trial {
    #[cfg(feature = "r1-progress")]
    timers: super::progress::Timers,
    control: Control,
    ticks: u64,
    grant: u64,
    entry: u64,
    probe_started: bool,
}

static mut TRIAL: Trial = Trial {
    #[cfg(feature = "r1-progress")]
    timers: super::progress::Timers::new(),
    control: Control::new(),
    ticks: 0,
    grant: 1,
    entry: 0,
    probe_started: false,
};

fn fail() -> ! {
    serial::exit(0x12)
}

/// # Safety
/// Current root and stack belong to the supervisor. Echo is stopped,
/// its endpoint drained and its private RW stack has no other mappings.
unsafe fn scrub(root: u64) {
    // SAFETY: The kernel stack remains mapped under both roots. IF and
    // DF are clear. Write exactly the 16 launch pages, without using
    // the stack until CR3 is restored. PCID and global mappings are off.
    unsafe {
        core::arch::asm!("mov rdx,cr3","mov cr3,{root}","rep stosq","mov cr3,rdx",
            root=in(reg)root,out("rdx") _,in("rax")0u64,
            inout("rdi")0x7fff0000u64=>_,inout("rcx")8192u64=>_,options(nostack));
        ((top(Echo as usize) - 16384) as *mut u8).write_bytes(0, 16384);
    }
}

/// # Safety
/// Current frame is authenticated, IF is clear. No other CPU, interrupt
/// or borrowed transaction can access TRIAL or the saved frames.
pub(super) unsafe fn handle(
    owner: Space,
    saved: &mut Frame,
    address: u64,
    roots: [u64; 4],
) -> Space {
    let trial = &raw mut TRIAL;
    // SAFETY: Sole entry under interrupt exclusion.
    let trial = unsafe { &mut *trial };
    let role = match owner {
        Probe => Role::Probe,
        Echo => Role::Echo,
        Heartbeat => Role::Heartbeat,
        SUPERVISOR => Role::Supervisor,
    };
    if echo_fault(role, saved.trap) {
        #[cfg(feature = "r1-progress")]
        {
            trial.timers.fault = now();
        }
        let generation = trial.control.death().unwrap_or_else(|_| fail());
        let ep = &raw mut ipc::ENDPOINT;
        // SAFETY: Echo stopped on its stack. Only Probe can have a
        // delivered call. Invalidate all rights before waking either task.
        unsafe {
            (*ep).die(now());
            if (*ep).take_failure(First) != Some(PeerDied) {
                fail()
            }
            result(&mut *frame(Probe), PeerDied as u64, 0, 0);
            result(&mut *frame(SUPERVISOR), 0, generation, 0);
        }
        #[cfg(feature = "r1-progress")]
        {
            // SAFETY: Supervisor blocked in bind. Its second result is the
            // fault timestamp used to set an absolute restart deadline.
            unsafe {
                (*frame(SUPERVISOR)).regs[10] = trial.timers.fault;
            }
            serial::record(b"KRS_ECHO_UD\n", generation, trial.timers.fault);
        }
        #[cfg(not(feature = "r1-progress"))]
        serial::emit(b"KRS_ECHO_UD\n");
        return Probe;
    }
    let op = saved.regs[0];
    let observed = event(owner, saved.trap, address, op);
    #[cfg(feature = "r1-progress")]
    // SAFETY: The authenticated frame is the only current task on this CPU.
    if let Some(next) = unsafe {
        trial
            .timers
            .handle(&mut trial.control, owner, saved, observed, &mut trial.ticks)
    } {
        return next;
    }
    match observed {
        Event::Tick => {
            trial.ticks += 1;
            if trial.ticks != saved.regs[11] {
                fail()
            }
            result(saved, 0, 0, 0);
            match trial.ticks {
                1 => serial::emit(b"KRS_HEARTBEAT_1\n"),
                2 => serial::emit(b"KRS_HEARTBEAT_2\n"),
                3 => {
                    serial::emit(b"KRS_HEARTBEAT_3\nKRS_BOOT_OK\n");
                    serial::exit(0x10)
                }
                _ => fail(),
            }
            SUPERVISOR
        }
        Event::Guard if trial.ticks == 2 => {
            // SAFETY: Probe is no longer runnable. No IPC borrow is live.
            unsafe { ipc::retire() }
            serial::emit(b"KRS_PROBE_GUARD_PF\n");
            Heartbeat
        }
        Event::Unknown if (16..=19).contains(&op) && matches!(owner, Probe | Echo) => {
            if !trial.control.bound() {
                if owner == Echo {
                    result(saved, Denied as u64, 0, 0);
                    return owner;
                }
                result(saved, StaleHandle as u64, 0, 0);
                serial::emit(b"KRS_STALE_DEAD\n");
                return owner;
            }
            // SAFETY: I1 frame and mapping invariants hold. No management
            // operation can interleave with the transaction.
            let target = unsafe { ipc::invoke(owner, saved, roots) };
            // SAFETY: Transaction completed with IF clear.
            unsafe {
                ipc::audit();
            }
            #[cfg(feature = "r1-progress")]
            super::progress::completion(owner, op, saved, trial.control.generation());
            if owner == Probe && op == 16 && saved.regs[0] == StaleHandle as u64 {
                serial::emit(b"KRS_STALE_REUSED\n")
            }
            target
        }
        Event::Unknown => {
            let arg = saved.regs[5];
            let action = if role.permits(op) {
                // SAFETY: Authenticated role and current frame, IF clear.
                unsafe { trial.manage(op, arg, roots[Echo as usize]) }
            } else {
                Err(Denied)
            };
            match action {
                Ok((target, value)) => {
                    result(saved, 0, value, 0);
                    target
                }
                Err(error) => {
                    result(saved, error as u64, 0, 0);
                    owner
                }
            }
        }
        _ => fail(),
    }
}

impl Trial {
    /// # Safety
    /// Authenticated management operation. Only the supervisor may
    /// initialize or scrub stopped frames or resume a blocked client.
    unsafe fn manage(&mut self, op: u64, arg: u64, root: u64) -> Result<(Space, u64), Error> {
        match (op, arg) {
            (32, 1) if self.ticks == 0 => Ok((Heartbeat, 0)),
            (32, 2) if self.ticks > 0 => {
                let launched = now();
                let generation = self.control.launch(launched)?;
                #[cfg(feature = "r1-progress")]
                serial::record(
                    if generation == 1 {
                        b"KRS_LAUNCH_1\n"
                    } else {
                        b"KRS_LAUNCH_2\n"
                    },
                    0,
                    launched,
                );
                // SAFETY: Echo has never run or was reaped, and the caller
                // is on the separate supervisor stack. Rebuild all registers.
                unsafe {
                    if generation == 1 {
                        self.entry = (*frame(Echo)).trap.rip;
                        #[cfg(not(feature = "r1-progress"))]
                        serial::emit(b"KRS_LAUNCH_1\n");
                    } else {
                        let ep = &raw mut ipc::ENDPOINT;
                        self.grant = (*ep).relaunch()?;
                        dispatch::prepare(Echo, Trap::initial(self.entry));
                        #[cfg(not(feature = "r1-progress"))]
                        serial::emit(b"KRS_LAUNCH_2\n");
                    }
                    (*frame(Echo)).regs[5] = self.grant;
                    (*frame(Echo)).regs[4] = generation;
                }
                Ok((Echo, generation))
            }
            (32, 3) if !self.probe_started && self.control.published() => {
                self.probe_started = true;
                #[cfg(feature = "r1-progress")]
                serial::emit(b"KRS_PROBE_START\n");
                Ok((Probe, 0))
            }
            (33, id) => {
                let signalled = now();
                self.control.ready(id, signalled)?;
                #[cfg(feature = "r1-progress")]
                serial::record(b"KRS_READY\n", 0, signalled);
                #[cfg(not(feature = "r1-progress"))]
                serial::emit(b"KRS_READY\n");
                Ok((SUPERVISOR, 0))
            }
            (34, id) => {
                self.control.publish(id)?;
                serial::emit(b"KRS_PUBLISHED\n");
                Ok((SUPERVISOR, 0))
            }
            (35, id) => {
                self.control.reap(id)?;
                // SAFETY: The fault revoked all authority. No outstanding
                // destination or completion may survive across scrubbing.
                unsafe {
                    if ipc::audit() != Usage::default() {
                        fail()
                    }
                    scrub(root);
                }
                serial::emit(b"KRS_ECHO_REAPED\n");
                Ok((
                    if cfg!(feature = "r1-progress") {
                        SUPERVISOR
                    } else {
                        Heartbeat
                    },
                    0,
                ))
            }
            (36, _) => {
                self.control.lookup()?;
                serial::emit(b"KRS_LOOKUP\n");
                Ok((SUPERVISOR, 0))
            }
            (37, id) => {
                self.control.bind(id)?;
                // SAFETY: Only Probe may request lookup. Its saved return
                // is pinned until this commit and distinct from the caller.
                unsafe {
                    result(&mut *frame(Probe), 0, self.grant, 0);
                }
                serial::emit(b"KRS_BOUND\n");
                Ok((Probe, 0))
            }
            _ => Err(Denied),
        }
    }
}
