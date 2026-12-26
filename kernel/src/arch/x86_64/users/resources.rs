//! Reclaim inactive Probe frames through one supervisor-only NX window.
use super::{EDIT, NX, TABLES, top};
use core::arch::asm;
use krs_kernel::memory::frames::{Active, Space::Probe};

pub(super) static mut LIVE: Option<Active<{ super::FRAMES }>> = None;

/// # Safety
/// On Heartbeat's kernel stack after switching away from Probe. IF clear,
/// no global translations or PCIDs, no other CPUs or live Probe references.
pub(super) unsafe fn reap(root: u64) -> bool {
    // SAFETY: Only this CPU accesses LIVE. The terminated Probe cannot
    // reenter. Its guarded stack and all its user frames are disjoint
    // from the current kernel stack, image and active address space.
    unsafe {
        let ledger = &raw mut LIVE;
        let Some(live) = (*ledger).as_mut() else {
            return false;
        };
        let before = live.available();
        let Some(count) = live.reap_probe(root, |physical| {
            // Replace any downgrade alias. Invalidate before use and again
            // before releasing the frame, even if verification failed.
            let slot = &raw mut TABLES.0[2][510];
            slot.write_volatile(physical | NX | 3);
            asm!("invlpg [{}]",in(reg) EDIT,options(nostack,preserves_flags));
            let page = EDIT as *mut u64;
            for i in 0..512 {
                page.wrapping_add(i).write_volatile(0);
            }
            let clean = (0..512).all(|i| page.wrapping_add(i).read_volatile() == 0);
            slot.write_volatile(0);
            asm!("invlpg [{}]",in(reg) EDIT,options(nostack,preserves_flags));
            clean
        }) else {
            return false;
        };
        let stack = (top(Probe as usize) - 16384) as *mut u8;
        stack.write_bytes(0, 16384);
        let expected = if super::TWO {
            let second =
                (top(krs_kernel::memory::frames::Space::Probe2 as usize) - 16384) as *mut u8;
            second.write_bytes(0, 16384);
            48
        } else if cfg!(any(feature = "u1-downgrade", feature = "i1-echo")) {
            25
        } else {
            23
        };
        count == expected && live.available() == before + count
    }
}
