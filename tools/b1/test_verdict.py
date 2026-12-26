import unittest
from verdict import classify, Capture


class Boot(unittest.TestCase):
    def test_restart_requires_death_reap_progress_and_a_new_binding(self):
        data = Capture(armed=True, running=True, shutdown=["guest-shutdown"], exit=33)
        sequence = ("HEARTBEAT_1 LAUNCH_1 READY PUBLISHED LOOKUP BOUND ECHO_UD STALE_DEAD "
                    "LOOKUP ECHO_REAPED HEARTBEAT_2 LAUNCH_2 READY PUBLISHED BOUND STALE_REUSED "
                    "REPLY_FIRST IPC_CLOSED IPC_DRAINED PROBE_GUARD_PF HEARTBEAT_3 BOOT_OK")
        lines = [f"KRS_{name}\n".encode() for name in sequence.split()]
        self.assertEqual(classify("r1-restart", data, b"".join(lines))[1], "passed")
        for i in range(len(lines)):
            for replacement in ([], [lines[i]] * 2):
                bad = b"".join(lines[:i] + replacement + lines[i + 1:])
                self.assertEqual(classify("r1-restart", data, bad)[1], "failed")
        lines[9], lines[11] = lines[11], lines[9]
        self.assertEqual(classify("r1-restart", data, b"".join(lines))[1], "failed")

    def test_rollback_needs_failed_staging_then_a_complete_launch(self):
        data = Capture(armed=True, running=True, shutdown=["guest-shutdown"], exit=33)
        serial = (b"KRS_HEARTBEAT_1\nKRS_PROBE_KERNEL_READ_PF\n"
                  b"KRS_PROBE_RECLAIMED\nKRS_HEARTBEAT_2\nKRS_BOOT_OK\n")
        prefix = b"KRS_STAGE_ROLLBACK\n"
        for bad in (serial, prefix, prefix + prefix + serial):
            self.assertEqual(classify("u1-rollback", data, bad)[1], "failed")
        self.assertEqual(classify("u1-rollback", data, prefix + serial)[1], "passed")

    def test_lifecycle_requires_reclamation_and_ordered_witness(self):
        data = Capture(armed=True, running=True, shutdown=["guest-shutdown"], exit=33)
        for variant, middle in [("u1-clock", b"CLOCK\nKRS_PROBE_CLOCK\nKRS_PROBE_KERNEL_READ_PF"),
                                ("u1-return", b"INVALID_RETURN")]:
            serial = (b"KRS_HEARTBEAT_1\nKRS_PROBE_" + middle +
                      b"\nKRS_PROBE_RECLAIMED\nKRS_HEARTBEAT_2\nKRS_BOOT_OK\n")
            self.assertEqual(classify(variant, data, serial)[1], "passed")
            for marker in (b"KRS_PROBE_RECLAIMED\n", middle):
                self.assertEqual(classify(variant, data, serial.replace(marker, b"", 1))[1], "failed")

    def test_new_user_cases_require_their_own_evidence(self):
        data = Capture(armed=True, running=True, shutdown=["guest-shutdown"], exit=33)
        for variant, middle in [("u1-vector", b"VECTOR_NM"), ("u1-port", b"PORT_GP"),
                                ("u1-unknown", b"UNKNOWN_OP\nKRS_PROBE_KERNEL_READ_PF"),
                                ("u1-downgrade", b"DOWNGRADE_PF")]:
            serial = b"KRS_HEARTBEAT_1\nKRS_PROBE_" + middle + b"\nKRS_PROBE_RECLAIMED\nKRS_HEARTBEAT_2\nKRS_BOOT_OK\n"
            self.assertEqual(classify(variant, data, serial)[1], "passed")
            self.assertEqual(classify(variant, data, serial.replace(middle, b"KERNEL_READ_PF"))[1], "failed")

    def test_normal_and_conflicts(self):
        data = Capture(armed=True, running=True, shutdown=["guest-shutdown"], exit=33)
        ok = b"KRS_BOOT_OK\n"
        for serial, expected in [(ok, "passed"), (ok * 2, "failed"), (b"", "failed"),
                                 (ok[:-1], "failed"), (ok + b"KRS_PANIC\n", "failed")]:
            self.assertEqual(classify("normal", data, serial)[1], expected)
        data.gap = "lost-serial"
        self.assertEqual(classify("normal", data, ok)[1], "incomplete")
        data.exit = 37
        self.assertEqual(classify("normal", data, ok)[1], "failed")

    def test_setup_and_deadline(self):
        for stage in ["greeting", "capabilities", "status", "cont"]:
            data = Capture(deadline=True, gap=stage)
            self.assertEqual(classify("normal", data, b"")[1], "incomplete")
        data = Capture(armed=True, running=True, deadline=True)
        self.assertEqual(classify("normal", data, b"")[1], "failed")
        self.assertEqual(classify("hang", data, b"")[1], "failed")
        self.assertEqual(classify("hang", data, b"KRS_INJECT_HANG\n")[1], "passed")
        data.gap = "monitor-lost"
        self.assertEqual(classify("hang", data, b"KRS_INJECT_HANG\n")[1], "incomplete")

    def test_reset_before_reply_or_after_success(self):
        data = Capture(armed=True, reset=True, gap="cont")
        self.assertEqual(classify("normal", data, b"")[:2], ("guest-reset", "failed"))
        self.assertEqual(classify("reset", data, b"KRS_INJECT_RESET\n")[1], "failed")
        data = Capture(armed=True, running=True, shutdown=["guest-reset"], exit=0)
        serial = b"KRS_BOOT_OK\nKRS_INJECT_RESET\n"
        self.assertEqual(classify("normal", data, serial)[1], "failed")
        self.assertEqual(classify("reset-after-marker", data, serial)[1], "passed")
        self.assertEqual(classify("reset", data, b"")[1], "failed")

    def test_panic_requires_matching_exit(self):
        data = Capture(armed=True, running=True, shutdown=["guest-shutdown"], exit=35)
        serial = b"KRS_INJECT_PANIC\nKRS_PANIC\n"
        self.assertEqual(classify("panic", data, b"KRS_PANIC\n")[1], "failed")
        self.assertEqual(classify("panic", data, serial)[1], "passed")
        data.exit = 33
        self.assertEqual(classify("panic", data, serial)[1], "failed")

    def test_memory_probe_requires_its_own_evidence(self):
        data = Capture(armed=True, running=True, shutdown=["guest-shutdown"], exit=33)
        ok = b"KRS_BOOT_OK\n"
        probe = b"KRS_U1_ROOTS_OK\nKRS_U1_REUSE_OK\nKRS_U1_REMAP_OK\n" + ok
        self.assertEqual(classify("u1-memory", data, ok)[1], "failed")
        self.assertEqual(classify("normal", data, probe)[1], "failed")
        self.assertEqual(classify("u1-memory", data, probe)[1], "passed")

    def test_ring3_requires_same_witness_before_and_after_the_right_fault(self):
        data = Capture(armed=True, running=True, shutdown=["guest-shutdown"], exit=33)
        before = b"KRS_HEARTBEAT_1\n"
        fault = b"KRS_PROBE_KERNEL_READ_PF\n"
        after = b"KRS_PROBE_RECLAIMED\nKRS_HEARTBEAT_2\nKRS_BOOT_OK\n"
        for bad in (fault + after, before + after, before + fault, before + fault + before + after):
            self.assertEqual(classify("u1-kernel", data, bad)[1], "failed")
        self.assertEqual(classify("u1-kernel", data, before + fault + after)[1], "passed")
        for variant in ("u1-foreign", "u1-readonly", "u1-spin"):
            self.assertEqual(classify(variant, data, before + fault + after)[1], "failed")

    def test_emergency_requires_exact_stack_label_and_terminal_exit(self):
        data = Capture(armed=True, running=True, shutdown=["guest-shutdown"], exit=37)
        for variant, marker in [("u1-kguard", b"KRS_KERNEL_GUARD_IST3\n"),
                                ("u1-ist", b"KRS_EMERGENCY_IST1\n")]:
            serial = b"KRS_HEARTBEAT_1\n" + marker
            self.assertEqual(classify(variant, data, serial)[1], "passed")
            for bad in (b"", marker, serial + b"KRS_BOOT_OK\n"):
                self.assertEqual(classify(variant, data, bad)[1], "failed")
            data.reset = True
            self.assertEqual(classify(variant, data, serial)[1], "failed")
            data.reset = False

    def test_echo_requires_delivery_and_later_heartbeat(self):
        data = Capture(armed=True, running=True, shutdown=["guest-shutdown"], exit=33)
        serial = (b"KRS_HEARTBEAT_1\nKRS_PROBE_CLOCK\nKRS_IPC_EMPTY\nKRS_IPC_STALE\nKRS_IPC_64\n"
                  b"KRS_IPC_CLOSED\nKRS_IPC_DRAINED\nKRS_PROBE_GUARD_PF\nKRS_PROBE_RECLAIMED\nKRS_HEARTBEAT_2\nKRS_BOOT_OK\n")
        self.assertEqual(classify("i1-echo", data, serial)[1], "passed")
        for marker in serial.splitlines(keepends=True):
            self.assertEqual(classify("i1-echo", data, serial.replace(marker, b""))[1], "failed")

    def test_stack_labels_must_match_the_interrupted_task(self):
        data = Capture(armed=True, running=True, shutdown=["guest-shutdown"], exit=33)
        serial = (b"KRS_HEARTBEAT_GATE\nKRS_HEARTBEAT_TIMER\nKRS_HEARTBEAT_1\n"
                  b"KRS_PROBE_GATE\nKRS_PROBE_PREEMPTED\nKRS_PROBE_RECLAIMED\n"
                  b"KRS_HEARTBEAT_2\nKRS_BOOT_OK\n")
        self.assertEqual(classify("u1-stacks", data, serial)[1], "passed")
        for wrong in (serial.replace(b"HEARTBEAT_TIMER", b"PROBE_PREEMPTED"),
                      serial.replace(b"KRS_PROBE_GATE\n", b""),
                      serial.replace(b"KRS_HEARTBEAT_GATE\n", b"")):
            self.assertEqual(classify("u1-stacks", data, wrong)[1], "failed")

    def test_ipc_schedules_require_distinct_ordered_evidence(self):
        data = Capture(armed=True, running=True, shutdown=["guest-shutdown"], exit=33)
        for variant, sequence in [
            ("i1-queue", "FIRST_QUEUED SECOND_BUSY REPLY_FIRST IPC_CLOSED SECOND_QUEUED REPLY_SECOND IPC_CLOSED"),
            ("i1-wait", "RX_BLOCKED RX_WOKEN REPLY_FIRST IPC_CLOSED"),
            ("i1-rxtime", "RX_BLOCKED RX_TIMER RX_BLOCKED RX_WOKEN REPLY_FIRST IPC_CLOSED"),
            ("i1-timeout", "PROBE_CLOCK CALL_TIMER IPC_STALE REPLY_FIRST IPC_CLOSED"),
            ("i1-death", "FIRST_DELIVERED SECOND_QUEUED ECHO_GUARD SECOND_PEER_DIED FIRST_PEER_DIED"),
        ]:
            markers = ("HEARTBEAT_1 " + sequence + " IPC_DRAINED PROBE_GUARD_PF PROBE_RECLAIMED HEARTBEAT_2 BOOT_OK").split()
            lines = [f"KRS_{marker}\n".encode() for marker in markers]
            self.assertEqual(classify(variant, data, b"".join(lines))[1], "passed")
            for index in range(len(lines)):
                partial = b"".join(lines[:index] + lines[index + 1:])
                self.assertEqual(classify(variant, data, partial)[1], "failed")
