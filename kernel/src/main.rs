#![no_std]
#![no_main]

#[cfg(not(all(target_arch = "x86_64", target_os = "none")))]
compile_error!("build the guest with --target x86_64-unknown-none");

#[cfg(feature = "u1-memory")]
#[path = "arch/x86_64/paging.rs"]
mod paging;
#[path = "arch/x86_64/serial.rs"]
mod serial;
#[cfg(feature = "u1-users")]
#[path = "arch/x86_64/users.rs"]
mod users;

mod boot {
    pub mod limine;
}

/// # Safety
/// Enter once from the trusted Limine bootloader, with stable boot
/// responses and exclusive access to the B1 devices on the primary CPU.
// SAFETY: This binary owns the unique ELF entry symbol. Limine supplies
// a System V entry stack with a dummy return address. Never return to it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _start() -> ! {
    serial::init();
    // SAFETY: Limine owns all responses on the sole CPU. No allocator,
    // interrupts or concurrent writers can invalidate them during the copy.
    if unsafe { boot::limine::validate() }.is_none() {
        serial::emit(b"KRS_INVALID_HANDOFF\n");
        serial::exit(0x12);
    }
    if cfg!(feature = "inject-panic") {
        serial::emit(b"KRS_INJECT_PANIC\n");
        panic!();
    }
    if cfg!(feature = "inject-hang") {
        serial::emit(b"KRS_INJECT_HANG\n");
        halt();
    }
    if !cfg!(feature = "inject-reset") {
        serial::emit(b"KRS_BOOT_OK\n");
    }
    if cfg!(any(
        feature = "inject-reset",
        feature = "inject-reset-after-marker"
    )) {
        serial::emit(b"KRS_INJECT_RESET\n");
        serial::reset();
    }
    serial::exit(0x10)
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    serial::emit(b"KRS_PANIC\n");
    serial::exit(0x11)
}

fn halt() -> ! {
    loop {
        // SAFETY: Guest-only ring 0 code. No memory or stack operands.
        // Keep interrupts masked without an IDT and halt again on wake.
        unsafe { core::arch::asm!("cli", "hlt", options(nomem, nostack)) }
    }
}
