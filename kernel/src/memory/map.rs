//! Physical memory accounting for B1. No pointers or allocator required.

use core::ops::Range;

const PAGE: u64 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Usable,
    BootloaderReclaimable,
    /// Includes all unknown memory types.
    Reserved,
}

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub base: u64,
    pub length: u64,
    pub kind: Kind,
}

#[derive(Debug, PartialEq, Eq)]
pub enum MapError {
    EmptyMap,
    InvalidRange,
    Overflow,
    Unsorted,
    Misaligned,
    Overlap,
    NoFreePages,
}

/// Count whole usable pages after excluding every page touched by boot objects.
/// Both inputs must be sorted by physical start address. Occupied byte ranges
/// are half-open and may overlap. Runs in linear time with constant extra space.
///
/// # Errors
/// Rejects malformed inputs and maps with no free pages.
pub fn free_pages(map: &[Entry], occupied: &[Range<u64>]) -> Result<u64, MapError> {
    validate(map, occupied)?;
    let pages = count_free_pages(map, occupied);
    if pages == 0 {
        Err(MapError::NoFreePages)
    } else {
        Ok(pages)
    }
}

fn validate(map: &[Entry], occupied: &[Range<u64>]) -> Result<(), MapError> {
    use MapError::*;

    if map.is_empty() {
        return Err(EmptyMap);
    }
    if occupied.iter().any(Range::is_empty) {
        return Err(InvalidRange);
    }
    if !occupied.is_sorted_by_key(|range| range.start) || !map.is_sorted_by_key(|entry| entry.base)
    {
        return Err(Unsorted);
    }

    let mut max_end = 0;
    let mut exclusive_end = 0;
    for &Entry { base, length, kind } in map {
        if length == 0 {
            return Err(InvalidRange);
        }
        let end = base.checked_add(length).ok_or(Overflow)?;
        // Only reserved entries may overlap each other. Track the furthest
        // end even when the most recent entry was nested inside another.
        if kind != Kind::Reserved {
            if !base.is_multiple_of(PAGE) || !length.is_multiple_of(PAGE) {
                return Err(Misaligned);
            }
            if base < max_end {
                return Err(Overlap);
            }
            exclusive_end = end;
        } else if base < exclusive_end {
            return Err(Overlap);
        }
        max_end = max_end.max(end);
    }
    Ok(())
}

// Both lists are sorted and usable regions are disjoint and page-aligned.
// Page numbers allow rounding up an occupied end even at u64::MAX.
fn count_free_pages(map: &[Entry], mut occupied: &[Range<u64>]) -> u64 {
    let mut pages = 0;
    for entry in map.iter().filter(|entry| entry.kind == Kind::Usable) {
        let mut next = entry.base / PAGE;
        let limit = next + entry.length / PAGE;
        while let Some((object, rest)) = occupied.split_first() {
            let start = object.start / PAGE;
            if start >= limit {
                break;
            }
            // Count only the gap before this object. Nested or overlapping
            // objects cannot move the first uncounted page backwards.
            pages += start.saturating_sub(next);
            next = next.max(object.end.div_ceil(PAGE));
            if next > limit {
                // The same object may also cover the next usable region.
                break;
            }
            occupied = rest;
        }
        pages += limit.saturating_sub(next);
    }
    pages
}
