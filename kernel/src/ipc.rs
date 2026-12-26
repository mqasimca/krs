//! Bounded Echo endpoint. The adapter supplies authenticated identities,
//! stable mappings and the monotonically sampled time under IF exclusion.
mod buffers;
use crate::memory::frames::Space;
use Error::*;
pub use buffers::{Message, buffers, destination, source};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u64)]
pub enum Error {
    InvalidArgument = 2,
    BadAddress,
    Denied,
    StaleHandle,
    Busy,
    TimedOut,
    PeerDied,
    NoSpace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Call,
    Receive,
    Reply,
    Close,
}

pub fn authorize(owner: Space, op: u64) -> Result<Operation, Error> {
    match (owner, op) {
        (Space::Probe, 16) => Ok(Operation::Call),
        (Space::Echo, 17) => Ok(Operation::Receive),
        (Space::Echo, 18) => Ok(Operation::Reply),
        (Space::Probe, 19) => Ok(Operation::Close),
        _ => Err(Denied),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    First,
    Second,
}

struct Call {
    caller: Client,
    request: Message,
    destination: u64,
    deadline: u64,
    right: u64,
}

/// Handle 1 is local to each task. Only Echo can receive and use
/// generation-specific reply handles, which always start above 1.
pub struct Endpoint {
    alive: bool,
    grants: [bool; 2],
    last: u64,
    queued: Option<Call>,
    delivered: Option<Call>,
    failures: [Option<Error>; 2],
}

impl Default for Endpoint {
    fn default() -> Self {
        Self::new()
    }
}

impl Endpoint {
    pub const fn new() -> Self {
        Self {
            alive: true,
            grants: [true; 2],
            last: 1,
            queued: None,
            delivered: None,
            failures: [None; 2],
        }
    }

    pub fn call(
        &mut self,
        caller: Client,
        handle: u64,
        request: Message,
        dest: u64,
        deadline: u64,
        now: u64,
    ) -> Result<(), Error> {
        self.expire(now);
        if !self.alive || handle != 1 || !self.grants[caller as usize] {
            return Err(StaleHandle);
        }
        if deadline == u64::MAX {
            return Err(InvalidArgument);
        }
        if deadline <= now {
            return Err(TimedOut);
        }
        destination(Space::Probe, dest)?;
        if self.queued.is_some()
            || self.delivered.as_ref().is_some_and(|c| c.caller == caller)
            || self.failures[caller as usize].is_some()
        {
            return Err(Busy);
        }
        self.last.checked_add(1).ok_or(NoSpace).map(|right| {
            self.last = right;
            self.queued = Some(Call {
                caller,
                request,
                destination: dest,
                deadline,
                right,
            });
        })
    }

    /// One immediate receive attempt. A blocked receiver is outside this fixture.
    pub fn receive(
        &mut self,
        handle: u64,
        deadline: u64,
        now: u64,
    ) -> Result<(Message, u64), Error> {
        self.expire(now);
        if !self.alive || handle != 1 {
            return Err(StaleHandle);
        }
        if deadline <= now {
            return Err(TimedOut);
        }
        if self.delivered.is_some() {
            return Err(NoSpace);
        }
        let call = self.queued.take().ok_or(Busy)?;
        let result = (call.request, call.right);
        self.delivered = Some(call);
        Ok(result)
    }

    pub fn check_reply(&mut self, right: u64, grant: u64, now: u64) -> Result<(), Error> {
        self.expire(now);
        if self.delivered.as_ref().map(|c| c.right) != Some(right) {
            return Err(StaleHandle);
        }
        if grant != 0 {
            return Err(Denied);
        }
        Ok(())
    }

    /// Consume only after the adapter has snapshotted a valid source.
    pub fn reply(&mut self, right: u64, grant: u64, now: u64) -> Result<(Client, u64), Error> {
        self.check_reply(right, grant, now)?;
        let call = self.delivered.take().expect("validated live right");
        Ok((call.caller, call.destination))
    }

    pub fn close(&mut self, caller: Client, handle: u64) -> Result<(), Error> {
        let grant = &mut self.grants[caller as usize];
        if handle != 1 || !*grant {
            return Err(StaleHandle);
        }
        *grant = false;
        Ok(())
    }

    pub fn expire(&mut self, now: u64) {
        for slot in [&mut self.queued, &mut self.delivered] {
            if let Some(call) = slot
                && (now >= call.deadline || !self.alive)
            {
                self.failures[call.caller as usize] = Some(if now >= call.deadline {
                    TimedOut
                } else {
                    PeerDied
                });
                *slot = None;
            }
        }
    }

    pub fn take_failure(&mut self, caller: Client) -> Option<Error> {
        self.failures[caller as usize].take()
    }

    pub fn die(&mut self, now: u64) {
        self.alive = false;
        self.grants = [false; 2];
        self.expire(now);
    }

    pub fn exit(&mut self, caller: Client) {
        self.grants[caller as usize] = false;
        self.failures[caller as usize] = None;
        for slot in [&mut self.queued, &mut self.delivered] {
            if slot.as_ref().is_some_and(|call| call.caller == caller) {
                *slot = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_generation_cannot_wrap_into_a_live_handle() {
        let mut ep = Endpoint::new();
        ep.last = u64::MAX;
        assert_eq!(
            ep.call(
                Client::First,
                1,
                Message::new(&[]).unwrap(),
                0x7fff0000,
                10,
                1
            ),
            Err(NoSpace)
        );
        assert!(ep.queued.is_none());
    }
}
