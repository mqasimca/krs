#![no_std]
#![forbid(unsafe_code)]

pub mod ipc;

pub mod memory {
    pub mod frames;
    pub mod map;
    pub mod paging;
}

pub mod boot {
    pub mod handoff;
}

pub mod process {
    pub(crate) const FIRST_PAGE: u64 = 0x10000;
    pub(crate) const STACK_TOP: u64 = 0x8000_0000;
    // Reserve 16 stack pages and one unmapped guard.
    pub(crate) const GUARD: u64 = STACK_TOP - 17 * 4096;

    pub mod clock;
    pub mod entry;
    pub mod image;
}

pub mod progress;
pub mod restart;
