#!/usr/bin/env python3
"""Installs DiscoveryOS from the real ISO in a virtual computer and puts it
through what can happen to a real one. See docs/BUILDING.md.

    python3 tests/vm/run.py --iso discovery-os.iso --upgrade discovery-upgrade-build.tar.gz SCENARIO…
"""
import argparse
import base64
import http.server
import json
import os
import random
import re
import shlex
import shutil
import subprocess
import sys
import tarfile
import threading
import time
import traceback

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from machine import Machine, Trouble  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
PW = "tree-hill9"
# The buttons to press first, in the usual dark look.
ACCENT = (180, 192, 255)
WEB = "http://10.0.2.2:8099"
# The helper answers before the network is up.
CURL = "curl -fsS --retry 60 --retry-delay 1 --retry-all-errors"
CONFIG = {
    "disk": "/dev/nvme0n1", "full_name": "Test Person", "username": "test", "hostname": "vmtest", "password": PW,
    "encrypt": True, "autologin": False, "timezone": "America/Denver", "locale": "en_US.UTF-8",
    "kb_layout": "us", "kb_variant": "", "kb_name": "English (US)", "swap": "zram",
}


class Run:
    def __init__(self, a, name):
        self.a = a
        self.name = name
        self.dir = os.path.join(a.work, name)
        shutil.rmtree(self.dir, ignore_errors=True)
        self.m = Machine(self.dir, disk_gb={"windows": 80, "newcomer-windows": 80, "newcomer-small": 25}.get(name, a.disk_gb), secure=name == "secure-boot", memory=8192 if name in ("newcomer", "newcomer-update") else 4096)
        self.t0 = time.time()
        self.wrong = []

    def say(self, text):
        print(f"[{int(time.time() - self.t0):5d}s] {text}", flush=True)

    def check(self, good, what):
        if not good:
            self.m.shot("wrong") if self.m.proc else None
            raise Trouble(what)
        self.say("ok: " + what)

    def expect(self, good, what):
        """Like check, but the rest still runs; the scenario fails at its end."""
        self.say(("ok: " if good else "WRONG: ") + what)
        if not good:
            self.wrong.append(what)

    # -------------------------------------------------------------- steps

    def live(self, network=True):
        self.m.start(iso=self.a.iso, network=network or bool(self.a.installer))
        self.m.up(wait=180)
        self.m.plug_in_disk()
        self.say("the USB stick's system answers")
        if self.a.installer:
            self.m.ok(f"{CURL} -o /run/discovery-installer {WEB}/discovery-installer && chmod 755 /run/discovery-installer")
            self.installer = "/run/discovery-installer"
        else:
            self.installer = "/usr/bin/discovery-installer"
        if not network and self.a.installer:
            # It was only there to bring this build's installer.
            self.m.qmp("set_link", name="net0", up=False)
            time.sleep(3)

    def install_cmd(self, **changes):
        conf = json.dumps({**CONFIG, **changes})
        return f"cat <<'END' | {self.installer} --backend > /run/install.out 2>&1\n{conf}\nEND"

    def install(self, network=True, live=True, **changes):
        if live:
            self.live(network)
        t = time.time()
        code, _ = self.m.run(self.install_cmd(**changes), wait=900)
        out = self.m.run("tail -n 3 /run/install.out; tail -n 40 /var/log/discovery-install.log")[1]
        self.check(code == 0 and '"done"' in out, f"installed in {int(time.time() - t)} s" + ("" if code == 0 else "\n" + out))
        print(self.m.run("efibootmgr; grep -i -A3 'bootctl' /var/log/discovery-install.log")[1])
        if self.a.installer:
            menu = [i for i in self.m.run("efibootmgr")[1].splitlines() if "* DiscoveryOS" in i]
            self.expect(len(menu) == 1 and "00000000-0000" not in menu[0], "the computer's own startup menu lists DiscoveryOS")
        self.m.shot("installer-desktop")
        self.m.off()

    def off_for_usb(self):
        """Off, with the firmware ready to start from the USB stick next. (This
        firmware puts a drive that comes back at the very end, after network
        starts and its command line; without entries it makes them in order.)"""
        self.m.ok("efibootmgr | grep -v DiscoveryOS | sed -nE 's/^Boot([0-9A-F]{4}).*/\\1/p' | xargs -r -n1 efibootmgr -q -B -b")
        self.m.off()

    def boot(self, password=PW, network=True, settle=True):
        """Start the installed system and wait for the sign-in screen."""
        self.network = network
        self.m.start(network=network)
        self.booted(password, settle)

    def booted(self, password=PW, settle=True):
        self.m.up(password=password)
        if settle:
            self.settled()

    def settled(self):
        self.m.run("systemctl is-system-running --wait", wait=300)
        self.m.run("for n in $(seq 60); do systemctl is-active -q discovery-startup-lock.service && break; sleep 1; done", wait=90)

    def version(self):
        return self.m.ok("cat /etc/discovery/version").strip()

    def build(self):
        return self.m.ok("discovery version").strip()

    def entries(self):
        return self.m.ok("mountpoint -q /efi || mount /efi; ls /efi/EFI/Linux").split()

    def state(self):
        return json.loads(self.m.ok("cat /var/lib/discovery/state.json"))

    def files_ok(self, note):
        """What the person had is still there."""
        out = self.m.run("cat /home/test/Documents/letter.txt; cat /etc/NetworkManager/system-connections/Home.nmconnection; stat -c '%U %a' /home/test/Documents/letter.txt; cat /etc/hostname")[1]
        good = "Dear Ann" in out and "psk=secret" in out and "test 644" in out and "vmtest" in out
        self.check(good, f"files, Wi-Fi and name are still there {note}" + ("" if good else "\n" + out))

    def make_files(self):
        self.m.ok("install -d -o test -g test /home/test/Documents && echo 'Dear Ann' > /home/test/Documents/letter.txt && chown test:test /home/test/Documents/letter.txt"
                  " && printf '[connection]\\nid=Home\\ntype=wifi\\n[wifi]\\nssid=Home\\n[wifi-security]\\nkey-mgmt=wpa-psk\\npsk=secret\\n' > /etc/NetworkManager/system-connections/Home.nmconnection"
                  " && chmod 600 /etc/NetworkManager/system-connections/Home.nmconnection && sync")

    def healthy(self, note=""):
        """Nothing failed to start and the health check has nothing to fix."""
        failed = self.m.run("systemctl --failed --plain --no-legend --no-pager")[1].strip()
        # Builds before 5.153 could measure into the security chip before it was ready. The build under test may not.
        if tuple(int(n) for n in re.search(r"(\d+)\.(\d+)", self.build()).groups()) < (5, 153):
            old = ("systemd-tpm2-setup-early.service", "systemd-pcrproduct.service", "systemd-pcrlogin@")
            failed = "\n".join(i for i in failed.splitlines() if not i.split()[0].startswith(old))
        # A virtual computer has no real clock battery, fingerprint reader and so on: those are not units that fail.
        self.expect(not failed, f"nothing failed to start {note} {failed}")
        if self.network:
            self.m.ok(f"[ -x /run/discovery-new ] || {{ {CURL} {WEB}/discovery -o /run/discovery-new && chmod 755 /run/discovery-new; }}", wait=120)
        doc = self.m.run("$([ -x /run/discovery-new ] && echo /run/discovery-new || echo discovery) doctor", wait=180)[1]
        bad = [i for i in doc.splitlines() if re.match(r"\s*(\x1b\[\d+m)?FIX", i)]
        # Builds up to 5.140 took "not reported" for "no spare room left".
        bad = [i for i in bad if self.network or "(0% left)" not in i]
        self.expect(not bad, f"the health check finds nothing to fix {note} {bad}")
        if bad:
            print(doc, self.m.run("efibootmgr")[1])

    def fetch_upgrade(self):
        self.m.ok(f"mkdir -p /var/tmp/up && {CURL} {WEB}/overlay.tar -o /var/tmp/up/overlay.tar && {CURL} {WEB}/discovery -o /var/tmp/up/discovery && chmod 755 /var/tmp/up/discovery", wait=120)

    def stage(self, files_only=True, wait=600):
        cmd = "/var/tmp/up/discovery update --add /var/tmp/up/overlay.tar" + (" --files-only" if files_only else "")
        t = time.time()
        out = self.m.ok(cmd, wait=wait)
        self.say(f"prepared in {int(time.time() - t)} s: {out.strip().splitlines()[-3:]}")
        s = self.state()["staged"]
        self.check(bool(s), f"a new version waits: {s}")
        return s

    def restart(self, password=PW, settle=True, wait_off=240):
        """Restart from the menu. (Switched off and on: the same to the system, easier to follow.)"""
        self.m.off(wait_off)
        self.boot(password, settle=settle)


# ------------------------------------------------------------------ scenarios

def s_install(r):
    """Install with a locked drive, start, health check, second start."""
    r.install()
    r.boot()
    r.m.shot("sign-in")
    r.make_files()
    r.healthy("after installing")
    print(r.m.run("discovery; systemd-analyze; systemd-analyze blame | head -15; journalctl -b -p err --no-pager | tail -40; bootctl list --no-pager | head -40")[1])
    e = r.entries()
    r.check(len(e) == 1 and "+" not in e[0], f"one version in the startup menu: {e}")
    r.restart()
    r.files_ok("after a restart")


def s_install_offline(r):
    """No internet at all, no drive lock, a swap file."""
    r.install(network=False, encrypt=False, swap="file")
    r.boot(password=None, network=False)
    r.m.shot("sign-in")
    r.make_files()
    r.healthy("offline")
    print(r.m.run("swapon --show; journalctl -b -p err --no-pager | tail -40")[1])
    r.check("/swap/swapfile" in r.m.run("swapon --show")[1], "the swap file is used")


def s_upgrade(r):
    """Bring in this build, start it, go back, and forward again."""
    r.install()
    r.boot()
    r.make_files()
    old = r.version()
    r.fetch_upgrade()
    new = r.stage()
    # Changed while the update waits.
    r.m.ok("echo waits > /etc/discovery-test-late; echo 'test:other-pass9' | chpasswd")
    r.restart()
    r.check(r.version() == new, f"the new version runs ({r.build()})")
    r.files_ok("after the upgrade")
    r.check(r.m.run("cat /etc/discovery-test-late")[1].strip() == "waits", "a setting changed while it waited came along")
    r.check(r.m.run("cmp <(grep ^test: /etc/shadow) <(grep ^test: /run/discovery/top/@sys/%s/etc/shadow || true)" % new)[0] in (0, 1), "accounts readable")
    r.healthy("after the upgrade")
    loops = r.m.run("journalctl -b --no-pager | grep -i 'ordering cycle'")[1].strip()
    r.expect(not loops, f"no services wait for each other in a circle {loops}")
    r.check(any(new in e and "+" not in e for e in r.entries()), "the new version counts as good")
    # The sign-in password changes on the new version: the earlier one, kept from before, has to take it too.
    r.m.ok("echo 'test:newest-pass7' | chpasswd")
    mine = r.m.ok("grep ^test: /etc/shadow").strip()
    r.m.ok("discovery back")
    r.restart()
    r.check(r.version() == old, "going back works")
    r.check(r.m.ok("grep ^test: /etc/shadow").strip() == mine, "the newest sign-in password works after going back")
    r.files_ok("after going back")
    r.healthy("after going back")
    # And an update from there starts, although "go back" told the boot loader to prefer the old one.
    # This time as Ground Control runs it, with weekly updates switched off by the person.
    r.m.ok("systemctl disable --now discovery-auto-update.timer")
    r.m.ok(f"mkdir -p /var/tmp/whole && {CURL} {WEB}/upgrade.tar.gz | tar -xz -C /var/tmp/whole", wait=120)
    # When the ISO is this very build, upgrade.sh rightly has nothing to do: the system is made to say it is older.
    r.m.ok("mkdir -p /run/older && cp /usr/share/discovery/enable-units.txt /run/older/ && sed 's/\"version\": *\"[^\"]*\"/\"version\": \"5.1\"/' /usr/share/discovery/release.json > /run/older/release.json")
    code, out = r.m.run("DISCOVERY_RELEASE=/run/older/release.json bash /var/tmp/whole/*/upgrade.sh --admin 2>&1", wait=900)
    print(out[-3000:])
    r.check(code == 0, "upgrade.sh says it worked")
    newer = r.state()["staged"]
    r.restart()
    r.check(r.version() == newer, "an update after going back starts")
    r.check(r.m.run("systemctl is-enabled discovery-auto-update.timer")[1].strip() == "disabled", "weekly updates stay off")
    r.check(r.m.run("systemctl is-enabled discovery-doctor.timer")[1].strip() == "enabled", "the other services stay on")
    r.healthy("after going back and forward")
    profiles_ready(r)


def profiles_ready(r):
    """The start after the first one of a version loads AppArmor's profiles already prepared.
    5.46 to 5.178 meant to, and compiled them twice at every start, unnoticed."""
    r.restart()
    log, kept = (r.m.run(c)[1] for c in ("journalctl -b --no-pager -o cat -u apparmor.service -u discovery-apparmor.service", "cd /var/cache/discovery/apparmor-watch && ls | wc -l && head -3 failed; grep -a ' -$' stamp"))
    modes = r.m.ok("cat /sys/kernel/security/apparmor/profiles").splitlines()
    print(log, kept, "\n".join(modes), sep="\n")
    r.expect("Reloading AppArmor" not in log and "apparmor: " not in log, "AppArmor's profiles load already prepared")
    held = [m for m in modes if m.endswith("(enforce)")]
    r.expect(held and all(m.startswith(("avahi", "dnsmasq")) for m in held), f"only the network services are held to their rules {held}")
    r.expect(sum(m.endswith("(complain)") for m in modes) > 100, "the other programs are watched")


def s_full_update(r):
    """The weekly update: newer packages from Arch, then undo and pacman."""
    r.install()
    r.boot()
    r.make_files()
    r.fetch_upgrade()
    old = r.version()
    code, out = r.m.run("/var/tmp/up/discovery update --latest --anyway", wait=1500)
    print(out[-3000:])
    r.check(code == 0, "newer packages were prepared")
    if not r.state()["staged"]:
        r.say("Arch has nothing newer")
    else:
        r.restart()
        r.check(r.version() != old, "the updated system runs: " + r.m.run("uname -r")[1])
        r.files_ok("after the update")
        r.healthy("after the update")
    out = r.m.ok("pacman -S --noconfirm --needed tree 2>&1", wait=300)
    print(out[-1500:])
    r.check(r.m.run("command -v tree")[0] == 0, "an app installs with pacman")
    r.m.ok("discovery undo", wait=300)
    r.restart()
    r.check(r.m.run("command -v tree")[0] != 0, "and undo takes it away again")
    r.files_ok("after undo")
    r.healthy("after undo")


def fixes(r, note):
    """What the installed health check wants fixed. Computers installed before
    5.144 can lack their entry in the firmware's menu: its own fix adds it."""
    def ask():
        out = r.m.run("discovery doctor", wait=180)[1]
        return [i.strip() for i in out.splitlines() if re.match(r"\s*(\x1b\[\d+m)?FIX", i)]
    bad = ask()
    if any("startup menu" in i for i in bad):
        r.say(f"the health check says: {bad}")
        print(r.m.ok("discovery fix boot-entry", wait=100))
        bad = ask()
    r.expect(not bad, f"the health check finds nothing to fix {note} {bad}")
    failed = r.m.run("systemctl --failed --plain --no-legend --no-pager")[1].strip()
    r.expect(not failed, f"nothing failed to start {note} {failed}")


def s_released(r):
    """An older released version, upgraded by its own 'discovery upgrade' to the newest release, then the weekly update."""
    r.a.installer = None  # everything as it was released
    for n in range(3):
        try:
            r.install()
            break
        except Trouble as e:
            # Installers before 5.144 now and then took the wrong new partition.
            if n == 2 or "installed in" not in str(e):
                raise
            r.say("the old installer stopped, once more")
            r.m.pull_plug()
    # Those installers left no entry in the firmware's menu. A real computer
    # offers the drive itself then; this firmware only does with an empty list.
    shutil.copy("/usr/share/OVMF/OVMF_VARS_4M.fd", r.m.vars)
    r.boot()
    r.make_files()
    old, was = r.version(), r.build()
    r.say(f"installed: {was}")
    r.m.ok("echo 'Defaults:test !authenticate' > /etc/sudoers.d/zz-vm && chmod 440 /etc/sudoers.d/zz-vm")
    # GitHub limits questions per address, and its test computers share theirs: ask for them (builds up to 5.145 give up).
    ask = f"DISCOVERY_RELEASES_URL={WEB}/latest " if r.a.latest else ""
    code, out = r.m.run(f"runuser -l test -c '{ask}discovery upgrade --yes' 2>&1", wait=900)
    print(out[-3500:])
    r.check(code == 0, "'discovery upgrade' says it worked")
    r.restart()
    r.check(r.version() != old and r.build() != was, f"the new version runs: {r.build()}")
    out = r.m.run(f"runuser -l test -c '{ask}discovery upgrade --check'")[1]
    r.expect("has the newest" in out, "it is the newest: " + out.strip())
    r.files_ok("after the upgrade")
    fixes(r, "after the upgrade")
    r.fetch_upgrade()
    r.m.ok("install -m755 /var/tmp/up/discovery /run/discovery-new; echo '127.0.0.1 api.github.com' >> /etc/hosts")
    out = r.m.run("runuser -l test -c '/run/discovery-new upgrade --check' 2>&1")[1]
    r.m.ok("sed -i '/api.github.com/d' /etc/hosts")
    r.expect("has the newest" in out, "the newest version is found through GitHub's website too: " + out.strip())
    r.m.shot("upgraded")
    upgraded = r.version()
    code, out = r.m.run("discovery update --latest --anyway", wait=1500)
    print(out[-2500:])
    r.check(code == 0, "newer packages were prepared")
    if r.state()["staged"]:
        r.restart()
        r.check(r.version() != upgraded, "the updated system runs: " + r.m.run("uname -r")[1])
        r.files_ok("after the update")
        fixes(r, "after the update")
    r.m.ok("discovery back")
    r.restart()
    r.check(r.version() != "", "going back starts: " + r.build())
    r.files_ok("after going back")


BREAKS = {
    # what is broken in the waiting version, and how each try ends
    "desktop": ("the sign-in screen's program is broken", "printf '#!/bin/sh\\nexit 1\\n' > {root}/usr/bin/cosmic-comp"),
    "greeter": ("the sign-in service cannot start", "printf '#!/bin/sh\\nexit 1\\n' > {root}/usr/bin/greetd"),
    "systemd": ("the system's first program is broken", "printf 'broken' > {root}/usr/lib/systemd/systemd"),
    "fstab": ("the settings name a drive that is not there", "sed -i 's/subvol=@var/subvol=@nothing/' {root}/etc/fstab"),
}


def bad_update(what):
    def go(r):
        r.install()
        r.boot()
        r.make_files()
        old = r.version()
        r.fetch_upgrade()
        new = r.stage()
        why, cmd = BREAKS[what]
        root = f"/run/discovery/top/@sys/{new}"
        r.m.ok("discovery >/dev/null; " + cmd.format(root=root) + "; sync")
        r.m.off()
        # Switched on once. From there on nobody touches it: it has to restart
        # by itself until the old version is back (until 5.179 someone had to
        # hold the power button for some of these).
        r.m.start()
        begun, seen = time.time(), 0
        while True:
            r.m.up(password=PW, wait=400)
            v = r.version()
            r.say(f"{time.time() - begun:.0f} s: {v} runs")
            if v == old:
                break
            seen += 1
            r.check(seen < 4, "the broken version has three tries")
            time.sleep(20)
            r.m.shot(f"bad-{seen}")
        r.settled()
        r.check(time.time() - begun < 900, f"back on the old version by itself after {time.time() - begun:.0f} s")
        r.files_ok("after a bad update")
        r.healthy("after a bad update")
        print(r.m.run("discovery failed-update; discovery")[1])
        r.check("did not start properly" in r.m.run("discovery failed-update")[1], "it says that the update did not start")
        r.m.ok("discovery cleanup --after-boot", wait=200)
        r.check(not any(new in e for e in r.entries()), "the broken version is cleaned up")
        # The next good update gets through.
        newer = r.stage()
        r.restart()
        r.check(r.version() == newer, "the next good update starts")
        r.healthy("after the next good update")
    go.__doc__ = f"A bad update: {BREAKS[what][0]}. The computer has to go back by itself."
    return go


