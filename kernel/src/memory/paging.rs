//! Four-level x86_64 tables for inactive U1 address spaces. Only fresh,
//! private, non-executable 4 KiB pages can be mapped in the low half.

use super::frames::{Active, Memory, PAGE, Page, Space};
use crate::process::{FIRST_PAGE, GUARD, STACK_TOP};

const PRESENT: u64 = 1;
const WRITE: u64 = 2;
const USER: u64 = 4;
const NX: u64 = 1 << 63;
const ADDRESS: u64 = 0x000f_ffff_ffff_f000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    ReadOnly,
    ReadWrite,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    InvalidAddress,
    AlreadyMapped,
    Exhausted,
    Unmapped,
    ReadOnlyPage,
}

fn indices(va: u64) -> Result<[usize; 4], Error> {
    if !va.is_multiple_of(PAGE) || !(FIRST_PAGE..STACK_TOP).contains(&va) || va == GUARD {
        return Err(Error::InvalidAddress);
    }
    Ok([39, 30, 21, 12].map(|shift| ((va >> shift) & 511) as usize))
}

impl<const N: usize> Memory<'_, N> {
    fn child(&self, entry: u64) -> Option<usize> {
        (entry & PRESENT != 0).then(|| self.slot(entry & ADDRESS))
    }

    /// Reserve all missing levels and the new leaf before publishing any
    /// entry. The API cannot name an existing frame to create an alias.
    pub fn map_zeroed(&mut self, space: Space, va: u64, access: Access) -> Result<(), Error> {
        let path = indices(va)?;
        let mut table = self.roots[space as usize];
        let mut needed = 5;
        for index in path {
            let Some(slot) = table else { break };
            needed -= 1;
            table = self.child(self.pages[slot][index]);
        }
        if table.is_some() {
            return Err(Error::AlreadyMapped);
        }
        if self.available() < needed {
            return Err(Error::Exhausted);
        }

        let mut slot = self.roots[space as usize].unwrap_or_else(|| self.take(space));
        self.roots[space as usize] = Some(slot);
        for index in &path[..3] {
            let next = self
                .child(self.pages[slot][*index])
                .unwrap_or_else(|| self.take(space));
            self.pages[slot][*index] = self.address(next) | PRESENT | USER | WRITE;
            slot = next;
        }
        let leaf = self.take(space);
        let flags = if access == Access::ReadWrite {
            WRITE
        } else {
            0
        };
        self.pages[slot][path[3]] = self.address(leaf) | PRESENT | USER | NX | flags;
        Ok(())
    }

    fn leaf(&self, space: Space, va: u64) -> Result<(usize, usize), Error> {
        let path = indices(va)?;
        let mut table = self.roots[space as usize].ok_or(Error::Unmapped)?;
        for index in &path[..3] {
            table = self
                .child(self.pages[table][*index])
                .ok_or(Error::Unmapped)?;
        }
        if self.pages[table][path[3]] & PRESENT == 0 {
            return Err(Error::Unmapped);
        }
        Ok((table, path[3]))
    }

    pub fn physical(&self, space: Space, va: u64) -> Option<u64> {
        let (table, index) = self.leaf(space, va).ok()?;
        Some(self.pages[table][index] & ADDRESS)
    }

    pub fn page(&self, space: Space, va: u64) -> Option<&Page> {
        Some(&self.pages[self.slot(self.physical(space, va)?)])
    }

    pub fn page_mut(&mut self, space: Space, va: u64) -> Result<&mut Page, Error> {
        let (table, index) = self.leaf(space, va)?;
        let entry = self.pages[table][index];
        if entry & WRITE == 0 {
            return Err(Error::ReadOnlyPage);
        }
        let slot = self.slot(entry & ADDRESS);
        Ok(&mut self.pages[slot])
    }

    pub fn make_read_only(&mut self, space: Space, va: u64) -> Result<(), Error> {
        let (table, index) = self.leaf(space, va)?;
        self.pages[table][index] &= !WRITE;
        Ok(())
    }

    /// Retain intermediate tables until space teardown.
    pub fn unmap(&mut self, space: Space, va: u64) -> Result<(), Error> {
        let (table, index) = self.leaf(space, va)?;
        let old = core::mem::take(&mut self.pages[table][index]);
        self.release(self.slot(old & ADDRESS));
        Ok(())
    }

    /// Borrow the bootloader's high-half subtrees for a supervisor-only
    /// probe. Clear U/S at the root even if a source entry allows users.
    pub fn prepare_root(&mut self, space: Space, upper: &[u64; 256]) -> Result<u64, Error> {
        let slot = self.roots[space as usize].ok_or(Error::Unmapped)?;
        for (dest, source) in self.pages[slot][256..].iter_mut().zip(upper) {
            *dest = source & !USER;
        }
        // Hardware may update accessed/dirty bits through physical addresses
        // during the adapter's exclusive use of the prepared table.
        self.pages.as_mut_ptr().expose_provenance();
        Ok(self.address(slot))
    }
}

