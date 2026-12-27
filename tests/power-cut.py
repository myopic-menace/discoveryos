#!/usr/bin/env python3
"""Cuts the power, or kills the program, at every step of preparing,
switching to, going back from, pinning, resetting, upgrading and cleaning up
system versions, and checks that the computer still starts, that a prepared
update is not lost, that nothing is left behind and that the next update works.

    sudo python3 tests/power-cut.py [PROGRAM] [--only WORD] [--every N]

Needs root, and a test build of 'discovery' (target/debug): only that has the
places to stop at (util::step). Everything happens on a scratch Btrfs drive in
a temporary folder. For each step the program is stopped there and
  - the drive is copied as it is on "disk" at that instant and started from
    the copy (a power cut: what was not written yet is gone), and
  - the program is killed and the drive used on as it is (a kill, a crash).

The boot partition is a plain folder, so that no FAT support is needed. What
FAT does is put on top: a file that was moved into place and not settled
since has no content yet (Linux writes a moved file's new directory entry
empty and fills in where its content is later: vfat_rename in
fs/fat/namei_vfat.c), so after a power cut it is empty.
"""
import argparse, datetime, fcntl, json, os, random, re, shutil, signal, subprocess, sys, tempfile, time

here = os.path.dirname(os.path.abspath(__file__))
ap = argparse.ArgumentParser()
ap.add_argument("program", nargs="?", default=os.path.join(here, "../target/debug/discovery"))
ap.add_argument("--only", help="only the situations with this word in their name")
ap.add_argument("--every", type=int, default=1, help="only every Nth step (a quick look)")
ap.add_argument("--keep-going", action="store_true", help="list every fault instead of stopping after the first ten")
args = ap.parse_args()
BIN = os.path.realpath(args.program)
if os.geteuid() != 0:
    sys.exit("needs root")

T = tempfile.mkdtemp(prefix="discovery-cut.", dir="/tmp")
TOP, ESP, RUN = f"{T}/top", f"{T}/esp", f"{T}/run"
IMG, STATE = f"{T}/disk.img", f"{T}/top/@var/lib/discovery"
LINUX = f"{ESP}/EFI/Linux"
V1, V2, V3 = "20261101.090000", "20261108.090000", "20261115.090000"
UKI = 8 * 1024 * 1024 + 4096
for d in (TOP, LINUX, RUN, f"{T}/bin", f"{T}/archive"):
    os.makedirs(d)


def sh(*a, **k):
    return subprocess.run(a, check=True, capture_output=True, text=True, **k).stdout


# ---------------------------------------------------------------- stand-ins

today = datetime.datetime.now(datetime.timezone.utc).date()
for back in range(1, 6):
    d = f"{T}/archive/{(today - datetime.timedelta(days=back)).strftime('%Y/%m/%d')}/core/os/x86_64"
    os.makedirs(d)
    open(f"{d}/core.db", "w").close()

# arch-chroot + pacman + mkinitcpio. "half" is there while pacman is at work:
# a version that has it must never be started.
open(f"{T}/bin/fake-chroot", "w").write("""#!/usr/bin/env bash
root="$1"; shift
lock="$root/usr/lib/discovery/pacman/db.lck"
work() {
    touch "$lock" "$root/usr/lib/half"
    if [ "${DISCOVERY_CUT_AT:-}" = "$1" ]; then kill -STOP "$PPID"; sleep 60; fi
    echo "$1" >> "$root/usr/lib/release"
    rm -f "$root/usr/lib/half" "$lock"
}
case "$*" in
  *archlinux-keyring) ;;
  "pacman -Su --noconfirm") work pacman ;;
  "pacman -S --needed --noconfirm orca") work added; touch "$root/usr/lib/orca" ;;
  "pacman -Rnsu --noconfirm htop") work removed ;;
  "mkinitcpio -P") head -c %d /dev/urandom > "$root/boot/discovery.efi" ;;
  *) echo "fake-chroot: $*" >&2; exit 8 ;;
esac
""" % UKI)
# The boot loader's own memory: which version it was told to start.
open(f"{T}/bin/bootctl", "w").write(f"""#!/usr/bin/env bash
[ "$1" = set-default ] || exit 1
printf %s "$2" > "{ESP}/default"
""")
for f in ("fake-chroot", "bootctl"):
    os.chmod(f"{T}/bin/{f}", 0o755)

