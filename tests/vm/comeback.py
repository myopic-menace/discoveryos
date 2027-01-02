"""A computer that always comes back, for tests/vm/run.py: updates from old
builds, updates cut off by the power, the internet or a full drive, versions
that do not start in ways that say nothing, and a damaged drive put right
from the USB stick.
"""
import difflib
import json
import random
import re
import subprocess
import time
from types import SimpleNamespace

from machine import Trouble
from run import CURL, PW, WEB, desk, fixes


def bad_lines(out, n=1500):
    return out.strip()[-n:]


def whole(r, when):
    """Nothing half done is left: the list of programs, the record and the startup menu agree."""
    db = r.m.run("pacman -Dk 2>&1 | tail -5; ls /usr/lib/discovery/pacman/db.lck 2>/dev/null", wait=200)[1].strip()
    r.expect("No database errors" in db and "db.lck" not in db, f"the list of programs is sound {when} {db[-400:]}")
    r.m.run("discovery >/dev/null")
    there = r.m.ok("ls /run/discovery/top/@sys").split()
    st, menu = r.state(), r.entries()
    for v in there:
        if v == st["staged"] or v == st.get("unfinished"):
            continue
        r.expect(any(v in e and not e.endswith(".staged") for e in menu), f"version {v} can be started {when} {menu}")


def put_upgrade(r):
    """This branch's upgrade file, as if downloaded in the browser."""
    r.m.ok(f"install -d -o test -g test /home/test/Downloads && {CURL} {WEB}/upgrade.tar.gz -o /home/test/Downloads/discovery-upgrade-build9.999.tar.gz && chown test:test /home/test/Downloads/*", wait=200)


def s_old(r):
    """An older release, a year of habits behind it, brought straight to this build, back again, and forward."""
    r.a.installer = None
    for n in range(3):
        try:
            r.install()
            break
        except Trouble as e:
            if n == 2 or "installed in" not in str(e):
                raise
            r.say("the old installer stopped, once more")
            r.m.pull_plug()
    import shutil
    shutil.copy("/usr/share/OVMF/OVMF_VARS_4M.fd", r.m.vars)
    r.boot()
    r.make_files()
    old, was = r.version(), r.build()
    r.say(f"installed: {was}")
    r.m.ok("echo 'Defaults:test !authenticate' > /etc/sudoers.d/zz-vm && chmod 440 /etc/sudoers.d/zz-vm")
    # Something of the person's own: a program, a service switched off, a pinned version.
    code, out = r.m.run("pacman -Sy --noconfirm --needed cowsay 2>&1", wait=400)
    r.say(f"a program of one's own: {code} {bad_lines(out, 200)}")
    own = code == 0
    put_upgrade(r)
    # Not in its help: ours is not signed, and builds since 5.84 refuse that.
    unsigned = r.m.run("grep -q -- --unsigned /usr/bin/discovery")[0] == 0
    file = "/home/test/Downloads/discovery-upgrade-build9.999.tar.gz"
    code, out = r.m.run(f"runuser -l test -c 'echo install | discovery upgrade {file} --yes {'--unsigned' if unsigned else ''}' 2>&1", wait=1500)
    print(out[-3500:])
    r.check(code == 0, f"{was} upgrades to this build")
    r.restart()
    now = r.build()
    r.check(r.version() != old and now != was, f"this build runs: {now}")
    r.files_ok("after the upgrade")
    fixes(r, "after the upgrade")
    whole(r, "after the upgrade")
    if own:
        r.expect(r.m.run("command -v cowsay")[0] == 0, "the person's own program is still there")
    r.m.ok("discovery cleanup --after-boot", wait=300)
    r.healthy("after the clean-up")
    new = r.version()
    # Back: the old build reads what this one wrote.
    print(r.m.ok("discovery back"))
    r.restart()
    r.check(r.version() == old, f"going back starts {was} again")
    r.files_ok("after going back")
    # (Not its health check: old ones had faults of their own.)
    r.expect(not r.m.run("systemctl --failed --plain --no-legend --no-pager")[1].strip(), "nothing failed to start after going back")
    code, out = r.m.run("discovery", wait=100)
    r.expect(code == 0 and "panicked" not in out, f"the old build lists its versions {bad_lines(out, 400)}")
    r.m.run("discovery cleanup --after-boot", wait=300)
    # And once more, this time by the old build's weekly kind of update first.
    put_upgrade(r)
    code, out = r.m.run(f"runuser -l test -c 'echo install | discovery upgrade {file} --yes {'--unsigned' if unsigned else ''}' 2>&1", wait=1500)
    r.check(code == 0, f"it upgrades a second time {'' if code == 0 else bad_lines(out)}")
    r.restart()
    r.check(r.version() not in (old, new) and r.build() == now, "this build runs again")
    code, out = r.m.run("discovery update --latest --anyway 2>&1", wait=1500)
    r.check(code == 0, f"and its own update works {'' if code == 0 else bad_lines(out)}")
    if r.state()["staged"]:
        r.restart()
    r.files_ok("at the end")
    r.healthy("at the end")
    whole(r, "at the end")


