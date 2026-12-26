use krs_kernel::{
    memory::{
        frames::{
            Region,
            Space::{Heartbeat, Probe},
        },
        map::{Entry, Kind},
        paging::{Access::ReadWrite, Error},
    },
    process::{
        clock::Clock,
        entry::{Event, Phase, Trap, event},
    },
};

#[test]
fn clock_converts_q35_ticks_and_fails_closed() {
    let mut clock = Clock::default();
    assert_eq!(clock.sample(0), Some(0));
    assert_eq!(clock.sample(123), Some(1230));
    assert_eq!(clock.sample(123), Some(1230));
    assert_eq!(clock.sample(122), None);
    assert_eq!(clock.sample(u64::MAX), None);
    assert_eq!(clock.sample(124), Some(1240));
    assert_eq!(clock.sample(u64::MAX / 10), Some(u64::MAX - 5));
    for owner in [Heartbeat, Probe] {
        let gate = Trap {
            vector: 128,
            ..Trap::initial(0x400200)
        };
        assert_eq!(event(owner, gate, 0, 0), Event::Clock);
    }
    assert_eq!(
        Phase::Running.advance(Event::Clock, 0),
        Some(Phase::Running)
    );
}

#[test]
fn user_guard_stack_stops_probe_without_excusing_kernel_failures() {
    let gate = Trap {
        vector: 128,
        rsp: 0x7ffef000,
        ..Trap::initial(0x400200)
    };
    assert_eq!(event(Probe, gate, 0, 0), Event::InvalidReturn);
    assert_eq!(
        Phase::Denied.advance(Event::InvalidReturn, 0),
        Some(Phase::Resumed)
    );
    assert_eq!(event(Heartbeat, gate, 0, 0), Event::Fatal);
    for bad in [
        Trap { cs: 8, ..gate },
        Trap {
            flags: 0x3202,
            ..gate
        },
        Trap { vector: 14, ..gate },
        Trap { error: 1, ..gate },
        Trap { rip: 0, ..gate },
    ] {
        assert_eq!(event(Probe, bad, 0, 0), Event::Fatal);
    }
    assert_eq!(
        event(
            Probe,
            Trap {
                rsp: 0x7fff0000,
                ..gate
            },
            0,
            0
        ),
        Event::Clock
    );
}

fn pool() -> Region<10> {
    Region::select(
        &[Entry {
            base: 0x100000,
            length: 40960,
            kind: Kind::Usable,
        }],
        &[],
    )
    .unwrap()
}

#[test]
fn failed_staging_returns_every_frame_and_preserves_existing_owners() {
    let mut ram = Box::new([[0; 512]; 10]);
    let mut vm = pool().attach(&mut ram);
    for (attempt, expected) in [
        (0, Err(Error::Exhausted)),
        (1, Ok(())),
        (2, Err(Error::AlreadyMapped)),
    ] {
        let result = vm.stage_users(|vm| {
            vm.map_zeroed(Heartbeat, 0x400000, ReadWrite)?;
            if attempt == 0 {
                vm.map_zeroed(Probe, 0x400000, ReadWrite)?;
                vm.map_zeroed(Heartbeat, 0x401000, ReadWrite)?;
            }
            Ok(())
        });
        assert_eq!(result, expected);
        assert_eq!(vm.available(), if attempt == 0 { 10 } else { 5 });
        assert_eq!(vm.physical(Probe, 0x400000), None);
    }
}

#[test]
fn retire_only_after_switch_and_release_only_after_scrubbing() {
    let mut ram = Box::new([[0; 512]; 10]);
    for fail in [true, false] {
        let mut vm = pool().attach(&mut ram);
        for owner in [Probe, Heartbeat] {
            vm.map_zeroed(owner, 0x400000, ReadWrite).unwrap();
            vm.page_mut(owner, 0x400000).unwrap().fill(0xdead);
        }
        let mut live = vm.finish_users(0x300000).unwrap();
        assert_eq!(live.available(), 0);
        let mut seen = Vec::new();
        for active in [0x100000, 0, 0x105000, 0x105000] {
            let before = seen.len();
            let count = live.reap_probe(active, |address| {
                seen.push(address);
                ram[((address - 0x100000) / 4096) as usize].fill(0);
                !fail || seen.len() < 3
            });
            if active != 0x105000 || before != 0 {
                assert_eq!(count, None);
                assert_eq!(seen.len(), before);
            } else {
                assert_eq!(count, if fail { None } else { Some(5) });
            }
        }
        let expected = [0x100000, 0x101000, 0x102000, 0x103000, 0x104000];
        assert_eq!(seen, expected[..if fail { 3 } else { 5 }]);
        assert_eq!(live.roots(), [0, 0x105000, 0, 0]);
        assert_eq!(live.available(), if fail { 0 } else { 5 });
        assert_eq!(ram[9], [0xdead; 512]);
    }
}

#[test]
fn split_counter_retries_rollover_but_stops_on_an_unstable_device() {
    let mut clock = Clock::default();
    for (reads, expected) in [
        (vec![(2, u32::MAX, 3), (3, 7, 3)], Some(128_849_018_950)),
        (vec![(3, 0, 4); 3], None),
    ] {
        let mut reads = reads.into_iter();
        assert_eq!(clock.read(|| reads.next().unwrap()), expected);
        assert!(reads.next().is_none());
    }
}

#[test]
fn two_clients_retire_together_without_releasing_echo_or_heartbeat() {
    use krs_kernel::memory::frames::Space::{Echo, Probe2};
    let mut ram = Box::new([[0; 512]; 20]);
    let mut vm = Region::select(
        &[Entry {
            base: 0x100000,
            length: 20 * 4096,
            kind: Kind::Usable,
        }],
        &[],
    )
    .unwrap()
    .attach(&mut ram);
    for owner in [Probe, Heartbeat, Echo, Probe2] {
        vm.map_zeroed(owner, 0x400000, ReadWrite).unwrap();
    }
    let mut live = vm.finish_users(0x300000).unwrap();
    let [first, hb, service, second] = live.roots();
    for active in [first, service, second] {
        assert_eq!(
            live.reap_probe(active, |_| panic!("premature release")),
            None
        );
    }
    let mut seen = vec![];
    assert_eq!(
        live.reap_probe(hb, |addr| {
            seen.push(addr);
            true
        }),
        Some(10)
    );
    assert_eq!(
        seen,
        (0..5)
            .chain(15..20)
            .map(|i| 0x100000 + i * 4096)
            .collect::<Vec<_>>()
    );
    assert_eq!(live.available(), 10);
    assert_eq!(live.roots(), [0, hb, service, 0]);
}
