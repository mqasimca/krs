//! U1 fixed task profile. Classify hardware evidence independently of the
//! selected guest stimulus. A kernel trap is never a task failure.

use super::STACK_TOP;
use crate::memory::frames::Space::{self, Heartbeat, Probe};

pub const TEXT: u64 = 0x400000;
pub const FOREIGN: u64 = 0x600000;
pub const SCRATCH: u64 = 0x800000;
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
    Unknown,
    VectorBlocked,
    PortBlocked,
    DowngradedWrite,
    Timer,
    Fatal,
}

impl Event {
    pub fn status(self) -> u64 {
        match self {
            Self::Denied => 4,
            Self::Unknown => 1,
            _ => 0,
        }
    }
}

pub fn event(owner: Space, mut trap: Trap, address: u64, op: u64) -> Event {
    // QEMU also saves RF on hardware IRQs. These frames are never resumed.
    if matches!(trap.vector, 7 | 13 | 14 | 32) {
        trap.flags &= !(1 << 16);
    }
    if !trap.resumable() {
        return Event::Fatal;
    }
    match (owner, trap.vector, trap.error, address, op) {
        (Heartbeat, 128, 0, _, 3) => Event::Tick,
        (Probe, 128, 0, _, 3) => Event::Denied,
        (_, 128, 0, _, _) => Event::Unknown,
        // Both restricted instructions are linked at the fixed stimulus site.
        (Probe, 7, 0, _, _) if trap.rip == TEXT + 0x200 => Event::VectorBlocked,
        (Probe, 13, 0, _, _) if trap.rip == TEXT + 0x200 => Event::PortBlocked,
        (Probe, 14, 7, SCRATCH, _) => Event::DowngradedWrite,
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
            (Self::Complete, _, _) => None,
            (_, Event::Unknown, _) => Some(self),
            (Self::Start, Event::Tick, 1) => Some(Self::Running),
            (Self::Running, Event::Denied, _) => Some(Self::Denied),
            (
                Self::Denied,
                Event::KernelRead
                | Event::ForeignRead
                | Event::ReadOnlyWrite
                | Event::VectorBlocked
                | Event::PortBlocked
                | Event::DowngradedWrite,
                _,
            )
            | (Self::Running, Event::Timer, 1..) => Some(Self::Resumed),
            (Self::Resumed, Event::Tick, 2) => Some(Self::Complete),
            _ => None,
        }
    }
}