def on_this_build(r):
    r.install()
    r.boot()
    r.make_files()
    r.fetch_upgrade()
    new = r.stage()
    r.restart()
    r.check(r.version() == new, "this build runs")
    r.m.ok("discovery cleanup --after-boot", wait=300)


PACKAGES = "discovery update --latest --anyway"


def s_net_drops(r):
    """The internet goes while an update or a new build comes in: it ends by itself, says so plainly, and the next go works."""
    on_this_build(r)
    here = r.version()
    # Slow enough to be cut: about 25 Mbit.
    r.m.ok("nft 'add table inet vmtest; add chain inet vmtest in { type filter hook input priority 10; }; add rule inet vmtest in iifname != lo meta l4proto tcp limit rate over 5 mbytes/second burst 2 mbytes drop'")
    rng = random.Random(r.a.seed)

    def link(up):
        r.m.qmp("set_link", name="net0", up=up)

    def go(what, cmd, gone_after, back_after=None, longest=900):
        r.m.ok("rm -f /run/go.*")
        r.m.tell(f"( {cmd} ) < /dev/null > /run/go.log 2>&1; echo $? > /run/go.code")
        t = time.time()
        time.sleep(gone_after)
        link(False)
        cut = time.time()
        if back_after is not None:
            time.sleep(back_after)
            link(True)
        # The helper does one thing at a time: an answer means that it ended.
        try:
            out = r.m.run("cat /run/go.log; echo \"ended $(cat /run/go.code)\"", wait=longest)[1]
        finally:
            link(True)
        took = time.time() - cut
        code = int(out.rsplit("ended ", 1)[1])
        r.say(f"{what}: the internet went after {cut - t:.0f} s" + (f", back {back_after} s later" if back_after is not None else "") + f"; it ended {took:.0f} s after with {code}:\n{bad_lines(out, 900)}")
        return code, out, took

    def online():
        r.m.ok("for n in $(seq 90); do curl -fsI --max-time 5 https://archive.archlinux.org/ >/dev/null && exit 0; sleep 1; done; exit 1", wait=600)

    for n in range(4):
        code, out, took = go("the packages", PACKAGES, rng.uniform(2, 45))
        st = r.state()
        r.expect(took < 500, f"it gives up by itself ({took:.0f} s)")
        if code:
            r.expect(not st["staged"] and not st.get("unfinished"), f"nothing half done waits {st['staged']} {st.get('unfinished')}")
            r.expect("internet" in out.lower(), "it says that the internet is the reason")
        online()
        r.m.run("discovery update --cancel", wait=200)
        whole(r, f"after the internet went ({n + 1})")
    code, out, took = go("the packages, with the internet back soon", PACKAGES, 12, 15)
    r.expect(code == 0, "a short break does not stop it")
    online()
    r.m.run("discovery update --cancel", wait=200)
    # A new build from GitHub, for a computer that says it is older.
    r.m.ok("echo 'Defaults:test !authenticate' > /etc/sudoers.d/zz-vm && chmod 440 /etc/sudoers.d/zz-vm; "
           "sed '0,/\"version\": *\"[^\"]*\"/s//\"version\": \"5.1\"/' /usr/share/discovery/release.json > /run/older.json; mount --bind /run/older.json /usr/share/discovery/release.json")
    for gone, back in ((3, None), (8, None), (6, 20), (25, None)):
        code, out, took = go("a new build", "runuser -l test -c 'discovery upgrade --yes --online'", gone, back)
        r.expect(took < 500, f"it gives up by itself ({took:.0f} s)")
        if back:
            r.expect(code == 0, "a short break does not stop the new build")
        elif code:
            r.expect(not r.state()["staged"], "nothing half done waits")
            r.expect("internet" in out.lower(), "it says that the internet is the reason")
        online()
        r.m.run("discovery update --cancel", wait=200)
    r.m.ok("umount /usr/share/discovery/release.json")
    # Then a whole one.
    r.m.ok("nft delete table inet vmtest")
    code, out = r.m.run(PACKAGES + " 2>&1", wait=1500)
    r.check(code == 0, f"with the internet there, the update works {'' if code == 0 else bad_lines(out)}")
    if r.state()["staged"]:
        r.restart()
        r.check(r.version() != here, "and starts")
    r.files_ok("at the end")
    r.healthy("at the end")
    whole(r, "at the end")