def s_power_cuts(r):
    """The power goes while an update is prepared and while it is switched to."""
    r.install()
    r.boot()
    r.make_files()
    r.fetch_upgrade()
    r.m.ok("sync")
    t = time.time()
    r.stage()
    whole = time.time() - t
    r.m.ok("discovery update --cancel; sync")
    rng = random.Random(r.a.seed)
    for n in range(r.a.cuts):
        kind = "prepare" if n % 2 == 0 else "switch"
        if kind == "prepare":
            r.m.tell("/var/tmp/up/discovery update --add /var/tmp/up/overlay.tar --files-only")
            wait = rng.uniform(0.2, whole * 1.05)
        else:
            r.stage()
            r.m.ok(f"echo {n} > /etc/discovery-test-late")
            r.m.tell("systemctl poweroff")
            wait = rng.uniform(0.1, 2.5)
        until = time.time() + wait
        while time.time() < until and r.m.proc.poll() is None:
            time.sleep(0.05)
        gone = r.m.proc.poll() is not None
        r.m.pull_plug()
        r.say(f"cut {n + 1}: power off {wait:.1f} s into '{kind}'" + (" (already off)" if gone else ""))
        r.boot()
        r.files_ok(f"after cut {n + 1}")
        st, ents, v = r.state(), r.entries(), r.version()
        r.say(f"  runs {v}, waiting {st['staged']}, menu {ents}")
        r.healthy(f"after cut {n + 1}")
        out = r.m.run("/var/tmp/up/discovery update --cancel; /var/tmp/up/discovery cleanup --after-boot; ls /run/discovery/top/@sys /efi/EFI/Linux; df -h /efi | tail -1", wait=300)[1]
        print(out)
    r.stage()
    r.restart()
    r.healthy("after all the cuts")
    r.files_ok("after all the cuts")


def s_repair(r):
    """The startup partition is wiped; the USB stick's Repair mode puts it back."""
    r.install()
    r.boot()
    r.make_files()
    old = r.version()
    r.fetch_upgrade()
    new = r.stage()
    r.restart()
    r.m.ok("discovery cleanup --after-boot", wait=200)
    r.off_for_usb()
    # Repair: choose the older version.
    r.live()
    inst = r.installer
    out = r.m.ok(f"{inst} --repair find")
    print(out)
    dev = re.search(r'"dev":\s*"([^"]+)"', out)[1]
    print(r.m.run(f"echo wrong-password | {inst} --repair open {dev}")[1])
    out = r.m.ok(f"echo '{PW}' | {inst} --repair open {dev}", wait=60)
    print(out)
    r.check(old in out and new in out, "both versions are found")
    r.check("Dear Ann" in r.m.run("cat /run/discovery-repair/home/test/Documents/letter.txt")[1], "the files can be copied off")
    print(r.m.ok(f"{inst} --repair start {old}"))
    r.m.ok(f"{inst} --repair close")
    r.m.off()
    r.boot()
    r.check(r.version() == old, "the version picked in Repair mode starts")
    r.healthy("after picking a version in Repair mode")
    # Its entry in the firmware's list goes, and one of the same name for a partition that is gone stays.
    r.m.ok("efibootmgr | sed -nE 's/^Boot([0-9A-F]{4}). DiscoveryOS.*/\\1/p' | xargs -r -n1 efibootmgr -q -B -b;"
           " efibootmgr -q -c -d /dev/nvme0n1 -p 2 -L DiscoveryOS -l '\\EFI\\systemd\\systemd-bootx64.efi'")
    r.check("missing from the computer's startup menu" in r.m.run("/run/discovery-new doctor", wait=180)[1], "a startup menu entry that starts nothing is noticed")
    print(r.m.ok("/run/discovery-new fix boot-entry", wait=100), r.m.run("efibootmgr")[1])
    r.healthy("after 'fix boot-entry'")
    # Now the startup partition loses its boot loader and the firmware its entries.
    r.m.ok("mount -o remount,rw /efi 2>/dev/null || mount /efi; rm -rf /efi/EFI/systemd /efi/EFI/BOOT /efi/loader; sync")
    r.m.off()
    shutil.copy("/usr/share/OVMF/OVMF_VARS_4M.fd", r.m.vars)
    r.live()
    r.m.ok(f"echo '{PW}' | {inst} --repair open {dev}", wait=60)
    print(r.m.ok(f"{inst} --repair fix-boot", wait=200))
    r.m.ok(f"{inst} --repair close")
    r.m.off()
    r.boot()
    r.healthy("after the startup menu was put back")
    r.files_ok("after the startup menu was put back")
    # And with the startup files themselves gone, with an earlier version to go back to.
    newer = r.stage()
    r.restart()
    r.check(r.version() == newer, "an update starts after the repair")
    r.m.ok("mount -o remount,rw /efi 2>/dev/null || mount /efi; rm -rf /efi/*; sync")
    r.m.off()
    shutil.copy("/usr/share/OVMF/OVMF_VARS_4M.fd", r.m.vars)
    r.live()
    print(r.m.ok(f"echo '{PW}' | {inst} --repair open {dev}", wait=60))
    print(r.m.ok(f"{inst} --repair fix-boot", wait=300))
    r.m.ok(f"{inst} --repair close")
    r.m.off()
    r.boot()
    r.healthy("after an emptied startup partition was repaired")
    r.check(r.version() == newer, "the version in use is the one that starts")
    r.expect(f"discovery-{old}.efi" in r.entries(), f"the earlier version is in the startup menu again: {r.entries()}")
    r.files_ok("after an emptied startup partition was repaired")
    # And with no file system left on it at all.
    r.m.ok("umount /efi; wipefs -af /dev/nvme0n1p1; dd if=/dev/zero of=/dev/nvme0n1p1 bs=1M count=8; sync")
    r.m.off()
    shutil.copy("/usr/share/OVMF/OVMF_VARS_4M.fd", r.m.vars)
    r.live()
    print(r.m.ok(f"echo '{PW}' | {inst} --repair open {dev}", wait=60))
    print(r.m.ok(f"{inst} --repair fix-boot", wait=300))
    r.m.ok(f"{inst} --repair close")
    r.m.off()
    r.boot()
    r.healthy("after a wiped startup partition was made again")


def s_install_again(r):
    """The power goes during an install; the next try over it works. Then a reinstall over a working system."""
    rng = random.Random(r.a.seed)
    for n in range(3):
        r.live()
        r.m.tell(r.install_cmd())
        time.sleep(rng.uniform(2, 60))
        r.m.pull_plug()
        r.say(f"power cut {n + 1} during the install")
    r.install()
    r.boot()
    r.healthy("after installs that were cut short")
    r.off_for_usb()
    r.install(hostname="second")
    r.boot()
    r.check(r.m.ok("cat /etc/hostname").strip() == "second", "installing over an old installation works")
    r.healthy("after installing again")


def s_full_drive(r):
    """The drive fills up while an update is prepared, and the computer starts with no room at all."""
    r.install()
    r.boot()
    r.make_files()
    old = r.version()
    r.fetch_upgrade()
    r.m.ok("discovery >/dev/null; sync")
    # Room for the update to begin (it asks for 5 GB), gone once its copy is there.
    r.m.ok("(while [ \"$(ls /run/discovery/top/@sys | wc -l)\" = 1 ]; do sleep 0.1; done; fallocate -l 100G /home/test/filler 2>/dev/null; for s in 4096 1024 256 64 16 4 1; do i=0; while fallocate -l ${s}M /home/test/filler.$s.$i 2>/dev/null; do i=$((i+1)); done; done; dd if=/dev/zero bs=64k of=/home/test/filler.last 2>/dev/null; sync) > /dev/null 2>&1 &")
    code, out = r.m.run("/var/tmp/up/discovery update --add /var/tmp/up/overlay.tar --files-only", wait=600)
    print(out[-1500:])
    r.say(f"the update with a drive filling up returned {code}; waiting: {r.state()['staged']}")
    print(r.m.run("df -h / /efi; btrfs filesystem usage / | head -20; ls -la /home/test")[1])
    r.restart()
    r.m.shot("full-drive")
    r.files_ok("on a full drive")
    r.say(f"runs {r.version()} (was {old}); display-manager: " + r.m.run("systemctl is-active display-manager")[1])
    print(r.m.run("systemctl --failed --no-legend; discovery doctor", wait=180)[1])
    r.m.ok("rm -f /home/test/filler*; sync", wait=200)
    r.restart()
    r.healthy("after making room again")
    s = r.stage()
    r.restart()
    r.check(r.version() == s, "updates work again after making room")


def s_recovery(r):
    """"DiscoveryOS: Recovery" in the startup menu: its menu comes up and goes back a version."""
    r.install()
    r.boot()
    r.make_files()
    old = r.version()
    r.fetch_upgrade()
    new = r.stage()
    r.restart()
    r.check(r.version() == new, "the new version runs")
    r.m.tell("discovery recovery --restart --yes")
    r.m.up(password=PW)
    time.sleep(12)
    r.m.shot("recovery-menu")
    r.check(r.m.run("systemctl is-active discovery-recovery.service")[1].strip() == "active", "the recovery menu is up")
    r.check(r.m.run("systemctl is-active display-manager")[0] != 0, "in place of the sign-in screen")
    r.m.type("5\n")
    time.sleep(20)
    r.m.shot("recovery-check")
    r.m.type("2\n")
    time.sleep(10)
    r.m.shot("recovery-back")
    r.m.type("8\n")
    r.m.up(password=PW)
    r.settled()
    r.check(r.version() == old, "picking 2 there went back to the version before")
    r.files_ok("after going back from recovery")
    r.healthy("after recovery")


def s_backups(r):
    """Backups to USB drives: one that knows only small files, one pulled out halfway, a locked one. Then settings put back and a person added are still right after going back."""
    r.install()
    r.boot()
    r.make_files()
    old = r.version()
    r.fetch_upgrade()
    new = r.stage()
    r.restart()
    r.check(r.version() == new, "this build runs")
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", os.path.join(r.dir, "big.qcow2"), "12G"], check=True)
    r.m.qmp("blockdev-add", **{"node-name": "late", "driver": "qcow2", "file": {"driver": "file", "filename": os.path.join(r.dir, "big.qcow2")}})

    def plug():
        r.m.qmp("device_add", driver="usb-storage", id="late0", drive="late", bus="xhci.0")
        r.m.ok("for n in $(seq 60); do d=$(lsblk -dno NAME,TRAN | awk '$2 == \"usb\" {print $1}'); [ -n \"$d\" ] && break; sleep 0.5; done; udevadm settle; [ -b /dev/$d ] && echo /dev/$d > /run/usb")

    def pull():
        r.m.qmp("device_del", id="late0")
        r.m.run("for n in $(seq 40); do [ -b $(cat /run/usb) ] || break; sleep 0.5; done; sleep 2")

    def now(good=True, wait=600):
        code, out = r.m.run("discovery backup now 2>&1", wait=wait)
        print(out[-1500:])
        r.check((code == 0) == good, "a backup is made" if good else "the backup says that it did not work")
        return out

    def newest(cmd, dev="$(cat /run/usb)"):
        """Run something in the newest copy of the home folder on the drive."""
        return r.m.run(f"mkdir -p /run/look && mount -o ro {dev} /run/look && cd \"$(find /run/look -name letter.txt -printf '%h\\n' | sort | tail -n 1)\" && {{ {cmd}; }}; c=$?; cd /; umount /run/look; exit $c", wait=120)

    def pulled_out_halfway(what):
        r.m.run("rm -f /run/pulled.log; (discovery backup now > /run/pulled.log 2>&1; echo ended $? >> /run/pulled.log) > /dev/null 2>&1 &")
        r.m.run("for n in $(seq 300); do [ $(du -sm /run/discovery/backup* 2>/dev/null | awk '{s += $1} END {print s + 0}') -gt 200 ] && break; grep -q ended /run/pulled.log && break; sleep 0.1; done", wait=60)
        pull()
        out = r.m.run("for n in $(seq 120); do grep -q ended /run/pulled.log && break; sleep 1; done; cat /run/pulled.log", wait=150)[1]
        print(out)
        r.expect("unplugged" in out, f"{what} pulled out halfway: it says so")

    # A stick as it comes from the shop, and a film too big for it. What sorts after the film has to be there too.
    plug()
    r.m.ok("mkfs.fat -F 32 -n STICK -I $(cat /run/usb) && udevadm settle; udevadm trigger --settle $(cat /run/usb);"
           " runuser -l test -c 'cd ~/Documents && truncate -s 4300M film.mkv && echo last > zebra.txt'; systemctl start discovery-home-snapshot")
    print(r.m.ok("discovery backup choose STICK < /dev/null 2>&1"))
    out = now()
    r.expect("4 GB" in out, "it says that a file is too big for this drive")
    print(newest("pwd; ls -la")[1])
    r.check(newest("cat zebra.txt")[1].strip() == "last", "everything else is on the drive, also what comes after the big file")
    pull()
    # Formatted again for Linux, and pulled out in the middle of the copy.
    plug()
    r.m.ok("wipefs -aq $(cat /run/usb); mkfs.ext4 -qF -L Blue $(cat /run/usb) && udevadm trigger --settle $(cat /run/usb);"
           " runuser -l test -c 'cd ~/Documents && rm film.mkv && for n in $(seq 12); do head -c 200000000 /dev/urandom > part$n; done; cat part* | sha256sum > /tmp/sum'; sync; sleep 2; systemctl start discovery-home-snapshot", wait=300)
    r.m.ok("discovery backup choose Blue < /dev/null 2>&1")
    pulled_out_halfway("a drive")
    plug()
    now()
    r.check(newest("cat part* | sha256sum | cmp - /tmp/sum")[0] == 0, "plugged in again, the next backup is whole")
    r.healthy("after a drive pulled out in a backup")
    pull()
    # A locked drive, its password remembered: opened, copied to and locked again by itself.
    plug()
    r.m.ok("wipefs -aq $(cat /run/usb); printf drive-pass1 | cryptsetup luksFormat -q --pbkdf pbkdf2 $(cat /run/usb) - && printf drive-pass1 | cryptsetup open $(cat /run/usb) t - && mkfs.ext4 -q -L Vault /dev/mapper/t && cryptsetup close t && udevadm trigger --settle $(cat /run/usb)", wait=200)
    print(r.m.ok("printf 'drive-pass1\\n' | discovery backup choose $(cat /run/usb) 2>&1", wait=200))
    print(r.m.ok("printf 'y\\ndrive-pass1\\n' | discovery backup remember-password 2>&1", wait=200))
    pulled_out_halfway("a locked drive")
    r.check(r.m.run("ls /dev/mapper | grep -c backup")[1].strip() == "0", "nothing of its lock is left open")
    plug()
    now()
    r.expect(r.m.run("lsblk -no TYPE $(cat /run/usb)")[1].split() == ["disk"], "the drive is locked again")
    r.m.ok("printf drive-pass1 | cryptsetup open $(cat /run/usb) t -")
    r.check(newest("cat part* | sha256sum | cmp - /tmp/sum", "/dev/mapper/t")[0] == 0, "and the copy in it is whole")
    r.m.ok("cryptsetup close t")
    pull()
    # A new password and a new person; then yesterday's settings are put back.
    # (What the timer does ten minutes after a start: from then on it counts as a good one.)
    r.m.ok("discovery cleanup --after-boot", wait=200)
    r.m.ok("useradd -m -c 'Bea Rivera' bea && echo 'bea:garden-gate5' | chpasswd && echo 'test:newest-pass7' | chpasswd && echo extra >> /etc/hosts")
    mine = r.m.ok("grep -E '^(test|bea):' /etc/shadow")
    print(r.m.ok("discovery undo settings --yes 2>&1"))
    r.check(r.m.run("grep -c extra /etc/hosts")[1].strip() == "0", "a changed setting is put back")
    r.check(r.m.run("grep -E '^(test|bea):' /etc/shadow")[1] == mine, "the passwords and the new person stay")
    # Gone back to the version from before that person came.
    r.m.ok("discovery back")
    r.restart()
    r.check(r.version() == old, "going back works")
    r.check(r.m.run("grep -E '^(test|bea):' /etc/shadow")[1] == mine, "the new person and both passwords are there after going back")
    r.check(r.m.run("runuser -l bea -c 'pwd && touch ~/mine && id -un'")[1].split() == ["/home/bea", "bea"], "and they can use their files")
    r.files_ok("after going back")
    r.healthy("after going back")
    print(r.m.run("ls -l /etc/pam.d/polkit-1 /usr/lib/pam.d/polkit-1 /etc/pam.d/sudo; pacman -Qo /usr/lib/pam.d/polkit-1 /etc/pam.d/polkit-1")[1])


def s_bring_back(r):
    """A computer is lost: its backup on a locked USB drive comes back on a clean one, every file compared. Then on another where the drive was pulled out while installing."""
    drive = os.path.join(r.dir, "vault.qcow2")
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", drive, "12G"], check=True)

    def plug():
        r.m.qmp("blockdev-add", **{"node-name": "late", "driver": "qcow2", "file": {"driver": "file", "filename": drive}})
        r.m.qmp("device_add", driver="usb-storage", id="late0", drive="late", bus="xhci.0")
        r.m.ok("for n in $(seq 60); do d=$(lsblk -dno NAME,TRAN | awk '$2 == \"usb\" {print $1}'); [ -n \"$d\" ] && break; sleep 0.5; done; udevadm settle; [ -b /dev/$d ] && echo /dev/$d > /run/usb")

    def pull():
        r.m.qmp("device_del", id="late0")
        r.m.run("for n in $(seq 40); do [ -b $(cat /run/usb) ] || break; sleep 0.5; done; sleep 2")
        r.m.qmp("blockdev-del", **{"node-name": "late"})

    folders = "Documents Pictures Music .local/share/discovery/local-ai"

    def all_of(home, owner):
        """Every file: its kind, rights, size, time, where a link leads, and what it holds. Each has to be the person's own."""
        return r.m.ok(f"cd {home} && find {folders} -type d -printf '%y %m %p\\n' -o -printf '%y %m %s %TY-%Tm-%Td %TH:%TM %l %p\\n' | sort && find {folders} -type f -print0 | sort -z | xargs -0 sha256sum"
                      f" && echo not theirs: && find {folders} '(' ! -user {owner} -o ! -group {owner} ')' -print", wait=300)

    def same(got, old, what):
        if got != old:
            a, b = old.splitlines(), got.splitlines()
            print("gone:", [i for i in a if i not in b][:20], "\nnew:", [i for i in b if i not in a][:20])
        r.check(got == old, what)

    # ---- the computer that gets lost
    r.install()
    r.boot()
    r.make_files()
    r.fetch_upgrade()
    r.stage()
    r.restart()
    r.m.ok(r"""cat > /run/fill <<'END'
set -e
cd ~
mkdir -p Documents/Taxes/2025 Documents/empty Pictures/Été Music .local/share/discovery/local-ai/chats
echo nine > 'Documents/100% done? [final] *.txt'; echo x > Documents/-rf; echo y > "$(printf 'Documents/two\nlines')"; echo z > 'Documents/ x '
echo secret > Documents/Taxes/2025/return.pdf; chmod 600 Documents/Taxes/2025/return.pdf; chmod 700 Documents/Taxes
printf '#!/bin/sh\necho hi\n' > Documents/run.sh; chmod 755 Documents/run.sh; : > Documents/nothing
ln -s letter.txt Documents/link; ln -s /nowhere/at/all Documents/broken; ln Documents/run.sh Documents/twin.sh
for n in $(seq 400); do echo "picture $n" > "Pictures/Été/$n ü.jpg"; done
touch -d '2011-03-04 05:06' Pictures/Été/1*.jpg
head -c 300000000 /dev/urandom > Music/concert.flac
echo '{"id":"c1","title":"Soup","msgs":[{"user":true,"text":"How long for lentils?"}]}' > .local/share/discovery/local-ai/chats/c1.json
END
chmod 644 /run/fill; runuser -l test -c 'bash /run/fill'; useradd -m -c 'Bea Rivera' bea; runuser -l bea -c 'mkdir -p Documents && echo bea > Documents/poem.txt'; sync; sleep 2; systemctl start discovery-home-snapshot""", wait=200)
    plug()
    r.m.ok("printf drive-pass1 | cryptsetup luksFormat -q --pbkdf pbkdf2 $(cat /run/usb) - && printf drive-pass1 | cryptsetup open $(cat /run/usb) t - && mkfs.ext4 -q -L Vault /dev/mapper/t && cryptsetup close t && udevadm trigger --settle $(cat /run/usb)", wait=200)
    print(r.m.ok("printf 'drive-pass1\\n' | discovery backup choose $(cat /run/usb) 2>&1", wait=200))
    print(r.m.ok("printf 'y\\ndrive-pass1\\n' | discovery backup remember-password 2>&1", wait=200))
    print(r.m.ok("discovery backup now 2>&1", wait=600))
    # Bea leaves, a letter changes, something is thrown away; the next backup is the one to come back.
    r.m.ok("userdel -r bea 2>/dev/null; runuser -l test -c 'echo second page >> ~/Documents/letter.txt; rm ~/Documents/nothing; echo new > ~/Documents/new.txt'; sync; sleep 61; systemctl start discovery-home-snapshot", wait=120)
    print(r.m.ok("discovery backup now 2>&1", wait=600))
    old = all_of("/home/test", "test")
    r.check("concert.flac" in old and "c1.json" in old and old.endswith("not theirs:\n"), f"two backups are made, of {len(old.splitlines())} lines of files")
    r.m.off()
    lost = r.m
    os.unlink(lost.disk)

    def another(name):
        """A clean computer: nothing of the first one is in it."""
        r.m = Machine(os.path.join(r.dir, name), disk_gb=r.a.disk_gb)
        r.live()
        plug()

    def ask(what, text="", good=True):
        out = r.m.run(f"printf '%s\\n' {shlex.quote(text)} | {r.installer} --restore {what}", wait=120)[1]
        try:
            a = json.loads(out.strip().splitlines()[-1])
        except (ValueError, IndexError):
            raise Trouble(f"--restore {what}: {out}")
        r.check(("error" not in a) == good, f"--restore {what.split()[0]} " + ("answers" if good else f"says no: {a.get('error')}"))
        return a.get("ok", a)

    def pick(person="test"):
        found = ask("find")
        locked = [s for s in found if s["luks_uuid"]]
        r.check(len(locked) == 1, "the locked drive is found")
        ask(f"open {locked[0]['luks_uuid']}", "not it", good=False)
        s = ask(f"open {locked[0]['luks_uuid']}", "drive-pass1")
        print([(p["person"], p["snapshot"], p["folders"]) for p in s["people"]])
        r.expect(sorted(p["person"] for p in s["people"]) == ["bea", "test"], "both people are offered, also the one who is only in the older backup")
        p = next(p for p in s["people"] if p["person"] == person)
        return {"uuid": s["uuid"], "luks_uuid": s["luks_uuid"], "drive": s["name"], **{k: p[k] for k in ("computer", "snapshot", "person", "id")}}

    # ---- a clean computer, and another name for the same person
    another("clean")
    p = pick()
    r.check(ask("size", json.dumps(p)) > 300_000_000, "it says how much comes back")
    r.install(live=False, username="tess", hostname="newone", restore=p)
    r.boot()
    same(all_of("/home/tess", "tess"), old, "every file is back on the clean computer, the same in every way")
    r.expect(r.m.run("ls /var/lib/discovery/bring-back.json /var/lib/discovery/bring-back.key")[0] != 0, "nothing waits any more, and the drive's key is gone")
    r.healthy("after bringing everything back")
    r.m.off()
    os.unlink(r.m.disk)

    # ---- one more, for Bea's older backup; the drive is pulled out before the files are copied
    another("later")
    p = pick("bea")
    pull()
    r.install(live=False, username="bea", hostname="third", restore=p)
    r.boot()
    r.check(r.m.run("ls /home/bea/Documents/poem.txt")[0] != 0, "without the drive her files wait")
    plug()
    r.check(r.m.run("for n in $(seq 120); do [ -e /home/bea/Documents/poem.txt ] && [ ! -e /var/lib/discovery/bring-back.json ] && exit 0; sleep 1; done; journalctl -b -u 'discovery-bring-back*' --no-pager | tail -20; exit 1", wait=150)[0] == 0, "plugged in, they come back by themselves")
    r.check(r.m.ok("cat /home/bea/Documents/poem.txt; stat -c %U /home/bea/Documents/poem.txt").split() == ["bea", "bea"], "and they are hers")
    r.healthy("after files that came later")


