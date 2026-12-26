//! U1-MEM and U1-PAGING exercise real x86_64 table bytes in host RAM.
use krs_kernel::memory::{
    frames::{
        Region,
        Space::{Heartbeat, Probe},
    },
    map::{Entry, Kind},
    paging::{Access::*, Error::*},
};

const PAGE: u64 = 4096;
const BASE: u64 = 0x100000;
const VA: u64 = 0x400000;

fn usable(count: u64) -> Entry {
    Entry {
        base: BASE,
        length: PAGE * count,
        kind: Kind::Usable,
    }
}

#[test]
fn same_address_different_owners_and_clean_reuse() {
    let mut ram = Box::new([[u64::MAX; 512]; 10]);
    let region = Region::select(&[usable(10)], &[]).unwrap();
    let mut vm = region.attach(&mut ram);
    vm.map_zeroed(Probe, VA, ReadWrite).unwrap();
    let original = vm.physical(Probe, VA).unwrap();
    assert_eq!(vm.physical(Heartbeat, VA), None);
    vm.page_mut(Probe, VA).unwrap().fill(0xfeed);
    vm.map_zeroed(Heartbeat, VA, ReadWrite).unwrap();
    assert_ne!(original, vm.physical(Heartbeat, VA).unwrap());
    assert_eq!(vm.page(Heartbeat, VA).unwrap(), &[0; 512]);
    assert_eq!(vm.page(Probe, VA).unwrap(), &[0xfeed; 512]);
    vm.destroy(Heartbeat);
    vm.destroy(Probe);
    vm.map_zeroed(Heartbeat, VA, ReadOnly).unwrap();
    assert_eq!(vm.physical(Heartbeat, VA), Some(original));
    assert_eq!(vm.page(Heartbeat, VA).unwrap(), &[0; 512]);
    assert_eq!(vm.page_mut(Heartbeat, VA), Err(ReadOnlyPage));
}

#[test]
fn selection_checks_the_entire_map_and_honors_partial_reservations() {
    use krs_kernel::memory::{frames::SelectError::*, map::MapError};
    let mut map = [
        Entry {
            base: 0,
            length: PAGE,
            kind: Kind::Usable,
        },
        Entry {
            base: PAGE,
            length: 8 * PAGE,
            kind: Kind::BootloaderReclaimable,
        },
        usable(6),
        Entry {
            base: 1 << 32,
            length: PAGE * 8,
            kind: Kind::Usable,
        },
    ];
    let busy = [
        BASE + 1..BASE + PAGE + 1,
        BASE + PAGE..BASE + 2 * PAGE,
        BASE + 5 * PAGE..u64::MAX,
    ];
    assert_eq!(
        Region::<3>::select(&map, &busy).unwrap().base(),
        BASE + 2 * PAGE
    );
    assert_eq!(Region::<4>::select(&map, &busy), Err(NoContiguousRun));
    assert_eq!(Region::<0>::select(&map, &[]), Err(NoContiguousRun));
    map[3].base = u64::MAX - 1;
    assert_eq!(Region::<1>::select(&map, &[]), Err(Map(MapError::Overflow)));
}

#[test]
fn exhausted_paths_are_atomic_and_teardown_recovers_tables() {
    let mut ram = Box::new([[0; 512]; 6]);
    let mut vm = Region::select(&[usable(6)], &[]).unwrap().attach(&mut ram);
    assert_eq!(vm.prepare_root(Probe, &[0; 256]), Err(Unmapped));
    assert_eq!(vm.map_zeroed(Probe, VA + 1, ReadOnly), Err(InvalidAddress));
    assert_eq!(vm.page(Probe, VA + 1), None);
    assert_eq!(vm.unmap(Probe, VA), Err(Unmapped));
    vm.map_zeroed(Probe, VA, ReadWrite).unwrap();
    assert_eq!(vm.available(), 1);
    for (space, va) in [
        (Heartbeat, VA),
        (Probe, VA + 0x200000),
        (Probe, 0x4000_0000),
    ] {
        assert_eq!(vm.map_zeroed(space, va, ReadOnly), Err(Exhausted));
        assert_eq!(vm.physical(space, va), None);
        assert_eq!(vm.available(), 1);
    }
    assert_eq!(vm.page(Probe, VA + PAGE), None);
    vm.map_zeroed(Probe, VA + PAGE, ReadWrite).unwrap();
    assert_eq!(vm.available(), 0);
    assert_eq!(vm.map_zeroed(Probe, VA, ReadWrite), Err(AlreadyMapped));
    vm.unmap(Probe, VA).unwrap();
    vm.map_zeroed(Probe, VA, ReadOnly).unwrap();
    assert_eq!(vm.page_mut(Probe, VA), Err(ReadOnlyPage));
    assert_eq!(vm.physical(Probe, VA + PAGE), Some(BASE + 5 * PAGE));
    vm.destroy(Probe);
    vm.destroy(Probe);
    assert_eq!(vm.available(), 6);
}

