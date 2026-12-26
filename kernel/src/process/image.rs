//! Allocation-free U1 preflight for static x86_64 executables.
//! No mappings or process state can be published during validation.

use super::{FIRST_PAGE, GUARD};

const PAGE: u64 = 4096;
const HEADER: usize = 64;
const PHDR: usize = 56;
const MAX_HEADERS: usize = 16;
const PT_LOAD: u32 = 1;
const PT_GNU_STACK: u32 = 0x6474_e551;
const R: u32 = 4;
const RX: u32 = 5;
const RW: u32 = 6;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Header,
    Table,
    Unsupported,
    Permissions,
    Size,
    Alignment,
    FileRange,
    UserRange,
    PageOverlap,
    Entry,
}

// Only called with constant offsets into complete ELF or program headers.
fn field<const N: usize>(header: &[u8], at: usize) -> [u8; N] {
    let mut bytes = [0; N];
    bytes.copy_from_slice(&header[at..at + N]);
    bytes
}

/// Return the entry address only after all program headers have passed.
/// The eventual loader must use the same immutable bytes throughout launch.
pub fn validate(image: &[u8]) -> Result<u64, Error> {
    let header = image.get(..HEADER).ok_or(Error::Header)?;
    if &header[..7] != b"\x7fELF\x02\x01\x01"
        || u16::from_le_bytes(field(header, 16)) != 2
        || u16::from_le_bytes(field(header, 18)) != 62
        || u32::from_le_bytes(field(header, 20)) != 1
        || u16::from_le_bytes(field(header, 52)) != HEADER as u16
        || u16::from_le_bytes(field(header, 54)) != PHDR as u16
    {
        return Err(Error::Header);
    }
    let entry = u64::from_le_bytes(field(header, 24));
    let offset = u64::from_le_bytes(field(header, 32));
    let count = usize::from(u16::from_le_bytes(field(header, 56)));
    if !(1..=MAX_HEADERS).contains(&count) || offset < HEADER as u64 || offset > image.len() as u64
    {
        return Err(Error::Table);
    }
    let table = image[offset as usize..]
        .get(..count * PHDR)
        .ok_or(Error::Table)?;
    check_segments(table, image.len() as u64, entry)
}

fn check_segments(table: &[u8], length: u64, entry: u64) -> Result<u64, Error> {
    let mut previous_end = FIRST_PAGE;
    let mut executable_entry = false;
    let mut stack_seen = false;
    for ph in table.as_chunks::<PHDR>().0 {
        let flags = u32::from_le_bytes(field(ph, 4));
        match u32::from_le_bytes(field(ph, 0)) {
            PT_GNU_STACK if !stack_seen && flags == RW => {
                stack_seen = true;
                continue;
            }
            PT_LOAD => {}
            _ => return Err(Error::Unsupported),
        }
        let base = u64::from_le_bytes(field(ph, 16));
        let size = u64::from_le_bytes(field(ph, 32));
        let end = validate_load(ph, length, flags, base, size)?;
        if base < previous_end {
            return Err(Error::PageOverlap);
        }
        // GUARD is page-aligned and bounds end, so rounding cannot overflow.
        previous_end = end.next_multiple_of(PAGE);
        executable_entry |= flags == RX && (base..base + size).contains(&entry);
    }
    if !executable_entry {
        return Err(Error::Entry);
    }
    Ok(entry)
}

fn validate_load(ph: &[u8], length: u64, flags: u32, base: u64, size: u64) -> Result<u64, Error> {
    if !matches!(flags, R | RX | RW) {
        return Err(Error::Permissions);
    }
    let offset = u64::from_le_bytes(field(ph, 8));
    let memory = u64::from_le_bytes(field(ph, 40));
    let align = u64::from_le_bytes(field(ph, 48));
    if memory == 0 || size > memory {
        return Err(Error::Size);
    }
    let end = base.checked_add(memory).ok_or(Error::UserRange)?;
    if base < FIRST_PAGE || end > GUARD {
        return Err(Error::UserRange);
    }
    if offset.checked_add(size).ok_or(Error::FileRange)? > length {
        return Err(Error::FileRange);
    }
    // Power-of-two alignment stricter than a page implies page congruence.
    let modulus = align.max(PAGE);
    if (align > 1 && !align.is_power_of_two()) || offset % modulus != base % modulus {
        return Err(Error::Alignment);
    }
    Ok(end)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Text<'a>(&'a [u8]);

impl Text<'_> {
    /// Write only validated bytes. Clear padding, BSS and the page tail.
    pub fn copy_into(&self, page: &mut crate::memory::frames::Page) {
        page.fill(0);
        for (word, chunk) in page.iter_mut().zip(self.0.chunks(8)) {
            let mut buf = [0; 8];
            buf[..chunk.len()].copy_from_slice(chunk);
            *word = u64::from_le_bytes(buf);
        }
    }
}

/// U1 fixtures have a single RX page including the ELF headers. Validation
/// already bounds the file range and requires a file-backed executable entry.
pub fn fixed_text(image: &[u8]) -> Result<(u64, Text<'_>), Error> {
    let entry = validate(image)?;
    if u64::from_le_bytes(field(image, 32)) != HEADER as u64
        || u16::from_le_bytes(field(image, 56)) != 1
        || u64::from_le_bytes(field(image, HEADER + 8)) != 0
        || u64::from_le_bytes(field(image, HEADER + 16)) != super::entry::TEXT
        || u64::from_le_bytes(field(image, HEADER + 40)) > PAGE
    {
        return Err(Error::Unsupported);
    }
    let length = u64::from_le_bytes(field(image, HEADER + 32));
    Ok((entry, Text(&image[..length as usize])))
}
