#![no_std]
#![no_main]

#[cfg(not(all(target_arch = "x86_64", target_os = "none")))]
compile_error!("build the guest with --target x86_64-unknown-none");

mod boot {
    pub mod limine;
}

// SAFETY: This binary owns the unique ELF entry symbol. Limine supplies
// a System V entry stack with a dummy return address. Never return to it.
#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    // Success requires the live handoff checks and serial path in B1.
    halt()
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    halt()
}

fn halt() -> ! {
    loop {
        // SAFETY: Guest-only ring 0 code. No memory or stack operands.
        // Keep interrupts masked without an IDT and halt again on wake.
        unsafe { core::arch::asm!("cli", "hlt", options(nomem, nostack)) }
    }
}