def s_wrong_password(r):
    """Wrong passwords at the unlock screen: asked again each time, and a way on if unlocking stops for good."""
    r.install()
    r.boot()
    r.fetch_upgrade()
    r.stage()
    r.restart(password=["not this", "nor this", "or this", "still wrong", PW])
    r.say("the right password works after four wrong ones")
    r.healthy("after wrong passwords")
    # A password with an accent, on a Spanish keyboard: there these keys type ñ, the accent and an a.
    dev = "/dev/disk/by-uuid/$(sed -n 's/.*rd.luks.name=\\([^=]*\\)=.*/\\1/p' /etc/kernel/cmdline)"
    r.m.ok(f"cp /etc/vconsole.conf /root/keys; printf '{PW}' > /run/old; printf 'contrase\\303\\261\\303\\2411' > /run/new; cryptsetup luksAddKey --batch-mode --key-file /run/old {dev} /run/new"
           " && printf 'KEYMAP=es\\nXKBLAYOUT=es\\n' > /etc/vconsole.conf && discovery read-only --run mkinitcpio -P", wait=400)
    r.restart(password="contrase;'a1")
    r.say("a password with letters that take a dead key opens the drive")
    r.m.ok("cp /root/keys /etc/vconsole.conf")
    # The way it was: three tries (here one), then systemd gives up.
    r.m.ok("sed -i 's/tries=0/tries=1/' /etc/kernel/cmdline && grep -q tries=1 /etc/kernel/cmdline && discovery read-only --run mkinitcpio -P", wait=300)
    r.m.off()
    r.m.start(network=True)
    r.check(r.m.wait_for("@ASK", wait=240), "the password is asked for")
    time.sleep(3)
    r.m.type("not this\n")
    time.sleep(25)
    r.m.shot("could-not-unlock")
    # A busy host can take longer than that to refuse the password, and an
    # Enter pressed before the page is there is lost.
    for _ in range(4):
        r.m.type("\n")
        again = r.m.wait_for("@ASK", wait=45)
        if again:
            break
    r.check(again, "Enter on the page for a failed start asks for the password again")
    time.sleep(3)
    r.m.shot("asked-again")
    r.m.type(PW + "\n")
    r.booted()
    r.healthy("after trying again")


def s_secure_boot(r):
    """Secure Boot with the computer's own keys, and a PIN: updates keep starting."""
    pin = "246810"
    r.install()
    r.boot()
    r.make_files()
    old = r.version()
    print(r.m.ok("discovery secureboot", wait=300))
    r.restart()
    r.check(r.m.run("bootctl status --no-pager 2>/dev/null | grep -i 'secure boot'")[1].count("enabled") == 1, "Secure Boot is on")
    r.healthy("with Secure Boot")
    # Three questions: the password, the PIN, the PIN again.
    r.m.ok("(discovery pin-unlock on > /run/pin.out 2>&1; echo $? > /run/pin.code) > /dev/null 2>&1 &")
    for answer in (PW, pin, pin):
        r.m.ok("for n in $(seq 100); do f=$(ls /run/systemd/ask-password/ask.* 2>/dev/null | head -n1); [ -n \"$f\" ] && break; sleep 0.3; done; s=$(sed -n 's/^Socket=//p' \"$f\");"
               f" printf %s '{answer}' | /usr/lib/systemd/systemd-reply-password 1 \"$s\"; for n in $(seq 50); do [ -e \"$f\" ] || break; sleep 0.1; done")
    out = r.m.run("for n in $(seq 180); do [ -e /run/pin.code ] && break; sleep 1; done; cat /run/pin.out | tail -5; cat /run/pin.code", wait=200)[1]
    r.check(out.strip().endswith("0"), f"the PIN is set: {out}")
    r.restart(password=["135791", "975310", pin])
    r.say("the PIN unlocks the drive, also after two wrong ones")
    r.fetch_upgrade()
    new = r.stage()
    r.restart(password=pin)
    r.check(r.version() == new, "an update starts with Secure Boot on, with the PIN")
    r.healthy("after an update with Secure Boot")
    r.m.ok("discovery back")
    r.restart(password=pin)
    r.check(r.version() == old, "going back works with Secure Boot on")
    r.files_ok("with Secure Boot")
    r.healthy("after going back with Secure Boot")


WINDOWS = r"""set -e
# ISOs up to 5.142 lack Arch's split-off package with the NTFS tools.
command -v ntfsresize >/dev/null || { pacman-key --init; pacman-key --populate; pacman -Sy --noconfirm ntfsprogs; } >/dev/null 2>&1
sgdisk -a 2048 -n 1:1M:+100M -t 1:ef00 -c 1:"EFI system partition" -n 2:0:+16M -t 2:0c01 \
       -n 3:0:+70G -t 3:0700 -c 3:"Basic data partition" -n 4:0:+900M -t 4:2700 /dev/nvme0n1
udevadm settle; sleep 1
mkfs.fat -F 32 /dev/nvme0n1p1; mkntfs -Q -q -L Windows /dev/nvme0n1p3
mkdir -p /run/w; mount /dev/nvme0n1p1 /run/w; mkdir -p /run/w/EFI/Microsoft/Boot
cp /usr/lib/systemd/boot/efi/systemd-bootx64.efi /run/w/EFI/Microsoft/Boot/bootmgfw.efi; umount /run/w
ntfs-3g /dev/nvme0n1p3 /run/w; head -c 300000000 /dev/urandom > /run/w/pagefile.sys; echo "holiday photos" > /run/w/photos.txt; umount /run/w
efibootmgr -q -c -d /dev/nvme0n1 -p 1 -L "Windows Boot Manager" -l '\EFI\Microsoft\Boot\bootmgfw.efi'
"""


def s_windows(r):
    """Next to Windows (a stand-in): DiscoveryOS starts, and Windows is still there, smaller and whole."""
    r.live()
    print(r.m.ok(WINDOWS, wait=300))
    d = json.loads(r.m.ok(f"{r.installer} --probe-disk /dev/nvme0n1"))
    mib, gib = 1 << 20, 1 << 30
    p = next(x for x in d["parts"] if x["number"] == 3)
    end = (p["start"] + p["size"]) // mib * mib
    room = 32 * gib
    r.install(live=False, plan={
        "mode": "alongside",
        "shrink": {"part": {k: p[k] for k in ("number", "start", "size")}, "new_size": end - room - p["start"]},
        "create": [{"start": end - room, "size": gib, "role": "esp"}, {"start": end - room + gib, "size": room - gib, "role": "root"}]})
    r.boot()
    r.make_files()
    out = r.m.run("efibootmgr")[1]
    r.expect("Windows Boot Manager" in out and "DiscoveryOS" in out, "the computer's own menu lists both\n" + out)
    r.healthy("next to Windows")
    out = r.m.run("mkdir -p /run/w && ntfs-3g -o ro /dev/nvme0n1p3 /run/w && cat /run/w/photos.txt && stat -c %s /run/w/pagefile.sys; umount /run/w; mount -o ro /dev/nvme0n1p1 /run/w && ls /run/w/EFI/Microsoft/Boot; umount /run/w")[1]
    r.expect("holiday photos" in out and "300000000" in out and "bootmgfw.efi" in out, "the Windows files are still there " + out)
    r.fetch_upgrade()
    new = r.stage()
    r.restart()
    r.check(r.version() == new, "an update starts next to Windows")
    r.files_ok("next to Windows")


# ---------------------------------------------------------- a person at the desktop

def desk(r, cmd, wait=120):
    """A command as the person signed in, inside their desktop."""
    who, uid = getattr(r, "person", ("test", 1000))
    line = f"export XDG_RUNTIME_DIR=/run/user/{uid} DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{uid}/bus; " + "eval \"$(systemctl --user show-environment | grep -E '^(WAYLAND_DISPLAY|DISPLAY|XDG_CURRENT_DESKTOP|XDG_SESSION_TYPE|XDG_DATA_DIRS|LANG)=' | sed 's/^/export /')\"; " + cmd
    return r.m.run(f"runuser -u {who} -- env HOME=/home/{who} USER={who} bash -c " + shlex.quote("cd; " + line), wait)


def signed_in(r):
    """Wait for the desktop of the account that signs in by itself."""
    for _ in range(60):
        if desk(r, "systemctl --user is-active -q graphical-session.target || pgrep -u $USER cosmic-panel >/dev/null")[0] == 0:
            break
        time.sleep(3)
    r.check(desk(r, "pgrep -u $USER cosmic-panel >/dev/null")[0] == 0, "the desktop is up")
    time.sleep(15)


def window(r, cmd, name, rest=9):
    """Open a window, take its picture, and close it again. It has to be alive until then."""
    desk(r, f"(setsid {cmd} > /tmp/{name}.log 2>&1 &)")
    time.sleep(rest)
    path = r.m.shot(name)
    prog = os.path.basename(next(i for i in cmd.split() if i != "env" and "=" not in i))[:15]  # as the system shortens names
    alive = desk(r, f"pgrep -u $USER -x {shlex.quote(prog)} >/dev/null")[0] == 0
    log = r.m.run(f"tail -c 1500 /tmp/{name}.log")[1].strip()
    r.expect(alive and "panicked" not in log, f"{cmd} opens" + (f" [{log}]" if log else ""))
    desk(r, f"pkill -u $USER -x {shlex.quote(prog)}; sleep 1")
    return path


def s_ground_control(r):
    """At the real desktop: the tour opens after the first sign-in, and every page of Ground Control opens."""
    r.install(autologin=True)
    r.boot()
    r.fetch_upgrade()
    new = r.stage()
    # The released build opened its tour at the start above, and with that
    # removed the entry that opens it. Put back as releases until 5.153 wrote
    # it: it names the installer, which hands over to Ground Control.
    entry = "/home/test/.config/autostart/org.discoveryos.Welcome.desktop"
    r.m.ok(f"install -d -o test -g test {os.path.dirname(entry)}; printf '[Desktop Entry]\\nType=Application\\nName=Ground Control\\n"
           f"Exec=discovery-installer --welcome --first\\nTerminal=false\\n' > {entry}; chown test:test {entry}; sync")
    r.restart()
    r.check(r.version() == new, f"this build runs ({r.build()})")
    signed_in(r)
    r.m.shot("first-sign-in")
    r.expect(desk(r, "pgrep -u test -x ground-control >/dev/null")[0] == 0, "the tour opens after the first sign-in")
    r.expect(r.m.run(f"test -e {entry}")[0] != 0, "and only that once")
    desk(r, "pkill -u test -x ground-control; sleep 1")
    for page in ("home", "updates", "settings", "tools", "personal", "boxes", "ai", "apps", "android", "backup", "help"):
        window(r, f"ground-control --page {page}", f"gc-{page}")
    # The way older menu entries ask for it.
    desk(r, "(setsid discovery-installer --welcome --page updates > /tmp/old.log 2>&1 &)")
    time.sleep(6)
    r.expect(desk(r, "pgrep -u test -x ground-control >/dev/null")[0] == 0, "the old name still opens it")
    # Opened again under another window: the same one comes forward, at the page asked for (5.187).
    desk(r, "(setsid cosmic-files > /dev/null 2>&1 &)")
    time.sleep(6)
    again = desk(r, "timeout 20 ground-control --page backup")[0]
    time.sleep(4)
    r.m.shot("gc-again")
    n = desk(r, "pgrep -u test -xc ground-control")[1].strip()
    r.expect(again == 0 and n == "1", f"opened again it is still one Ground Control ({n}, {again})")
    desk(r, "pkill -u test -x cosmic-files; pkill -u test -x ground-control; sleep 1")
    # Its pages are found in the launcher by what somebody would type.
    for words in ("install app", "backup", "go back"):
        r.m.key("meta_l")
        time.sleep(2)
        r.m.type(words)
        time.sleep(3)
        r.m.shot("launcher-" + words.replace(" ", "-"))
        if words == "backup":
            r.m.key("ret")
            time.sleep(7)
            r.m.shot("launcher-opened")
            r.expect(desk(r, "pgrep -u test -xa ground-control | grep -q backup")[0] == 0, "typing backup opens Back up your files")
        else:
            r.m.key("esc")
            time.sleep(1)
    # Fixes as Ground Control runs them: each names its steps, then its outcome.
    for fix, steps in [("fix boot-entry", 3), ("fix sleep", 3), ("fix app-store", 4), ("space free --yes", 2)]:
        code, said = r.m.run(f"bash -c 'discovery --window {fix} < <(sleep 900 2>/dev/null) 2>&1'", wait=900)
        print(said)
        named = [l for l in said.splitlines() if l.startswith("@at ") and not l.startswith("@at 0 0")]
        r.expect(code == 0 and len(named) >= steps and "@result" in said, f"'{fix}' names its steps and says how it went")
    # Light mode, changed while it is open.
    desk(r, "mkdir -p ~/.config/cosmic/com.system76.CosmicTheme.Mode/v1; echo false > ~/.config/cosmic/com.system76.CosmicTheme.Mode/v1/is_dark")
    time.sleep(6)
    r.m.shot("gc-light")
    print(r.m.run("ldd /usr/bin/ground-control; ls -l /usr/bin/ground-control; cat /tmp/gc-home.log | tail -20")[1])
    print(desk(r, "ps -o rss,cputime,comm -C ground-control; journalctl --user -b --no-pager | grep -i ground | tail")[1])
    r.healthy("at the desktop")


def s_local_ai(r):
    """At the real desktop: Local AI opens after an update from the release before, is one window however often it is started, and closes."""
    r.install(autologin=True)
    r.boot()
    # Until 5.157 its name in /usr/bin was a link to the installer.
    r.fetch_upgrade()
    new = r.stage()
    r.restart()
    r.check(r.version() == new, f"this build runs ({r.build()})")
    r.expect(r.m.run("test -f /usr/bin/local-ai -a ! -L /usr/bin/local-ai && /usr/bin/discovery-installer --help | grep -q 'installer window'")[0] == 0, "Local AI and the installer are two programs")
    signed_in(r)
    desk(r, "pkill -u test -x ground-control; sleep 1")
    # A chat to look at, and every kind of page.
    ai = "/home/test/.local/share/discovery/local-ai"
    chat = {"id": "c1", "title": "Raised beds", "msgs": [{"user": True, "text": "What goes where?"}, {"text": "## A plan\n\n| Bed | Spring |\n|---|---|\n| Sunny | Peas |\n\n1. **Start** inside\n\n```python\nprint(1)\n```"}], "updated": 1}
    r.m.run(f"runuser -u test -- mkdir -p {ai}/chats; echo {shlex.quote(json.dumps(chat))} > {ai}/chats/c1.json; chown test: {ai}/chats/c1.json")
    for name, asks in [("new", ""), ("chat", "DISCOVERY_DEMO_CHAT=c1"), *((s, f"DISCOVERY_DEMO_SHEET={s}") for s in ("today", "settings", "models", "settings-tools", "settings-schedules", "settings-voice"))]:
        desk(r, f"({asks} DISCOVERY_DEMO_SIZE=1100x760 setsid local-ai > /tmp/ai-{name}.log 2>&1 &)")
        time.sleep(8)
        r.m.shot(f"ai-{name}")
        log = r.m.run(f"tail -c 1500 /tmp/ai-{name}.log")[1].strip()
        r.expect(desk(r, "pgrep -u test -x local-ai >/dev/null")[0] == 0 and "panicked" not in log, f"Local AI opens ({name})" + (f" [{log}]" if log else ""))
        desk(r, "pkill -u test -x local-ai; sleep 1")
    # The way older menu entries ask for it; and a second start is the same window.
    desk(r, "(setsid discovery-installer --local-ai > /tmp/old.log 2>&1 &)")
    time.sleep(6)
    desk(r, "timeout 20 local-ai")
    r.expect(desk(r, "test $(pgrep -u test -x local-ai | wc -l) = 1")[0] == 0, "a second start shows the first window")
    r.m.shot("ai-again")
    print(desk(r, "ps -o rss,cputime,args -C local-ai")[1])
    window(r, "local-ai --words", "ai-words")
    r.healthy("at the desktop")


OLLAMA = "http://127.0.0.1:11434/api"