def s_package_cuts(r):
    """The power goes while new packages from Arch come in."""
    on_this_build(r)
    r.m.ok("sync")
    t = time.time()
    code, out = r.m.run(PACKAGES + " 2>&1", wait=1500)
    r.check(code == 0, f"once without a cut {'' if code == 0 else bad_lines(out)}")
    if not r.state()["staged"]:
        r.say("Arch has nothing newer: no packages to cut")
        return
    r.m.ok("discovery update --cancel; sync", wait=200)
    t = time.time()
    r.m.ok(PACKAGES, wait=1500)
    long = time.time() - t
    r.m.ok("discovery update --cancel; sync", wait=200)
    r.say(f"it takes {long:.0f} s with everything downloaded")
    rng = random.Random(r.a.seed)
    n, end = 0, r.t0 + r.a.minutes * 60
    while n < 3 or time.time() < end:
        n += 1
        if n % 3 == 1:
            # Once more with downloads.
            r.m.ok("rm -rf /var/cache/pacman/pkg/*; sync")
        r.m.tell(PACKAGES + " > /var/tmp/up.log 2>&1")
        wait = rng.uniform(1, long * 1.05)
        time.sleep(wait)
        r.m.pull_plug()
        r.say(f"cut {n}: {wait:.0f} s in")
        r.boot()
        r.files_ok(f"after cut {n}")
        r.healthy(f"after cut {n}")
        whole(r, f"after cut {n}")
        r.m.run("discovery update --cancel", wait=200)
    code, out = r.m.run(PACKAGES + " 2>&1", wait=1500)
    r.check(code == 0, f"the next update works {'' if code == 0 else bad_lines(out)}")
    r.restart()
    r.healthy("after the last update")
    whole(r, "after the last update")


def s_left_midway(r):
    """Someone switches the computer off from the menu while an update comes in: nothing half done starts, and the next go works."""
    on_this_build(r)
    t = time.time()
    r.m.ok(PACKAGES, wait=1500)
    long = time.time() - t
    r.m.ok("discovery update --cancel; sync", wait=200)
    r.say(f"an update takes {long:.0f} s")
    rng = random.Random(r.a.seed)
    for n in range(8):
        if n % 3 == 0:
            r.m.ok("rm -rf /var/cache/pacman/pkg/*; sync")
        r.m.tell(f"systemd-run --quiet --collect --unit=vmtest-update sh -c '{PACKAGES} > /var/tmp/up.log 2>&1'")
        wait = rng.uniform(1, long * 1.05)
        time.sleep(wait)
        t = time.time()
        r.m.off()
        r.say(f"{n + 1}: switched off {wait:.0f} s in; that took {time.time() - t:.0f} s")
        r.expect(time.time() - t < 100, "switching off does not take for ever")
        r.boot()
        st = r.state()
        r.say(f"runs {r.version()}; waiting: {st['staged']}, unfinished: {st.get('unfinished')}")
        r.files_ok(f"after switching off ({n + 1})")
        r.healthy(f"after switching off ({n + 1})")
        whole(r, f"after switching off ({n + 1})")
        r.m.run("discovery update --cancel", wait=200)
    code, out = r.m.run(PACKAGES + " 2>&1", wait=1500)
    r.check(code == 0, f"the next update works {'' if code == 0 else bad_lines(out)}")
    r.restart()
    r.healthy("at the end")
    whole(r, "at the end")


