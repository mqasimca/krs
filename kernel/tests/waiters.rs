use krs_kernel::{
    ipc::{Client::*, Error::*, *},
    memory::frames::Space::{Echo, Probe2},
};

const DEST: u64 = 0x7fff1000;
fn send(ep: &mut Endpoint, who: Client, now: u64) -> Result<(), Error> {
    ep.call(who, 1, Message::new(&[42]).unwrap(), DEST, 10, now)
}

#[test]
fn arrivals_on_either_side_of_registration_deliver_once() {
    for queued in [false, true] {
        let mut ep = Endpoint::new();
        if queued {
            send(&mut ep, First, 1).unwrap();
        }
        let mut delivery = ep.wait(1, DEST, 9, 2).unwrap();
        if !queued {
            assert_eq!(delivery, None);
            assert!(ep.waiting());
            assert_eq!(ep.wait(1, DEST, 9, 2), Err(Busy));
            send(&mut ep, First, 3).unwrap();
            assert_eq!(ep.wait(1, DEST, 9, 3), Err(Busy));
            delivery = ep.take_wake().unwrap().map(Some).unwrap();
        }
        let d = delivery.unwrap();
        assert_eq!(d.dest, DEST);
        assert_eq!(d.message.bytes(), [42]);
        assert!(!ep.waiting());
        assert_eq!(ep.take_wake(), None);
        assert_eq!(ep.reply(d.right, 0, 4), Ok((First, DEST)));
    }
}

#[test]
fn expiry_is_independent_and_exact_deadline_wins() {
    let mut ep = Endpoint::new();
    assert_eq!(ep.wait(1, 0, 5, 0), Err(BadAddress));
    assert_eq!(ep.wait(1, DEST, 1, 1), Err(TimedOut));
    assert_eq!(ep.wait(2, DEST, 5, 1), Err(StaleHandle));
    assert!(!ep.waiting());
    ep.wait(1, DEST, 5, 2).unwrap();
    ep.expire(4);
    assert_eq!(ep.take_wake(), None);
    send(&mut ep, Second, 5).unwrap();
    assert_eq!(ep.take_wake(), Some(Err(TimedOut)));
    let d = ep.wait(1, DEST, 12, 6).unwrap().unwrap();
    ep.expire(10);
    assert_eq!(ep.reply(d.right, 0, 10), Err(StaleHandle));
    assert_eq!(ep.take_failure(Second), Some(TimedOut));
    assert_eq!(ep.take_failure(Second), None);
    ep.wait(1, DEST, 13, 11).unwrap();
    ep.die(12);
    assert_eq!(ep.take_wake(), Some(Err(PeerDied)));
    assert_eq!(ep.take_wake(), None);
}

#[test]
fn two_local_handles_cannot_select_each_others_frames() {
    assert_eq!(authorize(Probe2, 16), Ok(Operation::Call));
    assert_eq!(authorize(Probe2, 19), Ok(Operation::Close));
    assert_eq!(authorize(Probe2, 17), Err(Denied));
    assert_eq!(destination(Probe2, 0x3ff000), Err(BadAddress));
    assert_eq!(destination(Echo, DEST), Ok(()));
    let mut ep = Endpoint::new();
    let m = Message::new(&[]).unwrap();
    assert_eq!(ep.call(Second, 1, m, 0x3ff000, 8, 1), Err(BadAddress));
    send(&mut ep, First, 1).unwrap();
    assert_eq!(send(&mut ep, Second, 2), Err(Busy));
    let first = ep.wait(1, DEST, 9, 2).unwrap().unwrap();
    send(&mut ep, Second, 3).unwrap();
    assert_eq!(ep.wait(1, DEST, 9, 4), Err(NoSpace));
    assert_eq!(ep.reply(first.right, 0, 5), Ok((First, DEST)));
    let second = ep.wait(1, DEST, 9, 6).unwrap().unwrap();
    assert_eq!(ep.reply(second.right, 0, 7), Ok((Second, DEST)));
}

#[test]
fn echo_guard_and_timer_are_attributed_to_user_mode_only() {
    use krs_kernel::process::entry::{Event, Trap, event};
    let t = Trap {
        vector: 14,
        error: 4,
        ..Trap::initial(0x400100)
    };
    assert_eq!(event(Echo, t, 0x7ffef000, 0), Event::EchoGuard);
    assert_eq!(
        event(Echo, Trap { cs: 8, ..t }, 0x7ffef000, 0),
        Event::Fatal
    );
    assert_eq!(
        event(
            Echo,
            Trap {
                vector: 32,
                error: 0,
                ..t
            },
            0,
            0
        ),
        Event::EchoTimer
    );
}
