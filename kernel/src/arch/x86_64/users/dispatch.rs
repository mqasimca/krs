//! Interrupt gates mask IF through selection and the final iretq.
use super::{APIC, EDIT, resources, time, top, traps};
use crate::serial;
use krs_kernel::{
    memory::frames::Space::{self, Echo, Heartbeat, Probe, Probe2},
    process::entry::{Event, Phase, SCRATCH, Trap, event},
};

static mut PHASE: Phase = Phase::Start;

#[repr(C)]
pub(super) struct Frame {
    pub(super) regs: [u64; 15],
    pub(super) trap: Trap,
}
const _: () = assert!(size_of::<Frame>() == 176);

// SysV returns these two integer words in RAX and RDX.
#[repr(C)]
pub(super) struct Resume {
    stack: *mut Frame,
    root: u64,
}

pub(super) fn frame(owner: Space) -> *mut Frame {
    (top(owner as usize) - size_of::<Frame>() as u64) as *mut Frame
}

/// # Safety
/// Initialize only while the thread's kernel stack is unused.
pub(super) unsafe fn prepare(owner: Space, trap: Trap) {
    // SAFETY: Aligned frame at the top of the exclusive 16 KiB stack.
    unsafe {
        frame(owner).write(Frame {
            regs: [0; 15],
            trap,
        });
        // Initial handle 1 is local to each I1 task. Heartbeat has no IPC grant.
        if cfg!(feature = "i1-echo") && owner != Heartbeat && !cfg!(feature = "r1-restart") {
            (*frame(owner)).regs[5] = 1;
            // The schedule label is data only. CR3 and RSP0 authenticate the client.
            (*frame(owner)).regs[4] = u64::from(owner == Probe2);
        }
    }
}

fn fail() -> ! {
    serial::emit(b"KRS_UNEXPECTED_TRAP\n");
    serial::exit(0x12)
}

pub(super) fn apic(offset: u64, value: u32) {
    // SAFETY: Timer fixture supervisor UC page at the checked xAPIC base.
    // All callers use aligned, writable 32-bit local APIC registers.
    unsafe {
        ((APIC + offset) as *mut u32).write_volatile(value);
    }
}

pub(super) fn arm_timer() {
    apic(0xf0, 0x1ff);
    apic(0x3e0, 3);
    apic(0x320, 32);
    apic(0x380, 1_000_000);
}

