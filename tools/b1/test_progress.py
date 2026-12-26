"""Synthetic traces with independent guest times and both wait outcomes."""
import unittest

from progress import analyze, timing
from verdict import Capture, classify

MS = 1_000_000


def fixture(sleeping=True):
    events = []

    def add(at, label, value=0):
        events.append((at * MS, label, value))

    for name in ("LAUNCH_1", "READY", "PUBLISHED", "PROBE_START", "LOOKUP", "BOUND"):
        add(1, name)
    for i in range(1, 11):
        add(2, "ATTEMPT", i)
        add(2, "DELIVERY", 1)
        add(2, "REPLY_FIRST")
        add(2, "REPORT", i)
    add(332, "BASELINE", 16)
    add(332, "ATTEMPT", 11)
    add(332, "DELIVERY", 1)
    add(332, "ECHO_UD", 1)
    add(332, "REPORT", 11)
    add(332, "LOOKUP")
    add(332, "ECHO_REAPED")
    add(332, "UNAVAILABLE")
    if not sleeping:
        add(382, "LOOKUP")
    for name in ("LAUNCH_2", "READY", "PUBLISHED"):
        add(382, name)
    if sleeping:
        add(383, "LOOKUP")
    add(383, "BOUND")
    add(383, "ATTEMPT", 12)
    add(383, "DELIVERY", 2)
    add(383, "REPLY_FIRST")
    add(383, "REPORT", 12)
    add(713, "ATTEMPT", 90)
    add(713, "STALE_REUSED")
    add(713, "REPORT", 90)
    add(713, "STALE_CLOSE")
    add(713, "BASELINE", 16)
    add(713, "IPC_DRAINED")
    for i in range(72):
        add(i * 10, "TICK", i + 1)
    ticks, lifecycle = [], []
    for seq, (ns, name, value) in enumerate(sorted(events, key=lambda e: e[0]), 1):
        rows = ticks if name == "TICK" else lifecycle
        rows.append(f"{seq:04x} {ns:016x} {value:016x} KRS_{name}\n".encode())
    return b"".join(ticks + lifecycle) + b"KRS_BOOT_OK\n"


class Progress(unittest.TestCase):
    def setUp(self):
        self.capture = Capture(armed=True, running=True, shutdown=["guest-shutdown"], exit=33)

    def test_both_timer_lookup_orders_and_capture_precedence(self):
        for sleeping in [True, False]:
            summary = {}
            result = classify("r1-progress", self.capture, fixture(sleeping), summary)
            self.assertEqual(result, ("guest-shutdown", "passed", None))
            self.assertEqual(summary["progress"], dict(
                before_ticks=33, outage_ticks=5, after_ticks=33, total_ticks=72,
                max_gap_ns=10 * MS, hold_ns=50 * MS, recovery_ns=51 * MS, unavailable=1))
        self.capture.gap = "serial-limit"
        self.assertEqual(classify("r1-progress", self.capture, fixture())[1], "incomplete")
        self.capture.reset = True
        self.assertEqual(classify("r1-progress", self.capture, fixture())[1], "failed")

    def test_corrupt_traces_fail_closed(self):
        data = fixture()
        rows = data.splitlines(keepends=True)
        for bad in [data[:-1], data + rows[0], rows[0] + data, b"".join(rows[1:]),
                    data.replace(b"0002 KRS_DELIVERY", b"0001 KRS_DELIVERY"),
                    data.replace(b"0010 KRS_BASELINE", b"000f KRS_BASELINE", 1),
                    data.replace(b"000b KRS_REPORT", b"000a KRS_REPORT"),
                    data.replace(b"0003 KRS_TICK", b"0002 KRS_TICK"),
                    data.replace(b"KRS_ECHO_UD", b"KRS_UNKNOWN"),
                    data.replace(b"KRS_STALE_CLOSE", b"KRS_IPC_CLOSED"),
                    data.replace(b"KRS_TICK", b"\xff", 1)]:
            self.assertEqual(classify("r1-progress", self.capture, bad)[1], "failed")

    def test_gap_includes_both_edges_and_exact_limit(self):
        ticks = list(range(10 * MS, 721 * MS, 10 * MS))
        args = [0, 0, 330 * MS, 330 * MS, 330 * MS, 380 * MS, 420 * MS, 750 * MS]
        for skip in [(0, 1), (12, 13), ()]:
            sample = [t for i, t in enumerate(ticks) if i not in skip]
            self.assertEqual(timing(sample, *args)["max_gap_ns"], 30 * MS)
            if skip:
                sample[skip[0]] += 1
            else:
                sample[-1] -= 1
            with self.assertRaisesRegex(ValueError, "heartbeat-gap"):
                timing(sample, *args)

    def test_one_nanosecond_boundaries_and_outage_edges(self):
        args = [0, 0, 330 * MS, 330 * MS, 330 * MS, 380 * MS, 830 * MS, 1160 * MS]
        ticks = list(range(0, args[-1], 10 * MS))
        self.assertEqual(timing(ticks, *args)["outage_ticks"], 4)
        for index, offset, rule in [(5, -1, "early-restart"), (6, 1, "late-recovery"),
                                    (2, -1, "short-window"), (7, -1, "short-window")]:
            change = args.copy()
            change[index] += offset
            with self.assertRaisesRegex(ValueError, rule):
                timing(ticks, *change)
        with self.assertRaisesRegex(ValueError, "outage-ticks"):
            timing([t for t in ticks if not args[4] < t < args[5]], *args)
        with self.assertRaisesRegex(ValueError, "window-ticks"):
            timing(ticks[24:], *args)
        with self.assertRaisesRegex(ValueError, "catch-up-burst"):
            timing([0, 1, *ticks[1:]], *args)
