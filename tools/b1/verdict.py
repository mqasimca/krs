"""Pure B1-BOOT observations and independent scenario expectations."""

from dataclasses import dataclass, field
from progress import analyze


@dataclass
class Capture:
    armed: bool = False
    running: bool = False
    reset: bool = False
    shutdown: list[str] = field(default_factory=list)
    exit: int | None = None
    gap: str | None = None
    deadline: bool = False


OK = b"KRS_BOOT_OK\n"
RESET = b"KRS_INJECT_RESET\n"
PANIC = b"KRS_PANIC\n"
HANG = b"KRS_INJECT_HANG\n"
EXPECTED = {
    "r1-progress": ("guest-shutdown", None, 33),
    "r1-restart": ("guest-shutdown",
        b"KRS_HEARTBEAT_1\nKRS_LAUNCH_1\nKRS_READY\nKRS_PUBLISHED\nKRS_LOOKUP\nKRS_BOUND\n"
        b"KRS_ECHO_UD\nKRS_STALE_DEAD\nKRS_LOOKUP\nKRS_ECHO_REAPED\nKRS_HEARTBEAT_2\n"
        b"KRS_LAUNCH_2\nKRS_READY\nKRS_PUBLISHED\nKRS_BOUND\nKRS_STALE_REUSED\n"
        b"KRS_REPLY_FIRST\nKRS_IPC_CLOSED\nKRS_IPC_DRAINED\nKRS_PROBE_GUARD_PF\nKRS_HEARTBEAT_3\n" + OK, 33),
    **{name: ("guest-shutdown", b"KRS_HEARTBEAT_1\n" + middle +
              b"KRS_IPC_DRAINED\nKRS_PROBE_GUARD_PF\nKRS_PROBE_RECLAIMED\nKRS_HEARTBEAT_2\n" + OK, 33)
       for name, middle in {
           "i1-queue": (b"KRS_FIRST_QUEUED\nKRS_SECOND_BUSY\nKRS_REPLY_FIRST\nKRS_IPC_CLOSED\n"
                        b"KRS_SECOND_QUEUED\nKRS_REPLY_SECOND\nKRS_IPC_CLOSED\n"),
           "i1-wait": b"KRS_RX_BLOCKED\nKRS_RX_WOKEN\nKRS_REPLY_FIRST\nKRS_IPC_CLOSED\n",
           "i1-rxtime": (b"KRS_RX_BLOCKED\nKRS_RX_TIMER\nKRS_RX_BLOCKED\n"
                         b"KRS_RX_WOKEN\nKRS_REPLY_FIRST\nKRS_IPC_CLOSED\n"),
           "i1-timeout": b"KRS_PROBE_CLOCK\nKRS_CALL_TIMER\nKRS_IPC_STALE\nKRS_REPLY_FIRST\nKRS_IPC_CLOSED\n",
           "i1-death": (b"KRS_FIRST_DELIVERED\nKRS_SECOND_QUEUED\nKRS_ECHO_GUARD\n"
                        b"KRS_SECOND_PEER_DIED\nKRS_FIRST_PEER_DIED\n"),
       }.items()},
    "i1-echo": ("guest-shutdown", b"KRS_HEARTBEAT_1\nKRS_PROBE_CLOCK\nKRS_IPC_EMPTY\nKRS_IPC_STALE\nKRS_IPC_64\n"
                b"KRS_IPC_CLOSED\nKRS_IPC_DRAINED\nKRS_PROBE_GUARD_PF\nKRS_PROBE_RECLAIMED\nKRS_HEARTBEAT_2\n" + OK, 33),
    "u1-kguard": ("kernel-fault", b"KRS_HEARTBEAT_1\nKRS_KERNEL_GUARD_IST3\n", 37),
    "u1-ist": ("kernel-fault", b"KRS_HEARTBEAT_1\nKRS_EMERGENCY_IST1\n", 37),
    "u1-stacks": ("guest-shutdown", b"KRS_HEARTBEAT_GATE\nKRS_HEARTBEAT_TIMER\nKRS_HEARTBEAT_1\n"
                  b"KRS_PROBE_GATE\nKRS_PROBE_PREEMPTED\nKRS_PROBE_RECLAIMED\nKRS_HEARTBEAT_2\n" + OK, 33),
    **{name: ("guest-shutdown", b"KRS_HEARTBEAT_1\nKRS_PROBE_" + marker
              + b"\nKRS_PROBE_RECLAIMED\nKRS_HEARTBEAT_2\n" + OK, 33)
       for name, marker in (("u1-guard", b"GUARD_PF"),
                            ("u1-kernel", b"KERNEL_READ_PF"),
                            ("u1-foreign", b"FOREIGN_READ_PF"),
                            ("u1-readonly", b"READONLY_WRITE_PF"),
                            ("u1-clock", b"CLOCK\nKRS_PROBE_CLOCK\nKRS_PROBE_KERNEL_READ_PF"),
                            ("u1-return", b"INVALID_RETURN"),
                            ("u1-vector", b"VECTOR_NM"),
                            ("u1-port", b"PORT_GP"),
                            ("u1-unknown", b"UNKNOWN_OP\nKRS_PROBE_KERNEL_READ_PF"),
                            ("u1-downgrade", b"DOWNGRADE_PF"),
                            ("u1-spin", b"PREEMPTED"))},
    "u1-rollback": ("guest-shutdown", b"KRS_STAGE_ROLLBACK\nKRS_HEARTBEAT_1\n"
                    b"KRS_PROBE_KERNEL_READ_PF\nKRS_PROBE_RECLAIMED\nKRS_HEARTBEAT_2\n" + OK, 33),
    "u1-memory": ("guest-shutdown", b"KRS_U1_ROOTS_OK\nKRS_U1_REUSE_OK\nKRS_U1_REMAP_OK\n" + OK, 33),
    "normal": ("guest-shutdown", OK, 33),
    "panic": ("panic", b"KRS_INJECT_PANIC\n" + PANIC, 35),
    "reset": ("guest-reset", RESET, 0),
    "reset-after-marker": ("guest-reset", OK + RESET, 0),
    "hang": ("timeout", HANG, None),
}


