//! The fixed I1 layout has no aliases, swapping or remapping. Live slots
//! own their destination pins. Derive counts from those same slots so
//! cancellation cannot leave an independent counter behind.
use super::{Endpoint, Error};
use crate::{
    memory::{
        frames::{
            Memory,
            Space::{self, *},
        },
        paging,
    },
    process::{STACK_TOP, entry::TEXT},
};

const STACK: u64 = STACK_TOP - 65536;
const PAGE: u64 = 4096;

/// Physical bases in the immutable launch layout. Capture after staging,
/// immediately before consuming Memory. Discard before address-space reuse.
pub struct FrameMap {
    stacks: [[u64; 16]; 4],
    scratch: u64,
}

impl FrameMap {
    pub fn capture<const N: usize>(
        vm: &mut Memory<'_, N>,
        two: bool,
    ) -> Result<Self, paging::Error> {
        let mut map = Self {
            stacks: [[0; 16]; 4],
            scratch: writable(vm, Probe, TEXT - PAGE)?,
        };
        for space in [Probe, Echo, Probe2]
            .into_iter()
            .take(if two { 3 } else { 2 })
        {
            for (i, slot) in map.stacks[space as usize].iter_mut().enumerate() {
                *slot = writable(vm, space, STACK + i as u64 * PAGE)?;
            }
        }
        Ok(map)
    }

    fn resolve(&self, owner: Space, addr: u64) -> u64 {
        // Only validated destinations enter the slots. The sole additional
        // page below the stack belongs to Probe.
        if addr < STACK {
            return self.scratch;
        }
        self.stacks[owner as usize][((addr - STACK) / PAGE) as usize]
    }
}

fn writable<const N: usize>(
    vm: &mut Memory<'_, N>,
    space: Space,
    va: u64,
) -> Result<u64, paging::Error> {
    vm.page_mut(space, va)?;
    vm.physical(space, va).ok_or(paging::Error::Unmapped)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub queued: usize,
    pub replies: usize,
    pub timers: usize,
    pub completions: usize,
    frames: [u64; 6],
    count: usize,
}

impl Usage {
    pub fn pinned(&self) -> &[u64] {
        &self.frames[..self.count]
    }

    fn pin(&mut self, map: &FrameMap, owner: Space, addr: u64) {
        let first = map.resolve(owner, addr);
        let last = map.resolve(owner, addr + 63);
        self.frames[self.count] = first;
        self.count += 1;
        if first != last {
            self.frames[self.count] = last;
            self.count += 1;
        }
    }
}

impl Endpoint {
    /// A live grant must match the current local endpoint identity.
    pub fn granted(&self, client: super::Client, handle: u64) -> bool {
        self.alive && self.grants[client as usize] && self.launch == handle
    }

    /// Snapshot at a transaction boundary. None indicates a missing client
    /// mapping and must prevent return to userspace.
    pub fn usage(&self, map: &FrameMap) -> Option<Usage> {
        let mut usage = Usage {
            queued: self.queued.is_some() as usize,
            replies: self.delivered.is_some() as usize,
            completions: self.failures.iter().flatten().count() + self.wake.is_some() as usize,
            ..Usage::default()
        };
        for call in [&self.queued, &self.delivered].into_iter().flatten() {
            usage.pin(map, call.caller.space(), call.destination);
            usage.timers += 1;
        }
        if let Some(wait) = &self.wait {
            usage.pin(map, Echo, wait.dest);
            usage.timers += 1;
        }
        if let Some(Ok(delivery)) = &self.wake {
            usage.pin(map, Echo, delivery.dest);
        }
        // Frame zero is reserved by the arena and marks an absent client.
        (!usage.pinned().contains(&0)).then_some(usage)
    }

    /// Trusted host launch transition for the same backing slots. Drain
    /// every old completion before granting either client or the receiver.
    /// Never reset the serial shared by grants and reply rights.
    pub fn relaunch(&mut self) -> Result<u64, Error> {
        if self.alive || self.wake.is_some() || self.failures.iter().any(Option::is_some) {
            return Err(Error::Busy);
        }
        self.last
            .checked_add(1)
            .ok_or(Error::NoSpace)
            .inspect(|&next| {
                self.last = next;
                self.launch = next;
                self.grants = [true; 2];
                self.alive = true;
            })
    }
}
