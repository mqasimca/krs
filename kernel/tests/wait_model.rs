//! Replay every order within a fixed one-receive horizon. No endpoint
//! cloning or access to internal queues. The oracle uses a FIFO of IDs.
#[path = "support/ipc.rs"]
mod support;
use Step::*;
use krs_kernel::ipc::{
    Client::{self, *},
    Endpoint,
    Error::{self, *},
    FrameMap, Message, Usage,
};
const DEST: u64 = 0x7fff1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Check,
    Register,
    Switch,
    Send(Client),
    Tick,
    Deadline,
    Reply,
    Death,
}

fn orders(prefix: &mut Vec<Step>, rest: &[Step], visit: &mut impl FnMut(&[Step])) {
    if rest.is_empty() {
        visit(prefix);
        return;
    }
    for &s in rest {
        let prerequisite = match s {
            Register => Some(Check),
            Switch => Some(Register),
            Reply => Some(Switch),
            Deadline => Some(Tick),
            _ => None,
        };
        if prerequisite.is_some_and(|p| rest.contains(&p)) {
            continue;
        }
        prefix.push(s);
        let next: Vec<_> = rest.iter().copied().filter(|&x| x != s).collect();
        orders(prefix, &next, visit);
        prefix.pop();
    }
}

#[test]
fn split_check_loses_the_only_arrival() {
    let mut witnesses = vec![];
    orders(
        &mut vec![],
        &[Check, Register, Switch, Send(First)],
        &mut |steps| {
            let (mut queued, mut saw_empty, mut registered) = (false, false, false);
            for &s in steps {
                match s {
                    Check => saw_empty = !queued,
                    Register => registered = saw_empty,
                    Send(_) => {
                        queued = true;
                        registered = false;
                    }
                    Switch if registered && queued => witnesses.push(steps.to_vec()),
                    _ => {}
                }
            }
        },
    );
    assert_eq!(witnesses, [vec![Check, Send(First), Register, Switch]]);
}

#[derive(Default)]
struct Oracle {
    queued: Option<Client>,
    delivered: Option<Client>,
    blocked: bool,
    wake: Option<Result<Client, Error>>,
    failed: [Option<Error>; 2],
    dead: bool,
    now: u64,
}

impl Oracle {
    fn cancel(&mut self) {
        if self.blocked {
            self.wake = Some(Err(if self.now >= 1 { TimedOut } else { PeerDied }));
            self.blocked = false;
        }
        if self.dead || self.now >= 2 {
            for c in [self.queued.take(), self.delivered.take()]
                .into_iter()
                .flatten()
            {
                self.failed[c as usize] = Some(if self.now >= 2 { TimedOut } else { PeerDied });
            }
        }
    }

    fn send(&mut self, c: Client) -> Result<(), Error> {
        if self.dead {
            return Err(StaleHandle);
        }
        if self.now >= 2 {
            return Err(TimedOut);
        }
        if self.queued.is_some() {
            return Err(Busy);
        }
        if self.blocked {
            self.blocked = false;
            self.delivered = Some(c);
            self.wake = Some(Ok(c));
        } else {
            self.queued = Some(c)
        }
        Ok(())
    }
}

struct Layout {
    map: FrameMap,
    frames: [[u64; 2]; 3],
}

impl Layout {
    fn check(&self, ep: &Endpoint, m: &Oracle, steps: &[Step]) {
        let usage = ep.usage(&self.map).unwrap();
        assert_eq!(usage.queued, m.queued.is_some() as usize, "{steps:?}");
        assert_eq!(usage.replies, m.delivered.is_some() as usize, "{steps:?}");
        assert_eq!(usage.completions, m.wake.is_some() as usize, "{steps:?}");
        let mut pins = vec![];
        for c in [m.queued, m.delivered].into_iter().flatten() {
            pins.push(self.frames[c as usize][1]);
        }
        assert_eq!(usage.timers, pins.len() + m.blocked as usize, "{steps:?}");
        if m.blocked || matches!(m.wake, Some(Ok(_))) {
            pins.push(self.frames[2][1]);
        }
        assert_eq!(usage.pinned(), pins, "{steps:?}");
    }
}

fn previous_launch(ep: &mut Endpoint) -> (u64, u64) {
    ep.wait(1, DEST, 1, 0).unwrap();
    for c in [First, Second] {
        ep.call(c, 1, Message::new(&[42]).unwrap(), DEST, 1, 0)
            .unwrap();
    }
    let stale = ep.take_wake().unwrap().unwrap().right;
    ep.die(0);
    for c in [First, Second] {
        assert_eq!(ep.take_failure(c), Some(PeerDied));
    }
    (ep.relaunch().unwrap(), stale)
}