ENV = {**os.environ, "PATH": f"{T}/bin:{os.environ['PATH']}", "DISCOVERY_TOP": TOP, "DISCOVERY_ESP": ESP, "DISCOVERY_STATE": STATE,
       "DISCOVERY_LOGDIR": f"{T}/log", "DISCOVERY_RUN": RUN, "DISCOVERY_NO_MOUNT": "1", "DISCOVERY_FAKE_EFI": "1", "DISCOVERY_CHROOT": f"{T}/bin/fake-chroot",
       "DISCOVERY_ARCHIVE": f"file://{T}/archive", "DISCOVERY_NEWS_URL": f"file://{T}/none", "DISCOVERY_YES": "1", "DISCOVERY_EXPLICIT": f"{T}/explicit"}
ENV.pop("DISCOVERY_NO_EFI", None)
open(f"{T}/explicit", "w").write("base\nhtop\n")

# ---------------------------------------------------------------- the drive

lock = open("/tmp/loop.lock", "w")


def mount(img=IMG):
    fcntl.flock(lock, fcntl.LOCK_EX)
    sh("mount", "-o", "loop,commit=300", img, TOP)


def umount():
    for _ in range(50):
        if subprocess.run(["umount", TOP], capture_output=True).returncode == 0:
            break
        time.sleep(0.1)
    fcntl.flock(lock, fcntl.LOCK_UN)


def read(p, default=""):
    try:
        return open(p).read()
    except OSError:
        return default


def state():
    return json.loads(read(f"{STATE}/state.json") or "{}")


def versions():
    return sorted(os.listdir(f"{TOP}/@sys"))


def entries():
    """name -> (version, tries left, waiting)"""
    out = {}
    for n in os.listdir(LINUX):
        m = re.fullmatch(r"discovery-(\d{8}\.\d{6})(?:\+(\d+)(?:-\d+)?)?\.efi(\.staged)?", n)
        if m:
            out[n] = (m[1], None if m[2] is None else int(m[2]), bool(m[3]))
    return out


def run(*a, booted, ok=True, env=None, **k):
    r = subprocess.run([BIN, *a], env={**ENV, "DISCOVERY_BOOTED": booted, **(env or {})}, capture_output=True, text=True, stdin=subprocess.DEVNULL, **k)
    if ok and r.returncode != 0:
        raise Fault(f"'discovery {' '.join(a)}' failed: {(r.stderr or r.stdout).strip()[-300:]}")
    return r


class Fault(Exception):
    pass


def need(cond, what):
    if not cond:
        raise Fault(what)


def entry_whole(name, vid):
    root = f"{TOP}/@sys/{vid}/boot/discovery.efi"
    try:
        return os.path.getsize(f"{LINUX}/{name}") >= UKI and open(root, "rb").read() == open(f"{LINUX}/{name}", "rb").read(UKI)
    except OSError:
        return False


CURRENT = [V3]  # what runs


def boot():
    """What systemd-boot does: the version it was told to start, else the
    newest whose tries are not used up. A file that is no program at all is
    not in its list. Returns the version that runs."""
    ents = {n: e for n, e in entries().items() if not e[2] and os.path.getsize(f"{LINUX}/{n}") > 0}
    need(ents, "nothing to start is left on the boot partition")
    told = read(f"{ESP}/default")
    pick = [n for n, e in ents.items() if told == f"discovery-{e[0]}.efi"]
    if not pick:
        ordered = sorted(ents, key=lambda n: (ents[n][1] != 0, ents[n][0]), reverse=True)
        pick = ordered[:1]
    name = pick[0]
    vid, tries, _ = ents[name]
    root = f"{TOP}/@sys/{vid}"
    need(os.path.isdir(root), f"the boot loader starts {name}, whose system copy is gone")
    need(entry_whole(name, vid), f"the boot loader starts {name}, which is not that version's startup image")
    need(read(f"{root}/etc/discovery/version").strip() == vid and f"subvol=@sys/{vid}" in read(f"{root}/etc/kernel/cmdline"), f"{vid} was started and does not know its own name")
    need(not os.path.exists(f"{root}/usr/lib/half"), f"{vid} was started with packages half installed")
    if tries is not None:  # this start was fine: the boot loader stops counting
        os.rename(f"{LINUX}/{name}", f"{LINUX}/discovery-{vid}.efi")
    shutil.rmtree(RUN, ignore_errors=True)
    os.makedirs(RUN)
    CURRENT[0] = vid
    return vid


