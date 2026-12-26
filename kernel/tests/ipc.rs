use krs_kernel::{
    ipc::{
        Client::{First, Second},
        Error::*,
        *,
    },
    memory::frames::Space::{Echo, Heartbeat, Probe},
};

#[test]
fn buffer_boundaries_and_owner_rights() {
    assert!(matches!(authorize(Probe, 16), Ok(Operation::Call)));
    assert!(matches!(authorize(Probe, 19), Ok(Operation::Close)));
    assert!(matches!(authorize(Echo, 17), Ok(Operation::Receive)));
    assert!(matches!(authorize(Echo, 18), Ok(Operation::Reply)));
    for (who, id) in [(Probe, 17), (Echo, 16), (Echo, 19), (Heartbeat, 16)] {
        assert_eq!(authorize(who, id), Err(Denied));
    }
    assert_eq!(source(Probe, u64::MAX, 0), Ok(0));
    assert_eq!(source(Probe, 0x400000, 65), Err(InvalidArgument));
    assert_eq!(source(Probe, u64::MAX, 1), Err(BadAddress));
    assert_eq!(source(Probe, 0x400fff, 2), Err(BadAddress));
    assert_eq!(source(Probe, 0x3fffe0, 64), Ok(64));
    assert_eq!(source(Echo, 0x3fffe0, 64), Err(BadAddress));
    assert_eq!(source(Echo, 0x400000, 64), Ok(64));
    assert_eq!(source(Echo, 0x7ffffff0, 17), Err(BadAddress));
    assert_eq!(source(Echo, 0x7fffffff, 1), Ok(1));
    assert_eq!(destination(Probe, 0x3fffe0), Err(BadAddress));
    assert_eq!(destination(Probe, 0x3fffc0), Ok(()));
    assert_eq!(destination(Echo, 0x7fff0fe0), Ok(()));
    assert_eq!(destination(Echo, 0x400000), Err(BadAddress));
    assert_eq!(destination(Probe, u64::MAX), Err(BadAddress));
    assert_eq!(
        buffers(Probe, 0x7fff0000, 1, 0x7fff0000),
        Err(InvalidArgument)
    );
    assert_eq!(buffers(Probe, 0x7fff0040, 1, 0x7fff0000), Ok(1));
    assert_eq!(buffers(Probe, 0x7fff0000, 0, 0x7fff0000), Ok(0));
    assert_eq!(buffers(Probe, 0, 1, 0), Err(BadAddress));
    assert_eq!(buffers(Probe, 0, 0, 0), Err(BadAddress));
}

fn send(ep: &mut Endpoint, c: Client, deadline: u64, now: u64) -> Result<(), Error> {
    ep.call(c, 1, Message::new(&[7; 64])?, 0x7fff0000, deadline, now)
}

#[test]
fn one_slot_snapshot_retry_and_replay() {
    let mut ep = Endpoint::default();
    assert_eq!(
        ep.call(First, 1, Message::new(&[]).unwrap(), 0, 10, 0),
        Err(BadAddress)
    );
    let mut bytes = [1; 64];
    let m = Message::new(&bytes).unwrap();
    bytes.fill(2);
    assert_eq!(Message::new(&[0; 65]), Err(InvalidArgument));
    assert_eq!(ep.call(First, 2, m, 0, 10, 0), Err(StaleHandle));
    assert_eq!(ep.call(First, 1, m, 0, 0, 0), Err(TimedOut));
    assert_eq!(send(&mut ep, First, u64::MAX, 1), Err(InvalidArgument));
    ep.call(First, 1, m, 0x7fff0080, 10, 1).unwrap();
    assert_eq!(send(&mut ep, Second, 20, 1), Err(Busy));
    assert_eq!(ep.receive(2, 9, 2), Err(StaleHandle));
    assert_eq!(ep.receive(1, 2, 2), Err(TimedOut));
    let (req, right) = ep.receive(1, 9, 2).unwrap();
    assert_eq!(req.bytes(), &[1; 64]);
    assert_eq!(send(&mut ep, First, 20, 2), Err(Busy));
    send(&mut ep, Second, 20, 2).unwrap();
    assert_eq!(ep.receive(1, 9, 3), Err(NoSpace));
    assert_eq!(ep.reply(right, 1, 4), Err(Denied));
    assert_eq!(ep.reply(right + 1, 0, 5), Err(StaleHandle));
    assert_eq!(ep.reply(right, 0, 9), Ok((First, 0x7fff0080)));
    assert_eq!(ep.reply(right, 0, 9), Err(StaleHandle));
    let (_, new) = ep.receive(1, 20, 10).unwrap();
    assert_ne!(right, new);
    assert_eq!(ep.reply(right, 0, 11), Err(StaleHandle));
    assert_eq!(ep.reply(new, 0, 11), Ok((Second, 0x7fff0000)));
    assert_eq!(ep.receive(1, 20, 12), Err(Busy));
    assert_eq!(ep.close(First, 0), Err(StaleHandle));
    assert_eq!(ep.close(First, 1), Ok(()));
    assert_eq!(send(&mut ep, First, 20, 12), Err(StaleHandle));
}

