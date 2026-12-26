"""Create a fresh BIOS disk in a private directory. Never open a host device."""

import hashlib
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[2]
TARGET = "x86_64-unknown-none"


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def snapshot(directory, work):
    """Keep only the inputs used by this local build and evaluator."""
    names = ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo/config.toml",
             "kernel/Cargo.toml", "kernel/build.rs", "kernel/linker.ld",
             "kernel/tests/check_elf.py", "boot/limine.conf"]
    for pattern in ("kernel/src/**/*.rs", "kernel/src/**/*.S", "kernel/src/**/*.ld", "tools/b1/*.py"):
        names.extend(sorted(p.relative_to(ROOT).as_posix() for p in ROOT.glob(pattern)))
    hashes = {}
    with zipfile.ZipFile(directory / "sources.zip", "x") as archive:
        for name in names:
            path = ROOT / name
            if path.is_symlink() or not path.resolve().is_relative_to(ROOT):
                raise ValueError("input outside checkout")
            content = path.read_bytes()
            hashes[name] = hashlib.sha256(content).hexdigest()
            archive.writestr(name, content)
            (work / name).parent.mkdir(parents=True, exist_ok=True)
            (work / name).write_bytes(content)
    return hashes


def build(directory, variant, review=None):
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        hashes = snapshot(directory, work)
        if review is None:
            return {"sources": hashes, **assemble(directory, variant, work)}
        from verify import reproduce
        return {"sources": hashes, **reproduce(directory, work, variant, review)}


def assemble(directory, variant, work, target=None):
    target = target or work / "target"
    feature = "guest" if variant == "normal" else "inject-" + variant
    if variant.startswith(("u1-", "i1-", "r1-")):
        feature = variant
    command = ["cargo", "build", "--frozen", "--profile", "b1", "--target", TARGET,
               "--bin", "krs-kernel", "--features", feature]
    subprocess.run(command, cwd=work, check=True, stdout=sys.stderr,
                   env=dict(os.environ, CARGO_TARGET_DIR=str(target)))
    kernel = target / TARGET / "b1/krs-kernel"
    subprocess.run([sys.executable, "-I", work / "kernel/tests/check_elf.py", kernel],
                   check=True, stdout=sys.stderr)
    disk = directory / "boot.img"
    # One active FAT16 partition with 1 MiB reserved for the BIOS loader.
    with disk.open("xb") as f:
        f.truncate(32768 * 512)
        f.seek(446)
        f.write(struct.pack("<B3sB3sII", 0x80, b"\xfe\xff\xff", 0x0e,
                            b"\xfe\xff\xff", 2048, 30720))
        f.seek(510)
        f.write(b"\x55\xaa")
    volume = str(disk) + "@@1048576"
    env = dict(os.environ, SOURCE_DATE_EPOCH="946684800", TZ="UTC")

    def run(*args):
        subprocess.run(args, env=env, check=True, stdout=sys.stderr)

    run("mformat", "-i", volume, "-H", "2048", "-T", "30720", "-N", "1", "::")
    loader = Path("/usr/share/limine/limine-bios.sys")
    files = {"limine-bios.sys": loader, "limine.conf": work / "boot/limine.conf", "kernel.elf": kernel}
    for name, path in files.items():
        run("mcopy", "-i", volume, path, "::/" + name)
    run("limine", "bios-install", "--quiet", disk)
    for name, path in files.items():
        actual = subprocess.check_output(["mcopy", "-i", volume, "::/" + name, "-"])
        if actual != path.read_bytes():
            raise ValueError(f"boot disk mismatch: {name}")
    return {"build": command, "sha256": {k: digest(v) for k, v in files.items()} | {"disk": digest(disk)}}


if __name__ == "__main__":
    # Invoked only inside the private build namespace.
    assemble(Path("/out"), sys.argv[1], ROOT, Path("/tmp/target"))
