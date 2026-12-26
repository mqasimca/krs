//! One-shot launch for the single-CPU QEMU profile.
use core::arch::asm;
use krs_kernel::{
    memory::{
        frames::{
            Page, Region,
            Space::{Heartbeat, Probe},
        },
        map::{Entry, Kind},
        paging::Access::ReadWrite,
    },
    process::{
        entry::{FOREIGN, KERNEL, SCRATCH, TEXT, Trap},
        image::fixed_text,
    },
};

#[path = "users/dispatch.rs"]
mod dispatch;
#[path = "users/traps.rs"]
mod traps;

#[path = "users/resources.rs"]
mod resources;
#[path = "users/time.rs"]
mod time;

#[cfg(feature = "i1-echo")]
#[path = "users/ipc.rs"]
mod ipc;
#[cfg(feature = "r1-progress")]
#[path = "users/progress.rs"]
mod progress;
#[cfg(feature = "r1-restart")]
#[path = "users/restart.rs"]
mod restart;
const TWO: bool = cfg!(any(feature = "i1-queue", feature = "i1-death"));
const TIMED: bool = cfg!(any(feature = "i1-rxtime", feature = "i1-timeout"));
const FRAMES: usize = if TWO || cfg!(feature = "r1-restart") {
    112
} else if cfg!(feature = "i1-echo") {
    96
} else {
    64
};
const HPET: u64 = KERNEL + 509 * PAGE;
const PAGE: u64 = 4096;
const EDIT: u64 = KERNEL + 510 * PAGE;
const APIC: u64 = KERNEL + 511 * PAGE;
const NX: u64 = 1 << 63;

#[repr(C, align(4096))]
struct Tables([Page; 3]);
static mut TABLES: Tables = Tables([[0; 512]; 3]);

// Each stack starts with a non-present page in both final address spaces.
#[repr(C, align(4096))]
struct Stack([u8; 5 * 4096]);
static mut STACKS: [Stack; 7] = [const { Stack([0; 5 * 4096]) }; 7];

fn top(index: usize) -> u64 {
    (&raw const STACKS) as u64 + ((index + 1) * size_of::<Stack>()) as u64
}

unsafe extern "C" {
    static __ro_start: u8;
    static __rw_start: u8;
    static __kernel_end: u8;
}

/// # Safety
/// The loader supplied a contiguous, disjoint image and the only CPU
/// still runs on the boot tables. Never edit these tables after launch.
unsafe fn kernel_tables(physical: u64, entries: &[Entry]) -> Option<u64> {
    let ro = (&raw const __ro_start) as u64;
    let rw = (&raw const __rw_start) as u64;
    let end = ((&raw const __kernel_end) as u64).next_multiple_of(PAGE);
    if end > HPET
        || !physical.is_multiple_of(PAGE)
        || physical >= 1 << 32
        || !entries.iter().any(|e| {
            e.kind == Kind::Reserved
                && e.base <= physical
                && physical + (end - KERNEL) <= e.base + e.length
        })
    {
        return None;
    }
    let pdpt = physical + ((&raw const TABLES) as u64 - KERNEL);
    let tables = &raw mut TABLES;
    // SAFETY: Single writer to statically allocated, inactive tables.
    let [l3, l2, l1] = unsafe { &mut (*tables).0 };
    l3[510] = (pdpt + PAGE) | 3;
    l2[0] = (pdpt + 2 * PAGE) | 3;
    for va in (KERNEL..end).step_by(PAGE as usize) {
        if (0..7).any(|i| va == top(i) - size_of::<Stack>() as u64) {
            continue;
        }
        let flags = if va < ro {
            1
        } else if va < rw {
            NX | 1
        } else {
            NX | 3
        };
        l1[((va - KERNEL) / PAGE) as usize] = (physical + (va - KERNEL)) | flags;
    }
    l1[509] = 0xfed00000 | NX | 0x1b;
    if cfg!(feature = "r1-progress")
        || TIMED
        || cfg!(any(feature = "u1-spin", feature = "u1-stacks"))
    {
        l1[511] = 0xfee00000 | NX | 0x1b;
    }
    Some(pdpt)
}

