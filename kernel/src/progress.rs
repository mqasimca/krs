//! Fixed R1-PROGRESS timers. All times are absolute guest nanoseconds.
use crate::ipc::Error;

const PERIOD: u64 = 10_000_000;
const HOLD: u64 = 50_000_000;

#[derive(Debug, PartialEq, Eq)]
pub enum Wake {
    Tick,
    Launch,
    Retry,
    Idle,
}

#[derive(Default)]
pub struct Schedule {
    heartbeat: Option<u64>,
    supervisor: Option<u64>,
    probe: Option<u64>,
}

impl Schedule {
    pub const fn new() -> Self {
        Self {
            heartbeat: None,
            supervisor: None,
            probe: None,
        }
    }

    /// Advance from the previous release, skipping missed periods.
    pub fn tick(&mut self, now: u64) -> Option<()> {
        let anchor = self.heartbeat.unwrap_or(now);
        let elapsed = now.checked_sub(anchor)?;
        self.heartbeat = Some(now.checked_add(PERIOD - elapsed % PERIOD)?);
        Some(())
    }

    pub fn sleep(&mut self, deadline: u64) {
        self.probe = Some(deadline)
    }

    /// A lookup can interrupt the wait, but cannot move the restart.
    pub fn hold(&mut self, fault: u64, deadline: u64) -> Result<(), Error> {
        if deadline.checked_sub(fault) != Some(HOLD) {
            return Err(Error::InvalidArgument);
        }
        self.supervisor = Some(deadline);
        Ok(())
    }

    pub fn release(&mut self, now: u64) -> bool {
        if self.supervisor.is_some_and(|at| now >= at) {
            self.supervisor = None;
            return true;
        }
        false
    }

    /// Only a userspace tick advances the periodic deadline.
    pub fn due(&mut self, now: u64) -> Wake {
        if self.heartbeat.is_some_and(|at| now >= at) {
            Wake::Tick
        } else if self.release(now) {
            Wake::Launch
        } else if self.probe.is_some_and(|at| now >= at) {
            self.probe = None;
            Wake::Retry
        } else {
            Wake::Idle
        }
    }
}
