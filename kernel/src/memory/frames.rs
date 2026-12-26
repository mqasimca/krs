//! Single-CPU U1 arena. Frame numbers stay private to one allocator.
//! The only roles with private address spaces in the initial launch list
//! are Probe and Heartbeat. No caller-supplied physical address grants access.

use super::map::{self, Entry, Kind, MapError};
use core::ops::Range;

pub type Page = [u64; 512];
pub(super) const PAGE: u64 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    Probe,
    Heartbeat,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SelectError {
    Map(MapError),
    NoContiguousRun,
}

/// A physical interval, without any authority to dereference it.
#[derive(Debug, PartialEq, Eq)]
pub struct Region<const N: usize> {
    base: u64,
}

impl<const N: usize> Region<N> {
    /// First fit below 4 GiB for the initial QEMU profile. Keep frame zero
    /// unavailable and exclude every page touched by a live boot object.
    pub fn select(map: &[Entry], occupied: &[Range<u64>]) -> Result<Self, SelectError> {
        first_fit(map, occupied, N as u64).map(|base| Self { base })
    }

    pub fn base(&self) -> u64 {
        self.base
    }

    /// The guest supplies exclusive storage for this region. Host fixtures
    /// use ordinary arrays and never dereference physical addresses.
    pub fn attach(self, pages: &mut [Page; N]) -> Memory<'_, N> {
        Memory {
            base: self.base,
            pages,
            owners: [None; N],
            roots: [None; 2],
        }
    }
}

/// Only edit inactive roots. A hardware adapter must switch away and
/// invalidate all translations before returning control to this API.
pub struct Memory<'a, const N: usize> {
    base: u64,
    pub(super) pages: &'a mut [Page; N],
    pub(super) owners: [Option<Space>; N],
    pub(super) roots: [Option<usize>; 2],
}

impl<const N: usize> Memory<'_, N> {
    pub fn available(&self) -> usize {
        self.owners.iter().filter(|slot| slot.is_none()).count()
    }

    pub(super) fn address(&self, slot: usize) -> u64 {
        self.base + slot as u64 * PAGE
    }

    pub(super) fn slot(&self, address: u64) -> usize {
        ((address - self.base) / PAGE) as usize
    }

    /// Mapping reserves capacity for the complete path before the first take.
    pub(super) fn take(&mut self, space: Space) -> usize {
        let slot = self
            .owners
            .iter()
            .position(Option::is_none)
            .expect("capacity preflight");
        self.pages[slot].fill(0);
        self.owners[slot] = Some(space);
        slot
    }

    pub(super) fn release(&mut self, slot: usize) {
        self.owners[slot] = None;
    }

    /// Retire all mappings before returning table and data frames to the pool.
    pub fn destroy(&mut self, space: Space) {
        self.roots[space as usize] = None;
        for owner in &mut self.owners {
            if *owner == Some(space) {
                *owner = None;
            }
        }
    }
}

fn first_fit(map: &[Entry], occupied: &[Range<u64>], count: u64) -> Result<u64, SelectError> {
    map::free_pages(map, occupied).map_err(SelectError::Map)?;
    const LIMIT: u64 = (1 << 32) / PAGE;
    if count == 0 || count > LIMIT {
        return Err(SelectError::NoContiguousRun);
    }
    for e in map.iter().filter(|e| e.kind == Kind::Usable) {
        // free_pages checked all ends and both input orders.
        let mut first = (e.base / PAGE).max(1);
        let end = ((e.base + e.length) / PAGE).min(LIMIT);
        for object in occupied {
            if object.start / PAGE >= end || first + count <= object.start / PAGE {
                break;
            }
            first = first.max(object.end.div_ceil(PAGE));
        }
        if first + count <= end {
            return Ok(first * PAGE);
        }
    }
    Err(SelectError::NoContiguousRun)
}

/// Ownership metadata surviving the loss of the boot direct map.
/// Root zero is reserved and denotes a retired task.
#[derive(Debug, PartialEq, Eq)]
pub struct Active<const N: usize> {
    pub(super) base: u64,
    pub(super) roots: [u64; 2],
    pub(super) owners: [Option<Space>; N],
}

impl<const N: usize> Active<N> {
    pub fn roots(&self) -> [u64; 2] {
        self.roots
    }

    pub fn available(&self) -> usize {
        self.owners.iter().filter(|owner| owner.is_none()).count()
    }

    /// Called after Probe is unscheduled and a flushing switch to Heartbeat.
    /// Revoke the root before any writes. A scrub failure quarantines the
    /// whole allocation and the guest must stop.
    pub fn reap_probe(&mut self, active: u64, mut scrub: impl FnMut(u64) -> bool) -> Option<usize> {
        if active != self.roots[Space::Heartbeat as usize] || self.roots[Space::Probe as usize] == 0
        {
            return None;
        }
        self.roots[Space::Probe as usize] = 0;
        let mut count = 0;
        for (index, owner) in self.owners.iter().enumerate() {
            if *owner == Some(Space::Probe) {
                if !scrub(self.base + index as u64 * PAGE) {
                    return None;
                }
                count += 1;
            }
        }
        for owner in &mut self.owners {
            if *owner == Some(Space::Probe) {
                *owner = None;
            }
        }
        Some(count)
    }
}
