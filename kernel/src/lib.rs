#![no_std]
#![forbid(unsafe_code)]

pub mod memory {
    pub mod map;
}

pub mod boot {
    pub mod handoff;
}

pub mod process {
    pub mod image;
}
