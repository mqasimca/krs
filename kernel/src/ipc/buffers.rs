//! Immutable I1 mappings. Each interval is contiguous in virtual space.
//! The kernel maps every stack page and one private page below Probe text.
use super::Error::{self, *};
use crate::{
    memory::frames::Space,
    process::{STACK_TOP, entry::TEXT},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Message {
    data: [u8; 64],
    len: usize,
}

impl Message {
    pub fn new(bytes: &[u8]) -> Result<Self, Error> {
        let mut data = [0; 64];
        data.get_mut(..bytes.len())
            .ok_or(InvalidArgument)?
            .copy_from_slice(bytes);
        Ok(Self {
            data,
            len: bytes.len(),
        })
    }
    pub fn bytes(&self) -> &[u8] {
        &self.data[..self.len]
    }
}

fn range(owner: Space, start: u64, len: u64, write: bool) -> Result<(), Error> {
    let end = start.checked_add(len).ok_or(BadAddress)?;
    let first = if owner == Space::Probe {
        TEXT - 4096
    } else {
        TEXT
    };
    let limit = if write { TEXT } else { TEXT + 4096 };
    if (start >= STACK_TOP - 65536 && end <= STACK_TOP) || (start >= first && end <= limit) {
        Ok(())
    } else {
        Err(BadAddress)
    }
}

pub fn source(owner: Space, start: u64, len: u64) -> Result<usize, Error> {
    if len > 64 {
        return Err(InvalidArgument);
    }
    if len != 0 {
        range(owner, start, len, false)?;
    }
    Ok(len as usize)
}

pub fn destination(owner: Space, start: u64) -> Result<(), Error> {
    range(owner, start, 64, true)
}

pub fn buffers(owner: Space, src: u64, len: u64, dest: u64) -> Result<usize, Error> {
    let size = source(owner, src, len)?;
    destination(owner, dest)?;
    if len != 0 && src < dest + 64 && dest < src + len {
        return Err(InvalidArgument);
    }
    Ok(size)
}