/// # Safety
/// Called exclusively by the assembly interrupt path on the single CPU.
/// NMI and double fault are terminal and never touch dispatch state.
pub(super) unsafe extern "C" fn handle(stack: *mut Frame) -> Resume {
    let (root, address): (u64, u64);
    // SAFETY: CPL0 and IF clear. Capture CR2 before any device access.
    let (roots, phase) = unsafe {
        core::arch::asm!("mov {}, cr3","mov {}, cr2",out(reg) root,out(reg) address);
        let ledger = &raw const resources::LIVE;
        let Some(live) = (*ledger).as_ref() else {
            fail()
        };
        (live.roots(), PHASE)
    };
    let Some(owner) = [Probe, Heartbeat, Echo, Probe2]
        .into_iter()
        .find(|&s| roots[s as usize] == root && stack == frame(s))
    else {
        fail()
    };
    // SAFETY: Matched the exact RSP0 frame, initialized by the CPU and
    // save stub. The Rust call stack grows below this frame.
    let saved = unsafe { &mut *stack };
    #[cfg(feature = "r1-restart")]
    if cfg!(feature = "r1-restart") {
        // SAFETY: Matched the active root and frame with IF clear. R1
        // supplies its own schedule and never enters the two-client path.
        unsafe {
            let next = super::restart::handle(owner, saved, address, roots);
            return resume(next, roots, phase);
        }
    }
    let observed = event(owner, saved.trap, address, saved.regs[0]);
    #[cfg(feature = "i1-echo")]
    if (super::TIMED && matches!(observed, Event::Timer | Event::EchoTimer))
        || (cfg!(feature = "i1-death") && observed == Event::EchoGuard)
    {
        // SAFETY: Checked current CR3, frame and user privilege. IF clear.
        unsafe {
            let target = super::ipc::interrupt(owner, saved, observed);
            super::ipc::audit();
            return resume(target, roots, phase);
        }
    }
    let Some(next) = phase.advance(observed, saved.regs[11]) else {
        fail()
    };
    let mut result = 0;
    let target = match observed {
        Event::Clock => {
            if phase == Phase::Resumed {
                // SAFETY: Heartbeat reentered through its own stack after
                // a flushing CR3 switch. Probe can no longer be scheduled.
                if owner != Heartbeat || !unsafe { resources::reap(root) } {
                    fail();
                }
                serial::emit(b"KRS_PROBE_RECLAIMED\n");
            }
            // SAFETY: IF clear, sole CPU, supervisor-only q35 HPET mapping.
            let Some(ns) = (unsafe { time::now() }) else {
                fail()
            };
            result = ns;
            if cfg!(feature = "u1-stacks") && phase == Phase::Start {
                serial::emit(b"KRS_HEARTBEAT_GATE\n");
                arm_timer();
            }
            if owner == Probe {
                serial::emit(b"KRS_PROBE_CLOCK\n");
            }
            owner
        }
        Event::InvalidReturn => {
            serial::emit(b"KRS_PROBE_INVALID_RETURN\n");
            Heartbeat
        }
        Event::Tick if next == Phase::Complete => {
            serial::emit(b"KRS_HEARTBEAT_2\nKRS_BOOT_OK\n");
            serial::exit(0x10)
        }
        Event::Tick => {
            serial::emit(b"KRS_HEARTBEAT_1\n");
            if cfg!(feature = "u1-spin") {
                arm_timer();
            }
            if cfg!(any(feature = "i1-wait", feature = "i1-rxtime")) {
                Echo
            } else {
                Probe
            }
        }
        Event::Denied => {
            if cfg!(feature = "u1-stacks") {
                serial::emit(b"KRS_PROBE_GATE\n");
                arm_timer();
            }
            if cfg!(feature = "u1-kguard") {
                // SAFETY: Defined assembly load from the non-present first
                // page of Probe's kernel stack. Only the IST handler may exit.
                unsafe {
                    core::arch::asm!("mov rax, [{}]","ud2",in(reg) top(Probe as usize)-20480,options(noreturn));
                }
            }
            if cfg!(feature = "u1-ist") {
                // SAFETY: CPL0-only gate on IST1, no return or unwinding.
                unsafe {
                    core::arch::asm!("int 0x81", "ud2", options(noreturn));
                }
            }
            if cfg!(feature = "u1-downgrade") {
                // SAFETY: Probe owns the active CR3 and IF is clear. EDIT
                // maps its private PT. SCRATCH is entry zero. No other CPU
                // or thread can touch it before the local invalidation.
                unsafe {
                    const _: () = assert!(SCRATCH.is_multiple_of(2 * 1024 * 1024));
                    let slot = EDIT as *mut u64;
                    let Some(entry) = krs_kernel::memory::paging::downgrade(slot.read_volatile())
                    else {
                        fail()
                    };
                    slot.write_volatile(entry);
                    core::arch::asm!("invlpg [{}]",in(reg) SCRATCH,options(nostack,preserves_flags));
                }
            }
            Probe
        }
        #[cfg(feature = "i1-echo")]
        Event::Unknown if (16..=19).contains(&saved.regs[0]) => {
            // SAFETY: Matched the current frame and active CR3. IF is
            // clear and the mappings cannot change during the transaction.
            let target = unsafe { super::ipc::invoke(owner, saved, roots) };
            // SAFETY: IF remains clear and only initialized frames are selected.
            return unsafe {
                super::ipc::audit();
                resume(target, roots, phase)
            };
        }
        Event::Unknown => {
            if owner == Probe {
                serial::emit(b"KRS_PROBE_UNKNOWN_OP\n");
            }
            owner
        }
        Event::VectorBlocked => {
            serial::emit(b"KRS_PROBE_VECTOR_NM\n");
            Heartbeat
        }
        Event::PortBlocked => {
            serial::emit(b"KRS_PROBE_PORT_GP\n");
            Heartbeat
        }
        Event::DowngradedWrite if cfg!(feature = "u1-downgrade") => {
            serial::emit(b"KRS_PROBE_DOWNGRADE_PF\n");
            Heartbeat
        }
        Event::KernelRead => {
            serial::emit(b"KRS_PROBE_KERNEL_READ_PF\n");
            Heartbeat
        }
        Event::ForeignRead => {
            serial::emit(b"KRS_PROBE_FOREIGN_READ_PF\n");
            Heartbeat
        }
        Event::ReadOnlyWrite => {
            serial::emit(b"KRS_PROBE_READONLY_WRITE_PF\n");
            Heartbeat
        }
        Event::Guard => {
            #[cfg(feature = "i1-echo")]
            // SAFETY: Probe is being stopped with IF clear and no IPC borrow.
            unsafe {
                super::ipc::retire();
            }
            serial::emit(b"KRS_PROBE_GUARD_PF\n");
            Heartbeat
        }
        Event::WitnessTimer if cfg!(feature = "u1-stacks") && saved.regs[14] != 0 => {
            apic(0xb0, 0);
            serial::emit(b"KRS_HEARTBEAT_TIMER\n");
            saved.trap.flags &= !(1 << 16);
            Heartbeat
        }
        Event::Timer if cfg!(any(feature = "u1-spin", feature = "u1-stacks")) => {
            apic(0xb0, 0);
            serial::emit(b"KRS_PROBE_PREEMPTED\n");
            Heartbeat
        }
        _ => fail(),
    };
    if observed != Event::WitnessTimer {
        saved.regs[0] = observed.status();
        saved.regs[2] = result;
        saved.regs[10] = 0;
    }
    // SAFETY: Only the current handler may switch frames with IF clear.
    unsafe { resume(target, roots, next) }
}

unsafe fn resume(target: Space, roots: [u64; 4], next: Phase) -> Resume {
    let stack = frame(target);
    // SAFETY: All selected frames were initialized before entry and remain on
    // distinct supervisor stacks. Commit RSP0 while IF remains clear.
    unsafe {
        if roots[target as usize] == 0 || !(*stack).trap.resumable() {
            fail();
        }
        PHASE = next;
        traps::select(top(target as usize));
    }
    Resume {
        stack,
        root: roots[target as usize],
    }
}
