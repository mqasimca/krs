"""One QEMU launch, one private QMP connection and one monotonic deadline."""

import json
import socket
import subprocess
import time

from verdict import Capture


def negotiate(channel, log, data, remaining):
    pending = bytearray()
    stage = "greeting"

    def send(command):
        nonlocal stage
        stage = command
        channel.settimeout(remaining())
        channel.sendall(json.dumps({"execute": command, "id": command}).encode() + b"\n")

    while True:
        try:
            channel.settimeout(remaining())
            chunk = channel.recv(8192)
        except TimeoutError:
            if pending:
                data.gap = "truncated-monitor"
            raise
        if not chunk:
            if pending or not data.shutdown:
                data.gap = "monitor-lost"
            return
        log.write(chunk)
        pending.extend(chunk)
        while b"\n" in pending:
            line, _, pending = pending.partition(b"\n")
            msg = json.loads(line)
            if not isinstance(msg, dict):
                raise ValueError("invalid QMP message")
            if "event" in msg:
                if data.armed and msg["event"] == "RESET":
                    data.reset = True
                if data.armed and msg["event"] == "SHUTDOWN":
                    data.shutdown.append(msg["data"]["reason"])
            elif stage == "greeting" and "QMP" in msg:
                send("qmp_capabilities")
            elif msg.get("id") != stage or "return" not in msg:
                raise ValueError("unexpected QMP response")
            elif stage == "qmp_capabilities":
                send("query-status")
            elif stage == "query-status" and msg["return"]["running"] is False:
                data.armed = True
                send("cont")
            elif stage == "cont":
                data.running = True
                stage = "events"
            else:
                raise ValueError("QEMU did not start paused")
            if not data.running:
                data.gap = stage + "-missing"
            else:
                data.gap = None


def observe(directory, command, seconds, env, pass_fds=()):
    data = Capture(gap="qmp-greeting-missing")
    deadline = time.monotonic() + seconds

    def remaining():
        left = deadline - time.monotonic()
        if left <= 0:
            raise TimeoutError
        return left

    with socket.socket(socket.AF_UNIX) as listener, (directory / "qmp.jsonl").open("xb") as log, \
            (directory / "qemu.log").open("xb") as diagnostics:
        listener.bind(str(directory / "qmp.sock"))
        listener.listen(1)
        proc = subprocess.Popen(command, cwd=directory, env=env, pass_fds=pass_fds, stdin=subprocess.DEVNULL,
                                stdout=diagnostics, stderr=subprocess.STDOUT)
        try:
            listener.settimeout(remaining())
            with listener.accept()[0] as channel:
                negotiate(channel, log, data, remaining)
            data.exit = proc.wait(timeout=remaining())
        except (TimeoutError, subprocess.TimeoutExpired):
            data.deadline = True
        except (OSError, ValueError, KeyError, TypeError):
            data.gap = "monitor-error"
            # Preserve a real process status even if the monitor failed first.
            try:
                data.exit = proc.wait(timeout=remaining())
            except (TimeoutError, subprocess.TimeoutExpired):
                data.deadline = True
        finally:
            if proc.poll() is None:
                proc.kill()
            else:
                data.exit = proc.returncode
            proc.wait()
            (directory / "qmp.sock").unlink(missing_ok=True)
    return data