def s_asleep_midway(r):
    """The computer falls asleep while an update comes in, and wakes up half a minute later."""
    r.m.light_sleep = True
    on_this_build(r)
    here = r.version()
    r.m.ok("rm -rf /var/cache/pacman/pkg/*; sync")
    r.m.ok(f"systemd-run --quiet --unit=vmtest-update -p RemainAfterExit=yes sh -c '{PACKAGES} > /var/tmp/up.log 2>&1; echo $? > /var/tmp/up.code'; rm -f /var/tmp/up.code")
    time.sleep(4)
    r.say("it can sleep: " + r.m.ok("cat /sys/power/state /sys/power/mem_sleep").strip().replace("\n", "; "))
    # Straight to the kernel, as little else helps here: the lid of a laptop
    # also closes in spite of an update's wish to stay awake.
    r.m.tell("rtcwake -v -m freeze -s 30 > /var/tmp/sleep.log 2>&1")
    time.sleep(40)
    try:
        r.m.qmp("system_wakeup")
    except Trouble:
        pass  # awake by its own clock
    # The first words after waking can get lost on the way.
    for go in range(6):
        time.sleep(5)
        try:
            r.m.run("true", wait=15)
            break
        except Trouble:
            r.check(go < 5, "it wakes up again")
    print(r.m.run("cat /var/tmp/sleep.log; dmesg | tail -25")[1])
    r.expect("suspend exit" in r.m.run("dmesg")[1], "it was asleep")
    r.say("meanwhile: " + r.m.run("cat /var/tmp/up.code 2>/dev/null || tail -c 300 /var/tmp/up.log")[1].strip())
    r.m.run("for n in $(seq 600); do [ -s /var/tmp/up.code ] && break; sleep 1; done", wait=700)
    r.expect(r.m.run("cat /var/tmp/up.code")[1].strip() == "0", "the update goes on after sleeping " + bad_lines(r.m.run("tail -c 1500 /var/tmp/up.log")[1]))
    if r.state()["staged"]:
        r.restart()
        r.check(r.version() != here, "and starts")
    r.healthy("at the end")
    whole(r, "at the end")


def s_little_things(r):
    """No room on the startup partition; a clock that lost its time; the startup partition damaged."""
    on_this_build(r)
    r.m.ok("mountpoint -q /efi || mount /efi; mount -o remount,rw /efi; free=$(df --output=avail -m /efi | tail -1); dd if=/dev/zero of=/efi/other-system.img bs=1M count=$((free - 30)) 2>/dev/null; sync; true")
    code, out = r.m.run(PACKAGES + " 2>&1", wait=900)
    r.say(f"with a full startup partition it ended with {code}:\n{bad_lines(out, 900)}")
    r.expect(code == 0 or "startup partition" in out, "it works, or says what is full")
    r.m.run("discovery update --cancel", wait=200)
    r.restart()
    r.expect("startup partition is nearly full" in r.m.run("discovery doctor", wait=180)[1], "the health check notices it")
    r.m.ok("mountpoint -q /efi || mount /efi; mount -o remount,rw /efi; rm -f /efi/other-system.img; sync")
    # The clock's battery is empty: it starts in 2001, first without the internet.
    r.m.off()
    r.say("starting with an empty clock battery")
    r.network = False
    r.m.start(network=False, extra=["-rtc", "base=2001-01-01T00:00:00"])
    r.booted()
    r.say("the clock says " + r.m.ok("date").strip())
    r.files_ok("with a wrong clock")
    r.healthy("with a wrong clock")
    r.m.off()
    r.network = True
    r.m.start(extra=["-rtc", "base=2001-01-01T00:00:00"])
    r.booted()
    r.m.ok("for n in $(seq 120); do [ $(date +%Y) -ge 2026 ] && timedatectl | grep -q 'synchronized: yes' && exit 0; sleep 1; done; true", wait=200)
    r.say("with the internet it says " + r.m.ok("date").strip())
    s = r.stage()
    r.m.off()
    r.m.start(extra=["-rtc", "base=2001-01-01T00:00:00"])
    r.booted()
    r.check(r.version() == s, "an update starts all the same")
    r.healthy("after an update with a wrong clock")
    r.restart()
    # The startup partition's own list of files is hurt, as when a phone cable or a cut hits it.
    r.m.ok("umount /efi 2>/dev/null; esp=$(blkid -t TYPE=vfat -o device | head -1); python3 -c \"import sys;f=open(sys.argv[1],'r+b');f.seek(65);b=f.read(1)[0];f.seek(65);f.write(bytes([b|1]))\" $esp; sync")
    r.restart()
    r.healthy("after the startup partition was not closed properly")
    s = r.stage()
    r.restart()
    r.check(r.version() == s, "updates still work")
    r.healthy("at the end")