/// # Safety
/// Enter once at CPL0 with interrupts off, exclusive usable memory,
/// validated direct-map spans and trusted executable address response.
pub unsafe fn launch(entries: &[Entry], offset: u64, physical: u64, base: u64) -> Option<()> {
    let (cr0, cr4, efer, apic, high): (u64, u64, u32, u32, u32);
    // SAFETY: Long mode QEMU q35 CPU with EFER and local APIC MSRs.
    unsafe {
        asm!("mov {}, cr0",out(reg) cr0);
        asm!("mov {}, cr4",out(reg) cr4);
        asm!("rdmsr",in("ecx") 0xc0000080u32,out("eax") efer,out("edx") _);
        asm!("rdmsr",in("ecx") 0x1bu32,out("eax") apic,out("edx") high);
    }
    // Require WP, NXE and xAPIC. Exclude SYSCALL, global translations, LA57 and PCID.
    if base != KERNEL
        || !offset.is_multiple_of(PAGE)
        || cr0 & (1 << 16) == 0
        || cr4 & ((1 << 7) | (1 << 12) | (1 << 17)) != 0
        || efer & ((1 << 11) | 1) != 1 << 11
        || (cfg!(feature = "i1-echo") && cr4 & (1 << 21) != 0)
        || high != 0
        || apic & !0x3ff != 0xfee00800
    {
        return None;
    }
    #[cfg(feature = "i1-echo")]
    let echo = fixed_text(include_bytes!(concat!(env!("OUT_DIR"), "/echo.elf"))).ok()?;
    #[cfg(any(feature = "i1-queue", feature = "i1-death"))]
    let second = fixed_text(include_bytes!(concat!(env!("OUT_DIR"), "/probe.elf"))).ok()?;
    #[cfg(feature = "r1-restart")]
    let supervisor =
        fixed_text(include_bytes!(concat!(env!("OUT_DIR"), "/supervisor.elf"))).ok()?;
    let probe = fixed_text(include_bytes!(concat!(env!("OUT_DIR"), "/probe.elf"))).ok()?;
    let heartbeat = fixed_text(include_bytes!(concat!(env!("OUT_DIR"), "/heartbeat.elf"))).ok()?;
    // SAFETY: Before any switch, on the only CPU under the loader contract.
    let pdpt = unsafe { kernel_tables(physical, entries)? };
    let region = Region::<FRAMES>::select(entries, &[]).ok()?;
    let ptr = offset.checked_add(region.base())? as *mut [Page; FRAMES];
    // SAFETY: The selected aligned usable frames are unaliased,
    // covered by the validated HHDM and initialized before borrowing.
    let pages = unsafe {
        ptr.write_bytes(0, 1);
        &mut *ptr
    };
    let mut vm = region.attach(pages);
    #[cfg(feature = "u1-rollback")]
    {
        // Fill the arena with two incomplete address spaces, then retry
        // normal staging on the same arena without resetting its state.
        let attempt = vm.stage_users(|vm| {
            vm.map_zeroed(Probe, TEXT, ReadWrite)?;
            for i in 0..64 {
                vm.map_zeroed(Heartbeat, TEXT + i * PAGE, ReadWrite)?;
            }
            Ok(())
        });
        if attempt != Err(krs_kernel::memory::paging::Error::Exhausted)
            || vm.available() != 64
            || vm.physical(Probe, TEXT).is_some()
            || vm.physical(Heartbeat, TEXT).is_some()
        {
            return None;
        }
        crate::serial::emit(b"KRS_STAGE_ROLLBACK\n");
    }
    vm.stage_users(|vm| {
        for (owner, (entry, bytes)) in [
            (Probe, probe),
            #[cfg(feature = "r1-restart")]
            (restart::SUPERVISOR, supervisor),
            (Heartbeat, heartbeat),
            #[cfg(feature = "i1-echo")]
            (krs_kernel::memory::frames::Space::Echo, echo),
            #[cfg(any(feature = "i1-queue", feature = "i1-death"))]
            (krs_kernel::memory::frames::Space::Probe2, second),
        ] {
            vm.map_zeroed(owner, TEXT, ReadWrite)?;
            bytes.copy_into(vm.page_mut(owner, TEXT)?);
            let trap = Trap::initial(entry);
            for va in (trap.rsp - 65536..trap.rsp).step_by(4096) {
                vm.map_zeroed(owner, va, ReadWrite)?;
            }
            // SAFETY: Each inactive stack is exclusive until the first iret.
            unsafe {
                dispatch::prepare(owner, trap);
            }
        }
        vm.map_zeroed(Heartbeat, FOREIGN, ReadWrite)?;
        #[cfg(feature = "i1-echo")]
        vm.map_zeroed(Probe, TEXT - PAGE, ReadWrite)?;
        if cfg!(feature = "u1-downgrade") {
            vm.map_zeroed(Probe, SCRATCH, ReadWrite)?;
            let table = vm.probe_table()?;
            // SAFETY: Still inactive, slot 510 is reserved outside the kernel
            // image. Only this supervisor NX alias maps the private leaf table.
            unsafe {
                TABLES.0[2][510] = table | NX | 3;
            }
        }
        Ok(())
    })
    .ok()?;
    #[cfg(feature = "i1-echo")]
    // SAFETY: All writable IPC mappings are final. No user entry or
    // interrupt is possible before the launch ledger has been installed.
    unsafe {
        ipc::MAP = Some(krs_kernel::ipc::FrameMap::capture(&mut vm, TWO).ok()?);
    }
    let live = vm.finish_users(pdpt).ok()?;
    let roots = live.roots();
    // SAFETY: No task or interrupt can access the ledger before entry.
    unsafe {
        resources::LIVE = Some(live);
    }
    // SAFETY: All roots now map all kernel code, descriptors and stacks
    // identically. No loader memory or HHDM pointer survives the switch.
    unsafe { traps::enter(roots, cr0) }
}
