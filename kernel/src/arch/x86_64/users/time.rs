//! The fixed q35 profile has a 64-bit HPET with a 10 ns period.
use super::HPET;
use krs_kernel::process::clock::Clock;

static mut CLOCK: Option<Clock> = None;

/// # Safety
/// Called with interrupts excluded on the only CPU. HPET is exclusively
/// owned and mapped uncacheable at HPET. No comparator is programmed.
pub(super) unsafe fn now() -> Option<u64> {
    let base = HPET as *mut u32;
    // SAFETY: Aligned 32-bit MMIO accesses within the mapped device.
    // The interrupt path serializes all access to CLOCK.
    unsafe {
        let storage = &raw mut CLOCK;
        let clock = &mut *storage;
        if clock.is_none() {
            if base.read_volatile() & (1 << 13) == 0
                || base.wrapping_add(1).read_volatile() != 10_000_000
            {
                return None;
            }
            base.wrapping_add(0x10 / 4).write_volatile(1);
            *clock = Some(Clock::default());
        }
        // A 32-bit MMIO read may straddle a low-word rollover.
        let low = base.wrapping_add(0xf0 / 4);
        let high = low.wrapping_add(1);
        clock.as_mut()?.read(|| {
            (
                high.read_volatile(),
                low.read_volatile(),
                high.read_volatile(),
            )
        })
    }
}
