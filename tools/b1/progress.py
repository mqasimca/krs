"""Independent R1-PROGRESS trace replay. Times are guest nanoseconds."""
import re
from itertools import pairwise

MS = 1_000_000
ROW = re.compile(rb"([0-9a-f]{4}) ([0-9a-f]{16}) ([0-9a-f]{16}) KRS_([A-Z0-9_]+)\n")


def require(ok, rule):
    if not ok:
        raise ValueError(rule)


def decode(data):
    lines = data.splitlines(keepends=True)
    require(lines and lines.pop() == b"KRS_BOOT_OK\n", "missing-completion")
    events, ticks = [], []
    records = {}
    last_seq = 0
    for line in lines:
        match = ROW.fullmatch(line)
        require(match, "invalid-row")
        seq, ns, value = (int(x, 16) for x in match.groups()[:3])
        name = match[4].decode("ascii")
        require(seq and seq not in records, "duplicate-sequence")
        records[seq] = ns
        if name == "TICK":
            require(not events and value == len(ticks) + 1 and seq > last_seq, "tick-order")
            ticks.append(ns)
        else:
            require(not events or seq > last_seq, "event-order")
            events.append((name, value, ns))
        last_seq = seq
    require(len(ticks) <= 128 and len(events) <= 256, "overflow")
    require(sorted(records) == list(range(1, len(records) + 1)), "sequence-gap")
    require(all(records[i] <= records[i + 1] for i in range(1, len(records))), "clock")
    return events, ticks


def timing(ticks, start, before, attempt, delivery, fault, launch, recovered, end):
    require(launch - fault >= 50 * MS, "early-restart")
    require(recovered - delivery <= 500 * MS, "late-recovery")
    require(attempt - before >= 330 * MS and end - recovered >= 330 * MS, "short-window")
    inside = [t for t in ticks if start < t < end]

    def count(a, b):
        return sum(a < t < b for t in inside)

    pre, during, post = count(before, attempt), count(fault, launch), count(recovered, end)
    require(pre >= 10 and post >= 10, "window-ticks")
    require(during > 0, "outage-ticks")
    gap = max(b - a for a, b in pairwise([start, *inside, end]))
    require(gap <= 30 * MS, "heartbeat-gap")
    require(all((a - ticks[0]) // (10 * MS) < (b - ticks[0]) // (10 * MS)
                for a, b in pairwise(ticks)), "catch-up-burst")
    return dict(before_ticks=pre, outage_ticks=during, after_ticks=post,
                max_gap_ns=gap, hold_ns=launch - fault, recovery_ns=recovered - delivery)


def analyze(data):
    events, ticks = decode(data)
    pos = 0

    def take(name, value=0):
        nonlocal pos
        require(pos < len(events) and events[pos][:2] == (name, value), f"expected-{name}-{value}")
        pos += 1
        return events[pos - 1][2]

    def next_is(name):
        return pos < len(events) and events[pos][0] == name

    def launch(generation):
        at = take(f"LAUNCH_{generation}")
        require(take("READY") - at < 100 * MS, "late-ready")
        take("PUBLISHED")
        return at

    initial = launch(1)
    require(ticks and ticks[0] <= initial, "initial-tick")
    start = take("PROBE_START")
    take("LOOKUP")
    take("BOUND")
    for request in range(1, 11):
        take("ATTEMPT", request)
        take("DELIVERY", 1)
        take("REPLY_FIRST")
        before = take("REPORT", request)
    take("BASELINE", 16)
    attempt = take("ATTEMPT", 11)
    delivery = take("DELIVERY", 1)
    fault = take("ECHO_UD", 1)
    take("REPORT", 11)
    take("LOOKUP")
    take("ECHO_REAPED")
    retries = 0
    while next_is("UNAVAILABLE"):
        refused = take("UNAVAILABLE")
        require(refused - fault < 50 * MS, "late-refusal")
        retries += 1
        if next_is("LAUNCH_2"):
            break
        require(take("LOOKUP") - refused >= MS, "early-retry")
    require(0 < retries <= 500, "unavailable-count")
    # If the timer won while Probe slept, its next lookup follows publication.
    sleeping = events[pos - 1][0] == "UNAVAILABLE"
    replacement = launch(2)
    if sleeping:
        require(take("LOOKUP") - refused >= MS, "early-retry")
    take("BOUND")
    take("ATTEMPT", 12)
    take("DELIVERY", 2)
    take("REPLY_FIRST")
    recovered = take("REPORT", 12)
    end = take("ATTEMPT", 90)
    take("STALE_REUSED")
    take("REPORT", 90)
    take("STALE_CLOSE")
    take("BASELINE", 16)
    take("IPC_DRAINED")
    require(pos == len(events), "extra-events")
    metrics = timing(ticks, start, before, attempt, delivery, fault, replacement, recovered, end)
    return dict(metrics, unavailable=retries, total_ticks=len(ticks))