def clean():
    """Nothing is left behind, once a clean-up has run."""
    st, ents, vs = state(), entries(), versions()
    staged = st.get("staged")
    need(not staged or staged in vs, f"the record waits for {staged}, which is not on the drive")
    for v in vs:
        mine = [e for e in ents.values() if e[0] == v]
        need(mine, f"{v} fills the drive and has no startup entry")
        need(v == staged or any(not e[2] for e in mine), f"{v} is left over from a preparation that was cut short")
        need(len(mine) == 1, f"{v} has more than one startup entry: {sorted(n for n, e in ents.items() if e[0] == v)}")
    for n, e in ents.items():
        need(e[0] in vs, f"the startup entry {n} has no system copy")
        need(not e[2] or e[0] == staged, f"{n} waits for nothing")
    need(sorted(m["id"] for m in st["versions"]) == vs, "the record and the drive do not list the same versions")
    for b in os.listdir(f"{STATE}/etc-base") if os.path.isdir(f"{STATE}/etc-base") else []:
        need(b == staged, f"the settings kept for {b} are left over")
    for f in os.listdir(LINUX):
        need(f in ents, f"{f} is left on the boot partition")


# ---------------------------------------------------------------- situations

def make_base():
    """A computer in use: three versions, the first pinned as the original."""
    sh("truncate", "-s", "12G", IMG)
    sh("mkfs.btrfs", "-q", "-f", IMG)
    mount()
    for s in ("@sys", "@var", f"@sys/{V1}"):
        sh("btrfs", "subvolume", "create", f"{TOP}/{s}")
    r = f"{TOP}/@sys/{V1}"
    for d in ("etc/discovery", "etc/kernel", "etc/pacman.d", "etc/systemd/system", "usr/lib/systemd/system", "usr/lib/modules/6.12", "usr/bin", "usr/lib/discovery/pacman", "usr/share/discovery", "boot"):
        os.makedirs(f"{r}/{d}")
    for f, t in {"etc/fstab": "# fstab\n", "etc/hostname": "allt\n", "etc/pacman.conf": "[options]\n", "etc/passwd": "root:x:0:0::/root:/bin/bash\nal:x:1000:1000:Al:/home/al:/bin/bash\n",
                 "etc/shadow": "root:!:19000::::::\nal:OLD:19000:0:99999:7:::\n", "usr/lib/systemd/systemd": "", "usr/bin/bash": "", "usr/lib/modules/6.12/vmlinuz": "",
                 "usr/share/discovery/enable-units.txt": "old.service\n"}.items():
        open(f"{r}/{f}", "w").write(t)
    old = (today - datetime.timedelta(days=30)).strftime("%Y/%m/%d")
    os.makedirs(STATE)
    prev = None
    for v in (V1, V2, V3):
        r = f"{TOP}/@sys/{v}"
        if prev:
            sh("btrfs", "subvolume", "snapshot", f"{TOP}/@sys/{prev}", r)
        open(f"{r}/etc/discovery/version", "w").write(v + "\n")
        open(f"{r}/etc/discovery/pin", "w").write(old + "\n")
        open(f"{r}/etc/kernel/cmdline", "w").write(f"root=UUID=fff rootflags=subvol=@sys/{v} rw\n")
        open(f"{r}/boot/discovery.efi", "wb").write(os.urandom(UKI))
        shutil.copy(f"{r}/boot/discovery.efi", f"{LINUX}/discovery-{v}.efi")
        prev = v
    open(f"{STATE}/base-packages", "w").write("base\n")
    json.dump({"versions": [{"id": v, "created": 1, "pin": old, "parent": None, "origin": "update"} for v in (V1, V2, V3)], "proven": {v: 1 for v in (V1, V2, V3)},
               "pins": [{"id": V1, "kind": "original", "label": "", "time": 1}]}, open(f"{STATE}/state.json", "w"))
    ov = f"{T}/ov/usr/share/discovery"
    os.makedirs(ov)
    os.makedirs(f"{T}/ov/usr/lib/systemd/system")
    open(f"{ov}/release.json", "w").write('{"version": "99.1", "changes": ["x"]}')
    open(f"{ov}/enable-units.txt", "w").write("old.service\nnew.service\n")
    open(f"{T}/ov/usr/lib/systemd/system/new.service", "w").write("[Service]\nExecStart=/bin/true\n[Install]\nWantedBy=multi-user.target\n")
    sh("tar", "-cf", f"{T}/ov.tar", "-C", f"{T}/ov", "usr")