def pulled_out(r, mine, names, move, answers):
    """The USB drive with the models (late0) is pulled out in the middle of things, and plugged in again."""
    usual = "/mnt/Big/AI Models/Ollama"

    def out(what):
        r.m.qmp("device_del", id="late0")
        code, text = r.m.run("for n in $(seq 30); do [ -e /dev/disk/by-uuid/$(sed -n 's,^PathExists=/dev/disk/by-uuid/,,p' /etc/systemd/system/discovery-models.path) ] || break; sleep 1; done; "
                             "for n in $(seq 20); do findmnt -n /mnt/Big >/dev/null || break; sleep 1; done; sleep 2; systemctl is-active ollama; findmnt -n /mnt/Big; ls -A /mnt/Big; discovery ai models", wait=90)
        print(f"-- pulled out {what}:\n{text}")
        r.expect("isn't connected" in text and "Big" in text, f"pulled out {what}: it says which drive is missing")
        r.expect(text.split("\n")[0].strip() != "active", "the engine rests")
        r.expect(r.m.run("ls -A /mnt/Big")[1].strip() == "", "the drive's empty folder stays empty")

    def back():
        r.m.qmp("device_add", driver="usb-storage", id="late0", drive="late", bus="xhci.0")
        text = r.m.run("for n in $(seq 60); do systemctl is-active -q ollama && break; sleep 1; done; sleep 2; findmnt -no SOURCE,LABEL /mnt/Big; systemctl is-active ollama; systemctl is-active -q ollama || journalctl -b -n 15 --no-pager -o cat -u ollama -u mnt-Big.mount -u discovery-models-drive -u discovery-models.path")[1]
        r.expect("active" in text.split(), f"plugged in again: {text.strip()}")
        now = names()
        r.expect(now == mine, "and every model is back" + ("" if now == mine else f": {now}"))

    # In an answer, with another program looking at a file there (as Files does),
    # and with another name on the drive when it comes back.
    r.m.ok("e2label $(findmnt -no SOURCE /mnt/Big) Renamed; echo hi > /mnt/Big/note.txt; systemd-run -q --unit=looking sh -c 'cd /mnt/Big; exec sleep 5000 < /mnt/Big/note.txt'")
    r.m.run(f"( curl -sS {OLLAMA}/generate -d '{{\"model\":\"smollm:135m\",\"prompt\":\"Tell a very long story\",\"options\":{{\"num_predict\":20000}}}}' > /tmp/answer.log 2>&1 ) > /dev/null 2>&1 &")
    time.sleep(8)
    out("in an answer")
    print(r.m.run("tail -c 300 /tmp/answer.log; journalctl -b -n 25 --no-pager -o cat -u ollama -u mnt-Big.mount -u discovery-models-drive -u discovery-models.path")[1])
    back()
    answers("after that")
    r.m.run("systemctl stop looking")
    # In a download: it waits, and goes on where it was.
    r.m.run("( discovery ai models get qwen2.5:3b > /tmp/get.log 2>&1; echo ended $? >> /tmp/get.log ) > /dev/null 2>&1 &")
    r.m.run("for n in $(seq 300); do [ \"$(tail -n 1 /tmp/get.log | awk '{print ($2 > 300000000)}')\" = 1 ] && break; sleep 0.2; done", wait=90)
    out("in a download")
    before = r.m.run("tail -n 2 /tmp/get.log")[1].strip()
    r.expect("ended" not in before, f"the download waits: {before}")
    n = int(r.m.run("wc -l < /tmp/get.log")[1])
    mine_now = sorted(mine)
    r.m.qmp("device_add", driver="usb-storage", id="late0", drive="late", bus="xhci.0")
    after = r.m.run(f"for n in $(seq 400); do grep -q ended /tmp/get.log && break; sleep 1; done; tail -n +{n + 1} /tmp/get.log | head -n 3; tail -n 2 /tmp/get.log", wait=420)[1]
    print(after)
    r.expect("is ready" in after, "with the drive back it finishes by itself")
    if "is ready" not in after:
        print(r.m.run("ls -la '/mnt/Big/AI Models/Ollama/blobs' | grep partial; journalctl -b -n 60 --no-pager -o cat -u ollama")[1])
    r.expect("qwen2.5:3b" in names(), "the new model is there")
    # On the disk before the drive is pulled again, or the removal can be lost and
    # the model is back: ext4 writes such things only every few seconds.
    r.m.ok("ollama rm qwen2.5:3b && sync")
    r.check(names() == mine_now, "with all the others")
    # In a move away from it, and then in one to it.
    r.m.ok("install -d -o test -g test /home/test/Other")
    r.m.run("( SUDO_USER=test discovery ai models move /home/test/Other --app > /tmp/away.log 2>&1 < <(exec sleep 1000 2>/dev/null); echo ended >> /tmp/away.log ) > /dev/null 2>&1 &")
    time.sleep(3)
    out("in a move away from it")
    print(r.m.run("for n in $(seq 60); do grep -q ended /tmp/away.log && break; sleep 1; done; grep -v '^@' /tmp/away.log; cat /etc/systemd/system/ollama.service.d/discovery-models.conf", wait=90)[1])
    r.expect("unplugged" in r.m.run("cat /tmp/away.log")[1], "the move stops and says why")
    back()
    move("/home/test/Other")
    r.check(names() == mine, "tried again, every model is moved")
    r.m.run("( SUDO_USER=test discovery ai models move '/mnt/Big/AI Models' --app > /tmp/to.log 2>&1 < <(exec sleep 1000 2>/dev/null); echo ended >> /tmp/to.log ) > /dev/null 2>&1 &")
    time.sleep(3)
    r.m.qmp("device_del", id="late0")
    print(r.m.run("for n in $(seq 60); do grep -q ended /tmp/to.log && break; sleep 1; done; grep -v '^@' /tmp/to.log; sleep 5; findmnt -n /mnt/Big; ls -A /mnt/Big", wait=90)[1])
    r.expect("unplugged" in r.m.run("cat /tmp/to.log")[1], "a move to it stops and says why")
    r.expect(r.m.run("ls -A /mnt/Big")[1].strip() == "", "and leaves nothing in its empty folder")
    r.check(names() == mine, "every model still works from where it was")
    r.m.qmp("device_add", driver="usb-storage", id="late0", drive="late", bus="xhci.0")
    # Nothing waits for this drive now, so it opens as at the next start.
    r.m.run("sleep 4; mount /mnt/Big")
    move("/mnt/Big/AI Models")
    r.check(names() == mine, f"tried again, they are all in {usual}")
    answers("after all of that")


def late(r):
    """The drive "big" is plugged in by USB while the computer runs."""
    r.m.qmp("blockdev-add", **{"node-name": "late", "driver": "qcow2", "file": {"driver": "file", "filename": os.path.join(r.dir, "big.qcow2")}})
    r.m.qmp("device_add", driver="usb-storage", id="late0", drive="late", bus="xhci.0")
    r.m.run("for n in $(seq 40); do [ -e /dev/disk/by-label/Big ] && break; sleep 0.5; done")


def model_drives(r, drives):
    """A computer with four models and other drives. Gives back the models, and ways to look, move and ask."""
    def names():
        out = r.m.run(f"curl -fsS --retry 30 --retry-delay 1 --retry-all-errors {OLLAMA}/tags", wait=60)[1]
        try:
            return sorted(m["name"] for m in json.loads(out)["models"])
        except (ValueError, KeyError):
            return out

    def move(to, good=True, wait=400):
        code, out = r.m.run(f"SUDO_USER=test discovery ai models move '{to}' --app < <(exec sleep 1000 2>/dev/null)", wait=wait)
        out = "\n".join(i for i in out.splitlines() if not i.startswith("@ "))
        if (code == 0) != good:
            print(r.m.run("cat /etc/systemd/system/ollama.service.d/discovery-models.conf; journalctl -b --no-pager -o cat -u ollama -u discovery-models.path -n 60; findmnt; discovery log 2>/dev/null | tail -20")[1])
        r.check((code == 0) == good, f"moving to {to}: {out[-600:]}")
        return out

    def answers(note):
        code, out = r.m.run(f"curl -fsS {OLLAMA}/generate -d '{{\"model\":\"smollm:135m\",\"prompt\":\"Hi\",\"stream\":false,\"options\":{{\"num_predict\":8}}}}'", wait=200)
        r.check(code == 0 and '"response"' in out, f"a model answers {note}" + ("" if code == 0 else out + r.m.run("journalctl -u ollama -n 30 --no-pager -o cat")[1]))

    def set_up():
        r.fetch_upgrade()
        r.stage()
        r.restart()
        r.m.ok("pacman -Sy --noconfirm --needed ollama >/tmp/pac.log 2>&1 || { tail -20 /tmp/pac.log; false; }", wait=600)
        r.m.ok("systemctl enable --now ollama.service")
        print(r.m.run("systemctl cat ollama.service --no-pager; id ollama; ls -ld /var/lib/ollama")[1])

    r.m.others = [(n, 12) for n in drives]
    r.install()
    r.boot()
    set_up()
    r.m.ok("; ".join(f"mkfs.ext4 -q -L Big /dev/disk/by-id/virtio-{n} || exit 1" if n == "big" else f"mkfs.ntfs -q -f -L Games /dev/disk/by-id/virtio-{n} || exit 1" for n in drives) + "; udevadm settle", wait=200)
    r.m.ok("for m in all-minilm smollm:135m; do for n in 1 2 3; do ollama pull $m >/dev/null 2>&1 && break; sleep 10; done; done", wait=600)
    # A big one that only has to be carried, so there is time for a power cut.
    r.m.ok("""cd /var/lib/ollama && head -c 3G /dev/urandom > b && s=$(sha256sum b | cut -d' ' -f1) && mv b blobs/sha256-$s
        c=$(cat manifests/registry.ollama.ai/library/smollm/135m | jq -c .config)
        mkdir -p manifests/registry.ollama.ai/library/heavy
        echo "{\\"schemaVersion\\":2,\\"mediaType\\":\\"application/vnd.docker.distribution.manifest.v2+json\\",\\"config\\":$c,\\"layers\\":[{\\"mediaType\\":\\"application/vnd.ollama.image.model\\",\\"digest\\":\\"sha256:$s\\",\\"size\\":3221225472}]}" > manifests/registry.ollama.ai/library/heavy/latest
        chown -R ollama:ollama /var/lib/ollama; sync""", wait=200)
    # One the engine puts together itself, as with those from Hugging Face.
    r.m.ok("cd /tmp && printf 'FROM smollm:135m\\nSYSTEM Hi\\n' > made && ollama create made -f made && sync")
    mine = names()
    r.check(len(mine) == 4, f"four models are here: {mine}")
    print(r.m.run("ollama --version; ls -R /var/lib/ollama/manifests* | head -40")[1])
    answers("from the usual place")
    return mine, names, move, answers, set_up


def s_models(r):
    """Local AI's models move to another drive, through a power cut and a start without it, and a reinstall finds them again."""
    mine, names, move, answers, set_up = model_drives(r, ["big"])
    # Opened by a click in Files: under /run/media, for that person alone.
    r.m.ok("mkdir -p /run/media/test && setfacl -m u:test:rx /run/media/test 2>/dev/null; mkdir -p /run/media/test/Big && mount /dev/disk/by-id/virtio-big /run/media/test/Big && mkdir '/run/media/test/Big/AI Models' && chown -R test:test /run/media/test/Big")
    # The power goes while the big one is on its way.
    r.m.tell("SUDO_USER=test discovery ai models move '/run/media/test/Big/AI Models' --app > /tmp/move.log 2>&1 < <(exec sleep 1000 2>/dev/null)")
    time.sleep(7)
    r.m.pull_plug()
    r.boot()
    print(r.m.run("ls -la '/mnt/Big/AI Models/Ollama/blobs' /var/lib/ollama/blobs; cat /etc/fstab; systemctl cat ollama --no-pager | tail -5")[1])
    r.check(names() == mine, "after a power cut on the way every model is still there")
    answers("after the power cut")
    out = move("/mnt/Big/AI Models")
    r.check(names() == mine, "every model is there after the move")
    answers("from the other drive")
    r.expect(r.m.run("ls /var/lib/ollama/blobs 2>/dev/null")[1].strip() == "", "the old copies are gone")
    r.m.ok("ollama rm all-minilm && ollama pull all-minilm >/dev/null 2>&1; ls '/mnt/Big/AI Models/Ollama/manifests/registry.ollama.ai/library/all-minilm'", wait=200)
    r.say("a new download lands there too")
    r.restart()
    r.check(names() == mine, "and after a restart")
    r.healthy("with models on another drive")
    # The drive is taken out, then plugged in again while the computer runs.
    r.m.off()
    r.m.others = []
    r.boot()
    r.expect(r.m.run("systemctl is-active ollama")[1].strip() == "inactive", "without the drive the engine waits")
    r.expect(r.m.run("ls -A /mnt/Big")[1].strip() == "", "and nothing is written where the drive belongs")
    # Plugged in while the computer runs: the engine starts by itself.
    late(r)
    r.expect(r.m.run("for n in $(seq 40); do systemctl is-active -q ollama && break; sleep 1; done; sleep 3; findmnt -no SOURCE /mnt/Big")[1].strip() != "", "plugged in later, the drive opens")
    r.expect(names() == mine, "and the models are back by themselves")
    r.m.off()
    r.m.others = [("big", 12)]
    r.boot()
    r.check(names() == mine, "with the drive back they are all there")
    # Files of a person and an account the new system doesn't know by number.
    r.m.ok("systemctl stop discovery-models.path ollama; chown -R 987:986 '/mnt/Big/AI Models/Ollama'; chmod -R o-rwx '/mnt/Big/AI Models/Ollama'; echo mine > /mnt/Big/letter.txt; sync")
    uuid = r.m.ok("blkid -s UUID -o value /dev/disk/by-id/virtio-big").strip()
    r.off_for_usb()
    # The whole drive with DiscoveryOS is erased; the other one is left alone.
    r.install(hostname="fresh", open_drives=[uuid])
    r.boot()
    r.check(r.m.ok("cat /mnt/Big/letter.txt").strip() == "mine", "a reinstall leaves the other drive alone")
    set_up()
    r.check(names() == [], "a fresh install has no models")
    if r.a.installer:
        r.m.qmp("set_link", name="net0", up=False)
    move("/mnt/Big/AI Models")
    r.check(names() == mine, "the same folder brings every model back, without the internet")
    answers("after a reinstall")
    r.m.qmp("set_link", name="net0", up=True)
    r.restart()
    r.check(names() == mine, "and they stay")
    r.healthy("after a reinstall with the old models")


def s_models_usb(r):
    """The USB drive with Local AI's models is pulled out in an answer, a download and a move, and comes back by another name."""
    mine, names, move, answers, _ = model_drives(r, ["big"])
    r.m.off()
    r.m.others = []
    r.boot()
    late(r)
    r.m.ok("mkdir -p /run/media/test/Big && mount /dev/disk/by-label/Big /run/media/test/Big && mkdir '/run/media/test/Big/AI Models' && chown -R test:test /run/media/test/Big")
    move("/run/media/test/Big/AI Models")
    pulled_out(r, mine, names, move, answers)
    r.healthy("after all that")


def s_models_windows(r):
    """Local AI's models move to a home folder and to a drive in Windows' format, and work from there."""
    mine, names, move, answers, _ = model_drives(r, ["big", "win"])
    r.m.ok("mkdir -p /run/media/test/Big && mount /dev/disk/by-id/virtio-big /run/media/test/Big && chown test:test /run/media/test/Big")
    move("/run/media/test/Big")
    # A home folder, and a drive in Windows' format.
    r.m.ok("install -d -o test -g test '/home/test/My models'")
    move("/home/test/My models")
    r.check(names() == mine, "in a home folder too")
    answers("from a home folder")
    r.m.ok("mkdir -p /run/media/test/Games && mount -t ntfs3 -o uid=1000,gid=1000,umask=022,windows_names /dev/disk/by-id/virtio-win /run/media/test/Games && mkdir /run/media/test/Games/AI && ls -la /run/media/test/Games")
    move("/run/media/test/Games/AI")
    r.check(names() == mine, "on a drive in Windows' format too")
    answers("from a drive in Windows' format")
    r.restart()
    r.check(names() == mine, "and after a restart")
    answers("then too")
    move("/home/test/My models")
    r.check(names() == mine, "and back again")


def computer_ready(r, fake_model):
    """This build on a desktop, set up to use the computer, with the stand-in model."""
    r.install(autologin=True)
    r.boot()
    # The stick carries the released build: this one's come with its upgrade.
    r.fetch_upgrade()
    new = r.stage()
    r.restart()
    r.check(r.version() == new, f"this build runs ({r.build()})")
    signed_in(r)
    r.m.shot("desktop")
    ai = "/home/test/.local/share/discovery/local-ai"
    prefs = {"default_model": fake_model.CHAT, "computer": True, "computer_model": fake_model.EYES, "computer_deaf": True, "shortcut_added": True, "words_shortcut_added": True}
    r.m.ok(f"install -d -o test -g test /home/test/.local/share/discovery {ai} && printf '%s' {shlex.quote(json.dumps(prefs))} > {ai}/prefs.json && chown test:test {ai}/prefs.json")
    # What setting up Local AI does for the mouse and keys (setup.rs).
    r.m.ok("for i in 1 2 3; do pacman -Sy --noconfirm --needed ydotool >/tmp/pac.log 2>&1 && break; sleep 10; done; pacman -Q ydotool || { tail -20 /tmp/pac.log; false; }", wait=600)
    r.m.ok("echo uinput > /etc/modules-load.d/uinput.conf; echo 'KERNEL==\"uinput\", SUBSYSTEM==\"misc\", TAG+=\"uaccess\", OPTIONS+=\"static_node=uinput\"' > /etc/udev/rules.d/43-uinput.rules; udevadm control --reload-rules; modprobe uinput; udevadm trigger --name-match=uinput; udevadm settle")
    # The stand-in for Ollama answers where Ollama would.
    r.m.run("systemctl disable --now ollama.service ollama.socket")
    r.m.ok(f"systemd-run --unit=fake-ollama --property=Restart=always systemd-socket-activate -l 127.0.0.1:11434 /usr/lib/systemd/systemd-socket-proxyd 10.0.2.2:{fake_model.PORT}; sleep 2; curl -fsS 127.0.0.1:11434/api/version")
    # COSMIC's one question, answered beforehand (it is tried by hand: docs/BUILDING.md).
    desk(r, "gdbus call --session --dest org.freedesktop.impl.portal.PermissionStore --object-path /org/freedesktop/impl/portal/PermissionStore --method org.freedesktop.impl.portal.PermissionStore.SetPermission screenshot true screenshot '' \"['yes']\"")
    return ai


def s_computer(r):
    """Local AI uses the computer for real: it looks, clicks to the point, types, asks before Enter, and stops when the mouse is taken."""
    import fake_model
    model = fake_model.Model()
    model.keep = r.dir
    ai = computer_ready(r, fake_model)
    # A person with a left-handed mouse and natural scrolling, as COSMIC's own
    # Settings writes it: neither is for the helper's mouse (5.159).
    desk(r, "mkdir -p ~/.config/cosmic/com.system76.CosmicComp/v1; cd ~/.config/cosmic/com.system76.CosmicComp/v1; "
            "printf %s '(state: Enabled, left_handed: Some(true), scroll_config: Some((method: None, natural_scroll: Some(true), scroll_button: None, scroll_factor: Some(3.0))))' > x.new; mv x.new input_default")
    # As the dock does it. The key and mouse helper isn't running yet: Local AI starts it.
    desk(r, "(setsid local-ai > /tmp/local-ai.log 2>&1 &)")
    time.sleep(12)
    r.m.shot("local-ai")
    comp = r.m.run("pgrep -x cosmic-comp")[1].split()
    drive = writes(r)
    r.m.type(f"open {model.page} in firefox and click each square, then type the words\n")

    def until(done, seconds):
        end = time.time() + seconds * r.m.slow
        while time.time() < end and not done():
            time.sleep(1)
        return done()
    until(lambda: any("open" in t for t in model.told), 90)
    r.m.shot("page")
    r.expect("--bar" in r.m.run("pgrep -a local-ai")[1], "the bar with Pause and Stop is up")
    # The desktop itself must not fall over when the window is put away.
    if r.m.run("pgrep -x cosmic-comp")[1].split() != comp:
        print(r.m.run("journalctl -b --no-pager _COMM=cosmic-comp | grep -v 'EGL' | head -80; coredumpctl info cosmic-comp --no-pager | head -120", wait=120)[1])
        r.check(False, "the desktop keeps running while Local AI steps aside")
    # A keyboard set to Colemak (5.158), as COSMIC's own Settings writes it:
    # keys are pressed by their place, so the words come out right only if
    # Local AI knows where each letter is.
    layout = lambda variant: desk(r, "mkdir -p ~/.config/cosmic/com.system76.CosmicComp/v1; cd ~/.config/cosmic/com.system76.CosmicComp/v1; "  # noqa: E731
                                  f'''printf %s '(rules: "", model: "", layout: "us", variant: "{variant}", options: None, repeat_delay: 600, repeat_rate: 25)' > x.new; mv x.new xkb_config''')
    layout("colemak")
    # A knock on the desk isn't taking the mouse.
    until(lambda: any(t.get("n") == 1 for t in model.told), 60)
    r.m.nudge(3, 2)
    until(lambda: any(s["action"] == "key" for s in model.steps), 180)
    time.sleep(6)
    r.m.shot("asks")
    hits = [t for t in model.told if "n" in t]
    print("told:", model.told, "\nsaw:", model.saw, "\nsteps:", model.steps)
    print(desk(r, f"cat /tmp/local-ai.log; tail -c 1500 {ai}/chats/*.json; cat {ai}/computer/*; systemctl --user status discovery-ydotoold --no-pager; cat .config/cosmic/com.system76.CosmicComp/v1/input_devices; cosmic-randr list --kdl; ls -l /dev/uinput /dev/input; grep -A4 -i mouse /proc/bus/input/devices")[1])
    r.check(any("open" in t for t in model.told), "it opened the page")
    r.expect(len(hits) == len(fake_model.SPOTS) and all(t["hit"] for t in hits), f"each square was hit at the first try: {hits}")
    r.expect(all(abs(t["dx"]) <= 4 and abs(t["dy"]) <= 4 for t in hits), "within four points of the middle")
    r.check(model.steps and model.steps[-1]["action"] == "key", "the words are typed, and Enter is next")
    r.expect(not any("typed" in t for t in model.told), "Enter waits for the person")
    # The window came back with its card, and the keyboard is in it. (Typed by
    # places on a US keyboard here, so that layout is set again.)
    layout("")
    time.sleep(3)
    r.m.type("go ahead\n")
    until(lambda: model.steps[-1]["action"] == "done", 60)
    time.sleep(6)
    r.m.shot("done")
    typed = [t["typed"] for t in model.told if "typed" in t]
    wrote(r, drive, f"a job on the computer, {len(model.steps)} steps")
    r.expect(typed == [fake_model.WORDS], f"after the OK, Enter was pressed once, and the words arrived whole: {typed}")
    # Minimized and brought back, never closed; and its icon is in the panel.
    r.expect('"panel_icon_added":true' in r.m.run(f"cat {ai}/prefs.json")[1].replace(" ", "") and "LocalAIPanel" in r.m.run("cat /home/test/.config/cosmic/com.system76.CosmicPanel.*/v1/plugins_*")[1], "its icon is in the panel")
    r.expect("--panel" in r.m.run("pgrep -a local-ai")[1], "and the panel runs it")
    chats = r.m.run(f"cat {ai}/chats/*.json")[1]
    r.expect("All six squares" in chats, "the chat says how it ended")
    # Firefox gives the names of its buttons and boxes, and a long job has a
    # notepad and is looked over before it is called done.
    r.expect(bool(model.numbers), "the box was pressed by its name, not its place")
    r.expect("parts" in model.asked and model.asked[-1] == "check", f"the job was split into parts, and checked at the end: {model.asked}")
    # Taking the mouse makes it step back.
    model.job, model.wait = 2, 2
    n = len(model.steps)
    r.m.type("now open firefox again and scroll down the page\n")
    until(lambda: len(model.steps) > n + 1, 60)
    for _ in range(12):
        r.m.nudge(40, 25)
    time.sleep(8)
    r.m.shot("taken")
    was = len(model.steps)
    time.sleep(8)
    r.expect(len(model.steps) > n and len(model.steps) == was, f"it stops when the mouse is taken ({was - n} steps)")
    turned = [t["wheel"] for t in model.told if "wheel" in t]
    r.expect(turned and all(w > 0 for w in turned), f"down is down, whatever the person's own mouse does: {turned[:8]}")
    r.expect('"paused":true' in r.m.run(f"cat {ai}/computer/*.json")[1].replace(" ", ""), "and waits to be told to carry on")
    print(desk(r, "cat /tmp/local-ai.log; ps -C local-ai,discovery-installer -o pid,pcpu,etime,args; journalctl --user -b -p warning --no-pager | tail -30")[1])


