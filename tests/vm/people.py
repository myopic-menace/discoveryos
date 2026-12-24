#!/usr/bin/env python3
"""The released DiscoveryOS as different people use it: by screen, mouse and
keyboard. A reviewer's scratch tests; the released ISO is used as it is."""
import csv, difflib, io, json, os, re, shlex, shutil, subprocess, sys, time, traceback
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import machine
import run as R
from machine import Machine, Trouble

EXTRA = ["-device", "qemu-xhci,id=xhci", "-device", "usb-tablet,bus=xhci.0"]
_start = Machine.start
def start(self, iso=None, network=True, extra=()):
    ex = list(EXTRA) + list(getattr(self, "always", [])) + list(extra)
    w, h = getattr(self, "screen", (1280, 800))
    ex += ["-global", f"virtio-gpu-device.xres={w}", "-global", f"virtio-gpu-device.yres={h}"]
    return _start(self, iso=iso, network=network, extra=ex)
Machine.start = start
machine.KEYS.update({",": "comma", "/": "slash", ";": "semicolon", "'": "apostrophe", "=": "equal", "\t": "tab", "[": "bracket_left", "]": "bracket_right"})
SHIFTED = {"!": "1", "@": "2", "#": "3", "$": "4", "%": "5", "&": "7", "*": "8", "(": "9", ")": "0", "?": "slash", ":": "semicolon", '"': "apostrophe", "_": "minus", "+": "equal", ">": "dot", "<": "comma", "|": "backslash", "~": "grave_accent"}
_type = Machine.type
def type_(self, text):
    for c in text:
        if c in SHIFTED: self.key("shift", SHIFTED[c])
        elif c.isupper(): self.key("shift", c.lower())
        else: self.key(machine.KEYS.get(c, c))
Machine.type = type_