#[test]
fn downgrade_unmap_and_remap_preserve_other_mappings() {
    let mut ram = Box::new([[0; 512]; 12]);
    let mut vm = Region::select(&[usable(12)], &[]).unwrap().attach(&mut ram);
    for va in [VA, VA + PAGE, VA + 0x200000, 0x4000_0000] {
        vm.map_zeroed(Probe, va, ReadWrite).unwrap();
        vm.page_mut(Probe, va).unwrap()[0] = va;
    }
    vm.make_read_only(Probe, VA).unwrap();
    assert_eq!(vm.page_mut(Probe, VA), Err(ReadOnlyPage));
    assert_eq!(vm.page(Probe, VA).unwrap()[0], VA);
    let old = vm.physical(Probe, VA);
    vm.unmap(Probe, VA).unwrap();
    assert_eq!(vm.unmap(Probe, VA), Err(Unmapped));
    assert_eq!(vm.page_mut(Probe, VA), Err(Unmapped));
    assert_eq!(vm.make_read_only(Probe, VA), Err(Unmapped));
    vm.map_zeroed(Probe, VA + 2 * PAGE, ReadWrite).unwrap();
    vm.map_zeroed(Probe, VA, ReadOnly).unwrap();
    assert_ne!(vm.physical(Probe, VA), old);
    assert_eq!(vm.page(Probe, VA).unwrap()[0], 0);
    for va in [VA + PAGE, VA + 0x200000, 0x4000_0000] {
        assert_eq!(vm.page(Probe, va).unwrap()[0], va);
    }
}

#[test]
fn reject_guard_kernel_low_and_unaligned_addresses() {
    let mut ram = Box::new([[0; 512]; 10]);
    let mut vm = Region::select(&[usable(10)], &[]).unwrap().attach(&mut ram);
    for va in [
        0,
        0xf000,
        VA + 1,
        0x7ffe_f000,
        0x8000_0000,
        0xffff_ffff_8000_0000,
    ] {
        assert_eq!(vm.map_zeroed(Probe, va, ReadOnly), Err(InvalidAddress));
        assert_eq!(vm.page_mut(Probe, va), Err(InvalidAddress));
    }
    assert_eq!(vm.available(), 10);
    vm.map_zeroed(Probe, 0x10000, ReadOnly).unwrap();
    vm.map_zeroed(Probe, 0x7fff_f000, ReadWrite).unwrap();
}

#[test]
fn inspect_physical_table_bytes_without_using_the_library_walker() {
    let mut ram = Box::new([[u64::MAX; 512]; 6]);
    let root = {
        let mut vm = Region::select(&[usable(6)], &[]).unwrap().attach(&mut ram);
        vm.map_zeroed(Probe, VA, ReadWrite).unwrap();
        vm.map_zeroed(Probe, VA + PAGE, ReadWrite).unwrap();
        vm.make_read_only(Probe, VA + PAGE).unwrap();
        vm.prepare_root(Probe, &[0x8007; 256]).unwrap()
    };
    let slot = |address: u64| ((address - BASE) / PAGE) as usize;
    let mut frame = slot(root);
    assert_eq!(&ram[frame][256..], &[0x8003; 256]);
    assert_eq!(ram[frame][1], 0);
    for index in [0, 0, 2] {
        let entry = ram[frame][index];
        assert_eq!(entry & 0xfff, 7);
        frame = slot(entry & !0xfff);
    }
    let nx = 1u64 << 63;
    assert_eq!(ram[frame][0], nx | (BASE + 4 * PAGE) | 7);
    assert_eq!(ram[frame][1], nx | (BASE + 5 * PAGE) | 5);
    assert_eq!(ram[frame][2], 0);
}