fn replay(steps: &[Step], layout: &Layout, reuse: bool) {
    let mut ep = Endpoint::new();
    let (grant, stale) = if reuse {
        previous_launch(&mut ep)
    } else {
        (1, 0)
    };
    let mut m = Oracle::default();
    let mut switched = false;
    let mut right = None;
    for &s in steps {
        match s {
            Check => continue, // Advisory only. Registration rechecks atomically.
            Register => {
                let expected = if m.dead {
                    Err(StaleHandle)
                } else if m.now >= 1 {
                    Err(TimedOut)
                } else {
                    m.delivered = m.queued.take();
                    m.blocked = m.delivered.is_none();
                    Ok(m.delivered)
                };
                let got = ep.wait(grant, DEST, 1, m.now);
                assert_eq!(
                    got.map(|d| d.map(|d| {
                        right = Some(d.right);
                        d.message.bytes().to_vec()
                    })),
                    expected.map(|c| c.map(|c| vec![c as u8])),
                    "{steps:?}"
                );
            }
            Switch => switched = true,
            Send(c) => {
                let msg = Message::new(&[c as u8]).unwrap();
                assert_eq!(
                    ep.call(c, grant, msg, DEST, 2, m.now),
                    m.send(c),
                    "{steps:?}"
                );
            }
            Tick | Deadline => {
                m.now += 1;
                m.cancel();
                ep.expire(m.now);
            }
            Death => {
                m.dead = true;
                m.cancel();
                ep.die(m.now);
            }
            Reply => {
                if let Some(r) = right {
                    let expected = m.delivered.take().map(|c| (c, DEST)).ok_or(StaleHandle);
                    assert_eq!(ep.reply(r, 0, m.now), expected, "{steps:?}");
                    assert_eq!(ep.reply(r, 0, m.now), Err(StaleHandle));
                }
            }
        }
        if reuse {
            // A delayed interrupt samples current time. An old right or
            // grant must not consume the new call or its pending wake.
            let before = ep.usage(&layout.map);
            ep.expire(m.now);
            assert_eq!(ep.reply(stale, 0, m.now), Err(StaleHandle));
            assert_eq!(ep.receive(1, 3, m.now), Err(StaleHandle));
            for c in [First, Second] {
                assert_eq!(ep.close(c, 1), Err(StaleHandle));
            }
            assert_eq!(ep.usage(&layout.map), before, "{steps:?}");
        }
        if switched {
            let wake = ep.take_wake().map(|w| {
                w.map(|d| {
                    right = Some(d.right);
                    d.message.bytes().to_vec()
                })
            });
            assert_eq!(
                wake,
                m.wake.take().map(|w| w.map(|c| vec![c as u8])),
                "{steps:?}"
            );
            assert_eq!(ep.take_wake(), None);
        }
        assert_eq!(ep.waiting(), m.blocked, "{steps:?}");
        for c in [First, Second] {
            assert_eq!(ep.take_failure(c), m.failed[c as usize].take(), "{steps:?}");
            assert_eq!(ep.take_failure(c), None);
        }
        layout.check(&ep, &m, steps);
    }
    assert_eq!(ep.usage(&layout.map), Some(Usage::default()));
}

#[test]
fn timer_and_death_on_both_sides_of_registration_and_switch() {
    let (map, frames, _) = support::mappings(true);
    let layout = Layout { map, frames };
    let mut count = 0;
    orders(
        &mut vec![],
        &[
            Check,
            Register,
            Switch,
            Send(First),
            Send(Second),
            Tick,
            Deadline,
            Reply,
            Death,
        ],
        &mut |steps| {
            replay(steps, &layout, false);
            replay(steps, &layout, true);
            count += 1
        },
    );
    assert_eq!(count, 7560);
}

#[test]
fn reused_slots_reject_old_replies_and_repeated_timer() {
    for c in [First, Second] {
        let mut ep = Endpoint::new();
        let msg = Message::new(&[]).unwrap();
        ep.wait(1, DEST, 3, 0).unwrap();
        ep.call(c, 1, msg, DEST, 1, 0).unwrap();
        let old = ep.take_wake().unwrap().unwrap();
        ep.expire(1);
        assert_eq!(ep.take_failure(c), Some(TimedOut));
        ep.wait(1, DEST, 3, 1).unwrap();
        ep.call(c, 1, msg, DEST + 64, 3, 1).unwrap();
        let new = ep.take_wake().unwrap().unwrap();
        ep.expire(1);
        assert_eq!(ep.take_wake(), None);
        assert_eq!(ep.take_failure(c), None);
        assert_eq!(ep.reply(old.right, 0, 2), Err(StaleHandle));
        assert_eq!(ep.reply(new.right, 0, 2), Ok((c, DEST + 64)));
    }
}
