use krs_kernel::{
    ipc::Error::*,
    process::entry::Trap,
    restart::{Control, Role::*, echo_fault},
};

#[test]
fn only_a_live_ready_generation_can_bind_a_waiting_probe() {
    let mut c = Control::default();
    assert_eq!(c.launch(1), Ok(1));
    assert_eq!(c.launch(2), Err(Busy));
    assert_eq!(c.publish(1), Err(Denied));
    assert_eq!(c.ready(2, 3), Err(StaleHandle));
    assert_eq!(c.ready(1, 100_000_000), Ok(()));
    assert_eq!(c.ready(1, 5), Err(StaleHandle));
    assert_eq!(c.publish(2), Err(StaleHandle));
    c.publish(1).unwrap();
    assert_eq!(c.bind(1), Err(Denied));
    c.lookup().unwrap();
    assert_eq!(c.lookup(), Err(Busy));
    c.bind(1).unwrap();
    assert!(c.bound());
    assert_eq!(c.death(), Ok(1));
    assert!(!c.published());
    assert!(!c.bound());
    c.lookup().unwrap();
    assert_eq!(c.bind(1), Err(Denied));
    assert_eq!(c.reap(2), Err(StaleHandle));
    assert_eq!(c.launch(4), Err(Busy));
    c.reap(1).unwrap();
    assert_eq!(c.launch(100_000_001), Ok(2));
    assert_eq!(c.ready(1, 100_000_002), Err(StaleHandle));
    c.ready(2, 100_000_002).unwrap();
    c.publish(2).unwrap();
    assert_eq!(c.bind(1), Err(StaleHandle));
    assert!(c.published());
    c.bind(2).unwrap();
    assert_eq!(c.death(), Ok(2));
    c.reap(2).unwrap();
    assert_eq!(c.launch(200_000_000), Err(NoSpace));
    assert!(!c.bound());
}

#[test]
fn failed_start_and_deadline_are_terminal() {
    let mut c = Control::new();
    assert_eq!(c.death(), Err(StaleHandle));
    assert_eq!(c.reap(0), Err(Denied));
    assert_eq!(c.launch(u64::MAX), Err(InvalidArgument));
    c.launch(0).unwrap();
    assert_eq!(c.ready(1, 100_000_000), Err(TimedOut));
    assert_eq!(c.launch(100_000_001), Err(NoSpace));
    let mut c = Control::new();
    c.launch(5).unwrap();
    c.death().unwrap();
    c.reap(1).unwrap();
    assert_eq!(c.launch(10), Err(NoSpace));
}

#[test]
fn management_authority_and_fault_site_are_exact() {
    for role in [Supervisor, Probe, Echo, Heartbeat] {
        for op in 32..=37 {
            assert_eq!(
                role.permits(op),
                match op {
                    33 => role == Echo,
                    36 => role == Probe,
                    _ => role == Supervisor,
                }
            );
        }
        assert!(!role.permits(38));
    }
    let t = Trap {
        vector: 6,
        ..Trap::initial(0x400200)
    };
    assert!(echo_fault(Echo, t));
    assert!(!echo_fault(Probe, t));
    for bad in [
        Trap { rip: 0x400201, ..t },
        Trap { vector: 14, ..t },
        Trap { cs: 8, ..t },
        Trap { error: 1, ..t },
    ] {
        assert!(!echo_fault(Echo, bad));
    }
}
