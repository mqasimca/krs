//! R1 fixed-template launch and publication checks. Only the supervisor
//! chooses to spend the second launch. The kernel enforces the ceiling.
use crate::{
    ipc::Error::{self, *},
    process::entry::{TEXT, Trap},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Supervisor,
    Probe,
    Echo,
    Heartbeat,
}

impl Role {
    pub fn permits(self, op: u64) -> bool {
        matches!(
            (self, op),
            (Self::Supervisor, 32 | 34 | 35 | 37) | (Self::Echo, 33) | (Self::Probe, 36)
        )
    }
}

pub fn echo_fault(role: Role, mut trap: Trap) -> bool {
    trap.flags &= !(1 << 16);
    role == Role::Echo
        && trap.vector == 6
        && trap.error == 0
        && trap.rip == TEXT + 0x200
        && trap.resumable()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Vacant,
    Starting(u64),
    Ready,
    Published,
    Dead { restartable: bool },
    Failed,
}

pub struct Control {
    state: State,
    generation: u64,
    pending: bool,
    bound: bool,
}

impl Default for Control {
    fn default() -> Self {
        Self::new()
    }
}

impl Control {
    pub const fn new() -> Self {
        Self {
            state: State::Vacant,
            generation: 0,
            pending: false,
            bound: false,
        }
    }
    pub fn launch(&mut self, now: u64) -> Result<u64, Error> {
        match self.state {
            State::Failed => return Err(NoSpace),
            State::Vacant => {}
            _ => return Err(Busy),
        }
        let deadline = now.checked_add(100_000_000).ok_or(InvalidArgument)?;
        self.generation += 1;
        self.state = State::Starting(deadline);
        Ok(self.generation)
    }

    fn current(&self, id: u64) -> Result<(), Error> {
        if id == self.generation {
            Ok(())
        } else {
            Err(StaleHandle)
        }
    }

    pub fn ready(&mut self, id: u64, now: u64) -> Result<(), Error> {
        self.current(id)?;
        let State::Starting(deadline) = self.state else {
            return Err(StaleHandle);
        };
        if now >= deadline {
            self.state = State::Failed;
            return Err(TimedOut);
        }
        self.state = State::Ready;
        Ok(())
    }

    pub fn publish(&mut self, id: u64) -> Result<(), Error> {
        self.current(id)?;
        if self.state != State::Ready {
            return Err(Denied);
        }
        self.state = State::Published;
        Ok(())
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn published(&self) -> bool {
        self.state == State::Published
    }

    pub fn lookup(&mut self) -> Result<(), Error> {
        if self.pending || self.bound {
            return Err(Busy);
        }
        self.pending = true;
        Ok(())
    }

    pub fn pending(&self) -> bool {
        self.pending
    }

    pub fn unavailable(&mut self) -> Result<(), Error> {
        if !self.pending || self.published() {
            return Err(Denied);
        }
        self.pending = false;
        Ok(())
    }

    pub fn bind(&mut self, id: u64) -> Result<(), Error> {
        self.current(id)?;
        if !self.pending || self.state != State::Published {
            return Err(Denied);
        }
        self.pending = false;
        self.bound = true;
        Ok(())
    }

    pub fn bound(&self) -> bool {
        self.bound
    }

    pub fn death(&mut self) -> Result<u64, Error> {
        let restartable = match self.state {
            State::Starting(_) | State::Ready => false,
            State::Published => self.generation == 1,
            _ => return Err(StaleHandle),
        };
        self.bound = false;
        self.state = State::Dead { restartable };
        Ok(self.generation)
    }

    pub fn reap(&mut self, id: u64) -> Result<(), Error> {
        self.current(id)?;
        let State::Dead { restartable } = self.state else {
            return Err(Denied);
        };
        self.state = if restartable {
            State::Vacant
        } else {
            State::Failed
        };
        Ok(())
    }
}
