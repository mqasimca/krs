use krs_kernel::{
    ipc::FrameMap,
    memory::{
        frames::{Memory, Page, Region, Space::*},
        map::{Entry, Kind},
        paging::{Access::ReadWrite, Error},
    },
};

// Map alternate pages first so adjacent virtual pages are physically disjoint.
pub fn mappings(two: bool) -> (FrameMap, [[u64; 2]; 3], u64) {
    let mut ram = Box::new([[0; 512]; 80]);
    let (mut vm, physical) = arena(&mut ram);
    let map = FrameMap::capture(&mut vm, two).unwrap();
    let scratch = vm.physical(Probe, 0x3ff000).unwrap();
    vm.make_read_only(Echo, 0x7ffff000).unwrap();
    assert!(matches!(
        FrameMap::capture(&mut vm, two),
        Err(Error::ReadOnlyPage)
    ));
    (map, physical, scratch)
}

pub fn arena(ram: &mut [Page; 80]) -> (Memory<'_, 80>, [[u64; 2]; 3]) {
    let mut vm = Region::select(
        &[Entry {
            base: 0x100000,
            length: 80 * 4096,
            kind: Kind::Usable,
        }],
        &[],
    )
    .unwrap()
    .attach(ram);
    assert!(matches!(
        FrameMap::capture(&mut vm, true),
        Err(Error::Unmapped)
    ));
    vm.map_zeroed(Probe, 0x3ff000, ReadWrite).unwrap();
    let mut physical = [[0; 2]; 3];
    for (space, pages) in [Probe, Probe2, Echo].into_iter().zip(&mut physical) {
        for i in (0..16).step_by(2).chain((1..16).step_by(2)) {
            vm.map_zeroed(space, 0x7fff0000 + i * 4096, ReadWrite)
                .unwrap();
        }
        *pages = [0x7fff0000, 0x7fff1000].map(|va| vm.physical(space, va).unwrap());
        assert_ne!(pages[0] + 4096, pages[1]);
    }
    (vm, physical)
}