class Screen:
    """Finds words on the screen and clicks them, as a person would."""
    def __init__(self, r): self.r, self.m = r, r.m

    def words(self, path=None):
        path = path or self.m.shot("look")
        if not path: return []
        out = []
        for neg in (False, True):
            big = "/tmp/ocr.png"
            subprocess.run(["convert", path, "-colorspace", "Gray", *(["-negate"] if neg else []), "-resize", "300%", "-normalize", big], check=True)
            t = subprocess.run(["tesseract", big, "-", "--psm", "12", "tsv"], capture_output=True, text=True).stdout
            for w in csv.DictReader(io.StringIO(t), delimiter="\t", quoting=csv.QUOTE_NONE):
                if (w.get("text") or "").strip() and float(w["conf"]) > 20:
                    out.append((int(w["left"]) // 3, int(w["top"]) // 3, int(w["width"]) // 3, int(w["height"]) // 3, w["text"].strip(), neg))
        self.size = subprocess.run(["identify", "-format", "%w %h", path], capture_output=True, text=True).stdout.split()
        return out

    def lines(self, words):
        """Words joined into runs on one line."""
        runs = []
        for neg in (False, True):
            ws = sorted((w for w in words if w[5] == neg), key=lambda w: (w[1] // 8, w[0]))
            for w in ws:
                for run in runs:
                    l = run[-1]
                    if l[5] == neg and abs((l[1] + l[3] / 2) - (w[1] + w[3] / 2)) < 7 and -2 <= w[0] - (l[0] + l[2]) < 18:
                        run.append(w); break
                else: runs.append([w])
        return runs

    def text(self):
        return "\n".join(" ".join(w[4] for w in l) for l in self.lines(self.words()))

    def find(self, phrase, words=None, nth=0):
        want = re.sub(r"\W", "", phrase.lower())
        n = len(phrase.split())
        hits = []
        for l in self.lines(words if words is not None else self.words()):
            for i in range(len(l)):
                for k in (n, n + 1, n - 1):
                    part = l[i:i + k] if k > 0 else []
                    if not part: continue
                    got = re.sub(r"\W", "", "".join(w[4] for w in part).lower())
                    s = difflib.SequenceMatcher(None, want, got).ratio()
                    if s > 0.84: hits.append((-round(s, 2), part[0][1], part[0][0], part[-1][0] + part[-1][2], part[0][3]))
        hits.sort()
        best = []
        for h in hits:
            if all(abs(h[1] - b[1]) > 8 or abs(h[2] - b[2]) > 30 for b in best): best.append(h)
        if len(best) <= nth: return None
        _, y, x0, x1, hh = best[nth]
        return ((x0 + x1) // 2, y + hh // 2)

    def move(self, x, y):
        w, h = map(int, self.size)
        self.m.qmp("input-send-event", events=[{"type": "abs", "data": {"axis": "x", "value": int(x * 32767 / w)}}, {"type": "abs", "data": {"axis": "y", "value": int(y * 32767 / h)}}])
        time.sleep(0.15)

    def press(self, x, y, button="left", times=1):
        self.move(x, y)
        for _ in range(times):
            for down in (True, False):
                self.m.qmp("input-send-event", events=[{"type": "btn", "data": {"down": down, "button": button}}])
                time.sleep(0.08)
        time.sleep(0.5)

    def wheel(self, n):
        for _ in range(abs(n)):
            for down in (True, False):
                self.m.qmp("input-send-event", events=[{"type": "btn", "data": {"down": down, "button": "wheel-down" if n > 0 else "wheel-up"}}])
            time.sleep(0.06)
        time.sleep(0.6)

    def click(self, phrase, nth=0, dx=0, dy=0, wait=12, times=1, must=True, button="left"):
        until = time.time() + wait
        while True:
            at = self.find(phrase, nth=nth)
            if at: break
            if phrase == "Continue" and time.time() > until - wait + 2:
                # White capitals on the light button: the reader can't, a person can.
                at = (int(int(self.size[0]) * .91), int(int(self.size[1]) * .928)); break
            if time.time() > until:
                self.r.say(f"(can't see '{phrase}')")
                self.m.shot("cannot-see-" + re.sub(r"\W+", "-", phrase)[:30])
                if must: raise Trouble(f"'{phrase}' is not on the screen:\n" + self.text()[:1500])
                return False
            time.sleep(1)
        self.r.say(f"click '{phrase}' at {at}")
        self.press(at[0] + dx, at[1] + dy, times=times, button=button)
        return True

    def see(self, phrase, wait=30):
        until = time.time() + wait
        while time.time() < until:
            if self.find(phrase): return True
            time.sleep(2)
        return False

    def show(self, name):
        """A picture for the reviewer, and its words in the log."""
        p = self.m.shot("SEE-" + name)
        if p: print(f"--- {name}:\n" + "\n".join(" ".join(w[4] for w in l) for l in self.lines([w for w in self.words(p)]) if not l[0][5]), flush=True)


def sh(r, cmd, wait=120):
    print("$ " + cmd[:200] + "\n" + r.m.run(cmd, wait)[1], flush=True)

def free_sudo(r):
    sh(r, "echo 'Defaults !authenticate' > /etc/sudoers.d/zz-vm; chmod 440 /etc/sudoers.d/zz-vm; visudo -c | tail -1")

def me(r, cmd, wait=120):
    print("% " + cmd[:200] + "\n" + R.desk(r, cmd, wait)[1], flush=True)


def p_newcomer(r):
    """Someone who has never seen Linux installs from the stick by mouse and signs in."""
    s = Screen(r)
    r.m.start(iso=r.a.iso); r.m.up(wait=180); r.m.plug_in_disk()
    r.say("live"); s.see("Welcome to DiscoveryOS", 120)
    time.sleep(5); s.show("welcome")
    s.click("Hardware report", must=False); time.sleep(8); s.show("hardware-report")
    r.m.key("alt", "f4"); time.sleep(2); s.show("after-closing-report")
    if not s.find("Install DiscoveryOS"): s.show("where-is-the-installer")
    s.click("About 10 minutes"); time.sleep(2); s.show("keyboard")
    s.click("Continue"); time.sleep(2); s.show("region")
    s.click("Continue"); time.sleep(3); s.show("drive")
    s.click("Continue"); time.sleep(2); s.show("drive-without-choosing")
    at = s.click("vmtest", must=False) or s.click("QEMU", must=False) or s.click("GB", must=False)
    time.sleep(3); s.show("drive-picked")
    if s.find("Erase this drive"): s.click("Erase this drive"); time.sleep(1); s.show("drive-erase")
    s.click("Continue"); time.sleep(2); s.show("account")
    s.click("Continue"); time.sleep(1); s.show("account-empty-continue")
    s.click("Your name", dy=28)
    r.m.type("Mary Ann O'Neil-Smith"); time.sleep(1); s.show("account-name")
    s.click("Password", dy=28); r.m.type("short\tshort"); time.sleep(1); s.show("account-short-password")
    s.click("Password", dy=28); r.m.key("ctrl", "a"); r.m.type("tree-hill9")
    s.click("Password again", dy=28); r.m.key("ctrl", "a"); r.m.type("tree-hill8"); time.sleep(1)
    s.click("Continue"); time.sleep(1); s.show("account-mismatch")
    s.click("Password again", dy=28); r.m.key("ctrl", "a"); r.m.type("tree-hill9"); time.sleep(1); s.show("account-ok")
    s.wheel(10); s.show("account-end")
    s.click("Continue"); time.sleep(2); s.show("use-cases")
    s.wheel(30); s.show("use-cases-end")
    s.click("Continue"); time.sleep(2); s.show("apps")
    s.click("Continue"); time.sleep(2); s.show("review"); s.wheel(20); s.show("review-end")
    s.click("Erase drive and install"); time.sleep(15); s.show("installing")
    t = time.time()
    while time.time() - t < 1200 and not s.find("Restart now") and not s.find("Try again"): time.sleep(8)
    r.say(f"installing took {int(time.time() - t)} s"); s.show("done")
    sh(r, "tail -40 /var/log/discovery-install.log")
    s.click("Restart now"); time.sleep(12); s.show("restarting")
    r.m.pull_plug()
    r.network = True
    r.m.start()
    if not r.m.wait_for("@ASK", wait=120): r.m.shot("no-question")
    time.sleep(3); s.show("unlock")
    r.m.type("wrong-one\n"); time.sleep(6); s.show("unlock-wrong")
    r.m.type("tree-hill9\n")
    r.m.up(password="tree-hill9"); r.settled(); time.sleep(6); s.show("sign-in")
    r.m.type("nope-nope1\n"); time.sleep(5); s.show("sign-in-wrong")
    r.m.key("ctrl", "a"); r.m.type("tree-hill9\n")
    for n in (10, 15, 30): time.sleep(n); s.show(f"first-desktop-{n}")
    sh(r, "getent passwd 1000; cat /etc/hostname; discovery apps; systemctl --failed --no-legend")
    for n in range(9):
        if s.click("Next", must=False, wait=4) or s.click("Continue", must=False, wait=1): time.sleep(2); s.show(f"tour-{n}")
        else: break
    for word in ("Done", "Start using", "Finish", "Get started", "Close"):
        if s.click(word, must=False, wait=2): break
    time.sleep(2); s.show("after-tour")
    r.m.key("alt", "f4"); time.sleep(2); s.show("plain-desktop")
    r.m.key("meta_l"); time.sleep(3); s.show("super-key")
    r.m.type("guide"); time.sleep(3); s.show("launcher-guide"); r.m.type("\n"); time.sleep(12); s.show("guide")
    r.m.key("alt", "f4"); time.sleep(2)
    r.m.key("meta_l"); time.sleep(2); r.m.type("settings"); time.sleep(3); s.show("launcher-settings"); r.m.type("\n"); time.sleep(6); s.show("settings")
    r.m.key("alt", "f4"); time.sleep(60)
    sh(r, "discovery apps; tail -30 /var/log/discovery/discovery.log")
    s.show("after-a-minute")
    # Shut down from the panel's own menu.
    r.m.key("meta_l"); time.sleep(2); r.m.type("shut"); time.sleep(3); s.show("launcher-shut"); r.m.type("\n"); time.sleep(6); s.show("shut-down-asked")


def keyboard(layout, variant, name, pw, keys, locale):
    def go(r):
        s = Screen(r)
        def typed():
            for k in keys: r.m.key(*k.split("+"))
        r.install(kb_layout=layout, kb_variant=variant, kb_name=name, password=pw, locale=locale, clock12=False)
        r.network = True
        r.m.start(); r.m.wait_for("@ASK", wait=150); time.sleep(4); s.show("unlock")
        typed(); time.sleep(1); r.m.shot("typed"); r.m.key("ret")
        got = r.m.wait_for("@HELLO", wait=60)
        r.expect(bool(got), f"the password typed on a {name} keyboard unlocks the drive")
        if not got:
            time.sleep(2); s.show("not-unlocked")
            r.m.pull_plug(); return
        r.settled(); time.sleep(8); s.show("sign-in")
        typed(); r.m.key("ret"); time.sleep(30); s.show("desktop")
        r.expect(R.desk(r, "pgrep -u test cosmic-panel >/dev/null")[0] == 0, "and signs in")
        sh(r, "localectl; cat /etc/vconsole.conf /etc/locale.conf; ls -la /home/test; journalctl -b -p err --no-pager | tail -20")
        # A plain text sign-in.
        r.m.key("ctrl", "alt", "f3"); time.sleep(4); r.m.type("test"); r.m.key("ret"); time.sleep(2); typed(); r.m.key("ret"); time.sleep(4); s.show("text-sign-in")
        r.expect("tty3" in r.m.run("who")[1], "the text sign-in takes it too")
        r.m.key("ctrl", "alt", "f1"); time.sleep(3)
        # The plain question behind the drawn unlock screen, and three wrong ones.
        r.m.off(); r.m.start(); r.m.wait_for("@ASK", wait=150); time.sleep(3); r.m.key("esc"); time.sleep(3); s.show("unlock-plain")
        typed(); r.m.key("ret"); got = r.m.wait_for("@HELLO", wait=60)
        r.expect(bool(got), "the plain question (Esc) takes it"); s.show("after-plain")
        if not got: r.m.pull_plug(); return
        r.settled()
        r.m.off(); r.m.start(); r.m.wait_for("@ASK", wait=150); time.sleep(3)
        for n in range(5): r.m.type("no"); r.m.key("ret"); time.sleep(7); s.show(f"wrong-{n + 1}")
        typed(); r.m.key("ret"); got = r.m.wait_for("@HELLO", wait=90)
        r.expect(bool(got), "after five wrong passwords the right one still opens it"); s.show("after-wrong")
    go.__doc__ = f"Someone with a {name} keyboard."
    return go


def signin(r, name="test", pw=R.PW):
    r.m.type(pw + "\n")
    for _ in range(40):
        if r.m.run(f"pgrep -u {name} cosmic-panel")[0] == 0: break
        time.sleep(3)
    time.sleep(12)


def p_small(r):
    """The least the README asks for: 4 GB of memory, a 25 GB drive, two slow cores, a small screen."""
    r.m.screen = (1366, 768)
    s = Screen(r)
    r.install(autologin=True, apps=["zen", "vlc", "libreoffice"], parts=["ai/local", "ai/dictation"])
    r.boot(); R.signed_in(r); r.make_files(); s.show("desktop")
    sh(r, "free -m; df -h /; discovery space; nproc; ps -eo rss,comm --sort=-rss | head -15")
    R.apps_ready(r, 1800)
    sh(r, "free -m; df -h / /efi; discovery apps; discovery space; discovery doctor", 200); s.show("apps-ready")
    for page in ("home", "updates", "help", "ai", "backup", "settings"): R.window(r, f"discovery-installer --welcome --page {page}", f"SEE-gc-{page}")
    for n in range(3):
        code, out = r.m.run("discovery update --latest --anyway" if n == 0 else "discovery update --files-only --anyway", wait=1800)
        print(f"update {n}: {code}", out[-1800:]); sh(r, "df -h / /efi; btrfs filesystem usage / | head -12; discovery")
        if r.state()["staged"]: r.restart(password=R.PW); R.signed_in(r)
    r.healthy("on a small computer"); sh(r, "discovery doctor; discovery space; free -m", 200); s.show("end")


def p_two_people(r):
    """A second person gets an account, picks themselves at sign-in and uses the computer."""
    s = Screen(r)
    r.install(parts=["ai/local", "ai/dictation"]); r.boot(); signin(r); r.make_files()
    sh(r, "busctl call org.freedesktop.Accounts /org/freedesktop/Accounts org.freedesktop.Accounts CreateUser ssi megan 'Megan' 0; echo megan:blue-lamp7 | chpasswd; id megan")
    R.apps_ready(r); r.restart(); r.settled(); time.sleep(8); s.show("sign-in")
    w, h = map(int, s.size)
    s.press(int(w * .299), int(h * .568)); time.sleep(3); s.show("people-list")
    s.press(int(w * .275), int(h * .617)); time.sleep(3); s.show("picked-megan")
    signin(r, "megan", "blue-lamp7"); s.show("megan-desktop")
    sh(r, "loginctl; id megan; pgrep -u megan -a | grep -v '\\[' | cut -c1-120 | head -60; ls -la /dev/uinput; getfacl -p /dev/uinput")
    uid = r.m.run("id -u megan")[1].strip()
    as_megan = lambda c: sh(r, f"runuser -u megan -- env HOME=/home/megan USER=megan XDG_RUNTIME_DIR=/run/user/{uid} WAYLAND_DISPLAY=wayland-1 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{uid}/bus bash -c " + shlex.quote("cd; " + c), 200)
    as_megan("ls -la; ls -la .config .local/share; ls /home/test; systemctl --user --failed --no-pager; discovery; discovery ai status; discovery dictate status; discovery backup; discovery apps; discovery mic; discovery keyring; discovery permissions | head -20")
    s.show("megan-later")
    for n in range(3): r.m.key("alt", "f4"); time.sleep(1)
    s.show("megan-bare-desktop")
    r.m.key("meta_l"); time.sleep(2); r.m.type("local ai"); time.sleep(3); r.m.type("\n"); time.sleep(12); s.show("megan-local-ai")
    r.m.key("alt", "f4"); time.sleep(1)
    for page in ("home", "backup", "updates", "ai", "apps", "help"):
        as_megan(f"(setsid discovery-installer --welcome --page {page} >/tmp/m.log 2>&1 &)"); time.sleep(8); s.show("megan-gc-" + page); r.m.key("alt", "f4"); time.sleep(2)
    as_megan("(setsid discovery update >/tmp/up.log 2>&1 &) ; sleep 8; cat /tmp/up.log"); s.show("megan-asks-for-update"); r.m.key("esc")
    r.m.key("meta_l", "esc"); time.sleep(3); s.show("megan-locked"); r.m.type("blue-lamp7\n"); time.sleep(5)
    r.healthy("with two people")


def p_away(r):
    """Left in a cupboard for five months, then switched on; and a clock battery that died."""
    import datetime
    s = Screen(r)
    now = datetime.datetime.now(datetime.timezone.utc)
    r.install(autologin=True); r.boot(); R.signed_in(r); r.make_files(); R.apps_ready(r); r.m.off()
    def at(when, network=True):
        r.network = network
        r.m.start(network=network, extra=["-rtc", "base=" + when.strftime("%Y-%m-%dT%H:%M:%S")]); r.booted(); R.signed_in(r)
    at(datetime.datetime(2015, 1, 1, 0, 0, 0)); s.show("dead-clock-online")
    sh(r, "date; timedatectl; journalctl -b -p warning --no-pager | tail -30; ls /run/discovery/top/@home-history; discovery; discovery doctor; discovery backup", 200)
    r.healthy("with a clock battery that died"); r.m.off()
    at(datetime.datetime(2015, 1, 1, 0, 0, 0), network=False); s.show("dead-clock-offline")
    sh(r, "date; discovery; discovery doctor; ls /run/discovery/top/@home-history /run/discovery/top/@sys", 200)
    sh(r, "systemctl start discovery-home-snapshot.service discovery-cleanup.service; ls /run/discovery/top/@home-history /run/discovery/top/@sys; journalctl -b -u 'discovery*' --no-pager | tail -30", 300)
    r.healthy("offline with a dead clock"); r.m.off()
    at(now + datetime.timedelta(days=150))
    sh(r, "systemctl disable --now systemd-timesyncd; date -s '+150 days'; date; systemctl list-timers --no-pager | head -20; journalctl -b -p warning --no-pager | tail -20; discovery doctor", 200); s.show("five-months")
    code, out = r.m.run("discovery update --latest --anyway", wait=1800); print(code, out[-2500:])
    r.expect(code == 0, "an update after five months away")
    sh(r, "ls /run/discovery/top/@home-history; discovery"); r.files_ok("after five months")
    window = R.window; window(r, "discovery-installer --welcome --page updates", "SEE-updates-after-months")


def p_new_drive(r):
    """The drive died: DiscoveryOS goes on a new one, and the files come back from the backup drive."""
    s = Screen(r)
    usb = os.path.join(r.dir, "usb.img")
    subprocess.run(["truncate", "-s", "8G", usb], check=True); subprocess.run(["mkfs.ext4", "-q", "-L", "Backups", usb], check=True)
    r.m.always = ["-drive", f"if=none,id=usb,format=raw,file={usb}", "-device", "usb-storage,drive=usb,removable=on,bus=xhci.0"]
    r.install(autologin=True); r.boot(); R.signed_in(r); r.make_files(); free_sudo(r)
    sh(r, "runuser -u test -- bash -c 'cd; mkdir -p Pictures/Trip Projects .config/keep; echo pic > Pictures/Trip/one.jpg; ln -s one.jpg Pictures/Trip/two.jpg; echo secret > Documents/private.txt; chmod 600 Documents/private.txt; echo \"spaces & ümlaut\" > \"Documents/naïve plan.txt\"; echo p > Projects/x'")
    me(r, "discovery backup drives; discovery backup choose Backups; discovery backup; discovery backup now; discovery backup folders; discovery backup", 400)
    R.window(r, "discovery-installer --welcome --page backup", "SEE-backup")
    sh(r, "find /run/media /media /mnt -maxdepth 5 2>/dev/null | head -40; lsblk -f"); r.m.off()
    os.unlink(r.m.disk); subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", r.m.disk, "40G"], check=True); shutil.copy("/usr/share/OVMF/OVMF_VARS_4M.fd", r.m.vars)
    r.install(autologin=True, full_name="Test Again", username="tess", hostname="newone")
    r.boot()
    for _ in range(40):
        if r.m.run("pgrep -u tess cosmic-panel")[0] == 0: break
        time.sleep(3)
    time.sleep(20); s.show("new-computer"); free_sudo(r)
    as_t = lambda c, w=300: sh(r, "runuser -u tess -- env HOME=/home/tess XDG_RUNTIME_DIR=/run/user/1000 WAYLAND_DISPLAY=wayland-1 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus bash -c " + shlex.quote("cd; " + c), w)
    as_t("discovery backup; discovery backup choose Backups; discovery backup; discovery backup restore; discovery help | grep -i -A2 backup")
    as_t("(setsid ground-control --page backup >/tmp/gc.log 2>&1 &)"); time.sleep(10); s.show("backup-page-on-new"); r.m.key("alt", "f4")
    as_t("udisksctl mount -b /dev/disk/by-label/Backups; find /run/media -maxdepth 7 -ls | head -60; cp -r /run/media/tess/Backups/*/*/ /tmp/back; ls -laR /tmp/back | head -40")
    as_t("discovery backup now; discovery backup; find /run/media -maxdepth 4 | head -40")
    r.healthy("on the new drive")


def p_passwords(r):
    """Wrong passwords at the unlock screen, as it is, and with endless tries asked for from outside."""
    s = Screen(r)
    r.install(autologin=True); r.boot(); R.signed_in(r)
    uuid = r.m.ok("cryptsetup luksUUID /dev/disk/by-partlabel/DiscoveryOS || blkid -t TYPE=crypto_LUKS -s UUID -o value").split()[-1]
    sh(r, "cat /proc/cmdline; lsblk -f"); r.m.off()
    for name, extra in (("as-it-is", []), ("tries-0", ["-smbios", f"type=11,value=io.systemd.stub.kernel-cmdline-extra=rd.luks.options={uuid}=discard,,tries=0"])):
        r.m.start(extra=extra); r.m.wait_for("@ASK", wait=120); time.sleep(4)
        for n in range(5):
            r.m.type(f"wrong-{n}\n"); time.sleep(9); s.show(f"{name}-wrong-{n + 1}")
        r.m.type(R.PW + "\n")
        got = r.m.wait_for("@HELLO", wait=100); s.show(f"{name}-after-the-right-one")
        r.expect(bool(got), f"starts with the right password after five wrong ones ({name})")
        if not got:
            for k in ("esc", "ret"): r.m.key(k); time.sleep(5); s.show(f"{name}-{k}")
            time.sleep(120); s.show(f"{name}-two-minutes-later"); r.m.pull_plug()
        else:
            r.m.run("true"); sh(r, "cat /proc/cmdline; systemctl show -p Result systemd-cryptsetup@discovery"); r.m.off()


def p_repair_screen(r):
    """Nothing starts any more; someone uses Repair on the stick by mouse."""
    s = Screen(r)
    r.install(autologin=True); r.boot(); R.signed_in(r); r.make_files()
    r.m.ok("mountpoint -q /efi || mount /efi; rm -rf /efi/EFI/*; sync"); r.off_for_usb()
    r.m.start(iso=r.a.iso); r.m.up(wait=180); r.m.plug_in_disk(); s.see("Keep Exploring", 120); time.sleep(5)
    w, h = map(int, s.size); s.press(int(w * .537), int(h * .47)); time.sleep(8)  # the thin link: the reader misses it; s.show("repair")
    s.click("The password you unlock", must=False); r.m.type("wrong-one\n"); time.sleep(8); s.show("repair-wrong-password")
    s.click("The password you unlock", must=False); r.m.key("ctrl", "a"); r.m.type(R.PW + "\n"); time.sleep(12); s.show("repair-open")
    s.wheel(5); s.show("repair-lower")
    if s.click("Fix it", must=False): time.sleep(45); s.show("repair-fixed"); s.wheel(-30); s.show("repair-fixed-top")
    if s.click("Open my files", must=False): time.sleep(10); s.show("repair-files"); r.m.key("alt", "f4"); time.sleep(2)
    s.wheel(30); s.click("Lock it again", must=False); time.sleep(5); s.show("repair-closed")
    sh(r, "tail -30 /var/log/discovery-install.log; efibootmgr"); r.m.off()
    r.boot(); R.signed_in(r); s.show("back"); r.files_ok("after Repair"); r.healthy("after Repair")


def p_net_drops(r):
    """The internet goes away in the middle of things and comes back."""
    s = Screen(r)
    link = lambda up: (r.say(f"internet {'back' if up else 'gone'}"), r.m.qmp("set_link", name="net0", up=up))
    r.install(autologin=True, apps=["zen", "vlc", "libreoffice"], parts=["ai/local", "ai/dictation"])
    r.boot(settle=False); R.signed_in(r); free_sudo(r)
    time.sleep(20); sh(r, "cat /run/discovery/setup-status.json"); link(False); time.sleep(15); s.show("setup-offline")
    R.window(r, "discovery-installer --welcome --page apps", "SEE-apps-offline"); R.window(r, "discovery-installer --welcome --page updates", "SEE-updates-offline")
    time.sleep(150); sh(r, "cat /run/discovery/setup-status.json; discovery apps"); link(True)
    R.apps_ready(r, 1800); sh(r, "discovery apps; journalctl -b -u 'discovery*' --no-pager | tail -40"); s.show("setup-finished")
    old = r.version()
    r.m.tell("discovery update --latest --anyway > /run/up.txt 2>&1; echo CODE $? >> /run/up.txt")
    r.m.wait_for("@OUT", wait=0.1); time.sleep(25); link(False); time.sleep(100); link(True)
    r.m.wait_for("@OUT", wait=1500); sh(r, "tail -c 2500 /run/up.txt; discovery")
    link(False); time.sleep(5); me(r, "discovery update; discovery upgrade; discovery ai status; discovery doctor", 400); s.show("offline"); link(True)
    if r.state()["staged"]: r.restart(password=R.PW); R.signed_in(r)
    r.expect(r.version() != old, "the update that lost its connection was finished and started"); r.healthy("after lost connections")


def p_sleep(r):
    """Closing the lid and opening it again: at the desktop, locked, and while things are going on."""
    s = Screen(r)
    r.m.always = ["-global", "ICH9-LPC.disable_s3=0"]
    r.install(autologin=True, parts=["ai/local", "ai/dictation"]); r.boot(); R.signed_in(r); R.apps_ready(r); free_sudo(r)
    sh(r, "cat /sys/power/state /sys/power/mem_sleep; systemd-inhibit --list --no-pager")
    sh(r, "echo s2idle > /sys/power/mem_sleep; cat /sys/power/mem_sleep")
    def nap(name, secs=30):
        """Sleeps as the menu does, and is woken by its clock."""
        before = r.m.run("cat /sys/power/suspend_stats/success; date +%s")[1].split()
        r.m.tell(f"rtcwake -m no -s {secs} >/dev/null; systemctl suspend"); r.m.wait_for("@OUT", wait=20); time.sleep(secs + 6); s.show(f"{name}-woke")
        after = r.m.run("cat /sys/power/suspend_stats/success; date +%s")[1].split(); r.say(f"{name}: sleeps {before[0]} to {after[0]}, clock moved {int(after[1]) - int(before[1])} s")
    for n in range(3): nap(f"nap-{n}"); r.m.type(R.PW + "\n"); time.sleep(6); s.show(f"nap-{n}-signed-in")
    sh(r, "date; nmcli -t general; ping -c1 -W3 10.0.2.2 | tail -2; journalctl -b --no-pager | grep -iE 'suspend|resum|PM:' | tail -30; systemctl --failed --no-pager")
    sh(r, "(setsid discovery update --latest --anyway >/run/up.txt 2>&1; echo CODE $? >>/run/up.txt) &"); time.sleep(6)
    sh(r, "for i in 1 2 3; do systemd-inhibit --list --no-pager; tail -c 300 /run/up.txt; pgrep -af 'discovery|inhibit' | head; sleep 6; done; cat /run/up.txt"); s.show("sleep-asked-during-update")
    for _ in range(90):
        if "CODE" in r.m.run("cat /run/up.txt")[1]: break
        time.sleep(10)
    sh(r, "tail -c 1500 /run/up.txt; discovery"); r.healthy("after sleeping")


def p_sound(r):
    """Speakers, a headset that comes and goes, and which one is used."""
    s = Screen(r)
    r.m.always = ["-audiodev", "none,id=a0", "-audiodev", "none,id=a1", "-device", "intel-hda", "-device", "hda-duplex,audiodev=a0"]
    r.install(autologin=True, parts=["ai/local", "ai/dictation"]); r.boot(); R.signed_in(r); free_sudo(r)
    state = "wpctl status | sed -n '/Audio/,/Video/p'; pactl get-default-sink; pactl get-default-source; pactl list sinks | grep -E 'Name|Mute|Volume: '; discovery mic"
    me(r, state); R.window(r, "discovery-installer --welcome --page settings", "SEE-settings-mic", 9)
    me(r, "wpctl set-volume @DEFAULT_AUDIO_SINK@ 40%; pw-play /usr/share/sounds/freedesktop/stereo/bell.oga; echo played $?")
    for n in range(2):
        r.m.qmp("device_add", driver="usb-audio", id="headset", audiodev="a1", bus="xhci.0"); time.sleep(8); r.say("headset in"); me(r, state); s.show(f"headset-in-{n}")
        me(r, "(timeout 20 pw-play /dev/zero --rate 48000 >/dev/null 2>&1 &) ; sleep 2; pactl list short sink-inputs")
        r.m.qmp("device_del", id="headset"); time.sleep(5); r.say("headset out"); me(r, state)
    for k in ("volumeup", "volumeup", "audiomute"): r.m.key(k); time.sleep(1)
    s.show("volume-keys"); me(r, "wpctl get-volume @DEFAULT_AUDIO_SINK@; discovery dictate status; discovery mic test 2>&1 | tail -20", 90)
    r.restart(password=R.PW); R.signed_in(r); me(r, state); r.healthy("with sound")


def p_screens(r):
    """A 4K screen, an ultrawide one, a second one that is plugged in, larger text."""
    s = Screen(r)
    r.install(autologin=True, parts=["ai/local"]); 
    for w, h in ((3840, 2160), (3440, 1440), (1920, 1080)):
        r.m.screen = (w, h); r.boot(); R.signed_in(r); s.show(f"{w}-desktop"); me(r, "cosmic-randr list")
        for page in ("home", "apps", "personal", "settings"): R.window(r, f"discovery-installer --welcome --page {page}", f"SEE-{w}-gc-{page}")
        R.window(r, "local-ai", f"SEE-{w}-local-ai", 12)
        if w != 1920: r.m.off()
    sh(r, "modprobe vkms; sleep 5; ls /sys/class/drm; for f in /sys/class/drm/card*-*/status; do echo $f $(cat $f); done"); me(r, "cosmic-randr list"); s.show("second-screen")
    R.window(r, "discovery-installer --welcome --page home", "SEE-second-screen-gc"); sh(r, "journalctl -b --no-pager | grep -i 'cosmic-comp' | tail -15")
    me(r, "cosmic-randr mode Virtual-1 1024 768 || true; cosmic-randr list"); time.sleep(3); s.show("smaller-while-running")
    r.healthy("with other screens")


def p_dictate(r):
    """Holding the button and talking, in the real desktop: into an editor, quickly again and again, after a pause, with the microphone changing."""
    import http.server, threading, functools
    s = Screen(r)
    say = {"one": "Pick up milk and eggs on the way home.", "two": "The meeting moved to Thursday at three.", "three": "Thanks, that works for me."}
    d = os.path.join(r.dir, "say"); os.makedirs(d)
    for n, words in say.items(): subprocess.run(["espeak-ng", "-s", "150", "-w", f"{d}/{n}.wav", words], check=True)
    srv = http.server.ThreadingHTTPServer(("0.0.0.0", 8097), functools.partial(http.server.SimpleHTTPRequestHandler, directory=d)); threading.Thread(target=srv.serve_forever, daemon=True).start()
    r.m.memory = 8192
    r.install(autologin=True, apps=["zen"], parts=["ai/dictation"]); r.boot(); R.signed_in(r); free_sudo(r); R.apps_ready(r)
    for _ in range(60):
        out = R.desk(r, "discovery dictate status")[1]
        if "ownload" not in out: break
        time.sleep(10)
    print(out); sh(r, "cd /tmp; for n in one two three; do curl -fsS -O http://10.0.2.2:8097/$n.wav; done; ls -la *.wav; chmod a+r *.wav")
    me(r, "(setsid pw-loopback --capture-props='media.class=Audio/Sink node.name=micin node.description=micin' --playback-props='media.class=Audio/Source node.name=mic node.description=mic' >/dev/null 2>&1 &); sleep 2; pactl load-module module-null-sink sink_name=spk; pactl set-default-source mic; pactl set-default-sink spk; pactl info | grep Default")
    for _ in range(3): r.m.key("alt", "f4"); time.sleep(1)
    me(r, "(setsid cosmic-edit >/tmp/edit.log 2>&1 &)"); time.sleep(8); s.show("editor")
    hold = lambda n, gap=2: me(r, f"discovery dictate start & sleep 0.6; pw-play --target micin /tmp/{n}.wav; sleep 0.3; discovery dictate stop; wait; sleep {gap}")
    me(r, "(sleep 1; pw-play --target micin /tmp/one.wav) & timeout 4 parecord -d mic --file-format=wav /tmp/heard.wav; wait; ls -la /tmp/heard.wav; od -An -td2 -j 60000 -N 64 /tmp/heard.wav")
    for n in ("one", "two", "three"): hold(n, 5); s.show(f"said-{n}")
    r.m.key("ret")
    for n in ("three", "two", "one", "three"): hold(n, 0)
    time.sleep(6); s.show("said-quickly")
    me(r, "discovery dictate start; sleep 0.1; discovery dictate stop; sleep 3; pactl list short source-outputs; discovery dictate status"); s.show("tapped-only")
    me(r, "discovery dictate start & sleep 4; discovery dictate stop; wait; sleep 3; pactl list short source-outputs"); s.show("said-nothing")
    r.m.key("meta_l", "h"); time.sleep(1.5); s.show("super-h-listening"); me(r, "pw-play --target micin /tmp/two.wav"); r.m.key("meta_l", "h"); time.sleep(5); s.show("super-h-done"); me(r, "pactl list short source-outputs")
    me(r, "pkill pw-loopback; sleep 1; discovery dictate start; sleep 1; discovery dictate stop; sleep 3; discovery dictate status"); s.show("no-microphone")
    me(r, "tail -40 ~/.local/state/discovery/dictate.log; free -m"); r.healthy("after dictating")


def p_busy(r):
    """A busy day: many windows, big files, an update preparing itself, little memory left, and everything still answers."""
    s = Screen(r)
    r.m.memory = 6144; r.m.screen = (1920, 1080)
    r.install(autologin=True, apps=["zen", "vlc", "libreoffice"], parts=["ai/local"]); r.boot(); R.signed_in(r); free_sudo(r); R.apps_ready(r, 1800)
    for _ in range(3): r.m.key("alt", "f4"); time.sleep(1)
    me(r, "for i in $(seq 1 3000); do echo \"$i,item $i,$((i*7%100))\"; done > Documents/big.csv; mkdir -p Downloads/a; for i in $(seq 1 400); do head -c 100000 /dev/urandom > Downloads/a/f$i.bin; done")
    me(r, "ollama pull qwen3:0.6b 2>&1 | tail -c 100", 600)
    me(r, "for c in local-ai ground-control cosmic-files cosmic-edit cosmic-term cosmic-settings; do (setsid $c >/dev/null 2>&1 &); sleep 2; done"); time.sleep(15); s.show("six-windows")
    me(r, "flatpak list --app --columns=application; (setsid flatpak run app.zen_browser.zen https://archlinux.org >/dev/null 2>&1 &); sleep 10; (setsid flatpak run org.libreoffice.LibreOffice --calc Documents/big.csv >/dev/null 2>&1 &); sleep 20"); s.show("eight-windows")
    sh(r, "free -m; cat /proc/pressure/memory /proc/pressure/io; ps -eo rss,pcpu,comm --sort=-rss | head -20")
    sh(r, "(setsid discovery update --latest --anyway >/run/up.txt 2>&1; echo CODE $? >>/run/up.txt) &")
    for n in range(4):
        r.m.key("meta_l", "2" if n % 2 == 0 else "1"); time.sleep(3); s.show(f"busy-workspace-{n}")
        r.m.key("meta_l"); time.sleep(2); r.m.type("files"); time.sleep(2); s.show(f"busy-launcher-{n}"); r.m.key("esc"); time.sleep(2)
        sh(r, "free -m | tail -2; cat /proc/loadavg; head -1 /proc/pressure/memory")
    for _ in range(90):
        if "CODE" in r.m.run("cat /run/up.txt")[1]: break
        time.sleep(10)
    sh(r, "tail -c 1500 /run/up.txt; journalctl -b --no-pager | grep -iE 'oom|killed process|out of memory' | tail"); s.show("after-update")
    r.m.key("meta_l", "esc"); time.sleep(4); s.show("locked"); r.m.type(R.PW + "\n"); time.sleep(5); s.show("unlocked")
    r.healthy("after a busy day")
    r.restart(password=R.PW); R.signed_in(r); s.show("next-morning"); r.healthy("the next morning")


PEOPLE = {"dictate": p_dictate, "busy": p_busy, "passwords": p_passwords, "repair-screen": p_repair_screen, "net-drops": p_net_drops, "sleep": p_sleep, "sound": p_sound, "screens": p_screens,
          "newcomer": p_newcomer, "small": p_small, "two-people": p_two_people, "away": p_away, "new-drive": p_new_drive,
          "german": keyboard("de", "", "German", "Zebra-yü9", ["shift+y", "e", "b", "r", "a", "slash", "z", "bracket_left", "9"], "de_DE.UTF-8"),
          "french": keyboard("fr", "", "French", "maison!24é", ["semicolon", "q", "i", "s", "o", "n", "slash", "shift+2", "shift+4", "2"], "fr_FR.UTF-8")}
R.SCENARIOS.clear(); R.SCENARIOS.update(PEOPLE)
_run = R.Run.__init__
def init(self, a, name):
    _run(self, a, name)
    if name in ("newcomer", "small", "two-people", "new-drive", "sleep", "sound", "screens", "tools"): self.m.memory = 6144
    if name == "small":
        self.m.memory = 4096; os.unlink(self.m.disk); subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", self.m.disk, "26G"], check=True)
R.Run.__init__ = init
if __name__ == "__main__":
    sys.exit(R.main())
