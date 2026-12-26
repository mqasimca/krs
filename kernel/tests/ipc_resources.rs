#[path = "support/ipc.rs"]
mod support;
use krs_kernel::ipc::{Client::*, Endpoint, Error::*, Message, Usage};
const CROSS: u64 = 0x7fff0fe0;
const PAGE: u64 = 0x7fff1000;

#[test]
fn reusing_endpoint_and_both_client_slots_requires_drained_completions() {
    let mut ep = Endpoint::new();
    let msg = Message::new(&[]).unwrap();
    assert_eq!(ep.relaunch(), Err(Busy));
    ep.wait(1, PAGE, 9, 0).unwrap();
    ep.call(First, 1, msg, PAGE, 8, 0).unwrap();
    ep.call(Second, 1, msg, PAGE, 8, 0).unwrap();
    ep.die(1);
    assert_eq!(ep.relaunch(), Err(Busy));
    for c in [First, Second] {
        assert_eq!(ep.take_failure(c), Some(PeerDied));
    }
    assert_eq!(ep.relaunch(), Err(Busy));
    let stale = ep.take_wake().unwrap().unwrap();
    let fresh = ep.relaunch().unwrap();
    assert_ne!(fresh, 1);
    assert_ne!(fresh, stale.right);
    assert_eq!(ep.receive(1, 9, 1), Err(StaleHandle));
    for c in [First, Second] {
        assert_eq!(ep.close(c, 1), Err(StaleHandle));
        assert_eq!(ep.call(c, 1, msg, PAGE, 10, 1), Err(StaleHandle));
        ep.call(c, fresh, msg, CROSS, 10, 1).unwrap();
        let (_, r) = ep.receive(fresh, 9, 1).unwrap();
        ep.expire(8);
        assert_eq!(ep.reply(stale.right, 0, 8), Err(StaleHandle));
        assert_eq!(ep.reply(r, 0, 8), Ok((c, CROSS)));
        ep.close(c, fresh).unwrap();
    }
}

#[test]
fn physical_pins_follow_wait_wake_delivery_and_exit() {
    let (map, [first, second, echo], scratch) = support::mappings(true);
    let msg = Message::new(&[]).unwrap();
    let mut ep = Endpoint::new();
    ep.wait(1, CROSS, 10, 0).unwrap();
    let waiting = ep.usage(&map).unwrap();
    assert_eq!(waiting.pinned(), echo);
    assert_eq!(waiting.timers, 1);
    ep.call(First, 1, msg, CROSS, 9, 0).unwrap();
    ep.call(Second, 1, msg, CROSS, 8, 0).unwrap();
    let full = ep.usage(&map).unwrap();
    assert_eq!(full.pinned(), [second, first, echo].concat());
    assert_eq!(
        (full.queued, full.replies, full.timers, full.completions),
        (1, 1, 2, 1)
    );
    assert_eq!(ep.call(First, 1, msg, PAGE, 9, 0), Err(Busy));
    assert_eq!(ep.usage(&map), Some(full));
    let right = ep.take_wake().unwrap().unwrap().right;
    let held = ep.usage(&map).unwrap();
    assert_eq!(held.pinned(), [second, first].concat());
    assert_eq!(ep.receive(1, 10, 0), Err(NoSpace));
    assert_eq!(ep.reply(right, 1, 1), Err(Denied));
    assert_eq!(ep.usage(&map), Some(held));
    ep.exit(Second);
    assert_eq!(ep.usage(&map).unwrap().pinned(), first);
    ep.exit(First);
    assert_eq!(ep.usage(&map), Some(Usage::default()));
    ep.die(1);
    let grant = ep.relaunch().unwrap();
    ep.call(First, grant, msg, 0x3fffc0, 9, 2).unwrap();
    assert_eq!(ep.usage(&map).unwrap().pinned(), [scratch]);
    ep.expire(9);
    let expired = ep.usage(&map).unwrap();
    assert!(expired.pinned().is_empty());
    assert_eq!(expired.completions, 1);
    assert_eq!(ep.take_failure(First), Some(TimedOut));
    assert_eq!(ep.usage(&map), Some(Usage::default()));
}