def prepared():
    run("update", "--force", booted=V3)
    # Settings changed while it waits.
    open(f"{TOP}/@sys/{V3}/etc/hostname", "w").write("samdt\n")
    os.remove(f"{TOP}/@sys/{V3}/etc/pacman.conf")


def failed_update():
    prepared()
    run("finalize", booted=V3)
    v = max(versions())
    os.rename(f"{LINUX}/discovery-{v}+3.efi", f"{LINUX}/discovery-{v}+0-3.efi")


def many_versions():
    """Two more than are kept, so that a clean-up has work."""
    for v in ("20261102.090000", "20261103.090000", "20261104.090000", "20261105.090000"):
        sh("btrfs", "subvolume", "snapshot", f"{TOP}/@sys/{V1}", f"{TOP}/@sys/{v}")
        r = f"{TOP}/@sys/{v}"
        open(f"{r}/etc/discovery/version", "w").write(v + "\n")
        open(f"{r}/etc/kernel/cmdline", "w").write(f"root=UUID=fff rootflags=subvol=@sys/{v} rw\n")
        shutil.copy(f"{r}/boot/discovery.efi", f"{LINUX}/discovery-{v}.efi")
        st = state()
        st["versions"].append({"id": v, "created": 1, "pin": "2026/10/01", "parent": V1, "origin": "update"})
        json.dump(st, open(f"{STATE}/state.json", "w"))


def upgraded():
    run("update", "--add", f"{T}/ov.tar", "--files-only", booted=V3)


def gone_back_and_updated():
    """Gone back to V2 (the boot loader is told so), then an update there."""
    run("back", booted=V3)
    boot()
    run("cleanup", "--after-boot", booted=V2)
    run("update", "--force", booted=V2)


def after_live(kept, first):
    """The prepared update `kept` is in use after at most one more restart."""
    need(kept in versions(), "the prepared update is gone")
    need(first == kept or boot_twice(first) == kept, "the prepared update never starts")
    need(read(f"{TOP}/@sys/{kept}/etc/hostname") == "samdt\n", "a setting changed while the update waited is lost")
    need(not os.path.exists(f"{TOP}/@sys/{kept}/etc/pacman.conf"), "a setting removed while the update waited is back")


def boot_twice(booted):
    run("finalize", booted=booted, ok=False)
    return boot()


def keeps(before, booted):
    need(before["staged"] in versions() and state().get("staged") == before["staged"] or booted == before["staged"], "the prepared update is gone")


def went_back(before, booted):
    # Told or not told yet, but never on the update that was waiting.
    need(booted in (V2, V3), f"{booted} runs after going back")
    if booted == V2:
        need(boot_twice(V2) == V2, "the restart after going back leaves the version gone back to")


def told_of_failure(before, booted):
    run("cleanup", "--after-boot", booted=booted)
    need(before["new"] in state().get("failed", []) and before["new"] in state().get("failed_pins", {}), "nobody is told that the update did not start, and the same packages are prepared again")


