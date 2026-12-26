//! Single CPU descriptor storage. Terminal IST handlers never return.
use super::{dispatch, top};
use core::arch::{asm, global_asm};
use krs_kernel::memory::frames::Space;
#[cfg(feature = "r1-restart")]
const INITIAL: Space = super::restart::SUPERVISOR;
#[cfg(not(feature = "r1-restart"))]
const INITIAL: Space = Space::Heartbeat;

#[cfg(feature = "r1-restart")]
// SAFETY: #UD has no hardware error word. Normalize like #NM.
global_asm!(
    ".section .text",
    ".global user_ud",
    "user_ud:",
    "push 0",
    "push 6",
    "jmp save"
);

// SAFETY: All stubs use the Frame layout, normalize the error slot and
// call with 16-byte alignment. Only a validated user frame reaches iretq.
global_asm!(include_str!("entry.S"),dispatch=sym dispatch::handle,terminal=sym terminal);

unsafe extern "C" {
    fn kernel_guard();
    fn emergency();
    #[cfg(feature = "r1-restart")]
    fn user_ud();
    fn user_nm();
    fn user_gp();
    fn user_pf();
    fn user_gate();
    fn user_timer();
    fn user_fatal();
    fn user_restore();
}

#[repr(C, packed)]
struct Pointer {
    limit: u16,
    base: u64,
}

static mut GDT: [u64; 7] = [
    0,
    0x00af9a000000ffff,
    0x00cf92000000ffff,
    0x00cff2000000ffff,
    0x00affa000000ffff,
    0,
    0,
];
static mut TSS: [u8; 104] = [0; 104];
static mut IDT: [u128; 256] = [0; 256];

fn gate(handler: unsafe extern "C" fn(), ist: u128, dpl: u128) -> u128 {
    let addr = handler as usize as u128;
    (addr & 0xffff) | (8 << 16) | (ist << 32) | ((0x8e | dpl << 5) << 40) | ((addr & !0xffff) << 32)
}

/// # Safety
/// CPU local, IF clear, kernel stack fully mapped in the selected root.
pub(super) unsafe fn select(stack: u64) {
    // SAFETY: Offset 4 is the unaligned RSP0 slot of the 104-byte TSS.
    unsafe {
        (&raw mut TSS)
            .cast::<u8>()
            .add(4)
            .cast::<u64>()
            .write_unaligned(stack);
    }
}

/// # Safety
/// All roots and initial frames are complete. Enter once on the BSP.
pub(super) unsafe fn enter(roots: [u64; 4], cr0: u64) -> ! {
    let tss = (&raw mut TSS).cast::<u8>();
    let base = tss as u64;
    let gdt = Pointer {
        limit: 55,
        base: (&raw const GDT) as u64,
    };
    let idt = Pointer {
        limit: 4095,
        base: (&raw const IDT) as u64,
    };
    // SAFETY: Exclusive initialization before ltr/lidt. IST1..3 start at
    // offsets 36,44,52. I/O bitmap begins beyond the TSS limit.
    unsafe {
        select(top(INITIAL as usize));
        for i in 0..3 {
            tss.add(36 + i * 8)
                .cast::<u64>()
                .write_unaligned(top(i + 4));
        }
        tss.add(102).cast::<u16>().write_unaligned(104);
        GDT[5] = 103 | ((base & 0xffffff) << 16) | (0x89 << 40) | ((base & 0xff000000) << 32);
        GDT[6] = base >> 32;
        IDT = [gate(user_fatal, 3, 0); 256];
        IDT[8] = gate(user_fatal, 1, 0);
        IDT[2] = gate(user_fatal, 2, 0);
        #[cfg(feature = "r1-restart")]
        {
            IDT[6] = gate(user_ud, 0, 0);
        }
        IDT[7] = gate(user_nm, 0, 0);
        IDT[13] = gate(user_gp, 0, 0);
        IDT[14] = gate(user_pf, 0, 0);
        if cfg!(feature = "u1-kguard") {
            IDT[14] = gate(kernel_guard, 3, 0);
        }
        if cfg!(feature = "u1-ist") {
            IDT[129] = gate(emergency, 1, 0);
        }
        IDT[32] = gate(user_timer, 0, 0);
        IDT[128] = gate(user_gate, 0, 3);
    }
    // SAFETY: Mask both PICs, disable FPU via TS and load kernel-owned
    // descriptors while the boot stack is still live. New RSP, GDT, IDT,
    // TSS and continuation are mapped across the non-returning CR3 switch.
    unsafe {
        asm!(
            "cli",
            // qemu64 supports SSE2. Enable the SSE instruction set while
            // keeping CR0.TS set at user entry so PXOR must raise #NM.
            "mov rax, cr4", "or rax, 512", "mov cr4, rax",
            "mov al, 255","out 0x21, al","out 0xa1, al",
            "lgdt [{gdt}]","push 8","lea rax, [rip + 2f]","push rax","retfq","2:",
            "mov ax, 16","mov ss, ax","mov ds, ax","mov es, ax",
            "xor eax,eax","mov fs, ax","mov gs, ax",
            "mov ax, 40","ltr ax","lidt [{idt}]",
            gdt=in(reg) &gdt,idt=in(reg) &idt,out("rax") _);
        asm!("mov cr0, {control}","mov rsp, {stack}","mov cr3, {root}","jmp {restore}",
            control=in(reg) cr0|8, stack=in(reg) dispatch::frame(INITIAL),
            root=in(reg) roots[INITIAL as usize],restore=sym user_restore,options(noreturn));
    }
}

/// # Safety
/// Enter only via terminal_entry with a normalized hardware frame on an
/// isolated IST stack. No scheduling, user return or task state access.
unsafe extern "C" fn terminal(frame: *const krs_kernel::process::entry::Trap, address: u64) -> ! {
    use crate::serial;
    let location = frame as u64 + 56;
    if location == top(6) || location == top(4) {
        // SAFETY: Both fixed ISTs have a complete seven-word frame at
        // this aligned position. The call stack is below it.
        let t = unsafe { frame.read() };
        match (t.cs, t.vector, t.error) {
            (8, 14, 0) if location == top(6) && address == top(0) - 20480 => {
                serial::emit(b"KRS_KERNEL_GUARD_IST3\n")
            }
            (8, 129, 0) if location == top(4) => serial::emit(b"KRS_EMERGENCY_IST1\n"),
            _ => {}
        }
    }
    serial::exit(0x12)
}