# What has gone to the drive since it started, and which program asked for it.
# (Btrfs compresses and writes out later, on nobody's account: the drive's own
# count is the true one, the programs' are what they handed over.)
WRITES = """import glob, json
p = {}
for f in glob.glob('/proc/[0-9]*/io'):
    try:
        n = [int(l.split()[1]) for l in open(f) if l.startswith('write_bytes')][0]
        if n: p[f.split('/')[2]] = [open(f[:-2] + 'comm').read().strip(), n]
    except (OSError, IndexError): pass
s = open('/sys/block/nvme0n1/stat').read().split()
print(json.dumps({'drive': int(s[6]) * 512, 'times': int(s[4]), 'up': float(open('/proc/uptime').read().split()[0]), 'programs': p}))"""


def writes(r, sync=True):
    return json.loads(r.m.ok(("sync; " if sync else "") + f"python3 -c {shlex.quote(WRITES)}"))


def wrote(r, a, what, b=None):
    """MB that went to the drive since `a`, and who wrote most of it."""
    b = b or writes(r)
    mb = (b["drive"] - a["drive"]) / 1e6
    by = {}
    for pid, (name, n) in b["programs"].items():
        by[name] = by.get(name, 0) + n - (a["programs"].get(pid, [name, 0])[1])
    top = ", ".join(f"{n} {v / 1e6:.2f}" for n, v in sorted(by.items(), key=lambda i: -i[1])[:10] if v > 0)
    r.say(f"WRITES {what}: {mb:.2f} MB in {b['up'] - a['up']:.0f} s, {b['times'] - a['times']} writes [{top}]")
    return mb


def newest_build(r):
    """Install, and bring in this branch's build."""
    r.install(autologin=True)
    r.boot()
    r.fetch_upgrade()
    new = r.stage()
    r.restart()
    r.check(r.version() == new, f"this build runs ({r.build()})")


def s_wear(r):
    """What a computer left alone at its desktop writes to its drive."""
    newest_build(r)
    signed_in(r)
    # Left alone for half an hour it goes to sleep, and then writes nothing at all.
    r.m.ok("systemctl mask --runtime sleep.target suspend.target hibernate.target hybrid-sleep.target")
    zero = {"drive": 0, "times": 0, "up": 0, "programs": {}}
    a = writes(r)
    wrote(r, zero, "starting up and signing in", a)
    time.sleep(900)
    b = writes(r)
    wrote(r, a, "the first quarter of an hour", b)
    r.m.ok("touch /run/since")
    first = b
    for i in range(8):
        time.sleep(300)
        # Not synced here: that would itself be a write.
        c = writes(r, sync=False)
        wrote(r, b, f"left alone, part {i + 1}", c)
        b = c
    mb = wrote(r, first, "left alone, all")
    print(r.m.run("find / -xdev -newer /run/since -type f -printf '%s %TT %p\\n' 2>/dev/null | grep -v -E ' /(proc|sys|run|dev)/' | sort -rn | head -60; for d in /home /var /root; do find $d -xdev -newer /run/since -type f -printf '%s %TT %p\\n'; done | sort -rn | head -80")[1])
    print(r.m.run("cat /proc/swaps; findmnt -t btrfs,vfat -o TARGET,OPTIONS; journalctl --disk-usage; journalctl -b --no-pager -o json --output-fields=SYSLOG_IDENTIFIER --since -40min | grep -o '\"SYSLOG_IDENTIFIER\":\"[^\"]*' | sort | uniq -c | sort -rn | head -25")[1])
    hour = mb / (b["up"] - first["up"]) * 3600
    r.say(f"WRITES an hour left alone: {hour:.1f} MB, {hour * 24 / 1000:.2f} GB a day")
    r.expect(hour < 200, "a computer left alone writes little")


def s_wear_work(r):
    """What the work in the background, a crash and the weekly update write to the drive."""
    r.m.memory = 8192
    newest_build(r)
    r.make_files()
    time.sleep(60)
    save = ("import os\nfor i in range(50):\n f=open('/home/test/.t','wb'); f.write(os.urandom(50000)); f.flush(); os.fsync(f.fileno()); f.close(); os.rename('/home/test/.t','/home/test/t')\n"
            " d=os.open('/home/test',0); os.fsync(d); os.close(d)")
    a = writes(r)
    r.m.ok(f"python3 -c {shlex.quote(save)}")
    wrote(r, a, "a 50 KB file saved safely 50 times (2.5 MB)")
    for unit in ("home-snapshot", "space", "doctor", "backup", "cleanup", "settings-copy", "flatpak-update", "library-update"):
        for go in ("first", "again"):
            a = writes(r)
            r.m.run(f"systemctl start discovery-{unit}.service", wait=300)
            wrote(r, a, f"{unit}, {go}")
    a = writes(r)
    desk(r, "discovery notify")
    wrote(r, a, "notify")
    # A program with 3 GB in memory crashes, with systemd's limits and with ours.
    crash = "import os\nb=[os.urandom(1<<26) for i in range(48)]\nos.abort()"
    mb = {}
    for whose in ("stock", "ours"):
        if whose == "stock":
            r.m.ok("mkdir -p /etc/systemd/coredump.conf.d; printf '[Coredump]\\nProcessSizeMax=32G\\nExternalSizeMax=32G\\nCompress=yes\\n' > /etc/systemd/coredump.conf.d/99-test.conf")
        else:
            r.m.ok("rm /etc/systemd/coredump.conf.d/99-test.conf; rm -f /var/lib/systemd/coredump/*")
        a = writes(r)
        r.m.run(f"systemd-run --wait -q -p LimitCORE=infinity python3 -c {shlex.quote(crash)}", wait=600)
        r.m.run("for i in $(seq 300); do sleep 2; systemctl list-units --plain --no-legend 'systemd-coredump@*' | grep -q . || break; done", wait=700)
        mb[whose] = wrote(r, a, f"a crash of a program with 3 GB in memory, {whose} limits")
        print(r.m.run("ls -l /var/lib/systemd/coredump; coredumpctl --no-pager | tail -3; systemd-analyze cat-config systemd/coredump.conf | grep -v '^#'")[1])
    r.expect(mb["ours"] < mb["stock"] and mb["ours"] < 2400, "a crash writes no more than the limit allows")
    r.expect("python" in r.m.run("coredumpctl --no-pager")[1], "and is still listed")
    a = writes(r)
    out = r.m.run("discovery update --latest --anyway", wait=1500)[1]
    print(out[-2500:])
    wrote(r, a, "the weekly update, made ready")


def weigh(r, what, user=False):
    """tests/vm/weigh.py inside: `snap` as root, `open` as the person."""
    r.m.ok(f"[ -s /run/weigh.py ] || {{ echo {base64.b64encode(open(os.path.join(HERE, 'weigh.py'), 'rb').read()).decode()} | base64 -d > /run/weigh.py; chmod 644 /run/weigh.py; }}")
    cmd = f"python3 /run/weigh.py {what}"
    return desk(r, cmd)[1].strip().splitlines()[-1:] if user else json.loads(r.m.ok(cmd))


def weighed(r, what, a, b, rows=14):
    """Processor time, wake-ups and memory between two snaps, biggest first."""
    s = b["up"] - a["up"]
    top = sum(v - a["groups"].get(k, 0) for k, v in b["groups"].items() if k == "/")
    r.say(f"WEIGHT {what}: {1000 * top / s:.2f} ms of processor a second, {(b['started'] - a['started']) / s * 60:.1f} programs started a minute, {b['used']} MB in use ({b['shared']} shared, {b['slab']} kernel), over {s:.0f} s")
    was = {p: v for p, v in a["programs"].items() if b["programs"].get(p, {}).get("name") == v["name"]}
    grew = [(v["cpu"] - was.get(p, {"cpu": 0})["cpu"], v["wakes"] - was.get(p, {"wakes": 0})["wakes"], v["mb"], v["name"]) for p, v in b["programs"].items()]
    print("  by processor:", *(f"\n    {1000 * c / s:7.3f} ms/s {w / s:6.2f} wakes/s {m:6.1f} MB  {n}" for c, w, m, n in sorted(grew, reverse=True)[:rows]))
    print("  by wake-ups:", *(f"\n    {1000 * c / s:7.3f} ms/s {w / s:6.2f} wakes/s {m:6.1f} MB  {n}" for c, w, m, n in sorted(grew, key=lambda i: -i[1])[:rows]))
    print("  by memory:", *(f"\n    {m:6.1f} MB  {n}" for c, w, m, n in sorted(grew, key=lambda i: -i[2])[:rows * 2]))
    print("  by service, also those that ended:", *(f"\n    {1000 * c / s:7.3f} ms/s  {k}" for c, k in sorted(((v - a["groups"].get(k, 0), k) for k, v in b["groups"].items()), reverse=True)[:rows * 2]))


def weight_of(r, note):
    """Start-up, windows, and eleven minutes left alone, of the build that runs."""
    signed_in(r)
    r.m.ok("systemctl mask --runtime sleep.target suspend.target hibernate.target hybrid-sleep.target")
    print(r.m.run("systemd-analyze time; systemd-analyze blame --no-pager | head -45; systemd-analyze critical-chain --no-pager")[1])
    print(desk(r, "systemd-analyze --user time; systemd-analyze --user blame --no-pager | head -25; systemd-analyze --user critical-chain --no-pager")[1])
    zero = {"up": 0, "programs": {}, "groups": {}, "started": 0}
    weighed(r, f"{note}, starting up and signing in", zero, weigh(r, "snap"))
    desk(r, "pkill -u test -x ground-control; sleep 1")
    for cmd in ("ground-control", "local-ai", "cosmic-files"):
        for cold in (True, False):
            ms = []
            for _ in range(3 if cold else 5):
                if cold:
                    r.m.ok("sync; echo 3 > /proc/sys/vm/drop_caches; sleep 2")
                ms += weigh(r, f"open 3 {cmd}", user=True)
                time.sleep(1)
            r.say(f"WEIGHT {note}, {cmd} on the screen after {', '.join(ms)} ms ({'from the drive' if cold else 'again'})")
    # Left open, nobody touching it.
    for cmd in ("ground-control", "local-ai"):
        desk(r, f"(setsid {cmd} > /tmp/open.log 2>&1 &)")
        time.sleep(40)
        a = weigh(r, "snap")
        time.sleep(120)
        weighed(r, f"{note}, {cmd} open", a, weigh(r, "snap"), rows=6)
        desk(r, f"pkill -u test -x {cmd}; sleep 1")
    time.sleep(60)
    a = weigh(r, "snap")
    time.sleep(660)
    weighed(r, f"{note}, left alone", a, weigh(r, "snap"))
    print(r.m.run("journalctl -b --no-pager -o short-monotonic | grep -E 'Consumed .* CPU' | sed 's/vmtest systemd//' | tail -80; journalctl -b --no-pager | wc -l")[1])


def s_weight(r):
    """What the system and its own apps cost: start-up, windows, memory, and processor time when left alone. The release before, then this build."""
    r.m.memory = 8192
    r.install(autologin=True)
    r.boot()
    # The very first start also sets things up: the next is an ordinary one.
    signed_in(r)
    r.restart()
    weight_of(r, "released")
    r.fetch_upgrade()
    new = r.stage()
    r.restart()
    signed_in(r)
    r.restart()
    r.check(r.version() == new, f"this build runs ({r.build()})")
    weight_of(r, "this build")


def comp(r):
    """The desktop's own program, for the person signed in."""
    return r.m.run("pgrep -u test -x cosmic-comp")[1].split()


def picture(r, name):
    """The screen as the desktop sees it: QEMU can't take one of a graphics card that draws for itself."""
    r.m.shots += 1
    name = f"{r.m.shots:02d}-{name}.png"
    code, out = desk(r, "rm -rf /tmp/pic; mkdir -p /tmp/pic; timeout 30 cosmic-screenshot --interactive=false --notify=false --save-dir /tmp/pic >/dev/null; "
                        f"{CURL} -T /tmp/pic/*.png {WEB}/{name}")
    if code == 0:
        shutil.move(os.path.join(r.a.work, "web", name), os.path.join(r.dir, name))
    else:
        r.say(f"(no picture {name}: {out[-200:]})")


def lives(r, note):
    """See-through windows are minimized and looked at in small: does the desktop go on, or start over?"""
    for app in ("cosmic-files", "cosmic-edit"):
        was = comp(r)
        desk(r, f"(setsid {app} > /tmp/{app}.log 2>&1 &)")
        time.sleep(8)
        picture(r, f"{note}-{app}")
        for keys, name in ((("meta_l", "f9"), "minimized"), (("alt", "tab"), "switched"), (("meta_l", "w"), "workspaces")):
            r.m.key(*keys)
            time.sleep(4)
            if not was or comp(r) != was:
                r.say(f"the desktop started over ({note}, {app}, {name})")
                return False
            picture(r, f"{note}-{app}-{name}")
            if name != "minimized":
                r.m.key("esc")
                time.sleep(1)
        desk(r, f"pkill -u test -x {app}; sleep 1")
    return True


def s_minimize(r):
    """See-through windows (Files, Text Editor) are minimized with a graphics card, and without one: the desktop goes on."""
    r.install(autologin=True)
    r.m.graphics = True
    r.boot()
    signed_in(r)
    print(r.m.run("pacman -Q cosmic-comp mesa linux 2>/dev/null")[1])
    r.check("+virgl" in r.m.run("journalctl -b -k --no-pager | grep features:")[1], "there is a graphics card that draws")
    r.check("true" in desk(r, "cat ~/.config/cosmic/com.system76.CosmicTheme.Dark/v2/frosted_windows")[1], "windows are see-through")
    desk(r, "mkdir -p ~/.config/cosmic/com.system76.CosmicSettings.Shortcuts/v1; echo '{(modifiers: [Super], key: \"F9\"): Minimize}' > ~/.config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom; sync; "
            "gdbus call --session --dest org.freedesktop.impl.portal.PermissionStore --object-path /org/freedesktop/impl/portal/PermissionStore --method org.freedesktop.impl.portal.PermissionStore.SetPermission screenshot true screenshot '' \"['yes']\"; sleep 2")
    r.expect(lives(r, "with"), "the desktop goes on, with a graphics card")
    r.m.off()
    r.m.graphics = False
    r.boot()
    signed_in(r)
    good = lives(r, "without")
    log = r.m.run("journalctl -b --no-pager _COMM=cosmic-comp | grep panicked")[1].strip()
    # COSMIC 1.12.0 falls over here: its stand-in for a missing graphics card
    # has no blur ("Custom Shaders not initialized"). Mended upstream on Dec 8
    # 2026 (cosmic-comp aef7e8b), after 1.12.0; from 1.13 on this has to pass.
    # vercmp would call 1:1.12.0-2 newer than 1:1.12.0, so the release is cut off.
    version = r.m.ok("pacman -Q cosmic-comp 2>/dev/null | sed 's/.* //; s/-[^-]*$//'").strip()
    known = r.m.ok(f"vercmp {shlex.quote(version)} 1:1.12.0").strip() in ("0", "-1") and "Custom Shaders not initialized" in log
    if good or not known:
        r.expect(good, f"the desktop goes on, without a graphics card {log}")
    else:
        r.say(f"known fault in COSMIC {version}, without a graphics card only: {log}")


def s_rust_kit(r):
    """The offline Rust kit: a broken-off download carries on, then with the internet cut the starter app is built, opened, changed and opened again."""
    r.m.memory = 8192
    r.install(autologin=True)
    r.boot()
    r.fetch_upgrade()
    new = r.stage()
    r.restart()
    r.check(r.version() == new, f"this build runs ({r.build()})")
    signed_in(r)
    desk(r, "pkill -u test -x ground-control; sleep 1")
    out = desk(r, "discovery ai kit rust")[1]
    r.check("not here" in out, f"nothing is fetched by itself: {out.strip()}")
    # Broken off on the way, then asked for again.
    desk(r, "timeout 12 discovery ai kit rust get > kit1.log 2>&1")
    begun = desk(r, "du -sm ~/.local/share/discovery/local-ai-addons 2>/dev/null; tail -2 kit1.log; discovery ai kit rust")[1]
    r.say(f"broken off: {begun.strip()}")
    code = desk(r, "time discovery ai kit rust get > kit2.log 2>&1", wait=2400)
    r.check(code[0] == 0, "it carries on, and is made ready" + ("" if code[0] == 0 else ": " + desk(r, "tail -5 kit2.log")[1]))
    print(code[1], desk(r, "cat kit2.log; discovery ai kit rust; free -m")[1])
    # From here on there is no internet.
    r.m.qmp("set_link", name="net0", up=False)
    time.sleep(3)
    r.check(desk(r, "curl -sS -m 8 https://static.rust-lang.org -o /dev/null")[0] != 0, "the internet is cut")
    env = ('K=$(readlink -f "$(discovery ai kit rust | sed -nE \'s/.*ready, in (.*) \\(about.*/\\1/p\')"); export PATH=$K/app/bin:$K/rust/bin:/usr/bin CARGO_HOME=$K/app/cargo CARGO_NET_OFFLINE=true; ')
    r.check(desk(r, "command -v cc cargo rustc")[0] != 0, "the computer itself has no compiler")
    start = desk(r, env + "du -sm $K; cp -r $K/app/starter first && cp -a $K/warm first/target && cd first && time cargo build 2>&1 | tail -30; test -x target/debug/starter", wait=1500)
    m = re.search(r"real\s+(\d+)m", start[1])
    r.expect(m and int(m[1]) < 2, "its crates came compiled, so only the app itself was built")
    r.check(start[0] == 0, "the starter app is built" + ("" if start[0] == 0 else "\n" + start[1]))
    print(start[1])
    window(r, "first/target/debug/starter", "kit-starter")
    # Changed: another name, another list of choices, and a crate from the kit it didn't use.
    change = ("cd first && sed -i 's/TITLE: &str = \"Starter\"/TITLE: \\&str = \"Seed swap\"/; s/\"Everyday\", \"Treat\", \"Gift\"/\"Flowers\", \"Herbs\", \"Beans\"/' src/app.rs && grep -q 'Seed swap' src/app.rs && grep -q Beans src/app.rs && "
              "sed -i 's/^\\[dependencies\\]/[dependencies]\\nregex = \"1\"/' Cargo.toml && printf '\\n#[test]\\nfn it_finds() { assert!(regex::Regex::new(\"b.d\").unwrap().is_match(\"bed\")); }\\n' >> src/app.rs && ")
    out = desk(r, env + change + "time cargo build 2>&1 | tail -30; test ${PIPESTATUS[0]} = 0 && cargo test 2>&1 | tail -30 && cargo clippy --version && cargo fmt --version", wait=1500)
    r.check(out[0] == 0 and "it_finds ... ok" in out[1], "a changed app, with another crate, is built and its test passes" + "\n" + out[1])
    window(r, "first/target/debug/starter", "kit-changed")
    r.expect(desk(r, env + "test -f $K/rust/share/doc/rust/html/book/index.html -a -f $K/app/LICENSES.md")[0] == 0, "the Rust book and the licences are in it")
    desk(r, "discovery ai kit rust remove")
    r.check("not here" in desk(r, "discovery ai kit rust")[1] and desk(r, "du -sm ~/.local/share/discovery/local-ai-addons | cut -f1")[1].strip().split("\n")[-1] in ("0", "1"), "it is removed, and the room is free again")
    r.check(desk(r, "test -x first/target/debug/starter")[0] == 0, "the app made with it stays")
    r.m.qmp("set_link", name="net0", up=True)
    time.sleep(10)
    r.healthy("at the desktop")