impl<const N: usize> Memory<'_, N> {
    /// Build the launch list in a fresh arena. An aborted attempt leaves
    /// no owner or published root. The next allocation clears each frame.
    pub fn stage_users<T>(
        &mut self,
        build: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        if self.available() != N {
            return Err(Error::AlreadyMapped);
        }
        let result = build(self);
        if result.is_err() {
            self.destroy(Space::Probe);
            self.destroy(Space::Heartbeat);
            self.destroy(Space::Echo);
            self.destroy(Space::Probe2);
        }
        result
    }

    /// Consume the inactive roots. Replace all borrowed upper entries
    /// with a single supervisor-only subtree, then turn the private text
    /// pages RX. The caller must supply a disjoint kernel-only PDPT and
    /// flush the boot mappings before executing either task.
    pub fn finish_users(self, kernel_pdpt: u64) -> Result<Active<N>, Error> {
        use crate::process::entry::TEXT;
        if kernel_pdpt == 0
            || kernel_pdpt & !ADDRESS != 0
            || (self.address(0)..self.address(N)).contains(&kernel_pdpt)
        {
            return Err(Error::InvalidAddress);
        }
        let mut roots = [0; 4];
        for space in [Space::Probe, Space::Heartbeat, Space::Echo, Space::Probe2] {
            if matches!(space, Space::Echo | Space::Probe2) && self.roots[space as usize].is_none()
            {
                continue;
            }
            let root = self.roots[space as usize].ok_or(Error::Unmapped)?;
            let (table, index) = self.leaf(space, TEXT)?;
            self.pages[root][256..].fill(0);
            self.pages[root][511] = kernel_pdpt | PRESENT | WRITE;
            self.pages[table][index] &= !(WRITE | NX);
            roots[space as usize] = self.address(root);
        }
        self.pages.as_mut_ptr().expose_provenance();
        Ok(Active {
            base: self.address(0),
            roots,
            owners: self.owners,
        })
    }
}

impl<const N: usize> Memory<'_, N> {
    /// Physical address for the supervisor's single-page editing window.
    pub fn probe_table(&self) -> Result<u64, Error> {
        let (table, _) = self.leaf(Space::Probe, crate::process::entry::SCRATCH)?;
        Ok(self.address(table))
    }
}

/// Require hardware evidence of a prior write to the private NX mapping.
/// The single-CPU adapter must invalidate this address before returning.
pub fn downgrade(entry: u64) -> Option<u64> {
    const ACCESSED: u64 = 1 << 5;
    const DIRTY: u64 = 1 << 6;
    const REQUIRED: u64 = PRESENT | USER | WRITE | NX | ACCESSED | DIRTY;
    (entry & REQUIRED == REQUIRED).then_some(entry & !WRITE)
}
