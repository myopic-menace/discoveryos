#!/usr/bin/env python3
"""Damages a closed Btrfs drive the way a power cut can: python3 damage-btrfs.py WHAT DEVICE

log    its list of the very last writes (there has to be one)
super  its first superblock; the copies stay
root   the newest version of its table of contents
"""
import os
import re
import subprocess
import sys

what, dev = sys.argv[1:]


def say(*a):
    return subprocess.run(["btrfs", "inspect-internal", *a, dev], capture_output=True, text=True, check=True).stdout


def places(block):
    """Where on the drive this block lies, from the map of the drive's parts."""
    for start, size, rest in re.findall(r"CHUNK_ITEM (\d+)\).*?length (\d+) (.*?)(?=CHUNK_ITEM|$)", say("dump-tree", "-t", "chunk"), re.S):
        if int(start) <= block < int(start) + int(size):
            return [int(at) + block - int(start) for at in re.findall(r"stripe \d+ devid \d+ offset (\d+)", rest)]
    return []


if what == "super":
    at = [65536]
else:
    block = int(re.search(rf"^{'log_root' if what == 'log' else 'root'}\s+(\d+)", say("dump-super"), re.M)[1])
    at = places(block) if block else []
if not at:
    sys.exit(f"there is no {what} to damage")
with open(dev, "r+b") as d:
    for a in at:
        d.seek(a)
        d.write(os.urandom(4096 if what == "super" else 16384))
    d.flush()
    os.fsync(d.fileno())
print(f"damaged at {at}")
