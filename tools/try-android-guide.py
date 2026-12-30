#!/usr/bin/env python3
"""Builds every Android example of Forge's guide with the Android kit, runs its
tests, and uses it as a person would (data/forge/android/NAME/steps).

    KIT=folder of the kit python3 tools/try-android-guide.py [--pictures FOLDER] [example ...]

Each example is laid over the kit's starter and the guide's look, as Forge does.
A line in `steps` is one visit with nothing saved, as `android look` takes it,
with "see words" and "not words" between the steps, all split by ";"."""
import os, shutil, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

GUIDE = Path(__file__).resolve().parent.parent / "data/forge/android"
KIT = Path(os.environ["KIT"]).resolve()


def android(*args, cwd="/"):
    env = {k: v for k, v in os.environ.items() if k not in ("JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS")}
    r = subprocess.run([KIT / "bin/android", *args], cwd=cwd, capture_output=True, text=True, timeout=200, env=env)
    return r.returncode == 0, (r.stdout + r.stderr).strip()


def make(name, d):
    shutil.copytree(KIT / "starter", d, ignore=shutil.ignore_patterns("*Activity.java", "Note*.java", "Store.java"))
    for over in (GUIDE / "look", GUIDE / name):
        for part in ("res", "src", "test", "assets"):
            if (over / part).is_dir():
                shutil.copytree(over / part, d / part, dirs_exist_ok=True)
    shutil.copy(GUIDE / name / "AndroidManifest.xml", d)


def visit(name, n, line, d, out, pictures):
    done, wrong, said = [], [], None
    for s in (s.strip() for s in line.split(";")):
        what, _, words = s.partition(" ")
        if what not in ("see", "not"):
            done.append(s)
            said = None
            continue
        if said is None:
            ok, said = android("look", d, (pictures or out) / f"{name}-{n}.png", "--out", out / f"o{n}", "--", *done)
            if not ok:
                return [said[-900:]]
            wrong += [l for l in said.splitlines() if l.startswith("! ") and l not in wrong]
        if (words in said) != (what == "see"):
            wrong.append(f'"{s}" after {done}: the screen says {said}')
    return wrong


def one(name, work, pictures):
    d, out = work / name, work / (name + "-out")
    make(name, d)
    out.mkdir()
    ok, said = android("build", d, out / "b")
    if not ok:
        return name, 0, [said[-3000:]]
    wrong = []
    if (d / "test").is_dir() and any((GUIDE / name / "test").glob("*")):
        ok, said = android("test", d, out / "t")
        if not ok:
            wrong.append(said[-1500:])
    lines = (GUIDE / name / "steps").read_text().splitlines()
    with ThreadPoolExecutor(2) as pool:
        for x in pool.map(lambda a: visit(name, a[0], a[1], d, out, pictures), enumerate(lines)):
            wrong += x
    return name, len(lines), wrong


def main():
    args, pictures = sys.argv[1:], None
    if "--pictures" in args:
        i = args.index("--pictures")
        pictures = Path(args[i + 1]).resolve()
        pictures.mkdir(parents=True, exist_ok=True)
        del args[i : i + 2]
    names = [d.name for d in sorted(GUIDE.iterdir()) if (d / "topic.md").exists() and (not args or d.name in args)]
    bad = 0
    with tempfile.TemporaryDirectory() as w, ThreadPoolExecutor(max(1, (os.cpu_count() or 2) // 2)) as pool:
        for name, visits, wrong in pool.map(lambda n: one(n, Path(w), pictures), names):
            bad += bool(wrong)
            print(("no  " if wrong else "ok  ") + name + f" ({visits} visits)" + "".join("\n    " + x.replace("\n", "\n    ") for x in wrong), flush=True)
    print(f"{len(names) - bad} of {len(names)} work")
    sys.exit(bool(bad))


main()
