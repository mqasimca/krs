//! Numeric checks for the x86_64 Limine handoff. A checked span proves
//! neither that the pages are mapped nor that a Rust reference is valid.

use core::ops::Range;

const BASE_REVISION: u64 = 6;
const WORD: u64 = 8;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Unacknowledged,
    UnexpectedRevision,
    MissingMap,
    MissingHhdm,
    EmptyMap,
    OverCapacity,
    NullPointer,
    Misaligned,
    Overflow,
    EmptyRegion,
}

/// Virtual byte spans of the required response headers.
#[derive(Debug, PartialEq, Eq)]
pub struct Responses {
    pub memory_map: Range<u64>,
    pub hhdm: Range<u64>,
}

/// Check words two and three of the base revision tag before the adapter
/// reads either response. The response pointers are already virtual.
pub fn check_responses(
    loaded_revision: u64,
    acknowledgement: u64,
    memory_map: u64,
    hhdm: u64,
) -> Result<Responses, Error> {
    if acknowledgement != 0 {
        return Err(Error::Unacknowledged);
    }
    if loaded_revision != BASE_REVISION {
        return Err(Error::UnexpectedRevision);
    }
    if memory_map == 0 {
        return Err(Error::MissingMap);
    }
    if hhdm == 0 {
        return Err(Error::MissingHhdm);
    }
    Ok(Responses {
        memory_map: virtual_span(memory_map, 3 * WORD)?,
        hhdm: virtual_span(hhdm, 2 * WORD)?,
    })
}

/// Bound the array of pointers by the adapter's actual descriptor storage.
pub fn check_table(address: u64, count: u64, capacity: usize) -> Result<Range<u64>, Error> {
    if count == 0 {
        return Err(Error::EmptyMap);
    }
    if count > capacity as u64 {
        return Err(Error::OverCapacity);
    }
    let bytes = count.checked_mul(WORD).ok_or(Error::Overflow)?;
    virtual_span(address, bytes)
}

/// Check each pointer from the table before copying its three-word descriptor.
pub fn check_descriptor(address: u64) -> Result<Range<u64>, Error> {
    virtual_span(address, 3 * WORD)
}

fn virtual_span(address: u64, bytes: u64) -> Result<Range<u64>, Error> {
    if address == 0 {
        return Err(Error::NullPointer);
    }
    if !address.is_multiple_of(WORD) {
        return Err(Error::Misaligned);
    }
    let end = address.checked_add(bytes).ok_or(Error::Overflow)?;
    Ok(address..end)
}

/// Translate a physical region known to be covered by the direct map.
/// The caller must establish coverage separately for the region's memory type.
pub fn direct_map(offset: u64, physical: Range<u64>) -> Result<Range<u64>, Error> {
    if physical.is_empty() {
        return Err(Error::EmptyRegion);
    }
    let start = offset.checked_add(physical.start).ok_or(Error::Overflow)?;
    let end = offset.checked_add(physical.end).ok_or(Error::Overflow)?;
    Ok(start..end)
}

/// Only Limine usable memory may contribute to the B1 free-page count.
pub fn memory_kind(raw: u64) -> crate::memory::map::Kind {
    use crate::memory::map::Kind;
    match raw {
        0 => Kind::Usable,
        5 => Kind::BootloaderReclaimable,
        _ => Kind::Reserved,
    }
}
