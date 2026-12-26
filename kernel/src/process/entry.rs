//! U1 fixed task profile. Classify hardware evidence independently of the
//! selected guest stimulus. A kernel trap is never a task failure.

use super::STACK_TOP;
use crate::memory::frames::Space::{self, Heartbeat, Probe};

pub const TEXT: u64 = 0x400000;
pub const FOREIGN: u64 = 0x600000;
pub const KERNEL: u64 = 0xffff_ffff_8000_0000;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Trap {
    pub vector: u64,
    pub error: u64,
    pub rip: u64,
    pub cs: u64,
    pub flags: u64,
    pub rsp: u64,
    pub ss: u64,
}

impl Trap {
    pub fn initial(entry: u64) -> Self {
        Self {
            rip: entry,
            cs: 0x23,
            flags: 0x202,
            rsp: STACK_TOP,
            ss: 0x1b,
            ..Self::default()
        }
    }

    pub fn resumable(self) -> bool {
        // Only arithmetic flags, reserved bit 1 and IF. RF can be set by
        // the CPU on a fault but must not be restored on a normal return.
        self.cs == 0x23
            && self.ss == 0x1b
            && (TEXT..TEXT + 4096).contains(&self.rip)
            && (STACK_TOP - 65536..=STACK_TOP).contains(&self.rsp)
            && self.flags & !0x8d5 == 0x202
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Tick,
    Denied,
    KernelRead,
    ForeignRead,
    ReadOnlyWrite,
    Timer,
    Fatal,
}

pub fn event(owner: Space, mut trap: Trap, address: u64, op: u64) -> Event {
    // QEMU also saves RF on hardware IRQs. Neither of these frames is resumed.
    if matches!(trap.vector, 14 | 32) {
        trap.flags &= !(1 << 16);
    }
    if !trap.resumable() {
        return Event::Fatal;
    }
    match (owner, trap.vector, trap.error, address, op) {
        (Heartbeat, 128, 0, _, 3) => Event::Tick,
        (Probe, 128, 0, _, 3) => Event::Denied,
        (Probe, 14, 5, KERNEL, _) => Event::KernelRead,
        (Probe, 14, 4, FOREIGN, _) => Event::ForeignRead,
        (Probe, 14, 7, TEXT, _) => Event::ReadOnlyWrite,
        (Probe, 32, 0, _, _) => Event::Timer,
        _ => Event::Fatal,
    }
}

/// The stopped task remains quarantined until shutdown. No transition
/// from Resumed can select it again, including a repeated interrupt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Start,
    Running,
    Denied,
    Resumed,
    Complete,
}

impl Phase {
    pub fn advance(self, event: Event, counter: u64) -> Option<Self> {
        match (self, event, counter) {
            (Self::Start, Event::Tick, 1) => Some(Self::Running),
            (Self::Running, Event::Denied, _) => Some(Self::Denied),
            (Self::Denied, Event::KernelRead | Event::ForeignRead | Event::ReadOnlyWrite, _)
            | (Self::Running, Event::Timer, 1..) => Some(Self::Resumed),
            (Self::Resumed, Event::Tick, 2) => Some(Self::Complete),
            _ => None,
        }
    }
}
