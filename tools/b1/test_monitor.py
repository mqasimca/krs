"""Offline QMP fixtures. Exercise the real parser with split and interleaved messages."""

import io
import json
import unittest
from unittest.mock import Mock

from monitor import negotiate
from verdict import Capture, classify

HELLO = b'{"QMP":{}}\n'
CAPS = b'{"return":{},"id":"qmp_capabilities"}\n'
PAUSED = b'{"return":{"running":false},"id":"query-status"}\n'
CONT = b'{"return":{},"id":"cont"}\n'
END = b'{"event":"SHUTDOWN","data":{"reason":"guest-shutdown"}}\n'


class Monitor(unittest.TestCase):
    def setUp(self):
        self.channel = Mock()
        self.data = Capture(gap="qmp-greeting-missing")
        self.log = io.BytesIO()

    def replay(self, *chunks):
        self.channel.recv.side_effect = chunks
        negotiate(self.channel, self.log, self.data, lambda: 1)

    def test_fragmented_replies(self):
        stream = HELLO + CAPS + PAUSED + b'{"event":"RESUME"}\n' + CONT + END
        self.replay(*[bytes([byte]) for byte in stream], b"")
        sent = [json.loads(c.args[0]) for c in self.channel.sendall.call_args_list]
        self.assertEqual([cmd["execute"] for cmd in sent], ["qmp_capabilities", "query-status", "cont"])
        self.assertEqual(len({cmd["id"] for cmd in sent}), 3)
        self.assertEqual(self.log.getvalue(), stream)
        self.assertEqual(self.data.shutdown, ["guest-shutdown"])
        self.assertTrue(self.data.running)
        self.assertIsNone(self.data.gap)

    def test_reset_before_acknowledgement(self):
        self.replay(HELLO + CAPS + PAUSED + b'{"event":"RESET"}\n', b"")
        self.assertEqual(classify("normal", self.data, b"")[:2], ("guest-reset", "failed"))

    def test_capture_loss_after_shutdown(self):
        self.replay(HELLO + CAPS + PAUSED + CONT + END + b"{", b"")
        self.data.exit = 33
        self.assertEqual(classify("normal", self.data, b"KRS_BOOT_OK\n")[1], "incomplete")

    def test_unknown_reply_and_running_guest_cannot_arm(self):
        for reply in (b'{"return":{},"id":"unexpected"}\n',
                      b'{"return":{"running":true},"id":"query-status"}\n'):
            with self.assertRaises(ValueError):
                self.replay(HELLO + CAPS + reply)
            self.assertFalse(self.data.armed)

    def test_partial_record_at_deadline_cannot_prove_hang(self):
        with self.assertRaises(TimeoutError):
            self.replay(HELLO + CAPS + PAUSED + CONT + b'{"event":', TimeoutError())
        self.data.deadline = True
        self.assertEqual(classify("hang", self.data, b"KRS_INJECT_HANG\n")[1], "incomplete")

    def test_stalled_setup(self):
        for prefix in (b"", HELLO, HELLO + CAPS, HELLO + CAPS + PAUSED):
            with self.assertRaises(TimeoutError):
                self.replay(prefix or b" ", TimeoutError())
            self.data.deadline = True
            self.assertEqual(classify("normal", self.data, b"")[1], "incomplete")