def s_full_packages(r):
    """The drive fills up while new packages come in, and an update is asked for with no room."""
    on_this_build(r)
    for n, left in enumerate((1500, 400)):
        # Room to begin, then only this many MB while the packages go in.
        r.m.ok("discovery >/dev/null; rm -rf /var/cache/pacman/pkg/*; sync")
        r.m.ok("n0=$(ls /run/discovery/top/@sys | wc -l); (while [ \"$(ls /run/discovery/top/@sys | wc -l)\" = \"$n0\" ]; do sleep 0.1; done; "
               f"free=$(df --output=avail -m / | tail -1); fallocate -l $((free - {left}))M /home/test/filler; sync) > /dev/null 2>&1 &")
        code, out = r.m.run(PACKAGES + " 2>&1", wait=1500)
        st = r.state()
        r.say(f"with {left} MB left it ended with {code}; waiting: {st['staged']}\n{bad_lines(out, 1200)}")
        if code:
            r.expect("full" in out.lower() or "space" in out.lower() or "room" in out.lower(), "it says that the drive is full")
            r.expect(not st["staged"] and not st.get("unfinished"), "nothing half done waits")
        whole(r, f"on a full drive ({left} MB)")
        r.m.run("discovery update --cancel", wait=200)
        r.restart()
        r.files_ok("on a full drive")
        r.m.ok("rm -f /home/test/filler*; sync", wait=200)
    r.m.ok("free=$(df --output=avail -m / | tail -1); fallocate -l $((free - 3000))M /home/test/filler; sync")
    code, out = r.m.run(PACKAGES + " 2>&1", wait=300)
    r.say(f"asked with 3 GB free: {code} {bad_lines(out, 500)}")
    r.expect(code != 0 and "free" in out.lower(), "with no room it says so and does not begin")
    r.m.ok("rm -f /home/test/filler*; sync", wait=200)
    code, out = r.m.run(PACKAGES + " 2>&1", wait=1500)
    r.check(code == 0, f"with room again it works {'' if code == 0 else bad_lines(out)}")
    r.restart()
    r.healthy("after making room")
    whole(r, "after making room")


# Versions that fail without a word. {root}: the waiting version, {image}: its startup image.
HANG = ("printf '[Unit]\\nBefore=display-manager.service cosmic-greeter.service\\n[Service]\\nType=oneshot\\nTimeoutStartSec=infinity\\nExecStart=/usr/bin/sleep infinity\\n"
        "[Install]\\nWantedBy=graphical.target\\n' > {root}/etc/systemd/system/vmtest-hang.service && systemctl --root={root} enable vmtest-hang.service")
SILENT = {
    "hang": ("something in it waits for ever, before the sign-in screen", HANG),
    "kernel": ("its startup image is damaged in the middle", "dd if=/dev/urandom of={image} bs=1M seek=6 count=3 conv=notrunc 2>/dev/null"),
    "image": ("its startup image is no program at all", "dd if=/dev/urandom of={image} bs=1M count=1 conv=notrunc 2>/dev/null"),
    "drivers": ("its first programs are gone", "rm -rf {root}/usr/lib/systemd/systemd* {root}/usr/lib/ld-linux-x86-64.so.2"),
}


def silent(what):
    def go(r):
        on_this_build(r)
        old = r.version()
        new = r.stage()
        why, cmd = SILENT[what]
        r.m.ok("discovery >/dev/null; mount -o remount,rw /efi 2>/dev/null; " + cmd.format(root=f"/run/discovery/top/@sys/{new}", image=f"/efi/EFI/Linux/discovery-{new}.efi.staged") + "; sync")
        r.m.off()
        held = tries = 0
        r.m.start()
        t = time.time()
        while True:
            tries += 1
            r.check(tries <= 8, f"start {tries} ({why})")
            try:
                r.m.up(password=PW, wait=420)
            except Trouble as e:
                # Nothing moved for seven minutes: a person would hold the power button.
                held += 1
                r.say(f"start {tries}: stuck ({str(e)[:80]}); the power button")
                r.m.shot(f"stuck-{tries}")
                r.m.pull_plug()
                r.m.start()
                continue
            v = r.version()
            r.say(f"start {tries} at {time.time() - t:.0f} s: {'the old' if v == old else 'the new'} version runs")
            if v == old:
                break
            # Does it restart by itself?
            heard = r.m.wait_for("@ASK", "@HELLO", wait=480)
            if heard:
                # The next start: "up" hears it once more.
                r.m.buf = heard.encode() + b"\n" + r.m.buf
                continue
            held += 1
            r.m.shot(f"waits-{tries}")
            print(r.m.run("systemctl list-jobs --no-pager | head; systemctl status --no-pager discovery-health | head -20; ls /efi/EFI/Linux")[1])
            r.say(f"start {tries}: nothing happens; the power button")
            r.m.pull_plug()
            r.m.start()
        r.settled()
        r.expect(held == 0, f"back on the old version without anyone holding the power button ({held} times, {tries} starts, {time.time() - t:.0f} s): {why}")
        r.files_ok("after a version that did not start")
        r.healthy("after a version that did not start")
        if what == "image":
            # The boot loader leaves out a file it can't read. It's put back from the version's own copy.
            r.m.ok("discovery cleanup --after-boot", wait=300)
            r.restart()
            r.check(r.version() == new, "its startup image is put back, and the update starts after all")
            r.healthy("after the image was put back")
            return
        r.check("did not start properly" in r.m.run("discovery failed-update")[1], "it says that the update did not start")
        r.m.ok("discovery cleanup --after-boot", wait=300)
        r.check(not any(new in e for e in r.entries()), "the version that did not start is gone")
        newer = r.stage()
        r.restart()
        r.check(r.version() == newer, "the next update starts")
        r.healthy("after the next update")
        whole(r, "after the next update")
    go.__doc__ = f"A version that fails without a word: {SILENT[what][0]}. The computer has to go back by itself."
    return go


