import hashlib
import os
from pathlib import Path
import tempfile
import unittest

from verify import sealed_disk, verify_pair


class Verify(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.disk = Path(self.tmp.name) / "boot.img"
        self.disk.write_bytes(b"reviewed")
        self.hash = hashlib.sha256(b"reviewed").hexdigest()
        self.pins = {"kernel.elf": "kernel", "disk": self.hash, "stack_bytes": 3120}

    def test_no_substitution_after_check(self):
        with sealed_disk(self.disk, self.hash) as fd:
            self.disk.write_bytes(b"replaced")
            self.assertEqual(os.pread(fd, 8, 0), b"reviewed")
            with self.assertRaises(PermissionError):
                os.pwrite(fd, b"x", 0)
            with self.assertRaises(PermissionError):
                os.ftruncate(fd, 0)

    def test_reject_changed_disk_before_launch(self):
        self.disk.write_bytes(b"replaced")
        with self.assertRaises(ValueError), sealed_disk(self.disk, self.hash):
            self.fail("unexpected launch")

    def test_builds_must_match_each_other_and_review(self):
        good = {"kernel.elf": "kernel", "disk": self.hash}
        verify_pair(good, good, self.pins)
        for field in good:
            bad = good | {field: "swapped"}
            with self.assertRaises(ValueError):
                verify_pair(good, bad, self.pins)
            with self.assertRaises(ValueError):
                verify_pair(bad, bad, self.pins)
        with self.assertRaises(ValueError):
            verify_pair(good, good, self.pins | {"stack_bytes": 65537})
