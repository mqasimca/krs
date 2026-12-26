use krs_kernel::{
    ipc::Error::*,
    progress::{Schedule, Wake::*},
    restart::Control,
};

#[test]
fn absolute_period_skips_missed_ticks_and_never_bursts() {
    let mut s = Schedule::default();
    assert_eq!(s.tick(7), Some(()));
    assert_eq!(s.due(10_000_006), Idle);
    assert_eq!(s.due(10_000_007), Tick);
    assert_eq!(s.tick(31_000_000), Some(()));
    assert_eq!(s.tick(31_000_001), None);
    assert_eq!(s.due(40_000_006), Idle);
    assert_eq!(s.due(40_000_007), Tick);
    assert_eq!(s.tick(u64::MAX), None);
}

#[test]
fn deadline_can_wake_supervisor_between_ticks_and_before_retry() {
    let mut s = Schedule::new();
    s.tick(0).unwrap();
    assert_eq!(s.hold(1, 50_000_000), Err(InvalidArgument));
    assert_eq!(s.hold(u64::MAX, 0), Err(InvalidArgument));
    s.hold(1, 50_000_001).unwrap();
    s.sleep(51_000_000);
    assert_eq!(s.due(50_000_000), Tick);
    s.tick(50_000_000).unwrap();
    assert_eq!(s.due(50_000_000), Idle);
    assert_eq!(s.due(50_000_001), Launch);
    assert_eq!(s.due(51_000_000), Retry);
    assert_eq!(s.due(51_000_001), Idle);
}

#[test]
fn temporary_refusal_does_not_consume_the_next_lookup() {
    let mut c = Control::new();
    assert_eq!(c.unavailable(), Err(Denied));
    c.lookup().unwrap();
    c.unavailable().unwrap();
    assert!(!c.pending());
    c.lookup().unwrap();
    c.launch(0).unwrap();
    c.ready(1, 1).unwrap();
    c.publish(1).unwrap();
    assert_eq!(c.unavailable(), Err(Denied));
    assert!(c.pending());
    c.bind(1).unwrap();
    assert_eq!(c.generation(), 1);
}
