#!/usr/bin/env python3
"""Puts the built Dart cursors into the Discovery theme.

    python3 tools/add-cursors.py PATH/TO/Discovery-cursors-prebuilt.tar.gz

The cursor files go in iso/airootfs/usr/share/icons/Discovery/cursors/ and
their alias links into iso/links.txt (made by build.sh and make-upgrade.sh),
so the source survives any unzip tool. The sources and the script that builds
the tar are in data/cursors/discovery-src/ (see its HANDOFF.md).
"""
import shutil, sys, tarfile
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
DEST = HERE / "iso/airootfs/usr/share/icons/Discovery/cursors"
LINKS = HERE / "iso/links.txt"
MARK = "# --- Discovery cursor aliases (written by tools/add-cursors.py) ---"


def main():
    if DEST.exists():
        shutil.rmtree(DEST)
    DEST.mkdir(parents=True)
    links = []
    with tarfile.open(sys.argv[1]) as tar:
        for m in tar.getmembers():
            parts = Path(m.name).parts
            if len(parts) != 3 or parts[1] != "cursors":
                continue
            name = parts[2]
            if m.issym():
                links.append(f"usr/share/icons/Discovery/cursors/{name} -> {m.linkname}")
            elif m.isfile():
                (DEST / name).write_bytes(tar.extractfile(m).read())
                (DEST / name).chmod(0o644)
    kept, skipping = [], False
    for line in LINKS.read_text().splitlines():
        if line == MARK:
            skipping = True
            continue
        if skipping and line.startswith("# --- "):
            skipping = False
        if not skipping:
            kept.append(line)
    LINKS.write_text("\n".join(kept).rstrip("\n") + "\n" + MARK + "\n" + "\n".join(sorted(links)) + "\n")
    print(f"{len(list(DEST.iterdir()))} cursor files, {len(links)} alias links")


if __name__ == "__main__":
    main()
