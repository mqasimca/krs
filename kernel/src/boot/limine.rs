//! Limine request block for the protocol snapshot in docs/research.md.
//! Each request ends with feature revision zero and a null response slot.

const COMMON: [u64; 2] = [0xc7b1dd30df4c8b88, 0x0a82e883a194f07b];

// SAFETY: The linker keeps this single 8-byte-aligned block in writable,
// non-executable storage. Only the bootloader writes it before entry.
// No Rust reference to the mutable storage is created.
#[used]
#[unsafe(link_section = ".limine_requests")]
static mut REQUESTS: [u64; 21] = [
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
    // End delimiter
    0xadc0e0531bb10d03,
    0x9572709f31764c62,
];
