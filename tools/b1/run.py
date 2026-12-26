"""Local B1-BOOT runner. Invoke from the repository root with Python 3.11+."""

import argparse
from dataclasses import asdict
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import uuid

from image import build, digest, ROOT
from monitor import observe
from verify import VerificationError, sealed_disk
from verdict import classify, EXPECTED

SECONDS = 5
OPTIONS = [
    "-machine", "pc-q35-11.2", "-bios", "bios-256k.bin", "-vga", "std",
    "-accel", "tcg", "-cpu", "qemu64", "-smp", "1",
    "-m", "128M", "-S", "-no-reboot", "-nic", "none", "-display", "none",
    "-monitor", "none", "-serial", "file:serial.log", "-qmp", "unix:qmp.sock,server=off",
    "-device", "isa-debug-exit,iobase=0xf4,iosize=4",
    "-drive", "file=boot.img,format=raw,if=ide,snapshot=on",
]


def save(path, obj):
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(obj, indent=2) + "\n")
    tmp.replace(path)


def main(variant, review=None):
    os.umask(0o077)
    run_id = uuid.uuid4().hex
    directory = Path.home() / ".local/state/krs/runs" / run_id
    directory.mkdir(parents=True)
    print(directory, file=sys.stderr)
    scenario = {"r1-progress": "R1-PROGRESS", "r1-restart": "R1-REUSE", "i1-queue": "I1-QUEUE", "i1-wait": "I1-RACE", "i1-rxtime": "I1-RACE",
                "i1-timeout": "I1-REPLY", "i1-death": "I1-RACE", "i1-echo": "I1-COPY", **dict.fromkeys(("u1-guard", "u1-kguard", "u1-ist", "u1-stacks"), "U1-ABI"),
                "u1-rollback": "U1-LOAD", "u1-return": "U1-ABI", "u1-clock": "U1-ABI",
                "u1-vector": "U1-STATE", "u1-port": "U1-STATE",
                "u1-unknown": "U1-ABI", "u1-downgrade": "U1-PAGING",
                "u1-readonly": "U1-PAGING", "u1-spin": "U1-CPU"}.get(
        variant, "U1-MEM" if variant.startswith(("u1-", "i1-", "r1-")) else "B1-BOOT")
    inputs = dict(run_id=run_id, scenario=scenario, variant=variant, layer="guest")
    summary = dict(inputs, schema=1, first_violation=None)
    inputs.update(options=OPTIONS, deadline_s=SECONDS, scenario_version=1, seed=None,
                  protocol="877c2d4c50e170575f8b8e7fbf7b8fa89b1dc157", base_revision=6)
    save(directory / "inputs.json", inputs)
    try:
        prefix = os.getenv("KRS_QEMU_PREFIX")
        env = os.environ.copy()
        if prefix:
            base = Path(prefix).resolve()
            qemu = base / "bin/qemu-system-x86_64"
            firmware = base / "share/qemu"
            env["LD_LIBRARY_PATH"] = str(base / "lib")
        else:
            binary = shutil.which("qemu-system-x86_64")
            if not binary:
                raise FileNotFoundError("qemu-system-x86_64")
            qemu = Path(binary).resolve()
            firmware = Path("/usr/share/qemu")
        inputs["revision"] = subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
        inputs.update(build(directory, variant, review))
        tools = [qemu, "limine", "rustc", "cargo", "mformat"]
        if variant.startswith(("u1-", "i1-", "r1-")) and variant != "u1-memory":
            tools.extend(["as", "ld"])
        for tool in tools:
            inputs[Path(tool).name] = subprocess.check_output(
                [tool, "--version"], text=True, env=env if tool == qemu else None).splitlines()[0]
        inputs["sha256"].update({p.name: digest(p) for p in
                                  [qemu, firmware / "bios-256k.bin", firmware / "vgabios-stdvga.bin"]})
        save(directory / "inputs.json", inputs)
        with sealed_disk(directory / "boot.img", inputs["sha256"]["disk"]) as fd:
            options = [arg.replace("file=boot.img,", f"file=/proc/self/fd/{fd},") for arg in OPTIONS]
            data = observe(directory, [qemu, "-L", firmware, *options], SECONDS, env, (fd,))
        serial = directory / "serial.log"
        if not serial.exists():
            data.gap = data.gap or "serial-missing"
        limit = 24576 if variant == "r1-progress" else 4096
        if serial.exists() and serial.stat().st_size > limit:
            data.gap = "serial-limit"
        save(directory / "capture.json", asdict(data))
        content = b""
        if serial.exists():
            with serial.open("rb") as stream:
                content = stream.read(limit)
        observation, verdict, reason = classify(variant, data, content, summary)
    except VerificationError as error:
        print(error, file=sys.stderr)
        observation, verdict, reason = "image-mismatch", "failed", None
    except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError) as error:
        print(error, file=sys.stderr)
        observation, verdict, reason = "setup-error", "incomplete", "prerequisite-or-build"
    if verdict == "failed":
        summary["first_violation"] = dict(rule="boot-contract", expected=EXPECTED[variant][0],
                                          observed=observation, seq=None)
    summary.update(observation=observation, verdict=verdict, incomplete_reason=reason,
                   evidence=sorted(p.name for p in directory.iterdir() if p.is_file()))
    save(directory / "digests.json", {
        name: {"bytes": (directory / name).stat().st_size, "sha256": digest(directory / name)}
        for name in summary["evidence"]
    })
    save(directory / "summary.json", summary)
    for path in directory.iterdir():
        if path.is_file():
            path.chmod(0o400)
    directory.chmod(0o500)
    print(json.dumps(summary))
    return {"passed": 0, "failed": 1, "incomplete": 2}[verdict]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("variant", choices=EXPECTED, nargs="?", default="normal")
    parser.add_argument("--verify", type=Path, metavar="PINS", help="require two isolated builds and reviewed hashes")
    args = parser.parse_args()
    sys.exit(main(args.variant, args.verify))
