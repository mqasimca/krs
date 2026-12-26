"""Local Linux B1 verification. The evaluator supplies the reviewed pins."""

from contextlib import contextmanager
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from image import digest


class VerificationError(ValueError):
    """The built or selected artifact violated a checked invariant."""


def verify_pair(first, second, pins):
    if first != second:
        raise VerificationError("isolated B1 builds differ")
    for key in ("disk", "kernel.elf"):
        if first[key] != pins[key]:
            raise VerificationError(f"unreviewed B1 artifact: {key}")
    if not 0 < pins["stack_bytes"] <= 65536:
        raise VerificationError("invalid B1 stack bound")


@contextmanager
def sealed_disk(path, reviewed_hash):
    """Give QEMU the same immutable bytes checked by the host."""
    with os.fdopen(os.memfd_create("b1", os.MFD_ALLOW_SEALING), "w+b") as image:
        with path.open("rb") as source:
            shutil.copyfileobj(source, image)
        image.flush()
        fd = image.fileno()
        fcntl.fcntl(fd, fcntl.F_ADD_SEALS, fcntl.F_SEAL_WRITE | fcntl.F_SEAL_SHRINK
                    | fcntl.F_SEAL_GROW | fcntl.F_SEAL_SEAL)
        image.seek(0)
        if hashlib.file_digest(image, "sha256").hexdigest() != reviewed_hash:
            raise VerificationError("selected disk differs from reviewed bytes")
        image.seek(0)
        yield fd


def isolated(work, output, variant):
    """No home, inherited environment, writable inputs, build cache or network."""
    rust = subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
    command = [
        "bwrap", "--unshare-all", "--die-with-parent", "--new-session", "--clearenv",
        "--ro-bind", "/usr", "/usr", "--symlink", "usr/lib", "/lib",
        "--symlink", "usr/lib", "/lib64", "--symlink", "usr/bin", "/bin",
        "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp",
        "--ro-bind", rust, "/rust", "--ro-bind", work, "/src", "--bind", output, "/out",
        "--setenv", "PATH", "/rust/bin:/usr/bin", "--setenv", "HOME", "/tmp",
        "--chdir", "/src", "python3", "-B", "tools/b1/image.py", variant,
    ]
    subprocess.run(command, stdin=subprocess.DEVNULL, timeout=60, check=True)


def inspect(output, pins):
    # Only accept a regular, fixed-size disk. Check its contents outside
    # the builder rather than trusting build logs or a builder-provided hash.
    disk = output / "boot.img"
    if disk.is_symlink() or not disk.is_file() or disk.stat().st_size != 16 * 1024**2:
        raise VerificationError("invalid disk output")
    hashes = {"disk": digest(disk)}
    if hashes["disk"] != pins["disk"]:
        return hashes  # Save the mismatch without parsing an unreviewed filesystem.
    for name in ("kernel.elf", "limine.conf", "limine-bios.sys"):
        content = subprocess.check_output(["mcopy", "-i", str(disk) + "@@1048576", "::/" + name, "-"])
        hashes[name] = hashlib.sha256(content).hexdigest()
    return hashes


def reproduce(directory, work, variant, review):
    pins = json.loads(review.read_bytes())[variant]
    with tempfile.TemporaryDirectory() as a, tempfile.TemporaryDirectory() as b:
        first, second = Path(a), Path(b)
        isolated(work, first, variant)
        isolated(work, second, variant)
        hashes = inspect(first, pins)
        repeat = inspect(second, pins)
        record = {"first": hashes, "second": repeat, "expected": pins}
        (directory / "verification.json").write_text(json.dumps(record, indent=2) + "\n")
        verify_pair(hashes, repeat, pins)
        shutil.copyfile(first / "boot.img", directory / "boot.img")
        return {"build": "two isolated b1 builds", "sha256": hashes, "stack_bytes": pins["stack_bytes"]}
