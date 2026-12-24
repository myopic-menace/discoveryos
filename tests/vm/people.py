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
            subprocess.run(["convert", path, "-colorspace", "Gray", *(["-negate"] if neg else []), "-resize", "200%", "-normalize", big], check=True)
            t = subprocess.run(["tesseract", big, "-", "--psm", "11", "tsv"], capture_output=True, text=True).stdout
            for w in csv.DictReader(io.StringIO(t), delimiter="\t", quoting=csv.QUOTE_NONE):
                if (w.get("text") or "").strip() and float(w["conf"]) > 20:
                    out.append((int(w["left"]) // 2, int(w["top"]) // 2, int(w["width"]) // 2, int(w["height"]) // 2, w["text"].strip(), neg))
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
    s.click("Install DiscoveryOS"); time.sleep(2); s.show("keyboard")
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
    """A second person gets an account and uses the computer beside the first."""
    s = Screen(r)
    r.install(parts=["ai/local", "ai/dictation"]); r.boot(); signin(r); r.make_files(); s.show("first")
    # Added the way COSMIC Settings does (accounts-daemon), so what a new account gets is the system's doing.
    sh(r, "busctl call org.freedesktop.Accounts /org/freedesktop/Accounts org.freedesktop.Accounts CreateUser ssi megan 'Megan' 0; echo megan:blue-lamp7 | chpasswd; id megan; ls -la /home/megan")
    R.apps_ready(r)
    r.m.key("meta_l", "esc"); time.sleep(2); s.show("locked")
    me(r, "loginctl; busctl call org.freedesktop.DisplayManager /org/freedesktop/DisplayManager/Seat0 org.freedesktop.DisplayManager.Seat SwitchToGreeter"); time.sleep(6); s.show("switch-user")
    s.click("Megan", must=False); time.sleep(2); s.show("picked-megan"); r.m.type("blue-lamp7\n"); time.sleep(40); s.show("megan-desktop")
    sh(r, "loginctl; pgrep -u megan -a | head -60")
    as_megan = lambda c: sh(r, "runuser -u megan -- env HOME=/home/megan XDG_RUNTIME_DIR=/run/user/$(id -u megan) DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u megan)/bus bash -c " + shlex.quote("cd; " + c), 200)
    as_megan("ls -la; ls -la .config .local/share; ls /home/test; cat /home/test/Documents/letter.txt; systemctl --user --failed --no-pager; discovery; discovery doctor; discovery ai status; discovery dictate status; discovery backup; discovery apps; discovery mic; discovery keyring; discovery permissions | head -20")
    as_megan("journalctl --user -b -p warning --no-pager | tail -40; systemctl --user list-units 'discovery*' --all --no-pager")
    r.m.key("alt", "f4"); time.sleep(1); r.m.key("meta_l"); time.sleep(2); r.m.type("local ai"); time.sleep(3); s.show("megan-launcher"); r.m.type("\n"); time.sleep(12); s.show("megan-local-ai")
    r.m.key("alt", "f4"); time.sleep(1); r.m.key("meta_l"); time.sleep(2); r.m.type("ground control"); time.sleep(3); r.m.type("\n"); time.sleep(10); s.show("megan-ground-control")
    sh(r, "systemctl start discovery-home-snapshot.service; ls /run/discovery/top/@home-history; discovery >/dev/null; ls /run/discovery/top/@home-history")
    as_megan("echo hi > note.txt; discovery history note.txt; discovery history /home/test/Documents/letter.txt")
    r.healthy("with two people")
    r.restart(); time.sleep(5); s.show("sign-in-two-people")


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
    r.install(autologin=True); r.boot(); R.signed_in(r); r.make_files()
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
    time.sleep(20); s.show("new-computer")
    as_t = lambda c, w=300: sh(r, "runuser -u tess -- env HOME=/home/tess XDG_RUNTIME_DIR=/run/user/1000 WAYLAND_DISPLAY=wayland-1 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus bash -c " + shlex.quote("cd; " + c), w)
    as_t("discovery backup; discovery backup choose Backups; discovery backup; discovery backup restore; discovery help | grep -i -A2 backup")
    as_t("(setsid ground-control --page backup >/tmp/gc.log 2>&1 &)"); time.sleep(10); s.show("backup-page-on-new"); r.m.key("alt", "f4")
    as_t("udisksctl mount -b /dev/disk/by-label/Backups; find /run/media -maxdepth 7 -ls | head -60; cp -r /run/media/tess/Backups/*/*/ /tmp/back; ls -laR /tmp/back | head -40")
    as_t("discovery backup now; discovery backup; find /run/media -maxdepth 4 | head -40")
    r.healthy("on the new drive")


PEOPLE = {"newcomer": p_newcomer, "small": p_small, "two-people": p_two_people, "away": p_away, "new-drive": p_new_drive,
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
