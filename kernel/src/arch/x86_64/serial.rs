//! Polled COM1 and the B1 QEMU test device. One CPU, interrupts masked.
use core::arch::asm;

const COM1: u16 = 0x3f8;

fn write(port: u16, byte: u8) {
    // SAFETY: Private to ring 0 boot code with exclusive access to COM1
    // and the emulated keyboard controller reset command.
    unsafe { asm!("out dx, al", in("dx") port, in("al") byte, options(nostack)) }
}

pub fn init() {
    write(COM1 + 1, 0);
    write(COM1 + 3, 0x80);
    write(COM1, 1);
    write(COM1 + 1, 0);
    write(COM1 + 3, 3);
    write(COM1 + 2, 7);
    write(COM1 + 4, 3);
}

fn ready(mask: u8) -> bool {
    for _ in 0..100_000 {
        let status: u8;
        // SAFETY: COM1 line status is a readable byte on this QEMU profile.
        unsafe { asm!("in al, dx", in("dx") COM1 + 5, out("al") status, options(nostack)) }
        if status != 0xff && status & mask != 0 {
            return true;
        }
    }
    false
}

pub fn emit(line: &[u8]) {
    for &byte in line {
        if !ready(0x20) {
            exit(0x12);
        }
        write(COM1, byte);
    }
    if !ready(0x40) {
        exit(0x12);
    }
}

pub fn exit(code: u32) -> ! {
    // SAFETY: The runner reserves the 32-bit isa-debug-exit port. QEMU
    // can return from this instruction while the shutdown is pending.
    unsafe { asm!("out dx, eax", in("dx") 0xf4u16, in("eax") code, options(nostack)) }
    crate::halt()
}

pub fn reset() -> ! {
    write(0x64, 0xfe);
    crate::halt()
}
