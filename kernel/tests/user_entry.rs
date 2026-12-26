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
    assert_eq!(event(Heartbeat, gate, 0, 1), Event::Unknown);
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
    assert_eq!(Resumed.advance(Event::Tick, 2), None);
    assert_eq!(Resumed.advance(Event::Clock, 0), Some(Reclaimed));
    assert_eq!(Reclaimed.advance(Event::Tick, 2), Some(Complete));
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

#[test]
fn restricted_instructions_require_precise_probe_faults() {
    use krs_kernel::process::entry::Phase;
    for (vector, expected) in [(7, Event::VectorBlocked), (13, Event::PortBlocked)] {
        let t = Trap {
            vector,
            flags: 0x10202,
            ..Trap::initial(0x400200)
        };
        assert_eq!(event(Probe, t, 0, 0), expected);
        assert_eq!(Phase::Denied.advance(expected, 0), Some(Phase::Resumed));
        assert_eq!(Phase::Running.advance(expected, 0), None);
        for bad in [
            Trap { error: 1, ..t },
            Trap { rip: 0x400201, ..t },
            Trap { cs: 8, ..t },
        ] {
            assert_eq!(event(Probe, bad, 0, 0), Event::Fatal);
        }
        assert_eq!(event(Heartbeat, t, 0, 0), Event::Fatal);
    }
}

#[test]
fn unknown_call_returns_error_without_advancing_or_granting_a_tick() {
    use krs_kernel::process::entry::Phase;
    let t = Trap {
        vector: 128,
        ..Trap::initial(0x400200)
    };
    for owner in [Probe, Heartbeat] {
        assert_eq!(event(owner, t, 0, u64::MAX), Event::Unknown);
        assert_eq!(
            event(owner, Trap { error: 1, ..t }, 0, u64::MAX),
            Event::Fatal
        );
    }
    assert_eq!(
        Phase::Denied.advance(Event::Unknown, 5),
        Some(Phase::Denied)
    );
    assert_eq!(Phase::Complete.advance(Event::Unknown, 5), None);
    assert_eq!(Event::Unknown.status(), 1);
    assert_eq!(Event::Denied.status(), 4);
    assert_eq!(Event::Tick.status(), 0);
}

#[test]
fn downgrade_requires_a_protection_write_to_the_scratch_page() {
    use krs_kernel::process::entry::Phase;
    let t = Trap {
        vector: 14,
        error: 7,
        ..Trap::initial(0x400200)
    };
    assert_eq!(event(Probe, t, 0x800000, 0), Event::DowngradedWrite);
    assert_eq!(
        Phase::Denied.advance(Event::DowngradedWrite, 0),
        Some(Phase::Resumed)
    );
    assert_eq!(
        event(Probe, Trap { error: 6, ..t }, 0x800000, 0),
        Event::Fatal
    );
}

#[test]
fn distinguish_user_guard_and_each_timer_owner() {
    use krs_kernel::process::entry::Phase;
    let t = Trap {
        vector: 14,
        error: 4,
        ..Trap::initial(0x400200)
    };
    assert_eq!(event(Probe, t, 0x7ffef000, 0), Event::Guard);
    assert_eq!(event(Heartbeat, t, 0x7ffef000, 0), Event::Fatal);
    assert_eq!(event(Probe, t, 0x7ffef001, 0), Event::Fatal);
    assert_eq!(Phase::Denied.advance(Event::Guard, 0), Some(Phase::Resumed));
    let irq = Trap {
        vector: 32,
        error: 0,
        ..t
    };
    assert_eq!(event(Heartbeat, irq, 0, 0), Event::WitnessTimer);
    assert_eq!(
        Phase::Start.advance(Event::WitnessTimer, 0),
        Some(Phase::Start)
    );
    assert_eq!(Phase::Denied.advance(Event::Timer, 1), Some(Phase::Resumed));
}
