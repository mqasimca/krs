use krs_kernel::memory::frames::Space::{Heartbeat, Probe};
use krs_kernel::process::entry::{Event, Trap, event};

#[test]
fn only_user_protection_faults_count() {
    let fault = Trap {
        cs: 0x23,
        ss: 0x1b,
        rip: 0x400080,
        rsp: 0x80000000,
        flags: 0x202,
        vector: 14,
        error: 5,
    };
    assert_eq!(
        event(Probe, fault, 0xffff_ffff_8000_0000, 0),
        Event::KernelRead
    );
    assert_eq!(
        event(Heartbeat, fault, 0xffff_ffff_8000_0000, 0),
        Event::Fatal
    );
    assert_eq!(
        event(Probe, Trap { cs: 8, ..fault }, 0xffff_ffff_8000_0000, 0),
        Event::Fatal
    );
}

#[test]
fn reject_privileged_flags_bad_selectors_and_out_of_range_return() {
    let t = Trap::initial(0x400080);
    assert!(t.resumable());
    assert!(
        Trap {
            flags: 0xad7,
            rsp: 0x7fff0000,
            rip: 0x400fff,
            ..t
        }
        .resumable()
    );
    for bad in [
        Trap { cs: 8, ..t },
        Trap { ss: 0x10, ..t },
        Trap { flags: 0x3202, ..t },
        Trap {
            flags: 0x10202,
            ..t
        },
        Trap { flags: 2, ..t },
        Trap { rip: 0x401000, ..t },
        Trap {
            rsp: 0x7ffeffff,
            ..t
        },
        Trap {
            rsp: 0x80000001,
            ..t
        },
    ] {
        assert!(!bad.resumable());
    }
}

#[test]
fn bind_each_event_to_vector_owner_and_error() {
    let t = Trap::initial(0x400080);
    let pf = Trap {
        vector: 14,
        flags: 0x10202,
        error: 4,
        ..t
    };
    assert_eq!(event(Probe, pf, 0x600000, 0), Event::ForeignRead);
    assert_eq!(event(Probe, pf, 0x400000, 0), Event::Fatal);
    assert_eq!(
        event(Probe, Trap { error: 7, ..pf }, 0x400000, 0),
        Event::ReadOnlyWrite
    );
    let gate = Trap { vector: 128, ..t };
    assert_eq!(event(Heartbeat, gate, 0, 3), Event::Tick);
    assert_eq!(event(Probe, gate, 0, 3), Event::Denied);
    assert_eq!(event(Heartbeat, gate, 0, 1), Event::Fatal);
    assert_eq!(event(Probe, Trap { vector: 32, ..t }, 0, 0), Event::Timer);
}

#[test]
fn require_continuity_and_never_reschedule_faulted_probe() {
    use krs_kernel::process::entry::Phase::*;
    assert_eq!(Start.advance(Event::Tick, 1), Some(Running));
    assert_eq!(Running.advance(Event::Denied, 0), Some(Denied));
    for fault in [Event::KernelRead, Event::ForeignRead, Event::ReadOnlyWrite] {
        assert_eq!(Running.advance(fault, 0), None);
        assert_eq!(Denied.advance(fault, 0), Some(Resumed));
        assert_eq!(Resumed.advance(fault, 0), None);
    }
    assert_eq!(Running.advance(Event::Timer, 0), None);
    assert_eq!(Running.advance(Event::Timer, 1), Some(Resumed));
    assert_eq!(Resumed.advance(Event::Tick, 1), None);
    assert_eq!(Resumed.advance(Event::Tick, 2), Some(Complete));
    assert_eq!(Complete.advance(Event::Tick, 1), None);
}

#[test]
fn timer_can_capture_rf_but_a_return_cannot_restore_it() {
    let interrupted = Trap {
        vector: 32,
        flags: 0x10202,
        ..Trap::initial(0x400078)
    };
    assert!(!interrupted.resumable());
    assert_eq!(event(Probe, interrupted, 0, 0), Event::Timer);
    assert_eq!(
        event(
            Heartbeat,
            Trap {
                vector: 128,
                ..interrupted
            },
            0,
            3
        ),
        Event::Fatal
    );
}
