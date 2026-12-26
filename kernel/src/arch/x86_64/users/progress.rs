//! Fixed schedule for the extended outage. The only idle context is
//! Heartbeat's Ring 3 pause loop. APIC one-shots run only in that context.
#[path = "progress/trace.rs"]
pub(super) mod trace;
use super::{
    dispatch::{Frame, apic, frame},
    ipc::{self, now, result},
    resources,
    restart::SUPERVISOR,
};
use krs_kernel::{
    ipc::Usage,
    memory::frames::Space::{self, Echo, Heartbeat, Probe},
    process::entry::Event,
    progress::{Schedule, Wake},
    restart::Control,
};
use trace::{exit, record};

pub(super) struct Timers {
    schedule: Schedule,
    pub fault: u64,
}
impl Timers {
    pub const fn new() -> Self {
        Self {
            schedule: Schedule::new(),
            fault: 0,
        }
    }

    /// # Safety
    /// The active root and frame were authenticated. IF clear, no other
    /// CPU or handler can observe blocked frames or the deadline queue.
    pub unsafe fn handle(
        &mut self,
        control: &mut Control,
        owner: Space,
        saved: &mut Frame,
        event: Event,
        ticks: &mut u64,
    ) -> Option<Space> {
        let ns = now();
        let op = saved.regs[0];
        let arg = saved.regs[5];
        match (owner, event, op) {
            (Heartbeat, Event::Tick, _) => {
                *ticks += 1;
                if saved.regs[11] != *ticks || self.schedule.tick(ns).is_none() {
                    exit(0x12)
                }
                record(b"KRS_TICK\n", *ticks, ns);
                result(saved, 0, 0, 0);
                saved.regs[14] = 0;
                if *ticks == 1 {
                    return Some(SUPERVISOR);
                }
                return Some(idle());
            }
            (Heartbeat, Event::WitnessTimer, _) => {
                apic(0xb0, 0);
                saved.trap.flags &= !(1 << 16);
                return Some(match self.schedule.due(ns) {
                    Wake::Tick => {
                        saved.regs[14] = 1;
                        Heartbeat
                    }
                    Wake::Idle => idle(),
                    Wake::Retry => Probe,
                    Wake::Launch => {
                        // SAFETY: The supervisor remains blocked in wait.
                        unsafe {
                            result(&mut *frame(SUPERVISOR), 0, 0, 0);
                        }
                        SUPERVISOR
                    }
                });
            }
            (Probe, Event::Clock, _) => {
                result(saved, 0, ns, 0);
                return Some(Probe);
            }
            (Probe, Event::Unknown, 1) => {
                result(saved, 0, 0, 0);
                if arg <= ns {
                    return Some(Probe);
                }
                self.schedule.sleep(arg);
                return Some(idle());
            }
            (SUPERVISOR, Event::Unknown, 38) => {
                self.schedule
                    .hold(self.fault, arg)
                    .unwrap_or_else(|_| exit(0x12));
                if self.schedule.release(ns) {
                    result(saved, 0, 0, 0);
                    return Some(SUPERVISOR);
                }
                control.unavailable().unwrap_or_else(|_| exit(0x12));
                record(b"KRS_UNAVAILABLE\n", 0, ns);
                // SAFETY: Consuming the pending lookup identifies a blocked Probe.
                unsafe { result(&mut *frame(Probe), 0, 0, 0) }
                result(saved, 0, 1, 0);
                return Some(Probe);
            }
            (SUPERVISOR, Event::Unknown, 39) if control.published() => {
                result(saved, 0, 0, 0);
                return Some(if control.pending() {
                    SUPERVISOR
                } else {
                    idle()
                });
            }
            (Probe, Event::Unknown, 16) => {
                if saved.regs[8] == 11 {
                    snapshot(control, saved.regs[13])
                }
                record(b"KRS_ATTEMPT\n", saved.regs[8], now());
            }
            (Probe, Event::Unknown, 4) => {
                if saved.regs[3] != 0
                    || !matches!(
                        (saved.regs[8], arg, saved.regs[4]),
                        (1..=10 | 12, 0, 1) | (11, 8, 0) | (90, 5, 0)
                    )
                {
                    exit(0x12)
                }
                record(b"KRS_REPORT\n", saved.regs[8], ns);
                result(saved, 0, 0, 0);
                return Some(Probe);
            }
            (Probe, Event::Unknown, 2) if arg == 0 => {
                snapshot(control, saved.regs[13]);
                // SAFETY: No more tasks will run. Check accounting before
                // the single final client teardown, then drain the trace.
                unsafe { ipc::retire() }
                trace::finish()
            }
            _ => {}
        }
        None
    }
}

fn idle() -> Space {
    apic(0xf0, 0x1ff);
    apic(0x3e0, 3);
    apic(0x320, 32);
    apic(0x380, 50_000);
    Heartbeat
}

fn snapshot(control: &Control, grant: u64) {
    let live = &raw const resources::LIVE;
    let ep = &raw const ipc::ENDPOINT;
    // SAFETY: Called only between IPC transactions on a masked Probe gate.
    let count = unsafe {
        if !control.bound()
            || control.pending()
            || !(*ep).granted(krs_kernel::ipc::Client::First, grant)
            || ipc::audit() != Usage::default()
        {
            exit(0x12)
        }
        (*live).as_ref().unwrap_or_else(|| exit(0x12)).available()
    };
    record(b"KRS_BASELINE\n", count as u64, now());
}

pub(super) fn completion(owner: Space, op: u64, saved: &Frame, generation: u64) {
    match (owner, op, saved.regs[0]) {
        (Echo, 17, 0) => record(b"KRS_DELIVERY\n", generation, now()),
        (Probe, 19, 5) => trace::emit(b"KRS_STALE_CLOSE\n"),
        _ => {}
    }
}
