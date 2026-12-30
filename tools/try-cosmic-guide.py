#!/usr/bin/env python3
"""Builds every COSMIC example of Forge's guide on the kit's starter, runs its
tests, and uses it as a person would (data/forge/cosmic/NAME/steps).

    python3 tools/try-cosmic-guide.py [--pictures FOLDER] [example ...]

Set CARGO to use another cargo ("cargo +1.101.0"), CARGO_TARGET_DIR to keep what
is compiled, OFFLINE=1 to never use the internet.

A line in `steps` is one visit, each with nothing saved: steps as --look takes
them, with "see words" and "not words" between them, all split by ";"."""
import os, re, shutil, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
KIT, GUIDE = ROOT / "data/rust-kit", ROOT / "data/forge/cosmic"
CARGO = os.environ.get("CARGO", "cargo").split()
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target/forge-guide")).resolve()


def make(name, work):
    """The starter with the example's files in it, as Forge starts an app."""
    d = work / name
    shutil.copytree(KIT / "starter", d)
    shutil.copy(KIT / "Cargo.lock", d)
    e = GUIDE / name
    shutil.copy(e / "app.rs", d / "src")
    if (e / "app").is_dir():
        shutil.copytree(e / "app", d / "src/app")
    c = (d / "Cargo.toml").read_text().replace('name = "starter"', f'name = "{name}"', 1)
    add = (e / "Cargo.add").read_text() if (e / "Cargo.add").exists() else ""
    (d / "Cargo.toml").write_text(c.replace("[dependencies]\n", "[dependencies]\n" + add, 1) + "\n[workspace]\n")
    return d


def cargo(d, *args):
    off = ["--offline"] if os.environ.get("OFFLINE") else []
    r = subprocess.run([*CARGO, *args, *off], cwd=d, capture_output=True, text=True, env={**os.environ, "CARGO_TARGET_DIR": str(TARGET)})
    return r.returncode == 0, r.stdout + r.stderr


def visit(name, n, line, pictures):
    """Everything up to each see or not, from the start: the program ends after one look."""
    done, wrong = [], []
    app = TARGET / "debug" / name
    steps = [s.strip() for s in line.split(";") if s.strip()]
    with tempfile.TemporaryDirectory() as home:
        said = None
        for i, s in enumerate(steps):
            what, _, words = s.partition(" ")
            if what not in ("see", "not"):
                done.append(s)
                said = None
                continue
            if said is None:
                shutil.rmtree(home, ignore_errors=True)
                os.makedirs(home)
                pic = (pictures or Path(home)) / f"{name}-{n}.png"
                r = subprocess.run([app, "--look", pic, *done], capture_output=True, text=True, timeout=60, env={**os.environ, "HOME": home, "APP_DATA": home + "/data", "XDG_CONFIG_HOME": home + "/c"})
                if r.returncode:
                    return [(r.stderr or r.stdout).strip()[-600:]]
                said = r.stdout.strip()
            if (words in said) != (what == "see"):
                wrong.append(f'"{s}" after {done}: the window says {said}')
    return wrong


def main():
    args, pictures = sys.argv[1:], None
    if "--pictures" in args:
        i = args.index("--pictures")
        pictures = Path(args[i + 1]).resolve()
        pictures.mkdir(parents=True, exist_ok=True)
        del args[i : i + 2]
    bad = 0
    names = [d.name for d in sorted(GUIDE.iterdir()) if (d / "app.rs").exists() and (not args or d.name in args)]
    with tempfile.TemporaryDirectory() as w, ThreadPoolExecutor(os.cpu_count() or 2) as pool:
        for name in names:
            wrong = []
            d = make(name, Path(w))
            ok, said = cargo(d, "build")
            if not ok or "warning: unused" in said or "never used" in said:
                wrong.append(said[-3000:])
            if ok and any("#[cfg(test)]" in f.read_text() for f in (d / "src").rglob("*.rs")):
                ok2, said = cargo(d, "test")
                if not ok2:
                    wrong.append(said[-2000:])
            lines = (GUIDE / name / "steps").read_text().splitlines() if ok else []
            for x in pool.map(lambda a: visit(name, a[0], a[1], pictures), enumerate(lines)):
                wrong += x
            bad += bool(wrong)
            print(("no  " if wrong else "ok  ") + name + f" ({len(lines)} visits)" + "".join("\n    " + x.replace("\n", "\n    ") for x in wrong), flush=True)
    print(f"{len(names) - bad} of {len(names)} work")
    sys.exit(bool(bad))


main()
