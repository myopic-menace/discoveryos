#!/usr/bin/env python3
"""Writes into an NTFS image the log Windows leaves: ntfs-log.py IMAGE 1.1|2.0
(1.1: it let go of the drive; 2.0: it is asleep, and remembers it)."""
import struct
import sys

image, version = sys.argv[1], [int(n) for n in sys.argv[2].split(".")]


def le(b, at, n):
    return int.from_bytes(b[at:at + n], "little")


with open(image, "r+b") as f:
    boot = f.read(512)
    cluster = le(boot, 11, 2) * boot[13]
    size = boot[64] - 256
    record = 1 << -size if size > -128 else (boot[64] * cluster)
    f.seek(le(boot, 48, 8) * cluster + 2 * record)
    rec = f.read(record)
    at = le(rec, 20, 2)
    while le(rec, at, 4) != 0x80:
        at += le(rec, at + 4, 4)
    run = at + le(rec, at + 32, 2)
    n, m = rec[run] & 15, rec[run] >> 4
    length, start = le(rec, run + 1, n) * cluster, le(rec, run + 1 + n, m) * cluster
    for copy in (0, 1):
        p = bytearray(4096)
        # The page: its name, the numbers that guard it, sizes, where the area is, the version.
        struct.pack_into("<4sHHQIIHHHH", p, 0, b"RSTR", 30, 9, 0, 4096, 4096, 48, version[1], version[0], 1)
        # The area: when, clients, none in use, closed properly.
        struct.pack_into("<QHHHHIHHQIHHII", p, 48, 9000 + copy, 1, 0xFFFF, 0xFFFF, 2, 67 - length.bit_length(), 64 + 160, 64, length, 0, 48, 64, 1, 0)
        struct.pack_into("<QQHHH6sI8s", p, 48 + 64, 0, 0, 0xFFFF, 0xFFFF, 0, b"", 8, "NTFS".encode("utf-16-le"))
        for i in range(1, 9):
            p[30 + 2 * i:32 + 2 * i] = p[i * 512 - 2:i * 512]
            struct.pack_into("<H", p, i * 512 - 2, 1)
        f.seek(start + copy * 4096)
        f.write(p)