def still_pinned(before, booted):
    need([p["id"] for p in state()["pins"]][:1] == [V1], "the original is no longer kept")


def has_new_service(before, booted):
    st = state()
    if st.get("staged"):
        need(os.path.lexists(f"{TOP}/@sys/{st['staged']}/etc/systemd/system/multi-user.target.wants/new.service"), "the new build waits without the services it brings")


NOTHING = lambda *a: None
# name: what comes before, the command cut short, the version running, what must hold after the next start
SITUATIONS = {
    "update": (NOTHING, ["update", "--force"], V3, still_pinned),
    "update over a waiting one": (prepared, ["update", "--force"], V3, still_pinned),
    "upgrade": (NOTHING, ["update", "--add", f"{T}/ov.tar", "--files-only"], V3, has_new_service),
    "upgrade, adding packages": (upgraded, ["stage-packages", "orca"], V3, still_pinned),
    "reset": (NOTHING, ["reset"], V3, still_pinned),
    "switch at shutdown": (prepared, ["finalize"], V3, lambda b, r: after_live(b["staged"], r)),
    "switch after going back": (gone_back_and_updated, ["finalize"], V2, lambda b, r: need(r == b["staged"] or boot_twice(r) == b["staged"], "the prepared update never starts")),
    "cancel": (prepared, ["update", "--cancel"], V3, still_pinned),
    "go back": (NOTHING, ["back"], V3, went_back),
    "go back with an update waiting": (prepared, ["back"], V3, went_back),
    "clean-up": (many_versions, ["cleanup"], V3, still_pinned),
    "clean-up after a good start": (prepared, ["cleanup", "--after-boot"], V3, keeps),
    "clean-up after a failed update": (failed_update, ["cleanup", "--after-boot"], V3, told_of_failure),
    "pin": (NOTHING, ["pin", "before the exam"], V3, still_pinned),
    "unpin": (NOTHING, ["unpin", "1"], V3, NOTHING),
    "startup image rebuilt": (NOTHING, ["publish-startup-image"], V3, still_pinned),
    "package change": (NOTHING, ["guard"], V3, still_pinned),
}


def recover(before, holds):
    """The computer is started after the cut and used on."""
    booted = boot()
    if random.random() < 0.5:  # else it is shut down again before the tidy-up
        run("cleanup", "--after-boot", booted=booted)
    holds(before, booted)
    booted = CURRENT[0]
    run("cleanup", "--after-boot", booted=booted)
    if state().get("staged"):
        # What waited all along is switched to, or was dropped on purpose.
        booted = boot_twice(booted)
        run("cleanup", "--after-boot", booted=booted)
    age_strays()
    run("cleanup", booted=booted)
    clean()
    # The next update works as ever.
    run("update", "--force", booted=booted)
    new = state().get("staged")
    need(new, "the next update prepares nothing")
    run("finalize", booted=booted)
    need(boot() == new, "the next update does not start")
    run("cleanup", "--after-boot", booted=new)
    clean()


def age_strays():
    for f in os.listdir(LINUX):
        if f not in entries():
            os.utime(f"{LINUX}/{f}", (1, 1))