def classify(variant, data, serial, summary=None):
    """Return observation, verdict and reason. Cleanup exits never enter data."""
    lines = serial.splitlines(keepends=True)
    reset = data.armed and (data.reset or "guest-reset" in data.shutdown)
    if reset:
        observation = "guest-reset"
    elif PANIC in lines:
        observation = "panic"
    elif lines.count(OK) > 1:
        observation = "duplicate-marker"
    elif data.running and data.exit == 37 and variant in ("u1-kguard", "u1-ist"):
        observation = "kernel-fault"
    elif data.running and data.exit not in (None, 33):
        observation = "wrong-exit"
    elif data.running and data.shutdown and data.shutdown != ["guest-shutdown"]:
        observation = "unexpected-shutdown"
    elif not data.running:
        return ("setup-timeout" if data.deadline else "setup-error",
                "incomplete", data.gap or "cont-unacknowledged")
    elif data.gap:
        return "capture-lost", "incomplete", data.gap
    elif data.deadline:
        observation = "timeout"
    elif data.exit is None or not data.shutdown:
        return "capture-lost", "incomplete", "missing-completion"
    elif OK not in lines:
        observation = "missing-marker"
    else:
        observation = "guest-shutdown"

    reason = {"guest-reset": ["guest-reset"], "timeout": []}.get(observation, ["guest-shutdown"])
    expected, transcript, code = EXPECTED[variant]
    serial_ok = serial == transcript
    if variant == "r1-progress" and observation == "guest-shutdown":
        try:
            metrics = analyze(serial)
        except ValueError as error:
            return str(error), "failed", None
        if summary is not None:
            summary["progress"] = metrics
        serial_ok = True
    matches = (data.running and not data.gap and data.shutdown == reason
               and data.deadline == (observation == "timeout")
               and serial_ok and observation == expected and data.exit == code)
    return observation, "passed" if matches else "failed", None
