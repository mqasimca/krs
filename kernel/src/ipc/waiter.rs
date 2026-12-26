//! One receive waiter. Checking the queue and publishing the wait take
//! one exclusive borrow. A wake remains latched until the adapter takes it.
use super::{
    Client, Endpoint,
    Error::{self, *},
    Message, destination,
};
use crate::memory::frames::Space;

pub(super) struct Wait {
    pub dest: u64,
    pub deadline: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Delivery {
    pub dest: u64,
    pub message: Message,
    pub right: u64,
}

impl Client {
    pub fn space(self) -> Space {
        match self {
            Self::First => Space::Probe,
            Self::Second => Space::Probe2,
        }
    }
}

impl Endpoint {
    pub fn waiting(&self) -> bool {
        self.wait.is_some()
    }

    pub fn wait(
        &mut self,
        handle: u64,
        dest: u64,
        deadline: u64,
        now: u64,
    ) -> Result<Option<Delivery>, Error> {
        self.expire(now);
        destination(Space::Echo, dest)?;
        match self.receive(handle, deadline, now) {
            Ok((message, right)) => Ok(Some(Delivery {
                dest,
                message,
                right,
            })),
            Err(Busy) if !self.waiting() && self.wake.is_none() => {
                self.wait = Some(Wait { dest, deadline });
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub(super) fn expire_wait(&mut self, now: u64) {
        if let Some(wait) = &self.wait
            && (now >= wait.deadline || !self.alive)
        {
            self.wake = Some(Err(if now >= wait.deadline {
                TimedOut
            } else {
                PeerDied
            }));
            self.wait = None;
        }
    }

    pub fn take_wake(&mut self) -> Option<Result<Delivery, Error>> {
        self.wake.take()
    }
}
