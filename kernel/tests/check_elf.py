"""Check the linked B1 artifact on the host without executing guest code."""

from pathlib import Path
from struct import Struct, pack
import sys

HEADER = Struct("<16sHHIQQQIHHHHHH")
SEGMENT = Struct("<IIQQQQQQ")
BASE = 0xFFFFFFFF80000000
# Independent fixture from the Limine protocol revision in docs/research.md.
REQUESTS = pack(
    "<21Q",
    0xF6B8F4B39DE7D1AE, 0xFAB91A6940FCB9CF, 0x785C6ED015D3E316, 0x181E920A7852B9D9,
    0xF9562B2D5C95A6C8, 0x6A7B384944536BDC, 6,
    0xC7B1DD30DF4C8B88, 0x0A82E883A194F07B, 0x67CF3D9D378A806F, 0xE304ACDFC50C3C62, 0, 0,
    0xC7B1DD30DF4C8B88, 0x0A82E883A194F07B, 0x48DCF1CB8AD2B852, 0x63984E959A98244B, 0, 0,
    0xADC0E0531BB10D03, 0x9572709F31764C62,
)


EXTENDED = REQUESTS[:-16] + pack(
    "<6Q", 0xC7B1DD30DF4C8B88, 0x0A82E883A194F07B,
    0x71BA76863CC55F63, 0xB2644A48C516A487, 0, 0,
) + REQUESTS[-16:]


def check(image):
    ident, kind, machine, _, entry, table, _, _, _, stride, count, *_ = HEADER.unpack_from(image)
    if ident[:7] != b"\x7fELF\x02\x01\x01" or (kind, machine) != (2, 62):
        raise ValueError("expected a little-endian x86_64 ELF executable")
    if entry != BASE or stride != SEGMENT.size or table + stride * count > len(image):
        raise ValueError("invalid entry or program header table")

    previous_end = BASE
    executable = False
    requests = []
    for pos in range(table, table + stride * count, stride):
        tag, flags, offset, va, _, size, memory, align = SEGMENT.unpack_from(image, pos)
        if tag != 1 or flags not in (4, 5, 6):
            raise ValueError("expected only R, RX or RW load segments")
        if align != 4096 or va % align or offset % align or va < previous_end:
            raise ValueError("unaligned or overlapping load segments")
        if size > memory or offset + size > len(image) or va + memory > 2**64:
            raise ValueError("invalid load range")
        previous_end = va + memory
        if flags == 5 and va <= entry < va + size:
            executable = True
        data = image[offset:offset + size]
        for expected in (REQUESTS, EXTENDED):
            if expected in data:
                if flags != 6 or data.index(expected) % 8 or data.count(expected) != 1:
                    raise ValueError("invalid request placement")
                requests.append(offset + data.index(expected))
    if not executable or len(requests) != 1:
        raise ValueError("missing executable entry or unique Limine request block")
    return requests[0]


def check_mutations(image, request_offset):
    table = HEADER.unpack_from(image)[5]
    for name, index in [
        ("wrong entry", 24),
        ("writable code", table + 4),
        ("altered base revision", request_offset + 6 * 8),
    ]:
        damaged = bytearray(image)
        damaged[index] ^= 2
        try:
            check(damaged)
        except ValueError:
            continue
        raise SystemExit(f"accepted {name}")


if __name__ == "__main__":
    artifact = Path(sys.argv[1])
    image = artifact.read_bytes()
    check_mutations(image, check(image))
    print(f"{artifact}: entry, segments, requests and three negative cases passed")
