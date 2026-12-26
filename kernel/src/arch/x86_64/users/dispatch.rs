//! Interrupt gates mask IF through selection and the final iretq.
use super::{APIC, EDIT, resources, time, top, traps};
use crate::serial;
use krs_kernel::{
    memory::frames::Space::{self, Heartbeat, Probe},
    process::entry::{Event, Phase, SCRATCH, Trap, event},
};

static mut PHASE: Phase = Phase::Start;

#[repr(C)]
pub(super) struct Frame {
    regs: [u64; 15],
    trap: Trap,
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
    }
}

fn fail() -> ! {
    serial::emit(b"KRS_UNEXPECTED_TRAP\n");
    serial::exit(0x12)
}

fn apic(offset: u64, value: u32) {
    // SAFETY: Spin-only supervisor UC page at the checked xAPIC base.
    // All callers use aligned, writable 32-bit local APIC registers.
    unsafe {
        ((APIC + offset) as *mut u32).write_volatile(value);
    }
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
    let Some(owner) = [Probe, Heartbeat]
        .into_iter()
        .find(|&s| roots[s as usize] == root && stack == frame(s))
    else {
        fail()
    };
    // SAFETY: Matched the exact RSP0 frame, initialized by the CPU and
    // save stub. The Rust call stack grows below this frame.
    let saved = unsafe { &mut *stack };
    let observed = event(owner, saved.trap, address, saved.regs[0]);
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
                apic(0xf0, 0x1ff);
                apic(0x3e0, 3);
                apic(0x320, 32);
                apic(0x380, 1_000_000);
            }
            Probe
        }
        Event::Denied => {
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
        Event::Timer if cfg!(feature = "u1-spin") => {
            apic(0xb0, 0);
            serial::emit(b"KRS_PROBE_PREEMPTED\n");
            Heartbeat
        }
        _ => fail(),
    };
    saved.regs[0] = observed.status();
    saved.regs[2] = result;
    saved.regs[10] = 0;
    let stack = frame(target);
    // SAFETY: Both frames were initialized before entry and remain on
    // distinct supervisor stacks. Commit RSP0 while IF remains clear.
    unsafe {
        if !(*stack).trap.resumable() {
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