def cut(name, at, img):
    """Run the situation's command up to step `at`. Leaves the drive as it is
    then, the copy a power cut would leave in `img`, and the boot partition of
    each. False: the command ended before that step."""
    _, cmd, booted, _ = SITUATIONS[name]
    steps = f"{T}/steps"
    open(steps, "w").close()
    env = {**ENV, "DISCOVERY_BOOTED": booted, "DISCOVERY_CUT_LOG": steps, "DISCOVERY_CUT_AT": str(at), "DISCOVERY_WHAT": "pacman -S x", "DISCOVERY_UKI": f"{TOP}/@sys/{V3}/boot/discovery.efi"}
    p = subprocess.Popen([BIN, *cmd], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
    _, status = os.waitpid(p.pid, os.WUNTRACED)
    p.returncode = 0
    if not os.WIFSTOPPED(status):
        return None
    last = (read(steps).strip().splitlines() or ["at the start"])[-1]
    sh("cp", "--sparse=always", IMG, img)
    shutil.rmtree(f"{T}/esp-cut", ignore_errors=True)
    shutil.copytree(ESP, f"{T}/esp-cut")
    loose = set()
    for line in read(steps).splitlines():
        what = line.split(" ", 1)[1]
        for word, act in (("moved, not settled: ", loose.add), ("in place, not settled: ", loose.add), ("settled: ", loose.discard)):
            if what.startswith(word):
                act(what[len(word):])
                break
    for f in loose:
        c = f.replace(ESP, f"{T}/esp-cut", 1)
        if f.startswith(ESP) and os.path.exists(c):
            open(c, "w").close()
    try:
        os.killpg(p.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    try:
        os.waitpid(p.pid, 0)
    except ChildProcessError:
        pass
    return last if at != "pacman" and at != "added" else "while the package manager was at work"


def put(src, dst):
    shutil.rmtree(dst, ignore_errors=True)
    shutil.copytree(src, dst)


faults, tried = [], 0
try:
    make_base()
    sh("sync", "-f", TOP)
    umount()
    os.rename(IMG, f"{T}/base.img")
    put(ESP, f"{T}/esp-base")
    for name, (before, cmd, booted, holds) in SITUATIONS.items():
        if args.only and args.only not in name:
            continue
        sh("cp", "--sparse=always", f"{T}/base.img", IMG)
        put(f"{T}/esp-base", ESP)
        mount()
        shutil.rmtree(RUN, ignore_errors=True)
        CURRENT[0] = booted
        before()
        was = {"staged": state().get("staged"), "new": max(versions())}
        if name == "startup image rebuilt":
            open(f"{TOP}/@sys/{V3}/boot/discovery.efi", "wb").write(os.urandom(UKI))
        sh("sync", "-f", TOP)
        umount()
        os.rename(IMG, f"{T}/ready.img")
        put(ESP, f"{T}/esp-ready")
        n, at, first = 0, 1, len(faults)
        todo = (["pacman"] if "update" in cmd and "--add" not in cmd and "--cancel" not in cmd else ["added"] if "stage-packages" in cmd else ["removed"] if "reset" in cmd else [])
        while True:
            step = todo.pop() if todo else at
            sh("cp", "--sparse=always", f"{T}/ready.img", IMG)
            put(f"{T}/esp-ready", ESP)
            shutil.rmtree(RUN, ignore_errors=True)
            mount()
            CURRENT[0] = booted
            where = cut(name, step, f"{T}/cut.img")
            if where is None:
                umount()
                if step == at:
                    break
                continue
            n += 1
            for how in ("killed", "power cut"):
                if how == "power cut":
                    umount()
                    os.replace(f"{T}/cut.img", IMG)
                    put(f"{T}/esp-cut", ESP)
                    mount()
                tried += 1
                random.seed(f"{name} {step} {how}")
                CURRENT[0] = booted
                try:
                    if how == "killed" and not name.startswith("switch") and random.random() < 0.3:
                        # Not restarted: the same command is simply given again.
                        run(*cmd, booted=booted, ok=False, env={"DISCOVERY_UKI": f"{TOP}/@sys/{V3}/boot/discovery.efi", "DISCOVERY_WHAT": "x"})
                    recover(was, holds)
                except (Fault, subprocess.CalledProcessError, OSError, KeyError) as e:
                    faults.append((name, how, where, str(e)))
                    print(f"  FAULT {name}, {how} at step {step} ({where.replace(T, '')}): {e}", flush=True)
            umount()
            if step == at:
                at += args.every
            if len(faults) >= 10 and not args.keep_going:
                break
        print(f"  {'ok   ' if len(faults) == first else 'FAIL '} {name}: cut short at {n} places, {len(faults) - first} faults", flush=True)
        if len(faults) >= 10 and not args.keep_going:
            break
finally:
    subprocess.run(["umount", TOP], capture_output=True)
    if not os.environ.get("KEEP"):
        shutil.rmtree(T, ignore_errors=True)
print()
if faults:
    sys.exit(f"{len(faults)} of {tried} tries left something wrong.")
print(f"All {tried} cuts came right again.")