#[test]
fn absent_client_mapping_fails_closed() {
    let (map, _, _) = support::mappings(false);
    let mut ep = Endpoint::new();
    ep.call(Second, 1, Message::new(&[]).unwrap(), PAGE, 10, 0)
        .unwrap();
    assert_eq!(ep.usage(&map), None);
}

#[test]
fn pending_client_failure_alone_blocks_relaunch() {
    let mut ep = Endpoint::new();
    ep.call(First, 1, Message::new(&[]).unwrap(), PAGE, 10, 0)
        .unwrap();
    ep.die(1);
    assert_eq!(ep.relaunch(), Err(Busy));
    assert_eq!(ep.take_failure(First), Some(PeerDied));
    assert!(ep.relaunch().is_ok());
}

#[test]
fn old_right_cannot_commit_to_frames_reassigned_to_another_client() {
    use krs_kernel::{
        ipc::FrameMap,
        memory::{
            frames::Space::{Probe, Probe2},
            paging::Access::ReadWrite,
        },
    };
    enum End {
        Reply,
        Timeout,
        Exit,
        Death,
    }
    for end in [End::Reply, End::Timeout, End::Exit, End::Death] {
        let mut ram = Box::new([[0; 512]; 80]);
        let (mut vm, [first, _, _]) = support::arena(&mut ram);
        let mut ep = Endpoint::new();
        let msg = Message::new(&[42]).unwrap();
        let map = FrameMap::capture(&mut vm, true).unwrap();
        ep.call(First, 1, msg, CROSS, 5, 0).unwrap();
        let (_, old) = ep.receive(1, 8, 0).unwrap();
        assert_eq!(ep.usage(&map).unwrap().pinned(), first);
        match end {
            End::Reply => assert_eq!(ep.reply(old, 0, 4), Ok((First, CROSS))),
            End::Timeout => {
                ep.expire(5);
                assert_eq!(ep.take_failure(First), Some(TimedOut));
            }
            End::Exit => ep.exit(First),
            End::Death => {
                ep.die(4);
                assert_eq!(ep.take_failure(First), Some(PeerDied));
            }
        }
        assert_eq!(ep.usage(&map), Some(Usage::default()));
        let pages = [PAGE - 4096, PAGE];
        for owner in [Probe, Probe2] {
            for va in pages {
                vm.page_mut(owner, va).unwrap().fill(0xdead);
                vm.unmap(owner, va).unwrap();
            }
        }
        for owner in [Probe2, Probe] {
            for va in pages {
                vm.map_zeroed(owner, va, ReadWrite).unwrap();
                assert_eq!(vm.page(owner, va).unwrap(), &[0; 512]);
                vm.page_mut(owner, va).unwrap().fill(0xcafe);
            }
        }
        assert_eq!(pages.map(|va| vm.physical(Probe2, va).unwrap()), first);
        let map = FrameMap::capture(&mut vm, true).unwrap();
        let grant = if matches!(end, End::Death) {
            ep.relaunch().unwrap()
        } else {
            1
        };
        ep.call(Second, grant, msg, CROSS, 9, 5).unwrap();
        let (_, new) = ep.receive(grant, 9, 5).unwrap();
        ep.expire(5);
        assert_eq!(ep.reply(old, 0, 5), Err(StaleHandle));
        assert_eq!(ep.usage(&map).unwrap().pinned(), first);
        for va in pages {
            assert_eq!(vm.page(Probe2, va).unwrap(), &[0xcafe; 512]);
        }
        assert_eq!(ep.reply(new, 0, 6), Ok((Second, CROSS)));
        assert_eq!(ep.usage(&map), Some(Usage::default()));
    }
}