def s_bad_session(r):
    """A version with a sign-in screen whose desktop is gone the moment someone signs in: after three goes the old one comes back."""
    on_this_build(r)
    old = r.version()
    new = r.stage()
    r.m.ok("discovery >/dev/null; printf '#!/bin/sh\\nsleep 2\\nexit 1\\n' > /run/discovery/top/@sys/" + new + "/usr/bin/cosmic-session; sync")
    r.restart()
    r.check(r.version() == new, "the version with the broken desktop runs")
    for n in range(8):
        try:
            time.sleep(12)
            r.m.type(PW + "\n")
            r.say(f"signed in ({n + 1})")
            time.sleep(4)
            r.m.shot(f"signed-in-{n + 1}")
            # It starts over when it has seen enough.
            heard = r.m.wait_for("@ASK", wait=12)
        except Trouble:
            heard = None
        if heard:
            r.m.buf = heard.encode() + b"\n" + r.m.buf
            break
    else:
        print(r.m.run("journalctl -b --no-pager -u discovery-desk-watch -u greetd -u display-manager | tail -40; cat /run/systemd/sessions/*; ls /efi/EFI/Linux")[1])
        r.check(False, "the computer leaves the version with the broken desktop")
    r.booted()
    r.check(r.version() == old, "the version before is back")
    r.files_ok("after a broken desktop")
    r.healthy("after a broken desktop")
    r.check("did not start properly" in r.m.run("discovery failed-update")[1], "it says that the update did not start")
    r.m.ok("discovery cleanup --after-boot", wait=300)
    r.check(not any(new in e for e in r.entries()), "the broken version is gone")
    # In a good one it stops watching once someone has worked in it.
    time.sleep(5)
    r.m.type(PW + "\n")
    time.sleep(200)
    r.m.shot("old-desktop")
    r.expect(old in r.m.run("cat /var/lib/discovery/desk-good")[1], "a desktop that stays speaks for its version")
    r.expect(r.m.run("systemctl is-active discovery-desk-watch")[1].strip() == "inactive", "and the watching ends")


def s_damaged_record(r):
    """The record of versions is damaged or gone: updates, going back and Repair go on."""
    on_this_build(r)
    good = r.state()
    for name, cmd in (("empty", ": > {f}"), ("full of zeros", "truncate -s 0 {f}; truncate -s 700 {f}"), ("cut short", "truncate -s 120 {f}"), ("gone", "rm {f}")):
        r.say(f"-- the record is {name}")
        before = r.version()
        r.m.ok(cmd.format(f="/var/lib/discovery/state.json") + "; sync")
        r.restart()
        r.check(r.version() == before, "the same version starts")
        code, out = r.m.run("discovery cleanup --after-boot 2>&1; discovery 2>&1", wait=300)
        print(bad_lines(out))
        r.expect("damaged" not in out, "its versions can be listed")
        r.healthy(f"with a record that was {name}")
        code, out = r.m.run("/usr/bin/discovery update --add /var/tmp/up/overlay.tar --files-only 2>&1", wait=900)
        r.expect(code == 0, f"an update is prepared {'' if code == 0 else bad_lines(out, 500)}")
        if code == 0:
            new = r.state()["staged"]
            r.restart()
            r.check(r.version() == new, "and starts")
            r.expect(r.m.run("discovery back")[0] == 0, "going back is possible")
            r.restart()
            r.check(r.version() == before, "and works")
            r.healthy("after going back")
        else:
            r.m.ok(f"cat > /var/lib/discovery/state.json <<'END'\n{json.dumps(good)}\nEND")
        whole(r, f"with a record that was {name}")
    # The note of the package date, without which no update can be made.
    r.m.ok("mount -o remount,rw / 2>/dev/null; : > /etc/discovery/pin; sync")
    code, out = r.m.run("/usr/bin/discovery update --add /var/tmp/up/overlay.tar --files-only 2>&1", wait=900)
    r.expect(code == 0, f"an update is prepared with an empty package date {'' if code == 0 else bad_lines(out, 500)}")


