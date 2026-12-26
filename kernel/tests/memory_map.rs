//! B1-MAP acceptance cases exercise only the public kernel API.
use krs_kernel::memory::map::{
    Entry,
    Kind::{self, *},
    MapError::*,
    free_pages,
};

// Independent of the implementation's page arithmetic.
const PAGE: u64 = 4096;

fn entry(kind: Kind, base: u64, length: u64) -> Entry {
    Entry { kind, base, length }
}

#[test]
fn adjacent_pages_count_once() {
    let map = [entry(Usable, 0, PAGE), entry(Usable, PAGE, PAGE)];
    assert_eq!(free_pages(&map, &[]), Ok(2));
}

#[test]
fn nested_reservations_cannot_hide_an_overlap() {
    let map = [
        entry(Reserved, 0, 16384),
        entry(Reserved, 4096, 4096),
        entry(Usable, 8192, 4096),
    ];
    assert_eq!(free_pages(&map, &[]), Err(Overlap));
}

#[test]
fn reserved_union_and_reclaimable_memory_stay_unavailable() {
    let map = [
        entry(Reserved, 1, 100),
        entry(Reserved, 50, PAGE - 50),
        entry(BootloaderReclaimable, PAGE, PAGE),
        entry(Usable, PAGE * 2, PAGE),
    ];
    assert_eq!(free_pages(&map, &[]), Ok(1));
    assert_eq!(free_pages(&map[..3], &[]), Err(NoFreePages));
}

#[test]
fn boot_objects_reserve_whole_pages_once() {
    let map = [entry(Usable, 0, PAGE * 4)];
    let occupied = [PAGE - 1..PAGE + 1, PAGE..PAGE * 2, PAGE * 3..u64::MAX];
    assert_eq!(free_pages(&map, &occupied), Ok(1));
    assert_eq!(
        free_pages(&map, &[0..PAGE, PAGE..PAGE * 4]),
        Err(NoFreePages)
    );
}

#[test]
fn malformed_late_entries_invalidate_the_whole_map() {
    let first = entry(Usable, PAGE, PAGE);
    for (bad, error) in [
        (entry(Reserved, 0, 1), Unsorted),
        (entry(Reserved, PAGE + 1, 1), Overlap),
        (entry(Reserved, PAGE * 2, 0), InvalidRange),
        (entry(Reserved, u64::MAX, 1), Overflow),
    ] {
        assert_eq!(free_pages(&[first, bad], &[]), Err(error));
    }
    assert_eq!(free_pages(&[], &[]), Err(EmptyMap));
    assert_eq!(free_pages(&[first], &[3..5, 1..2]), Err(Unsorted));
    assert_eq!(free_pages(&[first], &[1..2, 3..3]), Err(InvalidRange));
}

#[test]
fn usable_and_reclaimable_entries_require_alignment_and_exclusivity() {
    for kind in [Usable, BootloaderReclaimable] {
        for bad in [entry(kind, 1, PAGE), entry(kind, 0, PAGE - 1)] {
            assert_eq!(free_pages(&[bad], &[]), Err(Misaligned));
        }
        let region = entry(kind, 0, PAGE);
        for other in [entry(Reserved, 0, 1), entry(Usable, 0, PAGE)] {
            assert_eq!(free_pages(&[region, other], &[]), Err(Overlap));
            assert_eq!(free_pages(&[other, region], &[]), Err(Overlap));
        }
    }
}

#[test]
fn page_counts_match_individual_intersection_checks() {
    let map = [
        entry(Usable, PAGE, 2 * PAGE),
        entry(Usable, 4 * PAGE, 2 * PAGE),
    ];
    for start in [0, PAGE - 1, PAGE, PAGE + 1, 3 * PAGE, 5 * PAGE] {
        for end in [PAGE, PAGE + 1, 3 * PAGE, 4 * PAGE + 1, 6 * PAGE, u64::MAX] {
            if end <= start {
                continue;
            }
            let occupied = [start..end, 5 * PAGE..6 * PAGE];
            check_page_scan(&map, &[1, 2, 4, 5], &occupied);
        }
    }
}

#[test]
fn reversed_boot_object_is_invalid_even_outside_usable_memory() {
    let map = [entry(Usable, 0, PAGE)];
    let reversed = core::ops::Range {
        start: PAGE + 1,
        end: PAGE,
    };
    assert_eq!(
        free_pages(&map, core::slice::from_ref(&reversed)),
        Err(InvalidRange)
    );
}

#[test]
fn last_complete_page_and_partial_top_page_do_not_wrap() {
    let end = u64::MAX - (PAGE - 1);
    let map = [entry(Usable, end - PAGE, PAGE)];
    assert_eq!(free_pages(&map, &[0..1, end..u64::MAX]), Ok(1));
    assert_eq!(
        free_pages(&map, &[0..1, end - 1..u64::MAX]),
        Err(NoFreePages)
    );
    assert_eq!(free_pages(&[entry(Usable, end, PAGE)], &[]), Err(Overflow));
}

#[test]
fn overlapping_objects_across_map_boundaries_match_a_page_scan() {
    let map = [
        entry(Usable, 0, 2 * PAGE),
        entry(Reserved, 2 * PAGE, PAGE),
        entry(Usable, 3 * PAGE, PAGE),
        entry(Usable, 4 * PAGE, PAGE),
    ];
    let edges = [
        0,
        1,
        PAGE - 1,
        PAGE,
        PAGE + 1,
        2 * PAGE,
        3 * PAGE,
        4 * PAGE - 1,
        4 * PAGE,
        5 * PAGE,
        u64::MAX,
    ];
    let ranges: Vec<_> = edges
        .iter()
        .flat_map(|&start| edges.iter().map(move |&end| start..end))
        .filter(|range| !range.is_empty())
        .collect();
    for (i, first) in ranges.iter().enumerate() {
        for second in &ranges[i..] {
            let occupied = [first.clone(), second.clone()];
            check_page_scan(&map, &[0, 1, 3, 4], &occupied);
        }
    }
}

// Reference calculation checks each page against every byte interval.
// It does not round object boundaries or depend on reservation order.
fn check_page_scan(map: &[Entry], usable: &[u64], occupied: &[core::ops::Range<u64>]) {
    let count = usable
        .iter()
        .copied()
        .filter(|&page| {
            occupied
                .iter()
                .all(|r| r.end <= page * PAGE || r.start >= (page + 1) * PAGE)
        })
        .count();
    let expected = if count == 0 {
        Err(NoFreePages)
    } else {
        Ok(count as u64)
    };
    assert_eq!(free_pages(map, occupied), expected, "{occupied:?}");
}