# An app of real size, with its own tests, at a version that stays the same.
BIG_APP = "https://codeload.github.com/myopic-menace/lumen/tar.gz/bd702cb"


def s_android_kit(r):
    """The offline Android kit: a broken-off download carries on, then with the internet cut the starter app is built, opened, changed, signed, and a big app is built and tested."""
    r.m.memory = 8192
    r.install(autologin=True)
    r.boot()
    r.fetch_upgrade()
    new = r.stage()
    r.restart()
    r.check(r.version() == new, f"this build runs ({r.build()})")
    signed_in(r)
    out = desk(r, "discovery ai kit android")[1]
    r.check("not here" in out, f"nothing is fetched by itself: {out.strip()}")
    said = desk(r, "echo n | discovery ai kit android get")
    r.check(said[0] != 0 and "Software Development Kit License Agreement" in said[1] and "not here" in desk(r, "discovery ai kit android")[1], "Google's terms are shown, and without a yes nothing is fetched")
    desk(r, "echo y | timeout 9 discovery ai kit android get > kit1.log 2>&1")
    r.say("broken off: " + desk(r, "tail -1 kit1.log; discovery ai kit android")[1].strip())
    code = desk(r, "time (echo y | discovery ai kit android get > kit2.log 2>&1)", wait=2400)
    r.check(code[0] == 0, "it carries on, and is made ready" + ("" if code[0] == 0 else ": " + desk(r, "tail -c 2500 kit2.log")[1]))
    print(code[1], desk(r, "tail -4 kit2.log; discovery ai kit android; free -m")[1])
    got = desk(r, f"mkdir big && curl -fsSL --retry 3 {BIG_APP} | tar -xz -C big --strip-components=1")
    r.check(got[0] == 0, "a big app's source is here" + got[1])
    # From here on there is no internet.
    r.m.qmp("set_link", name="net0", up=False)
    time.sleep(3)
    r.check(desk(r, "curl -sS -m 8 https://dl.google.com -o /dev/null")[0] != 0, "the internet is cut")
    env = "K=$(readlink -f \"$(discovery ai kit android | sed -nE 's/.*ready, in (.*) \\(about.*/\\1/p')\"); PATH=$K/bin:/usr/bin; "
    r.check(desk(r, "command -v java javac node")[0] != 0, "the computer itself has no Java")
    out = desk(r, env + "du -sm $K; cp -r $K/starter first && time android build first out1 && android test first out1 && android look first one.png --out out1 -- 'press New note' 'fill Title = Milk' 'press Save'", wait=600)
    r.check(out[0] == 0 and "id=my.starter" in out[1] and "\nMilk" in out[1].replace("\r", ""), "the starter app is built, tested and used" + "\n" + out[1])
    steps = "test: kept\\npress New note\\nfill Title = Milk\\npress Save\\nopen again\\nsee Milk\\ntest: empty\\nsee Nothing here yet\\ntest: wrong\\nsee Bananas\\n"
    out = desk(r, env + f"printf '{steps}' > steps.txt && time android try first steps.txt pics --out out1", wait=600)
    r.check(out[0] == 0 and "PASS kept" in out[1] and "PASS empty" in out[1] and "FAIL wrong" in out[1], "a list of tests is run on it" + "\n" + out[1])
    change = ("sed -i 's/^id=.*/id=seeds.swap/; s/^name=.*/name=Seed swap/; s/^code=.*/code=2/' first/app.properties && "
              "sed -i 's/\"Notes\"/\"Seed swap\"/; s/n.heading(), 18/n.heading().toUpperCase(), 18/' first/src/forge/app/MainActivity.java && ")
    out = desk(r, env + change + "android build first out2 && android look first two.png --out out2 --dark -- 'press New note' 'fill Title = Beans' 'press Save'", wait=600)
    r.check(out[0] == 0 and "id=seeds.swap" in out[1] and "Seed swap" in out[1] and "BEANS" in out[1], "a changed app is built and shows the change" + "\n" + out[1])
    bad = desk(r, env + "cp -r first broken && sed -i 's/Seed swap\", 32/Seed swap\", many/' broken/src/forge/app/MainActivity.java && android build broken out3")
    r.check(bad[0] != 0 and "MainActivity.java:" in bad[1], f"a mistake is named with its place: {bad[1].strip()[:300]}")
    # Signed with a key made for this, as an update has to be.
    out = desk(r, env + "$K/jdk/bin/keytool -genkeypair -keystore t.p12 -storetype PKCS12 -storepass only-a-test -alias app -keyalg RSA -keysize 2048 -validity 100 -dname CN=test 2>/dev/null; "
                  "a=$(echo only-a-test | sign cert t.p12 app) && echo only-a-test | sign t.p12 app out2/app.apk signed.apk && test \"$a\" = \"$(sign whose signed.apk)\" && ! sign whose out2/app.apk")
    r.check(out[0] == 0 and "isn't signed" in out[1], "it is signed with the key it is given, and unsigned until then" + "\n" + out[1])
    out = desk(r, env + "time android build big out4 && time android build big out5 --try && time android test big out4", wait=900)
    r.check(out[0] == 0 and ".try" in out[1] and "(try)" in out[1], "a big app is built, a try copy too, and its tests pass" + "\n" + out[1][-2500:])
    for name in ("one", "two"):
        r.expect(desk(r, f"test $(stat -c %s {name}.png) -gt 8000")[0] == 0, f"the picture {name}.png is there")
    desk(r, "discovery ai kit android remove")
    r.check("not here" in desk(r, "discovery ai kit android")[1] and desk(r, "du -sm ~/.local/share/discovery/local-ai-addons | cut -f1")[1].strip().split("\n")[-1] in ("0", "1"), "it is removed, and the room is free again")
    r.check(desk(r, "test -s signed.apk")[0] == 0, "the app made with it stays")
    # The health check fetches the program it runs.
    r.m.qmp("set_link", name="net0", up=True)
    time.sleep(10)
    r.healthy("at the desktop")


# Written by the desktop's programs however well they are.
NOISE = re.compile(r"libEGL|MESA|dri2|Vulkan|vulkan|zink|GLES|llvmpipe|bluetooth|bluez|upower|UPower|ModemManager|iio-sensor", re.I)


