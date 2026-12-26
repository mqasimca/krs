//! Numeric B1-MAP fixtures for Limine on x86_64.
use krs_kernel::boot::handoff::{Error::*, *};

const BASE: u64 = 0xffff_8000_0000_0000;
const MAP: u64 = BASE + 0x1000;
const HHDM: u64 = BASE + 0x2000;

#[test]
fn reject_fallback_before_examining_responses() {
    assert_eq!(check_responses(6, 6, 0, 0), Err(Unacknowledged));
    for loaded in [5, 7, u64::MAX] {
        assert_eq!(check_responses(loaded, 0, 0, 0), Err(UnexpectedRevision));
    }
}

#[test]
fn response_addresses_already_include_the_offset() {
    let responses = check_responses(6, 0, MAP, HHDM).unwrap();
    assert_eq!(responses.memory_map, MAP..MAP + 24);
    assert_eq!(responses.hhdm, HHDM..HHDM + 16);
    assert_eq!(check_responses(6, 0, 0, HHDM), Err(MissingMap));
    assert_eq!(check_responses(6, 0, MAP, 0), Err(MissingHhdm));
}

#[test]
fn header_checks_cover_both_addresses_and_complete_spans() {
    assert_eq!(check_responses(6, 0, MAP + 1, HHDM), Err(Misaligned));
    assert_eq!(check_responses(6, 0, MAP, HHDM + 4), Err(Misaligned));
    assert_eq!(check_responses(6, 0, u64::MAX - 23, HHDM), Err(Overflow));
    assert_eq!(check_responses(6, 0, MAP, u64::MAX - 15), Err(Overflow));
}

#[test]
fn bound_table_by_pointer_count_before_reading() {
    assert_eq!(check_table(MAP, 0, 4), Err(EmptyMap));
    assert_eq!(check_table(MAP, 1, 4), Ok(MAP..MAP + 8));
    assert_eq!(check_table(MAP, 4, 4), Ok(MAP..MAP + 32));
    assert_eq!(check_table(0, 5, 4), Err(OverCapacity));
    assert_eq!(check_table(0, 1, 4), Err(NullPointer));
    assert_eq!(check_table(MAP + 1, 1, 4), Err(Misaligned));
    assert_eq!(check_table(u64::MAX - 15, 2, 4), Err(Overflow));
}

#[test]
#[cfg(target_pointer_width = "64")]
fn pointer_count_cannot_wrap_to_a_small_table() {
    assert_eq!(check_table(8, 1 << 61, usize::MAX), Err(Overflow));
}

#[test]
fn descriptor_is_three_words_even_at_the_address_limit() {
    let last = u64::MAX - 31;
    assert_eq!(check_descriptor(last), Ok(last..u64::MAX - 7));
    assert_eq!(check_descriptor(last + 8), Err(Overflow));
    assert_eq!(check_descriptor(0), Err(NullPointer));
    assert_eq!(check_descriptor(MAP + 4), Err(Misaligned));
}

#[test]
fn direct_map_checks_both_ends_and_applies_offset_once() {
    assert_eq!(direct_map(BASE, 0x1000..0x2000), Ok(MAP..HHDM));
    let limit = u64::MAX - BASE;
    assert_eq!(direct_map(BASE, 0..limit), Ok(BASE..u64::MAX));
    assert_eq!(direct_map(BASE, 0..limit + 1), Err(Overflow));
    assert_eq!(direct_map(BASE, limit + 1..limit + 2), Err(Overflow));
    assert_eq!(direct_map(BASE, 1..1), Err(EmptyRegion));
}

#[test]
fn limine_types_never_release_unknown_or_live_boot_pages() {
    use krs_kernel::memory::map::Kind;
    assert_eq!(memory_kind(0), Kind::Usable);
    assert_eq!(memory_kind(5), Kind::BootloaderReclaimable);
    for reserved in [1, 2, 3, 4, 6, 7, 8, u64::MAX] {
        assert_eq!(memory_kind(reserved), Kind::Reserved);
    }
}
