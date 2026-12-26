import unittest
from verdict import classify, Capture


class Boot(unittest.TestCase):
    def test_new_user_cases_require_their_own_evidence(self):
        data = Capture(armed=True, running=True, shutdown=["guest-shutdown"], exit=33)
        for variant, middle in [("u1-vector", b"VECTOR_NM"), ("u1-port", b"PORT_GP"),
                                ("u1-unknown", b"UNKNOWN_OP\nKRS_PROBE_KERNEL_READ_PF"),
                                ("u1-downgrade", b"DOWNGRADE_PF")]:
            serial = b"KRS_HEARTBEAT_1\nKRS_PROBE_" + middle + b"\nKRS_HEARTBEAT_2\nKRS_BOOT_OK\n"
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
        after = b"KRS_HEARTBEAT_2\nKRS_BOOT_OK\n"
        for bad in (fault + after, before + after, before + fault, before + fault + before + after):
            self.assertEqual(classify("u1-kernel", data, bad)[1], "failed")
        self.assertEqual(classify("u1-kernel", data, before + fault + after)[1], "passed")
        for variant in ("u1-foreign", "u1-readonly", "u1-spin"):
            self.assertEqual(classify(variant, data, before + fault + after)[1], "failed")