def s_everyday(r):
    """At the real desktop, as a person uses it: every switch both ways, files, a backup, printing, the microphone, and every app in the app list."""
    r.m.others = [("stick", 4)]
    r.install(autologin=True)
    r.boot()
    r.fetch_upgrade()
    # A whole upgrade brings Arch's lists; this shorter one (files only) doesn't.
    r.m.ok("pacman -Sy", wait=200)
    new = r.stage()
    # The packages new since the released version, as tools/upgrade.sh adds them.
    more = [i for i in open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../iso/airootfs/usr/share/discovery/upgrade-packages.txt")).read().splitlines() if i and i[0] != "#"]
    got, said = r.m.run(f"/var/tmp/up/discovery stage-packages {' '.join(more)} 2>&1", wait=400)
    r.check(got == 0, f"new packages are added: {said.strip()[-300:]}")
    r.restart()
    r.check(r.version() == new, f"this build runs ({r.build()})")
    signed_in(r)
    desk(r, "pkill -u test -x ground-control; sleep 1")

    def does(cmd, note="", person=False, code=0, wait=300, says=None):
        """One discovery command; everything it says goes in the log."""
        full = f"discovery {cmd} < /dev/null 2>&1"
        got, said = desk(r, full, wait) if person else r.m.run(full, wait=wait)
        print(f"$ {'' if person else 'sudo '}discovery {cmd}  [{got}]\n{said.rstrip()}")
        good = (code is None or got == code) and "panicked" not in said and (says is None or says in said)
        r.expect(good, f"{note or cmd}" + ("" if good else f": [{got}] {said.strip()[-300:]}"))
        return said

    # Looking, as the person.
    for cmd in ("", "apps", "backup", "power", "permissions", "drives", "library", "mouse", "about", "keyring", "deck-steam", "scheduler", "power-saver", "sign-in-once",
                "read-only", "apparmor", "hotspot-updates", "weekly-updates", "unlock-screen", "version", "added --list", "boxes", "dictate status", "android", "windows --list", "mic", "ai", "fix", "report"):
        does(cmd, person=True, code=None)
    # Every switch, and back to how it was.
    for word in ("off", "on", "off", "on"):
        said = r.m.run(f"SUDO_USER=test discovery sign-in-once {word} < /dev/null 2>&1")
        r.expect(said[0] == 0, f"sign-in-once {word}: {said[1].strip()}")
    for cmd in ("hotspot-updates", "weekly-updates", "scheduler", "read-only", "apparmor", "power-saver"):
        for word in ("off", "on", "off", "on"):
            does(f"{cmd} {word}")
    does("hotspot-updates off")
    for name in ("horizon", "koi", "orbit"):
        does(f"unlock-screen {name}", wait=600)
    # The USB stick's Firefox is gone, and so is its place in the panel.
    desk(r, "systemctl --user start discovery-notify.service")
    pinned = desk(r, "cat ~/.config/cosmic/com.system76.CosmicAppList/v1/favorites")[1]
    r.expect("firefox" not in pinned or r.m.run("test -e /usr/share/applications/firefox.desktop")[0] == 0, f"nothing is pinned that isn't there: {pinned.split()}")
    parts = "ps -u test -o comm= | grep -E '^cosmic-(panel|app|launcher)' | sort | uniq -c"
    before = desk(r, parts)[1]
    for name in ("nebula", "cosmic", "starlight"):
        said = does(f"icons {name}", person=True)
        r.expect("pkill" not in said, "without a complaint")
        time.sleep(3)
    # How many files COSMIC's settings program has open, what they are, and how many it may.
    held = "p=$(pgrep -u test -f cosmic-settings-daemon | head -1); ls /proc/$p/fd | wc -l; ls -l /proc/$p/fd | sed 's/.*-> //; s/[0-9]\\{2,\\}/N/g' | sort | uniq -c | sort -rn | head -4; grep 'open files' /proc/$p/limits"
    print(r.m.run(held)[1])
    for name in ("moonstone", "holo", "skyglass", "northlight", "frostline", "classic", "selenite"):
        does(f"look {name}", person=True)
        time.sleep(2)
        print(r.m.run(held)[1])
        r.m.shot(f"look-{name}")
    time.sleep(8)
    after = desk(r, parts)[1]
    r.expect(after == before, "the panel and all its parts are back" + ("" if after == before else f": {before} then {after}"))
    full = r.m.run("journalctl -b --no-pager -o cat | grep -ci 'too many open files'")[1].strip()
    r.expect(full == "0", f"and nothing ran out of open files ({full})")
    dumps = r.m.run("journalctl -b --no-pager -o cat | grep -c 'dumped core'")[1].strip()
    r.expect(dumps == "0", f"and nothing crashed on the way ({dumps})")
    # What X11 apps are told about text size and pointer.
    told = desk(r, "DISPLAY=:0 timeout 10 xrdb -query 2>&1; command -v cpp mcpp")[1]
    r.expect("Xcursor" in told or "Xft" in told, f"X11 apps are told the pointer and text size: {told.strip()}")
    # An earlier copy of a file.
    desk(r, "mkdir -p ~/Documents; echo one > ~/Documents/plan.txt; echo keep > '~odd' ; echo x > ~/Documents/'a b, c.txt'")
    does("home-snapshot", code=None)
    desk(r, "echo two > ~/Documents/plan.txt")
    does("history /home/test/Documents/plan.txt", says="plan.txt", code=None)
    r.m.run("systemctl start discovery-home-snapshot.service")
    print(r.m.run("echo 1 | discovery restore /home/test/Documents/plan.txt; ls -la /home/test/Documents; head /home/test/Documents/*")[1])
    # A backup drive, chosen, used, and stopped.
    r.m.ok("printf 'label: gpt\\n,,L\\n' | sfdisk -q /dev/disk/by-id/virtio-stick && udevadm settle && mkfs.ext4 -q -L Stick /dev/disk/by-id/virtio-stick-part1 && udevadm settle && sleep 3")
    print(r.m.run("lsblk -o NAME,SIZE,FSTYPE,LABEL,MOUNTPOINTS")[1])
    does("backup choose Stick", code=None)
    print(r.m.run("bash -c 'discovery --window backup choose < <(echo 0; echo true; sleep 60) 2>&1'", wait=200)[1])
    does("backup now", code=None, wait=400)
    does("backup", code=None)
    r.m.run("mkdir -p /tmp/look; mount -o ro /dev/disk/by-label/Stick /tmp/look && find /tmp/look -maxdepth 6 | head -40; umount /tmp/look")
    does("backup off", code=None)
    # A printer: one that writes to a file, and a page printed as the person.
    print(r.m.run("systemctl is-active cups.socket cups.service cups-browsed.service avahi-daemon; lpstat -r; lpinfo -m 2>/dev/null | head -5; "
                  "echo 'FileDevice Yes' >> /etc/cups/cups-files.conf; systemctl restart cups; lpadmin -p Test -E -v file:/tmp/printed -m raw; lpstat -p")[1])
    print(desk(r, "lpadmin -d Test 2>&1; echo hello | lp -d Test 2>&1; sleep 3; lpstat -o; lpstat -d")[1])
    # Sound: a microphone and speakers there would be on any computer.
    desk(r, "pactl load-module module-null-sink sink_name=out; pactl load-module module-null-sink media.class=Audio/Source/Virtual sink_name=mymic channel_map=mono; sleep 1")
    print(desk(r, "wpctl status | head -40")[1])
    first = desk(r, "for p in $(pgrep -u test -x pipewire); do ps -L -p $p -o cls=,rtprio=,comm=; done")[1]
    r.expect(re.search(r"^\s*(RR|FF)\s", first, re.M), f"the sound server goes first when the computer is busy: {first.split()}")
    for cmd in ("mic", "mic use 1", "mic fix", "mic test"):
        does(cmd, person=True, code=None)
    # Networks: a hotspot, and none at all.
    print(r.m.run("nmcli -t dev; nmcli -t con show --active; c=$(nmcli -t -f NAME con show --active | head -1); nmcli con mod \"$c\" connection.metered yes; nmcli con up \"$c\"; discovery background-ok; echo background-ok: $?; "
                  "nmcli con mod \"$c\" connection.metered unknown; nmcli con up \"$c\"; discovery background-ok; echo background-ok: $?")[1])
    r.m.qmp("set_link", name="net0", up=False)
    time.sleep(8)
    for cmd in ("upgrade --check", "library update", "firmware update"):
        does(cmd, code=None, note=f"{cmd} without a network", wait=200)
    window(r, "ground-control --page updates", "offline-updates")
    r.m.qmp("set_link", name="net0", up=True)
    time.sleep(12)
    # What a double-click on everyday files opens.
    kinds = {"photo.png": "image/png", "photo.jpg": "image/jpeg", "drawing.svg": "image/svg+xml", "scan.tiff": "image/tiff", "phone.avif": "image/avif",
             "paper.pdf": "application/pdf", "notes.txt": "text/plain", "readme.md": "text/markdown", "list.csv": "text/csv", "page.html": "text/html",
             "film.mp4": "video/mp4", "film.mkv": "video/x-matroska", "film.webm": "video/webm", "film.mov": "video/quicktime", "song.mp3": "audio/mpeg", "song.flac": "audio/flac", "song.ogg": "audio/x-vorbis+ogg", "song.m4a": "audio/mp4",
             "things.zip": "application/zip", "things.tar.gz": "application/x-compressed-tar", "things.7z": "application/x-7z-compressed", "a folder": "inode/directory", "script.sh": "application/x-shellscript", "setup.exe": "application/vnd.microsoft.portable-executable"}
    for what, kind in kinds.items():
        said = desk(r, f"gio mime {shlex.quote(kind)} 2>&1 | head -1; xdg-mime query default {shlex.quote(kind)}")[1].split("\n")
        r.expect(said[-1].strip() or (len(said) > 1 and said[-2].strip().endswith(".desktop")), f"{what} opens with {' / '.join(i.strip() for i in said if i.strip())}")
    # And a few for real: made here, opened as Files does it.
    desk(r, "mkdir -p ~/try && cd ~/try && cp /usr/share/icons/hicolor/scalable/apps/*discovery*.svg . 2>/dev/null; echo '# Hello' > readme.md; echo 'a,b' > list.csv; mkdir -p 'a folder'; echo x > 'a folder/x.txt'; zip -qr things.zip 'a folder' list.csv; mkdir -p ~/zips; cp things.zip ~/zips/; "
            "gst-launch-1.0 -q videotestsrc num-buffers=60 ! videoconvert ! theoraenc ! oggmux ! filesink location=film.ogv; gst-launch-1.0 -q videotestsrc num-buffers=1 ! videoconvert ! pngenc ! filesink location=photo.png; ls", wait=120)
    for f in filter(None, desk(r, "ls -p ~/try | grep -v /")[1].split("\n")):
        before = set(desk(r, "ps -u test -o pid= ")[1].split())
        said = desk(r, f"(setsid gio open ~/try/{shlex.quote(f)} > /tmp/open.log 2>&1 &); sleep 10; cat /tmp/open.log")[1]
        r.m.shot("open-" + re.sub(r"[^A-Za-z0-9]", "-", f)[:24])
        own = [i for i in desk(r, "ps -u test -o pid=,comm=")[1].splitlines() if i.split() and i.split()[0] not in before and i.split()[-1] not in ("ps", "bash", "runuser", "sleep", "gio")]
        r.expect(own, f"{f} opens: {sorted({i.split(None, 1)[1] for i in own})} {said.strip()[:200]}")
        desk(r, "".join(f"kill {i.split()[0]} 2>/dev/null; " for i in own) + "sleep 1")
    r.expect(desk(r, "cat '/home/test/try/things/a folder/x.txt'")[1].strip() == "x", "the zip was unpacked beside itself")
    # The same in COSMIC Files itself, by keyboard: what does it do with a zip?
    desk(r, "(setsid cosmic-files ~/zips > /tmp/files.log 2>&1 &)")
    time.sleep(9)
    r.m.key("down")
    time.sleep(1)
    r.m.shot("files-zip-picked")
    r.m.key("ret")
    time.sleep(8)
    r.m.shot("files-zip-opened")
    # It asks where to extract to (see the picture); the opener for other apps stays out of its way.
    r.expect(desk(r, "ls -A ~/zips")[1].strip() == "things.zip" and desk(r, "pgrep -u test -x cosmic-files")[0] == 0, "Files asks before it unpacks")
    desk(r, "pkill -u test -x cosmic-files; sleep 1; rm -rf ~/zips/*; cp ~/try/things.zip ~/zips/; (setsid gio open ~/zips/things.zip > /tmp/open.log 2>&1 &)")
    time.sleep(20)
    r.m.shot("zip-from-an-app")
    r.expect(desk(r, "ls ~/zips/things; pgrep -u test -x cosmic-files")[0] == 0, "opened from an app, its folder is shown")
    desk(r, "pkill -u test -x cosmic-files")
    # GTK 3 apps (Network Configurator) take the desktop's colours, dark and light.
    theme = desk(r, "gsettings get org.gnome.desktop.interface gtk-theme; ls -d /usr/share/themes/adw-gtk3")[1].split()
    r.expect(theme == ["'adw-gtk3'", "/usr/share/themes/adw-gtk3"], f"GTK 3 apps use the theme that takes COSMIC's colours: {theme}")
    mode = "~/.config/cosmic/com.system76.CosmicTheme.Mode/v1/is_dark"
    for word in ("true", "false"):
        desk(r, f"mkdir -p $(dirname {mode}); echo {word} > {mode}; sleep 5; readlink ~/.config/gtk-3.0/gtk.css")
        for name, env in (("own", ""), ("dark-theme", "GTK_THEME=adw-gtk3-dark")):
            window(r, f"env {env} nm-connection-editor", f"gtk3-dark-{word}-{name}")
    desk(r, f"echo true > {mode}; sleep 4")
    # Every app in the app list opens, and is still there a while later.
    since = r.m.run("date +%s")[1].strip()
    apps = desk(r, "for d in ~/.local/share/applications /usr/local/share/applications /var/lib/flatpak/exports/share/applications /usr/share/applications; do ls $d/*.desktop 2>/dev/null; done")[1].split("\n")
    seen = set()
    for path in filter(None, map(str.strip, apps)):
        name = os.path.basename(path)
        if name in seen:
            continue
        seen.add(name)
        text = r.m.run(f"sed -n '/^\\[Desktop Entry\\]/,/^\\[Desktop Action/p' {shlex.quote(path)}")[1]
        if re.search(r"^(NoDisplay|Hidden)=true", text, re.M) or "Type=Application" not in text:
            continue
        only = re.search(r"^OnlyShowIn=(.*)", text, re.M)
        if only and "COSMIC" not in only[1]:
            continue
        unit = "try-" + re.sub(r"[^A-Za-z0-9]", "-", name)[:40]
        title = (re.search(r"^Name=(.*)", text, re.M) or ["", name])[1]
        before = set(desk(r, "ps -u test -o pid= ")[1].split())
        desk(r, f"(setsid gio launch {shlex.quote(path)} > /tmp/{unit}.log 2>&1 &)")
        time.sleep(12)
        r.m.shot("app-" + re.sub(r"[^A-Za-z0-9]", "", title)[:20])
        now = [i for i in desk(r, "ps -u test -o pid=,comm=")[1].splitlines() if i.split() and i.split()[0] not in before]
        log = desk(r, f"tail -n 8 /tmp/{unit}.log | cut -c1-200")[1].strip()
        print(f"-- {title} ({name}): {sorted({i.split(None, 1)[1] for i in now if len(i.split()) > 1})}\n{log}")
        own = [i for i in now if i.split()[-1] not in ("ps", "bash", "runuser", "sleep")]
        r.expect(own, f"{title} opens")
        desk(r, "".join(f"kill {i.split()[0]} 2>/dev/null; " for i in own) + "sleep 2")
        # The Screenshot tool belongs to the desktop itself: Esc closes it.
        if "Screenshot" in title:
            r.m.key("esc")
    print(r.m.run(f"journalctl -b --no-pager -o cat --since @{since} | grep 'dumped core' | tail -20")[1])
    # What the logs hold after all of that.
    print("\n== system log\n" + "\n".join(i for i in r.m.run("journalctl -b -p warning --no-pager -o short-monotonic | cut -c1-260 | grep -v '^ *#\\|Stack trace\\|^ *$' | sort -k3 -u | tail -150")[1].splitlines() if not NOISE.search(i)))
    print("\n== what DiscoveryOS's own services noted\n" + r.m.run("journalctl -b --no-pager -o cat _COMM=discovery | cut -c1-260 | sort | uniq -c | sort -rn | head -150")[1])
    print("\n== the person's log\n" + "\n".join(i for i in desk(r, "journalctl --user -b -p warning --no-pager -o short-monotonic | cut -c1-260 | grep -v '^ *#\\|Stack trace\\|^ *$' | tail -150")[1].splitlines() if not NOISE.search(i)))
    print(desk(r, "systemctl --user --failed --no-pager; systemctl --failed --no-pager; tail -40 /var/log/discovery/discovery.log")[1])
    r.healthy("after an everyday round")




def s_evening(r):
    """At the real desktop: light mode, a bigger scale, the lock screen, a screenshot, the trash, a second account, and all of it again after a restart."""
    newest_build(r)
    signed_in(r)
    desk(r, "pkill -u test -x ground-control; sleep 1")
    shown = (("ground-control", "home"), ("ground-control --page personalization", "personalization"), ("ground-control --page settings", "settings"), ("ground-control --first", "tour"),
             ("local-ai", "local-ai"), ("discovery-installer --apps", "apps"), ("discovery-installer --not-from-here /tmp/Firefox_Setup.exe", "not-from-here"), ("cosmic-files", "files"))
    mode = "~/.config/cosmic/com.system76.CosmicTheme.Mode/v1/is_dark"
    desk(r, f"mkdir -p $(dirname {mode}); echo false > {mode}")
    time.sleep(5)
    r.m.shot("light-desktop")
    def middle(shot=None):
        """The middle of the screen, now or in an earlier picture."""
        path = os.path.join(r.dir, "middle.ppm")
        if shot:
            subprocess.run(["convert", shot, "-depth", "8", path], check=True)
        else:
            r.m.qmp("screendump", filename=path, format="ppm")
        with open(path, "rb") as f:
            f.readline(), (size := f.readline().split()), f.readline()
            data = f.read()
        wide = int(size[0]) * 3
        return data[wide * 150:wide * 450]
    # A window can run and still not be drawn: see-through ones were gone after
    # the panel changed its shape behind one (5.187).
    bare = middle()
    def drawn(cmd, name):
        shot = window(r, cmd, name)
        r.expect(shot and middle(shot) != bare, f"{name} can be seen")
    for cmd, name in shown:
        drawn(cmd, f"light-{name}")
    # Back in the dark, the title bar COSMIC draws is dark as well (COSMIC 1.12 left it light).
    def bar():
        desk(r, "(setsid -f discovery-installer --apps >/dev/null 2>&1 </dev/null); sleep 8")
        path = os.path.join(r.dir, "bar.ppm")
        r.m.qmp("screendump", filename=path, format="ppm")
        with open(path, "rb") as f:
            f.readline(), (size := f.readline().split()), f.readline()
            data = f.read()
        i = (20 * int(size[0]) + 200) * 3
        desk(r, "pkill -u test -x discovery-insta; sleep 2")
        return tuple(data[i:i + 3])
    said = bar()
    r.expect(min(said) > 150, f"light: the title bar is light {said}")
    desk(r, f"echo true > {mode}; sleep 6")
    said = bar()
    r.expect(max(said) < 110, f"dark again: the title bar is dark {said}")
    said = desk(r, "cat ~/.config/cosmic/com.system76.CosmicTheme.*/v2/name; systemctl --user --no-pager status discovery-theme-follow.path | head -4")[1]
    r.expect("Duskfall" in said and "Duskfall \"" not in said and "active (waiting)" in said, f"and the theme keeps its name: {said.split()}")
    # Bigger, as on a small sharp screen.
    outputs = desk(r, "cosmic-randr list --kdl 2>&1 || cosmic-randr list 2>&1")[1]
    print(outputs)
    name = (re.search(r'output "([^"]+)"', outputs) or re.search(r"^(\S+)", outputs) or ["", "Virtual-1"])[1]
    now = re.search(r"mode (\d+) (\d+) \d+ *(?:#true|current=#true|.*current)", outputs)
    w, h = (now[1], now[2]) if now else ("1280", "800")
    for scale in ("1.5", "2"):
        said = desk(r, f"cosmic-randr mode --scale {scale} {shlex.quote(name)} {w} {h} 2>&1")
        r.expect(said[0] == 0, f"scale {scale}: {said[1].strip()[-200:]}")
        time.sleep(4)
        for cmd, what in shown:
            drawn(cmd, f"scale-{scale.replace('.', '-')}-{what}")
    desk(r, f"cosmic-randr mode --scale 1 {shlex.quote(name)} {w} {h}; sleep 3")
    # Another look and back, while a window covers the panel.
    desk(r, "(setsid cosmic-files >/dev/null 2>&1 &); sleep 6; discovery look holo; sleep 6; discovery look duskfall; sleep 6; pkill -u $USER -x cosmic-files; sleep 3", 120)
    r.m.shot("looks-changed")
    drawn("cosmic-files", "files-after-looks")
    # A screenshot lands in Pictures, a notice shows, and the trash gives back what it took.
    # The Print key, as a person presses it: COSMIC asks what to take, Enter takes it.
    r.m.key("print")
    time.sleep(5)
    r.m.shot("print-key")
    r.m.key("ret")
    time.sleep(5)
    said = desk(r, "find ~ -newer /proc/1/cmdline -name '*creenshot*.png' 2>/dev/null")[1]
    r.expect(".png" in said, f"a screenshot is saved: {said.split()[-3:]}")
    desk(r, "notify-send -a DiscoveryOS 'A notice' 'With a line of words that is long enough to need a second line on the screen, as some of ours do.'; sleep 1")
    r.m.shot("notice")
    said = desk(r, "echo mine > ~/Documents/letter.txt; gio trash ~/Documents/letter.txt; ls ~/Documents; gio trash --list; gio trash --restore \"$(gio trash --list | grep letter | cut -f1)\"; cat ~/Documents/letter.txt")[1]
    r.expect(said.strip().endswith("mine"), f"the trash gives a file back: {said.split()}")
    # Locked, a wrong password, then the right one. COSMIC doesn't tell logind
    # (LockedHint stays "no"), so the middle of the screen is what's looked at.
    open_ = middle()
    desk(r, "loginctl lock-session $(loginctl list-sessions --no-legend | awk '$3==\"test\"{print $1; exit}')")
    time.sleep(6)
    r.m.shot("locked")
    r.expect(middle() != open_, "the screen locks")
    r.m.type("wrong")
    r.m.key("ret")
    time.sleep(5)
    r.m.shot("locked-wrong")
    r.expect(middle() != open_, "a wrong password doesn't open it")
    r.m.type(PW)
    r.m.key("ret")
    time.sleep(6)
    r.m.shot("unlocked")
    r.expect(middle() == open_, "and the right password opens it")
    # A second account, made the way COSMIC's settings do it.
    said = r.m.run("busctl call org.freedesktop.Accounts /org/freedesktop/Accounts org.freedesktop.Accounts CreateUser ssi megan 'Second Person' 0 2>&1; ls -A /home/megan /home/megan/.config/cosmic; id megan")
    print(said[1])
    r.expect("com.system76.CosmicTheme.Dark" in said[1], "a second account starts with DiscoveryOS's look")
    said = r.m.run("chpasswd <<< 'megan:second-pass1'; runuser -u megan -- env HOME=/home/megan USER=megan bash -lc 'cd; discovery 2>&1 | head -30; discovery look 2>&1 | head; discovery apps 2>&1 | head'")
    print(said[1])
    r.expect("panicked" not in said[1], "and discovery's commands work for it")
    desk(r, "discovery look holo; discovery icons nebula; sleep 3", 120)
    kept = desk(r, "discovery look; discovery icons")[1]
    r.restart()
    signed_in(r)
    again = desk(r, "discovery look; discovery icons")[1]
    r.expect(kept == again, f"look and icons stay after a restart: {again.strip()[-300:]}")
    desk(r, "pkill -u test -x ground-control; sleep 2")
    r.m.shot("after-restart")
    dumps = r.m.run("journalctl --no-pager -o cat | grep 'dumped core' | sort | uniq -c")[1].strip()
    r.expect(not dumps, f"nothing crashed {dumps}")
    r.healthy("after an evening at the desktop")


def s_second(r):
    """A computer in German, and a second person without administrator rights signs in: everything opens for them too."""
    r.install(autologin=True, locale="de_DE.UTF-8", timezone="Europe/Berlin")
    r.boot()
    r.fetch_upgrade()
    new = r.stage()
    r.restart()
    r.check(r.version() == new, f"this build runs ({r.build()})")
    signed_in(r)
    print(desk(r, "locale; date; discovery; discovery power; discovery space; discovery about | head -5")[1])
    print(r.m.ok("busctl call org.freedesktop.Accounts /org/freedesktop/Accounts org.freedesktop.Accounts CreateUser ssi megan 'Second Person' 0; chpasswd <<< 'megan:second-pass1'; "
                 "sed -i 's/^user = \"test\"/user = \"megan\"/' /etc/greetd/cosmic-greeter.toml; cat /etc/greetd/cosmic-greeter.toml; id megan; sync"))
    r.restart()
    r.person = ("megan", int(r.m.ok("id -u megan")))
    signed_in(r)
    r.m.shot("second-first-sign-in")
    r.expect(desk(r, "pgrep -u $USER -x ground-control >/dev/null")[0] == 0, "the tour opens at the second person's first sign-in")
    desk(r, "pkill -u $USER -x ground-control; sleep 2")
    r.m.shot("second-desktop")
    print(desk(r, "systemctl --user --failed --no-pager; ls -A ~ ~/.config ~/.config/autostart")[1])
    for page in ("home", "updates", "settings", "tools", "personal", "boxes", "ai", "apps", "backup", "help", "guide", "tv"):
        window(r, f"ground-control --page {page}", f"second-{page}")
    for cmd, name in (("discovery-installer --apps", "apps-window"), ("cosmic-files", "files"), ("cosmic-settings", "cosmic-settings"), ("cosmic-store", "store"), ("gtk-launch app.zen_browser.zen", "browser")):
        desk(r, f"(setsid {cmd} > /tmp/second-{name}.log 2>&1 &); sleep 12")
        r.m.shot(f"second-{name}")
        desk(r, "pkill -u $USER -f 'discovery-installer|cosmic-files|cosmic-settings$|cosmic-store|zen'; sleep 1")
    for cmd in ("", "doctor", "power", "space", "backup", "apps", "permissions", "mic", "tv", "look holo", "icons nebula", "look duskfall", "icons starlight", "keyring", "dictate status", "history ~/.bashrc", "update", "back", "fix sleep"):
        got, said = desk(r, f"timeout 60 discovery {cmd} < /dev/null 2>&1", 90)
        print(f"$ discovery {cmd} -> {got}\n{said[-900:]}")
        r.expect("panicked" not in said and got != 124, f"discovery {cmd} ends without a fault")
    # In their own desktop, an administrator's password opens what needs one.
    desk(r, "rm -f /tmp/space.out; systemd-run --user --collect -q sh -c 'discovery space > /tmp/space.out 2>&1; echo \"ended $?\" >> /tmp/space.out'; sleep 8")
    r.m.shot("second-password")
    r.m.type(PW + "\n")
    said = r.m.run("for n in $(seq 40); do grep -q ^ended /tmp/space.out && break; sleep 1; done; cat /tmp/space.out")[1]
    print(said[-1500:])
    r.m.shot("second-password-typed")
    r.expect("administrator of this computer" in said and "ended 0" in said, "an administrator's password lets a second person see what takes up space")
    if "ended 0" not in said:
        print(r.m.run("journalctl -b --no-pager -o short | grep -iE 'polkit|pkexec|faillock' | tail -20")[1])
    print(r.m.run("journalctl -b --no-pager -o cat -p warning _UID=$(id -u megan) | sort | uniq -c | sort -rn | head -60")[1])
    dumps = r.m.run("journalctl --no-pager -o cat | grep 'dumped core' | sort | uniq -c")[1].strip()
    r.expect(not dumps, f"nothing crashed {dumps}")
    r.healthy("with a second person")


def s_show(r):
    """A person shows Local AI a job once: it sees what they press and write, never their password, and does it again."""
    import fake_model
    model = fake_model.Model(f"http://10.0.2.2:{fake_model.PORT}/show")
    model.keep, model.job = r.dir, "show"
    ai = computer_ready(r, fake_model)
    desk(r, "mkdir -p ~/.config/cosmic/com.system76.CosmicComp/v1; cd ~/.config/cosmic/com.system76.CosmicComp/v1; "
            "printf %s '(state: Enabled, acceleration: Some((profile: Some(Flat), speed: 0.0)))' > x.new; mv x.new input_default")
    desk(r, "(setsid local-ai > /tmp/local-ai.log 2>&1 &)")
    time.sleep(12)

    def until(done, seconds):
        end = time.time() + seconds * r.m.slow
        while time.time() < end and not done():
            time.sleep(1)
        return done()

    def find(name, color, part=(0, 0, 1, 1)):
        """The middle of this color on the screen, in that part of it."""
        for _ in range(20):
            shot = r.m.shot(name)
            w, h = (int(n) for n in subprocess.run(["identify", "-format", "%w %h", shot], capture_output=True, text=True).stdout.split())
            l, t, pw, ph = int(part[0] * w), int(part[1] * h), int((part[2] - part[0]) * w), int((part[3] - part[1]) * h)
            raw = subprocess.run(["convert", shot, "-crop", f"{pw}x{ph}+{l}+{t}", "+repage", "-depth", "8", "rgb:-"], capture_output=True).stdout
            at = fake_model.middle(raw, pw, ph, color)
            if at:
                return int(l + at[0]), int(t + at[1])
            time.sleep(1)
        r.check(False, f"{name} can be found on the screen")

    def bar():
        return "--bar" in r.m.run("pgrep -a local-ai")[1]
    # With the keyboard: +, and its fourth line.
    r.m.key("tab")
    r.m.key("ret")
    time.sleep(1)
    for _ in range(4):
        r.m.key("down")
    r.m.shot("menu")
    r.m.key("ret")
    r.check(until(bar, 30), "it watches, and the bar says so")
    time.sleep(3)
    r.m.shot("watching")
    desk(r, f"(setsid xdg-open {model.page} > /tmp/browser.log 2>&1 &)")
    if not until(lambda: any("open" in t for t in model.told), 90):
        print(r.m.run("cat /tmp/browser.log; pgrep -a firefox; command -v firefox xdg-open")[1])
        r.check(False, "the page is open")
    time.sleep(5)
    r.m.press(*find("page", (0, 255, 0)))
    time.sleep(2)
    r.m.type("may 2026")
    time.sleep(2)
    r.m.press(*find("month", (0, 255, 255)))
    time.sleep(2)
    r.m.type("swordfish9")
    time.sleep(4)
    r.m.press(*find("password", (255, 0, 255)))
    r.expect(until(lambda: any(t.get("got") == "may 2026" and t.get("secret") == "swordfish9" for t in model.told), 15), f"the page has it all: {model.told}")
    time.sleep(5)
    # Done, on the bar.
    r.m.press(*find("done", ACCENT, (0.67, 0.01, 0.73, 0.1)))
    r.check(until(lambda: any("did a job on their computer once" in q for q in model.said), 90), "it writes the steps down")
    # Alone on the screen, its window has room for the whole form.
    r.m.run("pkill -u test -f '[z]en|[f]irefox'")
    time.sleep(6)
    said = "\n".join(model.said)
    asked = next(q for q in model.said if "did a job on their computer once" in q)
    print("what it saw:\n" + asked[:3000])
    r.expect("Open Zen Browser" in asked and "may 2026" in asked, "it saw the app and what was written")
    r.expect("\u201cMonth\u201d" in asked and "\u201cGet it\u201d" in asked, "and the names of the box and the button")
    r.expect("ask me to type my password myself" in asked, "a repeat will stop for the password")
    r.expect("swordfish" not in said, "the password was told to no model")
    r.expect(r.m.run(f"ls {ai}/skills")[0] != 0 or "statement" not in r.m.run(f"ls {ai}/skills")[1], "nothing is kept before Save")
    r.m.press(*find("steps", ACCENT, (0.79, 0.78, 0.88, 0.88)))
    time.sleep(3)
    r.m.shot("saved")
    kept = r.m.run(f"cat {ai}/skills/*/SKILL.md; cat {ai}/shown.json")[1]
    print(kept)
    r.check("Type the month (this time it was \u201cmay 2026\u201d)" in kept, "the steps are saved")
    r.expect(r.m.run("grep -rl swordfish /home/test/.local/share/discovery /home/test/.cache/discovery* /run/user/1000/discovery* 2>/dev/null")[1].strip() == "", "the password is in no file of it")
    # And again, by itself.
    model.steps.clear()
    before = len(model.said)
    # Do it, the arrow beside the skill's name.
    r.m.press(984, 178)
    time.sleep(4)
    r.m.shot("asked")
    desk(r, f"(setsid xdg-open {model.page} > /tmp/browser.log 2>&1 &)")
    until(lambda: model.steps and model.steps[-1]["action"] == "done", 240)
    time.sleep(8)
    r.m.shot("again")
    print("told:", model.told, "\nsteps:", model.steps)
    r.expect("parts" not in model.asked, "no model had to split the job")
    r.expect(any("Type the month (this time it was" in q for q in model.said[before:]), "its steps are on the notepad")
    r.expect(any("June 2026" in str(t.get("got")) for t in model.told), "it did it again, with the new month")


def s_tv(r):
    """Jellyfin on a TV without a router: two pretend Wi-Fi chips, one makes the hotspot, the other is the TV."""
    r.install(autologin=True)
    r.boot()
    r.fetch_upgrade()
    r.m.ok("pacman -Sy", wait=200)
    new = r.stage()
    got, said = r.m.run("/var/tmp/up/discovery stage-packages dnsmasq kiwix-tools zim-tools iw dhcpcd jellyfin-server jellyfin-web 2>&1", wait=900)
    r.check(got == 0, f"the hotspot's parts and Jellyfin are added: {said.strip()[-300:]}")
    r.restart()
    r.check(r.version() == new, f"this build runs ({r.build()})")
    signed_in(r)

    def person(cmd, wait=200):
        """As an app in the desktop would: from the person's own session, with nobody there to type a password."""
        return desk(r, f"timeout {wait} systemd-run --user --quiet --collect --wait --pipe -- {cmd} < /dev/null 2>&1", wait + 20)

    got, said = person("discovery tv")
    print(said)
    r.expect(got == 1 and "No Wi-Fi" in said, "without Wi-Fi it says so")
    r.m.ok("modprobe mac80211_hwsim radios=2; udevadm settle; sleep 6")
    print(r.m.run("ls /sys/class/net; nmcli dev; nmcli -f WIFI-PROPERTIES dev show wlan0; iw reg get; firewall-cmd --get-zones; aa-status 2>/dev/null | grep -A3 enforce")[1])
    r.m.ok("nmcli dev set wlan1 managed no; ip netns add tv; iw phy $(cat /sys/class/net/wlan1/phy80211/name) set netns name tv; sleep 2; ip netns exec tv ip link set lo up")
    tv = "ip netns exec tv "
    r.m.run("systemctl disable --now jellyfin.service", wait=120)
    # A book in the person's Kiwix folder, and a program of theirs on Kiwix's usual port.
    r.m.ok("""mkdir -p /tmp/zim /home/test/Kiwix; cd /tmp/zim; echo '<html><head><title>Knots</title></head><body>Bowline and clove hitch</body></html>' > index.html
python3 - <<'P'
import struct, zlib
part = lambda k, d: struct.pack('>I', len(d)) + k + d + struct.pack('>I', zlib.crc32(k + d))
open('/tmp/zim/i.png', 'wb').write(b'\\x89PNG\\r\\n\\x1a\\n' + part(b'IHDR', struct.pack('>IIBBBBB', 48, 48, 8, 2, 0, 0, 0)) + part(b'IDAT', zlib.compress((b'\\0' + b'\\x40' * 144) * 48)) + part(b'IEND', b''))
P
zimwriterfs --welcome=index.html --illustration=i.png --language=eng --name=knots --title=Knots --description=Knots --creator=test --publisher=test /tmp/zim /home/test/Kiwix/knots_en_all_2026-01.zim; chown -R test:test /home/test/Kiwix; ls -l /home/test/Kiwix""", wait=60)
    r.m.run("mkdir -p /tmp/other; echo not for the TV > /tmp/other/index.html; (setsid python3 -m http.server 8080 -d /tmp/other >/dev/null 2>&1 &); sleep 1")
    # No internet, as in a cabin.
    r.m.qmp("set_link", name="net0", up=False)
    time.sleep(6)
    got, said = person("discovery tv on")
    print(said)
    print(r.m.run("nmcli dev; nmcli -f all con show 'TV hotspot' | grep -E '^(connection|802|ipv4|IP4)'; firewall-cmd --get-active-zones; iw dev; journalctl -b -u NetworkManager --no-pager -o cat | tail -40")[1])
    r.check(got == 0 and "Wi-Fi for the TV: on" in said, "it starts, with no password asked and no internet")
    name = re.search(r"Wi-Fi name: +(.*)", said)[1].strip()
    psk = re.search(r"Password: +(.*)", said)[1].strip()
    print(r.m.run("ps -u test -o args= | grep -v grep | grep systemd-inhibit; systemd-inhibit --list --no-pager | grep -i tv")[1])

    def join(name, psk):
        r.m.run("pkill -f wpa_supplicant.*tv.conf; pkill dhcpcd; sleep 2")
        r.m.ok("printf 'network={\\n ssid=\"%s\"\\n psk=\"%s\"\\n key_mgmt=WPA-PSK\\n}\\n' " + f"{shlex.quote(name)} {shlex.quote(psk)} > /tmp/tv.conf")
        r.m.run(tv + "wpa_supplicant -B -i wlan1 -c /tmp/tv.conf -f /tmp/tv.log; sleep 12")
        said = r.m.run(tv + "dhcpcd -4 -1 -t 25 --nohook resolv.conf wlan1 2>&1; " + tv + "ip -4 addr show wlan1; tail -5 /tmp/tv.log", wait=60)[1]
        print(said)
        return "inet 10.42.0." in said

    r.check(join(name, psk), "the TV joins with that name and password and gets an address")
    got, said = r.m.run(tv + "curl -s -m 20 http://10.42.0.1:8096/System/Info/Public")
    r.expect(got == 0 and "ServerName" in said, f"the TV reaches Jellyfin: {said[:200]}")
    find = ("import socket; s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1); s.settimeout(8); "
            "s.sendto(b'who is JellyfinServer?', ('10.42.0.255', 7359)); print(s.recv(2000).decode())")
    got, said = r.m.run(tv + f"python3 -c {shlex.quote(find)} 2>&1")
    r.expect("10.42.0.1" in said, f"and finds it by itself, at the hotspot's address: {said.strip()[-300:]}")
    time.sleep(4)
    got, said = r.m.run(tv + "curl -sL -m 20 http://10.42.0.1:8080/; " + tv + "curl -sL -m 20 'http://10.42.0.1:8080/content/knots_en_all_2026-01/index.html'; " + tv + "curl -s -m 5 -o /dev/null -w 'inside:%{http_code}' http://10.42.0.1:42080/")
    print(said[-600:], r.m.run("ss -Hltnp | grep 8080; nft list ruleset | grep -iE '42080|8080|dnat'")[1])
    r.expect("Bowline" in said and "not for the TV" not in said, "a phone reads Kiwix's books at port 8080, and not what else is there")
    r.expect("inside:200" not in said, "the ports behind it aren't open themselves")
    # Another service, only for this computer until the person switches it on.
    serve = "(cd /tmp/abs; setsid python3 -m http.server 13378 --bind 127.0.0.1 >/dev/null 2>&1 &); sleep 1"
    r.m.ok("mkdir -p /tmp/abs; echo '<title>Audiobookshelf</title>a long book' > /tmp/abs/index.html; " + serve)
    shelf = tv + "curl -s -m 10 http://10.42.0.1:13378/"
    start = lambda: r.m.run(tv + "curl -s -m 20 http://10.42.0.1/")[1]
    said = person("discovery tv services")[1]
    print(said)
    r.expect("Audiobookshelf (port 13378): blocked" in said and r.m.run(shelf)[0] != 0, "another service is found by its name, and blocked")
    r.expect(person("discovery tv allow 13378")[0] != 0 and r.m.run(shelf)[0] != 0, "only an administrator can open it")
    print(r.m.ok("discovery tv allow 13378"))
    r.expect("a long book" in r.m.run(shelf)[1], "switched on, a phone opens it at once")
    page = start()
    print(page[-700:])
    r.expect(all(f'href="http://10.42.0.1:{p}"' in page for p in (8096, 8080, 13378)), "the start page has Jellyfin, Kiwix and it")
    r.m.run("pkill -f 'http.server 13378'; sleep 1")
    page = start()
    r.expect("Not running" in page and "10.42.0.1:13378" not in page, "and says so when it isn't running")
    r.m.run(serve)
    r.m.run("(setsid python3 -m http.server 9000 >/dev/null 2>&1 &); sleep 1")
    r.expect(r.m.run("curl -s -m 5 -o /dev/null http://127.0.0.1:9000")[0] == 0 and r.m.run(tv + "curl -s -m 5 -o /dev/null http://10.42.0.1:9000")[0] != 0, "but nothing else on this computer")
    # The TV holds Jellyfin open.
    hold = "import socket, time; s = socket.create_connection(('10.42.0.1', 8096)); time.sleep(25)"
    r.m.run(f"(setsid {tv} python3 -c {shlex.quote(hold)} >/dev/null 2>&1 &); sleep 2")
    said = person("discovery tv")[1]
    print(said, r.m.run("ss -Htn state established; ip -4 neigh")[1])
    r.expect("a TV has Jellyfin open" in said, "it knows a TV is watching")
    # A new name and password, and the older band.
    print(person("discovery tv password popcorn and pickles")[1], person("discovery tv name Den TV")[1], person("discovery tv band older")[1])
    r.expect(join("Den TV", "popcorn and pickles"), "the TV joins again after they were changed")
    r.expect(r.m.run(tv + "curl -s -m 20 http://10.42.0.1:8096/System/Info/Public")[0] == 0, "and plays")
    r.expect("a long book" in r.m.run("sleep 4; " + shelf)[1], "and the other services are there again")
    r.m.ok("discovery tv block 13378")
    r.expect(r.m.run(shelf)[0] != 0 and "Audiobookshelf" not in start(), "blocked again, it is gone from the start page too")
    window(r, "ground-control --page tv", "gc-tv", 14)
    # Left alone, it switches itself off (an hour as shipped, a minute here).
    r.m.run("pkill -f wpa_supplicant.*tv.conf; pkill dhcpcd; sleep 2")
    said = person("discovery tv watch 1", wait=240)[1]
    print(said)
    r.expect("TV hotspot" not in r.m.run("nmcli -t con show --active")[1], "it switches itself off when nothing is on it")
    r.expect(person("discovery tv on")[0] == 0, "and on again")
    # Started from the desktop's own network list, it has nothing beside it.
    beside = "systemctl --user is-active discovery-tv-awake"
    desk(r, "systemctl --user stop discovery-tv-awake")
    r.expect(person("discovery tv on")[0] == 0 and desk(r, "sleep 1; " + beside)[0] == 0, "switched on once more, its start page and its switching off are there again")
    got, said = person("discovery tv off")
    print(said, r.m.run("nmcli dev; systemd-inhibit --list --no-pager | grep -i 'tv hotspot'")[1])
    r.expect(got == 0 and "TV hotspot" not in r.m.run("nmcli -t con show --active; systemd-inhibit --list --no-pager")[1], "it switches off and sleep is allowed again")
    # Back online: a cable's internet is passed on to the TV.
    r.m.qmp("set_link", name="net0", up=True)
    time.sleep(12)
    r.expect(person("discovery tv on")[0] == 0 and join("Den TV", "popcorn and pickles"), "it starts again, the same as before")
    r.expect(r.m.run(tv + "curl -s -m 20 -o /dev/null http://1.1.1.1")[0] == 0, "with a cable, the TV has internet too")
    # Its profile keeps it from the log and from systemd's list of accounts.
    # It does without both: the TV got its address above. Anything else is new.
    denied = sorted(set(re.findall(r'apparmor="DENIED" operation="(\S+)".* profile="(\S+)" name="(\S+)"', r.m.run("journalctl -b -k --no-pager -o cat")[1])))
    print("AppArmor refused:", denied)
    denied = [d for d in denied if d[1] != "dnsmasq" or d[2] not in ("/systemd/journal/dev-log", "/systemd/userdb/io.systemd.DynamicUser")]
    r.expect(not denied, f"AppArmor lets the address service work {denied}")
    person("discovery tv off")
    r.healthy("after the hotspot")


def s_overnight(r):
    """A question left for the night: the computer stays awake for it, the night starts it, and after a power cut it is finished by itself."""
    import fake_night
    model = fake_night.Model()
    r.install(autologin=True)
    r.boot()
    r.fetch_upgrade()
    new = r.stage()
    r.restart()
    r.check(r.version() == new, f"this build runs ({r.build()})")
    signed_in(r)
    r.m.ok("for i in 1 2 3; do pacman -Sy --noconfirm --needed ollama >/tmp/pac.log 2>&1 && break; sleep 10; done; pacman -Q ollama || { tail -20 /tmp/pac.log; false; }", wait=600)
    r.m.run("systemctl disable --now ollama.service ollama.socket")
    # It is there after a restart too, as Ollama is.
    unit = f"[Service]\nExecStart=/usr/bin/systemd-socket-activate -l 127.0.0.1:11434 /usr/lib/systemd/systemd-socket-proxyd 10.0.2.2:{fake_night.PORT}\nRestart=always\n[Install]\nWantedBy=multi-user.target\n"
    r.m.ok(f"printf '%s' {shlex.quote(unit)} > /etc/systemd/system/fake-ollama.service; systemctl daemon-reload; systemctl enable --now fake-ollama; sleep 2; curl -fsS 127.0.0.1:11434/api/version")
    # An evening in the past, so that the real time after the power cut is later.
    r.m.ok("timedatectl set-ntp false; date -s \"$(date -d '2 days ago' +%F) 21:30\"")
    now = int(r.m.ok("date +%s"))
    ai = "/home/test/.local/share/discovery/local-ai"
    chat = {"id": "c1", "title": "Harbours", "model": "", "created": now, "updated": now, "msgs": [{"user": True, "text": "Write about harbours", "at": now}]}
    jobs = [{"id": "j1", "chat": "c1", "task": "Write about harbours", "made": now, "asked": now}]
    r.m.ok(f"install -d -o test -g test /home/test/.local/share/discovery {ai} {ai}/chats; printf '%s' {shlex.quote(json.dumps(chat))} > {ai}/chats/c1.json; printf '%s' {shlex.quote(json.dumps(jobs))} > {ai}/jobs.json; chown -R test:test {ai}; sync")
    # What sending a question with "Overnight" on does (localai_extras::tonight).
    code, out = desk(r, "systemctl --user enable --now discovery-ai-jobs.timer discovery-ai-awake.timer 2>&1 && systemctl --user start --no-block discovery-ai-awake.service 2>&1")
    r.check(code == 0, f"the night is set {out}")
    time.sleep(5)
    held = r.m.run("systemd-inhibit --list --no-pager")[1]
    r.check("A job is set for tonight" in held, "the computer is kept awake for it" + ("" if "A job is set" in held else "\n" + held + desk(r, "systemctl --user status discovery-ai-awake --no-pager")[1]))
    out = r.m.run("systemctl suspend 2>&1")[1]
    r.expect("nhibit" in out, f"going to sleep is refused: {out.strip()[:200]}")
    r.expect(not model.begun, "it doesn't start before the night")
    # The night: the timer starts it, not this test.
    r.m.ok("date -s \"$(date -d 'tomorrow' +%F) 03:05\"")
    kept = f"cat {ai}/night/j1.json 2>/dev/null"
    for _ in range(90):
        if "Point 9 " in r.m.run(kept)[1]:
            break
        time.sleep(2)
    else:
        print(desk(r, "systemctl --user list-timers --all --no-pager; systemctl --user status discovery-ai-jobs --no-pager")[1], r.m.run(kept)[1])
        r.check(False, "the night starts it, and what is written is kept")
    r.say("ok: the night starts it, and what is written is kept")
    held = r.m.run("systemd-inhibit --list --no-pager")[1]
    r.expect("Doing the jobs asked for by morning" in held, "the computer stays awake while it works")
    r.expect("A job is set for tonight" not in r.m.run("sleep 25; systemd-inhibit --list --no-pager")[1], "waiting for the night has ended")
    r.m.pull_plug()
    model.pace = 0.2
    r.boot()
    signed_in(r)
    for _ in range(60):
        if '"done":true' in r.m.run(f"cat {ai}/jobs.json")[1].replace(" ", ""):
            break
        time.sleep(3)
    text = r.m.run(f"cat {ai}/chats/c1.json")[1]
    print("begun at:", model.begun, desk(r, "systemctl --user status discovery-ai-resume discovery-ai-jobs --no-pager; journalctl --user -b --no-pager -o cat -u discovery-ai-resume -u discovery-ai-jobs")[1])
    msgs = json.loads(text)["msgs"]
    r.check(len(msgs) == 2, f"after the power cut the answer is in the chat: {len(msgs)} messages")
    wrong = [w for w in fake_night.WORDS if msgs[1]["text"].count(w.strip()) != 1]
    r.expect(not wrong, f"nothing is missing or said twice {wrong[:3]}")
    r.expect(len(model.begun) == 2 and model.begun[1] > 0, f"it went on where it was: {model.begun}")
    r.expect(r.m.run(f"ls {ai}/night-at-work {ai}/night/j1.json 2>/dev/null")[1].strip() == "", "and nothing is left to go on with")
    r.healthy("after the night")


SCENARIOS = {
    "tv": s_tv,
    "show": s_show, "everyday": s_everyday, "evening": s_evening, "second": s_second,
    "minimize": s_minimize,
    "rust-kit": s_rust_kit, "android-kit": s_android_kit,
    "weight": s_weight,
    "wear": s_wear, "wear-work": s_wear_work,
    "computer": s_computer, "overnight": s_overnight,
    "windows": s_windows,
    "backups": s_backups, "bring-back": s_bring_back,
    "recovery": s_recovery, "wrong-password": s_wrong_password, "ground-control": s_ground_control, "local-ai": s_local_ai, "models": s_models, "models-usb": s_models_usb, "models-windows": s_models_windows, "secure-boot": s_secure_boot,
    "full-drive": s_full_drive,
    "install": s_install, "install-offline": s_install_offline, "upgrade": s_upgrade, "full-update": s_full_update,
    "power-cuts": s_power_cuts, "repair": s_repair, "install-again": s_install_again,
    **{f"bad-{k}": bad_update(k) for k in BREAKS},
    "released": s_released,
}


def serve(folder):
    class Quiet(http.server.SimpleHTTPRequestHandler):
        def __init__(self, *a, **k):
            super().__init__(*a, directory=folder, **k)

        def log_message(self, *a):
            pass

        def do_PUT(self):
            # Pictures taken inside (picture).
            with open(os.path.join(folder, os.path.basename(self.path)), "wb") as f:
                f.write(self.rfile.read(int(self.headers["Content-Length"])))
            self.send_response(201)
            self.end_headers()
    s = http.server.ThreadingHTTPServer(("127.0.0.1", 8099), Quiet)
    threading.Thread(target=s.serve_forever, daemon=True).start()


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--iso", required=True)
    p.add_argument("--upgrade", required=True, help="discovery-upgrade-buildN.tar.gz")
    p.add_argument("--installer", help="use this discovery-installer in place of the ISO's")
    p.add_argument("--latest", help="GitHub's answer about the newest release, asked beforehand")
    p.add_argument("--work", default="/tmp/discovery-vm")
    p.add_argument("--disk-gb", type=int, default=40)
    p.add_argument("--cuts", type=int, default=8)
    p.add_argument("--seed", type=int, default=int(time.time()))
    p.add_argument("--minutes", type=int, default=40, help="how long the ones in stress.py go on (or NAME@MINUTES)")
    import comeback  # these use this file
    import first_day
    import play
    import stress
    import week
    SCENARIOS.update({**stress.SCENARIOS, **comeback.SCENARIOS, **week.SCENARIOS, **first_day.SCENARIOS, **play.SCENARIOS})
    p.add_argument("scenario", nargs="*", help=", ".join(SCENARIOS))
    a = p.parse_args()
    web = os.path.join(a.work, "web")
    shutil.rmtree(web, ignore_errors=True)
    os.makedirs(web)
    with tarfile.open(a.upgrade) as t:
        member = next(m for m in t.getmembers() if m.name.endswith("/overlay.tar"))
        with t.extractfile(member) as src, open(f"{web}/overlay.tar", "wb") as dst:
            shutil.copyfileobj(src, dst)
    subprocess.run(["tar", "-xf", f"{web}/overlay.tar", "-C", web, "--strip-components=2", "usr/bin/discovery"], check=True)
    shutil.copy(a.upgrade, f"{web}/upgrade.tar.gz")
    shutil.copy(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../damage-btrfs.py"), web)
    if a.installer:
        shutil.copy(a.installer, f"{web}/discovery-installer")
    if a.latest:
        shutil.copy(a.latest, f"{web}/latest")
    serve(web)
    bad = 0
    print(f"seed {a.seed}")
    for name in a.scenario or list(SCENARIOS):
        name, _, minutes = name.partition("@")
        a.minutes = int(minutes or a.minutes)
        print(f"\n== {name}: {(SCENARIOS[name].__doc__ or '').strip()}", flush=True)
        r = Run(a, name)
        try:
            SCENARIOS[name](r)
            if r.wrong:
                raise Trouble("; ".join(r.wrong))
            r.say(f"{name}: all good")
        except Exception:
            bad += 1
            traceback.print_exc(file=sys.stdout)
            print(f"[{int(time.time() - r.t0):5d}s] {name}: FAILED {r.wrong}", flush=True)
            try:
                if r.m.proc:
                    r.m.shot("failed")
                    print(r.m.run("journalctl -b -p warning --no-pager | tail -60; tail -30 /var/log/discovery/discovery.log", wait=30)[1])
            except Exception as e:
                print(f"(no more to read: {e})")
        finally:
            r.m.pull_plug()
            if os.path.exists(r.m.disk):
                os.unlink(r.m.disk)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
