//! Copies under fixed user mappings and interrupt exclusion.
use core::arch::asm;
use krs_kernel::{
    ipc::{self, Error, Message},
    memory::frames::Space,
};

pub(super) fn snapshot(owner: Space, address: u64, length: u64) -> Result<Message, Error> {
    let len = ipc::source(owner, address, length)?;
    let mut bytes = [0; 64];
    // SAFETY: The fixed mapping check covers every byte in the current
    // task. No Rust slice is formed over discontiguous user pages.
    for (i, b) in bytes[..len].iter_mut().enumerate() {
        unsafe {
            asm!("mov {byte}, byte ptr [{addr}]",byte=out(reg_byte) *b,addr=in(reg) address+i as u64,options(nostack,readonly,preserves_flags));
        }
    }
    Message::new(&bytes[..len])
}

/// # Safety
/// The selected root must own a validated writable 64-byte destination.
/// All kernel mappings are identical, IF is clear and SMAP is disabled.
pub(super) unsafe fn publish(root: u64, dest: u64, data: &[u8]) {
    // SAFETY: Interrupt exclusion pins both roots. REP copies precisely
    // the validated bytes, including across a page boundary. DF is clear.
    // No Rust code runs with the temporary CR3. Restore it before return.
    unsafe {
        asm!("mov rax,cr3","mov cr3,{root}","rep movsb","mov cr3,rax",
        root=in(reg)root,out("rax") _,inout("rsi")data.as_ptr()=>_,
        inout("rdi")dest=>_,inout("rcx")data.len()=>_,options(nostack));
    }
}
