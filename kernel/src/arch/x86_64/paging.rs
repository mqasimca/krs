//! Privileged U1-MEM probe. No user entry, interrupts or live table edits.
use crate::serial;
use core::arch::asm;
use krs_kernel::memory::{
    frames::{
        Memory, Page, Region,
        Space::{self, Heartbeat, Probe},
    },
    map::{Entry, Kind},
    paging::Access::{ReadOnly, ReadWrite},
};

const FRAMES: usize = 12;
const TEST: u64 = 0x400000;

struct BootRoot {
    address: u64,
    upper: [u64; 256],
}

impl BootRoot {
    /// # Safety
    /// Requires the trusted Limine x86_64 handoff and unchanged boot mappings.
    unsafe fn capture(entries: &[Entry], offset: u64) -> Option<Self> {
        let (cr0, address, cr4, efer): (u64, u64, u64, u32);
        // SAFETY: Ring 0 in long mode, where the EFER MSR is present.
        unsafe {
            asm!("mov {}, cr0", out(reg) cr0);
            asm!("mov {}, cr3", out(reg) address);
            asm!("mov {}, cr4", out(reg) cr4);
            asm!("rdmsr", in("ecx") 0xc0000080u32, out("eax") efer, out("edx") _);
        }
        // Require WP and NXE. Reject PGE, LA57, PCID and SMAP so a CR3
        // reload flushes translations and the ring 0 test can read low RAM.
        if cr0 & (1 << 16) == 0
            || efer & (1 << 11) == 0
            || cr4 & ((1 << 7) | (1 << 12) | (1 << 17) | (1 << 21)) != 0
            || !address.is_multiple_of(4096)
            || !offset.is_multiple_of(4096)
            || offset < 0xffff_8000_0000_0000
        {
            return None;
        }
        if !entries.iter().any(|e| {
            e.kind == Kind::BootloaderReclaimable && (e.base..e.base + e.length).contains(&address)
        }) {
            return None;
        }
        let base = offset.checked_add(address)?;
        base.checked_add(4096)?;
        // SAFETY: This page-aligned root belongs to reclaimable RAM mapped
        // by Limine. Copy its upper entries without borrowing live CPU tables.
        let upper = unsafe { ((base + 2048) as *const [u64; 256]).read_volatile() };
        Some(Self { address, upper })
    }

    /// # Safety
    /// Memory must own the physical pages backing its tables. The high half
    /// must still contain all boot code, stack, GDT and HHDM mappings.
    unsafe fn sample(&self, vm: &mut Memory<'_, FRAMES>, space: Space) -> Option<u64> {
        vm.physical(space, TEST)?;
        let root = vm.prepare_root(space, &self.upper).ok()?;
        let value;
        // SAFETY: The single CPU keeps IF clear and executes only this block
        // under the borrowed high half. The low address is present, aligned
        // and initialized. No Rust references to individual pages are live.
        // Restore the boot CR3 before touching tables or freeing any frame.
        // The memory clobber covers the load and hardware access-bit writes.
        unsafe {
            asm!(
                "mov cr3, {new}",
                "mov {value}, [{va}]",
                "mov cr3, {old}",
                new = in(reg) root, old = in(reg) self.address, va = in(reg) TEST,
                value = out(reg) value, options(nostack, preserves_flags)
            );
        }
        Some(value)
    }
}

/// # Safety
/// Call once with validated descriptors and exclusive access to usable RAM
/// through the loader's direct map. No other CPU, allocator or DMA user.
pub unsafe fn probe(entries: &[Entry], offset: u64) -> Option<()> {
    // SAFETY: The caller keeps the boot mappings and page tables unchanged.
    let boot = unsafe { BootRoot::capture(entries, offset)? };
    let region = Region::<FRAMES>::select(entries, &[]).ok()?;
    let address = offset.checked_add(region.base())?;
    // SAFETY: Selection covers one contiguous, page-aligned usable span
    // with checked direct-map ends. Initialize all bytes before borrowing
    // u64s and keep the only mutable view until both roots are inactive.
    let pages = unsafe {
        let ptr = address as *mut [Page; FRAMES];
        ptr.write_bytes(0, 1);
        &mut *ptr
    };
    let mut vm = region.attach(pages);
    for (space, word) in [(Probe, 0x1234), (Heartbeat, 0x5678)] {
        vm.map_zeroed(space, TEST, ReadWrite).ok()?;
        vm.page_mut(space, TEST).ok()?.fill(word);
    }
    let original = vm.physical(Probe, TEST)?;
    if vm.physical(Heartbeat, TEST)? == original {
        return None;
    }
    // SAFETY: Only the two fresh roots can reference these private pages.
    // Each sample restores the original root before returning.
    unsafe {
        if boot.sample(&mut vm, Probe)? != 0x1234 || boot.sample(&mut vm, Heartbeat)? != 0x5678 {
            return None;
        }
    }
    serial::emit(b"KRS_U1_ROOTS_OK\n");
    vm.destroy(Probe);
    vm.destroy(Heartbeat);
    vm.map_zeroed(Heartbeat, TEST, ReadOnly).ok()?;
    if vm.physical(Heartbeat, TEST)? != original
        || vm.page(Heartbeat, TEST)?.iter().any(|&x| x != 0)
    {
        return None;
    }
    // SAFETY: Same exclusive, inactive arena. The new leaf is readable.
    if unsafe { boot.sample(&mut vm, Heartbeat)? } != 0 {
        return None;
    }
    serial::emit(b"KRS_U1_REUSE_OK\n");
    // Consume the freed slot at a different VA, then replace TEST in the
    // same root. A surviving translation would return the old page's zero.
    vm.unmap(Heartbeat, TEST).ok()?;
    vm.map_zeroed(Heartbeat, TEST + 4096, ReadOnly).ok()?;
    vm.map_zeroed(Heartbeat, TEST, ReadWrite).ok()?;
    vm.page_mut(Heartbeat, TEST).ok()?[0] = 0x9abc;
    vm.make_read_only(Heartbeat, TEST).ok()?;
    // SAFETY: The unchanged upper mappings and fresh leaf remain valid
    // until the sample has restored the original CR3.
    if vm.physical(Heartbeat, TEST)? == original
        || unsafe { boot.sample(&mut vm, Heartbeat)? } != 0x9abc
    {
        return None;
    }
    vm.destroy(Heartbeat);
    if vm.available() != FRAMES {
        return None;
    }
    serial::emit(b"KRS_U1_REMAP_OK\n");
    Some(())
}