#[test]
fn deadlines_and_death_complete_each_client_once() {
    let mut ep = Endpoint::new();
    send(&mut ep, First, 3, 1).unwrap();
    assert_eq!(ep.receive(1, 20, 3), Err(Busy));
    assert_eq!(ep.take_failure(First), Some(TimedOut));
    send(&mut ep, First, 5, 3).unwrap();
    let (_, old) = ep.receive(1, 10, 4).unwrap();
    assert_eq!(ep.reply(old, 0, 5), Err(StaleHandle));
    assert_eq!(ep.take_failure(First), Some(TimedOut));
    send(&mut ep, First, 10, 5).unwrap();
    let (_, new) = ep.receive(1, 20, 6).unwrap();
    assert_eq!(ep.reply(old, 0, 7), Err(StaleHandle));
    send(&mut ep, Second, 15, 7).unwrap();
    ep.die(10);
    assert_eq!(ep.take_failure(First), Some(TimedOut));
    assert_eq!(ep.take_failure(Second), Some(PeerDied));
    assert_eq!(ep.reply(new, 0, 11), Err(StaleHandle));
    assert_eq!(ep.take_failure(Second), None);
    assert_eq!(send(&mut ep, First, 20, 11), Err(StaleHandle));
    assert_eq!(ep.receive(1, 20, 12), Err(StaleHandle));
}

#[test]
fn cancel_queued_and_delivered_without_waking_dead_clients() {
    let mut ep = Endpoint::new();
    send(&mut ep, First, 10, 1).unwrap();
    let (_, right) = ep.receive(1, 20, 2).unwrap();
    send(&mut ep, Second, 10, 2).unwrap();
    ep.exit(Second);
    ep.exit(First);
    ep.die(11);
    assert_eq!(ep.take_failure(First), None);
    assert_eq!(ep.take_failure(Second), None);
    assert_eq!(ep.reply(right, 0, 12), Err(StaleHandle));
}

#[test]
fn expiry_at_commit_and_peer_death_cannot_wake_twice() {
    for deadline in [9, 10] {
        let mut ep = Endpoint::new();
        send(&mut ep, First, deadline, 1).unwrap();
        let (_, right) = ep.receive(1, 20, 2).unwrap();
        send(&mut ep, Second, 15, 2).unwrap();
        if deadline == 10 {
            assert_eq!(ep.reply(right, 0, 9), Ok((First, 0x7fff0000)));
        }
        ep.die(9);
        ep.expire(30);
        assert_eq!(
            ep.take_failure(First),
            if deadline == 9 { Some(TimedOut) } else { None }
        );
        assert_eq!(ep.take_failure(Second), Some(PeerDied));
        assert_eq!(ep.take_failure(First), None);
        assert_eq!(ep.reply(right, 0, 30), Err(StaleHandle));
    }
}

#[test]
fn both_clients_see_one_failure_when_echo_dies_before_their_deadlines() {
    let mut ep = Endpoint::new();
    send(&mut ep, First, 10, 1).unwrap();
    let (_, right) = ep.receive(1, 20, 2).unwrap();
    ep.call(Second, 1, Message::new(&[]).unwrap(), 0x7fff0000, 12, 3)
        .unwrap();
    ep.die(4);
    assert_eq!(ep.reply(right, 0, 5), Err(StaleHandle));
    for client in [First, Second] {
        assert_eq!(ep.take_failure(client), Some(PeerDied));
        assert_eq!(ep.take_failure(client), None);
    }
}