OPEN = f"printf %s '{PW}' | cryptsetup open --key-file - /dev/nvme0n1p2 harm"


def repair(r, what, wait=300):
    code, out = r.m.run(f"printf %s '{PW}' | {r.installer} --repair {what}", wait=wait)
    r.say(f"Repair, {what}: {code} {bad_lines(out, 900)}")
    return code, out


class Look:
    """Reads the words on the screen and presses them, as a person would."""

    def __init__(self, r):
        self.r, self.m = r, r.m

    def find(self, phrase):
        path = self.m.shot("look")
        want = [re.sub(r"\W", "", w.lower()) for w in phrase.split()]
        for invert, psm in (([], "11"), ([], "6"), (["-negate"], "11"), ([], "3")):
            subprocess.run(["convert", path, "-colorspace", "Gray", *invert, "-resize", "300%", "-normalize", "/tmp/look.png"], check=True)
            tsv = subprocess.run(["tesseract", "/tmp/look.png", "-", "--psm", psm, "tsv"], capture_output=True, text=True).stdout
            words = [w for w in (line.split("\t") for line in tsv.splitlines()[1:]) if len(w) == 12 and w[11].strip()]
            for i in range(len(words) - len(want) + 1):
                part = words[i:i + len(want)]
                near = all(abs(int(w[7]) - int(part[0][7])) < 40 for w in part)
                if near and all(difflib.SequenceMatcher(None, a, re.sub(r"\W", "", w[11].lower())).ratio() > 0.8 for a, w in zip(want, part)):
                    left, right = int(part[0][6]), int(part[-1][6]) + int(part[-1][8])
                    return (left + right) // 6, (int(part[0][7]) * 2 + int(part[0][9])) // 6
        return None

    def see(self, phrase, wait=40):
        end = time.time() + wait
        while True:
            at = self.find(phrase)
            if at or time.time() > end:
                return at
            time.sleep(2)

    def press(self, phrase, wait=40):
        at = self.see(phrase, wait)
        self.r.check(bool(at), f"'{phrase}' can be seen")
        self.at(*at)
        time.sleep(1)

    def at(self, x, y):
        """Presses there, with a pointer that goes straight to a place."""
        path = self.m.shot("press")
        w, h = map(int, subprocess.run(["identify", "-format", "%w %h", path], capture_output=True, text=True).stdout.split())
        self.m.qmp("input-send-event", events=[{"type": "abs", "data": {"axis": a, "value": int(v * 32767 / of)}} for a, v, of in (("x", x, w), ("y", y, h))])
        time.sleep(0.4)
        for down in (True, False):
            self.m.qmp("input-send-event", events=[{"type": "btn", "data": {"button": "left", "down": down}}])
            time.sleep(0.12)


