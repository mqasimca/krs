//! Limine request block for the protocol snapshot in docs/research.md.
//! Each request ends with feature revision zero and a null response slot.

const COMMON: [u64; 2] = [0xc7b1dd30df4c8b88, 0x0a82e883a194f07b];

// SAFETY: The linker keeps this single 8-byte-aligned block in writable,
// non-executable storage. Only the bootloader writes it before entry.
// No Rust reference to the mutable storage is created.
#[used]
#[unsafe(link_section = ".limine_requests")]
static mut REQUESTS: [u64; if cfg!(feature = "u1-users") { 27 } else { 21 }] = [
    // Start delimiter
    0xf6b8f4b39de7d1ae,
    0xfab91a6940fcb9cf,
    0x785c6ed015d3e316,
    0x181e920a7852b9d9,
    // Base revision
    0xf9562b2d5c95a6c8,
    0x6a7b384944536bdc,
    6,
    // Memory map
    COMMON[0],
    COMMON[1],
    0x67cf3d9d378a806f,
    0xe304acdfc50c3c62,
    0,
    0,
    // Higher half direct map
    COMMON[0],
    COMMON[1],
    0x48dcf1cb8ad2b852,
    0x63984e959a98244b,
    0,
    0,
    // Executable address
    #[cfg(feature = "u1-users")]
    COMMON[0],
    #[cfg(feature = "u1-users")]
    COMMON[1],
    #[cfg(feature = "u1-users")]
    0x71ba76863cc55f63,
    #[cfg(feature = "u1-users")]
    0xb2644a48c516a487,
    #[cfg(feature = "u1-users")]
    0,
    #[cfg(feature = "u1-users")]
    0,
    // End delimiter
    0xadc0e0531bb10d03,
    0x9572709f31764c62,
];

use krs_kernel::{
    boot::handoff,
    memory::map::{self, Entry, Kind},
};

/// # Safety
/// The trusted bootloader must supply stable, mapped and initialized response
/// storage for all checked spans. Only call at primary CPU entry, before reuse.
pub unsafe fn validate() -> Option<u64> {
    // SAFETY: Read our own aligned request block after the loader's last
    // writes, before interrupts or other CPUs. No aliases or later mutation.
    let words = unsafe { (&raw const REQUESTS).read_volatile() };
    let responses = handoff::check_responses(words[5], words[6], words[12], words[18]).ok()?;

    // SAFETY: The checked x86_64 spans hold three and two initialized u64s
    // respectively under the caller's contract. Response pointers are virtual.
    let [_, count, table] = unsafe { (responses.memory_map.start as *const [u64; 3]).read() };
    // SAFETY: The same contract covers the HHDM header.
    let [_, offset] = unsafe { (responses.hhdm.start as *const [u64; 2]).read() };

    let mut entries = [Entry {
        base: 0,
        length: 0,
        kind: Kind::Reserved,
    }; 128];
    handoff::check_table(table, count, entries.len()).ok()?;
    let entries = &mut entries[..count as usize];
    for (index, entry) in entries.iter_mut().enumerate() {
        // SAFETY: check_table bounds this aligned slot in the loader-owned
        // array. The caller keeps the whole array readable through this loop.
        let address = unsafe { (table as *const u64).add(index).read() };
        handoff::check_descriptor(address).ok()?;
        // SAFETY: Each independently checked descriptor spans three aligned
        // words in stable loader memory. Copy it before any reclamation.
        let [base, length, kind] = unsafe { (address as *const [u64; 3]).read() };
        *entry = Entry {
            base,
            length,
            kind: handoff::memory_kind(kind),
        };
        if entry.kind == Kind::Usable {
            handoff::direct_map(offset, base..base.checked_add(length)?).ok()?;
        }
    }
    // Limine marks the image, stack, tables and response storage non-usable.
    // B1 makes no further allocations and never reclaims bootloader memory.
    let free = map::free_pages(entries, &[]).ok()?;
    #[cfg(feature = "u1-memory")]
    // SAFETY: First use of usable RAM on the sole CPU. The loader keeps
    // the high half and boot tables live throughout the supervisor probe.
    unsafe {
        crate::paging::probe(entries, offset)?;
    }
    #[cfg(feature = "u1-users")]
    {
        handoff::check_descriptor(words[24]).ok()?;
        // SAFETY: A stable three-word executable-address response under
        // the loader contract. No usable memory has been handed to users.
        unsafe {
            let [_, physical, base] = (words[24] as *const [u64; 3]).read();
            crate::users::launch(entries, offset, physical, base)?;
        }
    }
    Some(free)
}