#[test]
fn releasing_one_space_preserves_the_other_and_denies_old_access() {
    let mut ram = Box::new([[0; 512]; 11]);
    let mut vm = Region::select(&[usable(11)], &[]).unwrap().attach(&mut ram);
    vm.map_zeroed(Probe, VA, ReadWrite).unwrap();
    vm.map_zeroed(Heartbeat, VA, ReadWrite).unwrap();
    vm.page_mut(Heartbeat, VA).unwrap()[511] = 37;
    vm.page_mut(Probe, VA).unwrap().fill(u64::MAX);
    let frame = vm.physical(Probe, VA);
    vm.unmap(Probe, VA).unwrap();
    vm.map_zeroed(Heartbeat, VA + PAGE, ReadWrite).unwrap();
    assert_eq!(vm.physical(Heartbeat, VA + PAGE), frame);
    assert_eq!(vm.page(Heartbeat, VA + PAGE), Some(&[0; 512]));
    assert_eq!(vm.page_mut(Probe, VA), Err(Unmapped));
    vm.destroy(Probe);
    assert_eq!(vm.available(), 5);
    assert_eq!(vm.page(Heartbeat, VA).unwrap()[511], 37);
    vm.destroy(Heartbeat);
    assert_eq!(vm.available(), 11);
}

#[test]
fn final_roots_drop_boot_aliases_and_seal_both_text_pages() {
    let mut ram = Box::new([[0; 512]; 10]);
    let region = Region::select(&[usable(10)], &[]).unwrap();
    let mut vm = region.attach(&mut ram);
    for space in [Probe, Heartbeat] {
        vm.map_zeroed(space, VA, ReadWrite).unwrap();
        vm.prepare_root(space, &[u64::MAX; 256]).unwrap();
    }
    assert_eq!(
        vm.finish_users(0x300000).unwrap().roots(),
        [BASE, BASE + 5 * PAGE, 0, 0]
    );
    for root in [0, 5] {
        assert_eq!(ram[root][256..511], [0; 255]);
        assert_eq!(ram[root][511], 0x300003);
        assert_eq!(ram[root + 3][0], BASE + (root as u64 + 4) * PAGE + 5);
    }
}

#[test]
fn reject_bad_kernel_subtrees_and_missing_text() {
    let mut ram = Box::new([[0; 512]; 10]);
    for address in [0, 1, BASE, BASE + 9 * PAGE] {
        let vm = Region::select(&[usable(10)], &[]).unwrap().attach(&mut ram);
        assert_eq!(vm.finish_users(address), Err(InvalidAddress));
    }
    for va in [VA, VA + PAGE] {
        let mut vm = Region::select(&[usable(10)], &[]).unwrap().attach(&mut ram);
        vm.map_zeroed(Probe, va, ReadWrite).unwrap();
        assert_eq!(vm.finish_users(0x300000), Err(Unmapped));
    }
}

#[test]
fn downgrade_requires_a_written_private_nx_page() {
    use krs_kernel::memory::paging::downgrade;
    let mut ram = Box::new([[0; 512]; 10]);
    let mut vm = Region::select(&[usable(10)], &[]).unwrap().attach(&mut ram);
    assert_eq!(vm.probe_table(), Err(Unmapped));
    vm.map_zeroed(Probe, 0x800000, ReadWrite).unwrap();
    assert_eq!(vm.probe_table(), Ok(BASE + 3 * PAGE));
    let dirty = (1u64 << 63) | 0x104067;
    assert_eq!(downgrade(dirty), Some(dirty - 2));
    for bit in [0, 1, 2, 5, 6, 63] {
        assert_eq!(downgrade(dirty ^ (1 << bit)), None);
    }
}

#[test]
fn echo_has_a_third_private_root() {
    use krs_kernel::memory::frames::Space::Echo;
    let mut ram = Box::new([[0; 512]; 15]);
    let mut vm = Region::select(&[usable(15)], &[]).unwrap().attach(&mut ram);
    for owner in [Probe, Heartbeat, Echo] {
        vm.map_zeroed(owner, VA, ReadWrite).unwrap();
    }
    assert_eq!(
        vm.finish_users(0x300000).unwrap().roots(),
        [BASE, BASE + 5 * PAGE, BASE + 10 * PAGE, 0]
    );
    assert_eq!(ram[13][0], BASE + 14 * PAGE + 5);
}
