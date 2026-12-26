//! Single-CPU Echo adapter. IPC only runs with IF clear and stable private
//! text, scratch and stack mappings. No user reference crosses a switch.
use super::{
    dispatch::{Frame, frame},
    time,
};
use crate::serial;
use core::arch::asm;
use krs_kernel::{
    ipc::{self, Client::First, Endpoint, Error, Message, Operation},
    memory::frames::Space::{self, Echo, Probe},
};

static mut ENDPOINT: Endpoint = Endpoint::new();

/// # Safety
/// The only CPU has stopped Probe and cannot be interrupted by IPC.
pub(super) unsafe fn retire() {
    let endpoint = &raw mut ENDPOINT;
    // SAFETY: No transaction can hold a reference after its syscall returns.
    unsafe {
        (*endpoint).exit(First);
    }
}

fn now() -> u64 {
    // SAFETY: Called only under interrupt exclusion in the q35 handler.
    unsafe { time::now() }.unwrap_or_else(|| serial::exit(0x12))
}

fn snapshot(owner: Space, address: u64, length: u64) -> Result<Message, Error> {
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
unsafe fn publish(root: u64, dest: u64, data: &[u8]) {
    // SAFETY: Interrupt exclusion pins both roots. REP copies precisely
    // the validated bytes, including across a page boundary. DF is clear.
    // No Rust code runs with the temporary CR3. Restore it before return.
    unsafe {
        asm!("mov rax,cr3","mov cr3,{root}","rep movsb","mov cr3,rax",
        root=in(reg)root,out("rax") _,inout("rsi")data.as_ptr()=>_,
        inout("rdi")dest=>_,inout("rcx")data.len()=>_,options(nostack));
    }
}

fn result(saved: &mut Frame, status: u64, first: u64, second: u64) {
    saved.regs[0] = status;
    saved.regs[2] = first;
    saved.regs[10] = second;
}

/// # Safety
/// The caller established the authenticated current frame and root, with
/// no nested dispatch, scheduling or changes to any user mapping.
pub(super) unsafe fn invoke(owner: Space, saved: &mut Frame, roots: [u64; 3]) -> Space {
    let endpoint = &raw mut ENDPOINT;
    // SAFETY: This is the sole CPU and terminal exceptions never dispatch.
    let ep = unsafe { &mut *endpoint };
    let r = saved.regs;
    let (handle, src, len, dst) = (r[5], r[4], r[3], r[9]);
    let mut target = owner;
    let outcome = (|| {
        match ipc::authorize(owner, r[0])? {
            Operation::Call => {
                ipc::buffers(owner, src, len, dst)?;
                let request = snapshot(owner, src, len)?;
                ep.call(First, handle, request, dst, r[7], now())?;
                target = Echo;
            }
            Operation::Receive => {
                ipc::destination(owner, src)?;
                let (request, right) = ep.receive(handle, len, now())?;
                // SAFETY: Validated above under the active Echo root.
                unsafe {
                    publish(roots[Echo as usize], src, request.bytes());
                }
                return Ok((request.bytes().len() as u64, right));
            }
            Operation::Reply => {
                ep.check_reply(handle, dst, now())?;
                let message = snapshot(owner, src, len)?;
                let (_, dest) = ep.reply(handle, dst, now())?;
                // SAFETY: The sole blocked Probe retains the checked
                // private destination. Its saved frame is distinct from Echo.
                unsafe {
                    publish(roots[Probe as usize], dest, message.bytes());
                    result(&mut *frame(Probe), 0, len, 0);
                }
                match len {
                    0 => serial::emit(b"KRS_IPC_EMPTY\n"),
                    64 => serial::emit(b"KRS_IPC_64\n"),
                    _ => {}
                }
                target = Probe;
            }
            Operation::Close => {
                ep.close(First, handle)?;
                serial::emit(b"KRS_IPC_CLOSED\n");
            }
        }
        Ok::<_, Error>((0, 0))
    })();
    match outcome {
        Err(e) => {
            if owner == Echo && e == Error::StaleHandle && r[0] == 18 {
                serial::emit(b"KRS_IPC_STALE\n");
            }
            result(saved, e as u64, 0, 0);
        }
        Ok((a, b)) => result(saved, 0, a, b),
    }
    if owner == Echo
        && let Some(error) = ep.take_failure(First)
    {
        // SAFETY: Echo is current and the expired caller is blocked.
        unsafe {
            result(&mut *frame(Probe), error as u64, 0, 0);
        }
        target = Probe;
    }
    target
}