def s_repair_hands(r):
    """The startup partition is emptied and the drive damaged; someone puts it right with the stick and the mouse alone."""
    s = Look(r)
    on_this_build(r)
    r.m.ok("mountpoint -q /efi || mount /efi; mount -o remount,rw /efi 2>/dev/null; rm -rf /efi/*; sync")
    r.m.tablet = True
    harm(r)
    # This branch's installer in the place of the stick's.
    r.m.ok("mount --bind /run/discovery-installer /usr/bin/discovery-installer; pkill -x discovery-insta; sleep 1; true")
    who = r.m.ok("ps -o user= -C cosmic-panel | head -1").strip()
    desk(SimpleNamespace(m=r.m, person=(who, int(r.m.ok(f"id -u {who}")))),
         "(setsid discovery-installer > /tmp/hands.log 2>&1 &)")
    s.press("Repair this computer", 60)
    field = s.see("The password you unlock")
    r.check(bool(field), "it asks for the password")
    s.at(*field)
    r.m.type("wrong-one\n")
    time.sleep(12)
    r.m.shot("wrong-password")
    # A line about it may have moved the field down.
    s.at(*(s.find("The password you unlock") or field))
    r.m.key("ctrl", "a")
    r.m.type(PW + "\n")
    r.check(bool(s.see("put right", 90)), "it says that the drive was damaged and is put right")
    r.m.shot("put-right")
    for _ in range(6):
        if s.find("Fix it"):
            break
        r.m.key("pgdn")
        r.m.qmp("input-send-event", events=[{"type": "btn", "data": {"down": d, "button": "wheel-down"}} for d in (True, False)] * 4)
        time.sleep(1)
    s.press("Fix it")
    time.sleep(60)
    r.m.shot("fixed")
    # The round button's spaced letters can't be read off its colours: it is
    # right under the last card.
    r.m.qmp("input-send-event", events=[{"type": "btn", "data": {"down": d, "button": "wheel-down"}} for d in (True, False)] * 20)
    time.sleep(2)
    last = s.see("For experienced users")
    r.check(bool(last), "the last card can be seen")
    s.at(last[0], last[1] + 59)
    time.sleep(8)
    r.m.shot("closed")
    print(r.m.run("tail -n 40 /var/log/discovery-install.log")[1])
    r.m.off()
    r.boot()
    r.files_ok("after Repair by mouse")
    r.healthy("after Repair by mouse")


def harm(r, what="log"):
    """The power goes while files are saved, and what was written last can't be read. Leaves the stick's system running."""
    r.m.ok("mount -o remount,rw /efi 2>/dev/null; efibootmgr | grep -v DiscoveryOS | sed -nE 's/^Boot([0-9A-F]{4}).*/\\1/p' | xargs -r -n1 efibootmgr -q -B -b; sync")
    r.m.tell("for n in $(seq 400); do echo $n > /home/test/Documents/n; sync /home/test/Documents/n; done & sleep 2.5; for n in $(seq 4000); do echo $n > /home/test/Documents/m; sync /home/test/Documents/m; done")
    time.sleep(8)
    r.m.pull_plug()
    r.live()
    dev = json.loads(r.m.ok(f"{r.installer} --repair find"))["ok"][0]["dev"]
    r.m.ok(OPEN.replace("/dev/nvme0n1p2", dev))
    r.say(r.m.ok(f"{CURL} {WEB}/damage-btrfs.py -o /run/damage.py && python3 /run/damage.py {what} /dev/mapper/harm").strip())
    r.m.ok("cryptsetup close harm; sync")
    return dev


def s_damaged_drive(r):
    """A power cut damages the drive. Its list of the last writes: the start puts that right by itself. Its front page: Repair on the USB stick does."""
    on_this_build(r)
    harm(r)
    r.m.off()
    r.say("starting from the damaged drive")
    r.m.start()
    try:
        r.booted()
    except Trouble as e:
        r.check(False, f"it starts all the same ({str(e)[:100]})")
    print(r.m.run("dmesg | grep -i 'btrfs\\|discovery:' | tail -20")[1])
    r.expect("last writes was damaged" in r.m.run("dmesg")[1], "the start put the drive right")
    r.files_ok("after the start put it right")
    r.healthy("after the start put it right")
    dev = harm(r, "super")
    code, out = repair(r, f"open {dev}")
    r.expect(code == 0, "Repair opens the drive")
    r.expect("Dear Ann" in r.m.run("cat /run/discovery-repair/home/test/Documents/letter.txt")[1], "the files can be copied off")
    repair(r, "fix-boot")
    repair(r, "close")
    print(r.m.run("dmesg | grep -i btrfs | tail -20")[1])
    r.m.off()
    r.m.start()
    try:
        r.booted()
    except Trouble as e:
        r.check(False, f"the computer starts again after Repair ({str(e)[:100]})")
    r.files_ok("after Repair")
    r.healthy("after Repair")
    s = r.stage()
    r.restart()
    r.check(r.version() == s, "updates work after Repair")
    r.healthy("after the next update")


SCENARIOS = {
    "old": s_old, "net-drops": s_net_drops, "package-cuts": s_package_cuts, "full-packages": s_full_packages, "left-midway": s_left_midway, "asleep-midway": s_asleep_midway, "little-things": s_little_things,
    **{f"silent-{k}": silent(k) for k in SILENT},
    "bad-session": s_bad_session, "damaged-record": s_damaged_record, "damaged-drive": s_damaged_drive, "repair-hands": s_repair_hands,
}
