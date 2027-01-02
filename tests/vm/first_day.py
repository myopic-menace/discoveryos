"""A new person's first day: DiscoveryOS from a USB stick, by screen, mouse and
keyboard, with nothing typed in a terminal. Words are found on the screen with
tesseract. Every step leaves a picture (SEE-…) and its words in the log."""
import csv
import difflib
import io
import os
import re
import shutil
import subprocess
import time

from machine import Trouble

LIGHT = ("Continue", "Erase drive and install", "Resize and install")
NAME, PW = "Sam Rivera", "tree-hill9"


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
            back = phrase in LIGHT and self.find("Back")
            if back:
                # Words on the light button: the reader can't see them, a person can. It is on the same line as Back, at the other end.
                at = (int(self.size[0]) - 100, back[1]); break
            if time.time() > until:
                self.r.say(f"(can't see '{phrase}')")
                self.m.shot("cannot-see-" + re.sub(r"\W+", "-", phrase)[:30])
                if must: raise Trouble(f"'{phrase}' is not on the screen:\n" + self.text()[:1500])
                return False
            time.sleep(1)
        self.r.say(f"click '{phrase}' at {at}")
        self.press(at[0] + dx, at[1] + dy, times=times, button=button)
        return True

    def away(self):
        """The pointer out of the way: a button under it is drawn another way, and the reader can't see it."""
        self.move(int(self.size[0]) - 3, int(self.size[1]) // 2)
        time.sleep(0.5)

    def dark(self, wait=20):
        """Until the screen goes dark, as the last page of the installer says."""
        until = time.time() + wait
        while time.time() < until:
            p = self.m.shot("look")
            if p and float(subprocess.run(["convert", p, "-colorspace", "Gray", "-format", "%[fx:mean]", "info:"], capture_output=True, text=True).stdout or 1) < 0.004: return True
            time.sleep(0.3)
        return False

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



# ------------------------------------------------------------ helpers

def sh(r, cmd, wait=120):
    print("$ " + cmd[:200] + "\n" + r.m.run(cmd, wait)[1], flush=True)


def sam(r, cmd, wait=120):
    """As the person signed in."""
    import shlex
    line = "cd; export XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus; eval \"$(systemctl --user show-environment | grep -E '^(WAYLAND_DISPLAY|DISPLAY|XDG_[A-Z_]*)=' | sed 's/^/export /')\"; " + cmd
    return r.m.run("runuser -u $(id -nu 1000) -- env HOME=$(getent passwd 1000 | cut -d: -f6) bash -c " + shlex.quote(line), wait)


def stick(r, size="8G"):
    """What writing the ISO to an 8 GB stick does, byte for byte."""
    path = os.path.join(r.dir, "stick.img")
    subprocess.run(["cp", r.a.iso, path], check=True)
    subprocess.run(["truncate", "-s", size, path], check=True)
    r.m.stick = path


def new_installer(r):
    """This branch's installer in place of the released one."""
    from run import CURL, WEB
    r.m.ok(f"{CURL} -o /run/new {WEB}/discovery-installer && install -m755 /run/new /usr/bin/discovery-installer; pkill discovery-insta; sleep 1")


def from_stick(r, s, network=True):
    r.m.start(network=network)
    r.m.up(wait=180)
    r.say("the stick's system answers")
    if r.a.installer:
        s.see("Welcome to DiscoveryOS", 120)
        new_installer(r)
        launch(r, s, "install discoveryos")
    s.see("Welcome to DiscoveryOS", 120)
    time.sleep(4)
    s.show("welcome")
    sh(r, "cat /proc/cmdline; findmnt /run/archiso/bootmnt; findmnt /run/archiso/copytoram; lsblk -f; free -m")


def account(r, s):
    for n in range(3):
        for field, dy, words in ((None, 0, NAME), ("Password", 30, PW), ("Password again", 30, PW)):
            if field:
                s.click(field, dy=dy)
            elif not s.click("Your first and last name", must=False, wait=5):
                s.click("Your name", dy=28)
            r.m.key("ctrl", "a")
            r.m.type(words)
        time.sleep(1)
        # A busy computer can miss a click: what was typed then went nowhere.
        if s.find("Sam Rivera") and not s.find("The two passwords don't match yet"):
            break
    s.show("account-filled")


def begin(s):
    """The first page's big button. The reader often misses its words among the stars; it doesn't move."""
    if not s.click("About 10 minutes", must=False, wait=2):
        s.r.say("press the first page's big button")
        s.press(400, 233)
        s.away()


def install(r, s, picks=(), look=True):
    """Every page with what it suggests, as someone in a hurry does."""
    begin(s)
    time.sleep(2)
    for page in ("keyboard", "region", "drive"):
        s.show(page)
        s.click("Continue")
        time.sleep(2)
    s.show("after-drive")
    if not s.find("Set up your account"):
        s.click("Main drive")
        time.sleep(2)
        s.show("drive-picked")
        s.click("Continue")
        time.sleep(2)
    if look:
        s.click("Continue")
        time.sleep(1)
        s.show("account-nothing-typed")
    account(r, s)
    s.wheel(20)
    s.show("account-end")
    s.click("Continue")
    time.sleep(2)
    for n in range(2):
        s.show(f"choices-{n}")
        for p in picks:
            s.click("Music and video" if p == "VLC" else "Office and email", must=False, wait=3)
            time.sleep(2)
            s.click(p, must=False, wait=3)
        if look:
            s.wheel(30)
            s.show(f"choices-{n}-end")
        s.click("Continue")
        time.sleep(2)
    s.show("review")
    s.wheel(30)
    s.show("review-end")
    s.click("Erase drive and install")
    time.sleep(20)
    s.show("installing")
    t = time.time()
    while time.time() - t < 1500 and not s.find("Restart, and pull out") and not s.find("Try again"):
        time.sleep(6)
    s.show("installed")
    r.check(bool(s.find("Restart, and pull out")), f"installed by mouse in {int(time.time() - t)} s")
    sh(r, "tail -15 /var/log/discovery-install.log; efibootmgr")


def unlock(r, s, name="unlock"):
    """Typed before the unlock screen is drawn, a password goes nowhere."""
    s.see("Type your password", 60)
    time.sleep(1)
    s.show(name)
    r.m.type(PW + "\n")


def first_start(r, s, leave_stick=True):
    """Restart from the installer. Someone forgets to take the stick out."""
    # The reader can't see the light button two lines below.
    at = s.find("Restart, and pull out")
    r.check(bool(at), "it says to restart")
    s.press(333, at[1] + 85)
    if not leave_stick:
        r.expect(s.dark(), "the screen goes dark")
        r.m.qmp("device_del", id="stick")
    got = r.m.wait_for("@ASK", "@HELLO", wait=200)
    r.expect(bool(got) and got.startswith("@ASK"), f"after the restart it asks for the drive's password, stick {'still in' if leave_stick else 'out'}: {got}")
    unlock(r, s)
    r.check(bool(r.m.wait_for("@HELLO", wait=120)), "the password opens it")
    r.network = True
    r.settled()
    time.sleep(8)
    s.show("sign-in")


def sign_in(r, s):
    r.m.type(PW + "\n")
    for _ in range(40):
        if r.m.run("pgrep -u 1000 cosmic-panel")[0] == 0:
            break
        time.sleep(3)
    time.sleep(12)


def launch(r, s, words, wait=8):
    """Super, type, Enter."""
    r.m.key("meta_l")
    time.sleep(2.5)
    r.m.type(words)
    time.sleep(3)
    s.show("launcher-" + re.sub(r"\W", "-", words))
    r.m.key("ret")
    time.sleep(wait)
    s.show("opened-" + re.sub(r"\W", "-", words))


def close(r):
    r.m.key("alt", "f4")
    time.sleep(2)


def tour(r, s):
    s.show("first-desktop")
    at = s.find("Next")
    if not at:
        r.expect(False, "the tour opens by itself")
        return
    for n in range(8):
        s.press(*at)
        s.away()
        time.sleep(1)
        s.show(f"tour-{n + 1}")
        if not s.find("Back"):
            break
    time.sleep(2)
    s.show("after-tour")


def password_asked(r, s):
    """The desktop's own password window."""
    time.sleep(4)
    s.show("password-window")
    r.m.type(PW + "\n")
    time.sleep(4)


def office_look(r, s):
    """Which theme LibreOffice draws itself in."""
    print(sam(r, """gsettings get org.gnome.desktop.interface gtk-theme; gsettings get org.gnome.desktop.interface color-scheme
        flatpak list --runtime --columns=ref; ls -la ~/.config/gtk-3.0 ~/.config/gtk-3.0/cosmic
        gdbus call --session --dest org.freedesktop.portal.Desktop --object-path /org/freedesktop/portal/desktop --method org.freedesktop.portal.Settings.ReadAll "['org.gnome.desktop.interface','org.freedesktop.appearance']"
        flatpak run --command=sh org.libreoffice.LibreOffice -c 'ls /usr/share/themes /usr/share/runtime/share/themes /usr/share/runtime/share/themes/*; ls -la $XDG_CONFIG_HOME $XDG_CONFIG_HOME/gtk-3.0/; env | grep -i gtk'""")[1], flush=True)
    launch(r, s, "libreoffice writer", 30)
    sam(r, "flatpak kill org.libreoffice.LibreOffice")
    sh(r, "flatpak install --system --noninteractive flathub org.gtk.Gtk3theme.adw-gtk3 org.gtk.Gtk3theme.adw-gtk3-dark; flatpak list --runtime --columns=ref", 400)
    for name, env in (("theme", ""), ("theme-dark", "--env=GTK_THEME=adw-gtk3-dark")):
        sam(r, f"(setsid flatpak run {env} org.libreoffice.LibreOffice --writer --norestore > /tmp/lo.log 2>&1 &)")
        time.sleep(25)
        s.show("office-" + name)
        sam(r, "flatpak kill org.libreoffice.LibreOffice")
        time.sleep(3)


# ------------------------------------------------------------ situations

def s_newcomer(r):
    """Someone new: the stick, the installer by mouse, the tour, and a first day."""
    r.m.screen = (1280, 800)
    s = Screen(r)
    stick(r)
    from_stick(r, s)
    install(r, s, picks=("VLC", "LibreOffice"))
    first_start(r, s)
    r.m.type("nope-nope1\n")
    time.sleep(5)
    s.show("sign-in-wrong")
    r.m.key("ctrl", "a")
    sign_in(r, s)
    tour(r, s)
    sh(r, "discovery apps; systemctl --failed --no-legend; lsblk; free -m")
    close(r)
    s.show("plain-desktop")
    # Straight to the browser, before it has come down.
    launch(r, s, "browser")
    close(r)
    launch(r, s, "ground control")
    until = time.time() + 1500
    while time.time() < until and "LibreOffice" not in sam(r, "flatpak list --app --columns=name")[1]:
        time.sleep(20)
    s.show("home-apps-ready")
    sh(r, "discovery apps; flatpak list --app; tail -20 /var/log/discovery/discovery.log")
    close(r)
    time.sleep(3)
    s.show("desktop-apps-ready")
    launch(r, s, "zen", 25)
    r.m.key("ctrl", "l")
    r.m.type("example.com\n")
    time.sleep(8)
    s.show("a-web-page")
    close(r)
    # A letter, written and saved.
    launch(r, s, "text editor")
    r.m.type("Dear Ann, this is my first letter.")
    r.m.key("ctrl", "s")
    time.sleep(4)
    s.show("save-letter")
    r.m.type("letter.txt\n")
    time.sleep(3)
    s.show("letter-saved")
    close(r)
    print(sam(r, "find ~ -name 'letter*' -not -path '*/.*'; ls -la ~")[1])
    launch(r, s, "files")
    close(r)
    office_look(r, s)
    launch(r, s, "store", 25)
    close(r)
    launch(r, s, "wallpaper")
    close(r)
    launch(r, s, "printer")
    close(r)
    launch(r, s, "wi-fi")
    close(r)
    launch(r, s, "guide", 12)
    close(r)
    r.m.key("print")
    time.sleep(4)
    s.show("print-key")
    r.m.key("esc")
    r.m.key("meta_l", "esc")
    time.sleep(4)
    s.show("locked")
    r.m.type(PW + "\n")
    time.sleep(5)
    s.show("unlocked-again")
    for page in ("updates", "settings", "backup", "help", "apps", "tools"):
        sam(r, f"(setsid ground-control --page {page} > /tmp/gc.log 2>&1 &)")
        time.sleep(7)
        s.show("gc-" + page)
        close(r)
    r.healthy("after a first day")
    sh(r, "journalctl -b -p err --no-pager | tail -40; coredumpctl --no-pager | tail; discovery doctor")
    launch(r, s, "restart")
    s.click("Restart", must=False, wait=5)
    got = r.m.wait_for("@ASK", wait=150)
    r.expect(bool(got), "it restarts from the desktop")
    if not got:
        return
    unlock(r, s)
    r.m.wait_for("@HELLO", wait=120)
    r.settled()
    time.sleep(6)
    sign_in(r, s)
    s.show("second-start")


def s_newcomer_update(r):
    """Someone new installs a release (newcomer-update-5.NN), and takes the newest from Ground Control by mouse."""
    r.m.screen = (1280, 800)
    s = Screen(r)
    stick(r)
    from_stick(r, s)
    install(r, s, look=False)
    first_start(r, s, leave_stick=False)
    sign_in(r, s)
    tour(r, s)
    close(r)
    print(sam(r, "mkdir -p ~/Documents; echo 'Dear Ann' > ~/Documents/letter.txt")[1])
    was, old = r.build(), r.version()
    launch(r, s, "ground control")
    s.click("Updates", must=False)
    time.sleep(20)
    s.show("updates")
    if s.click("Upgrade now", must=False, wait=40):
        password_asked(r, s)
    else:
        # Nothing newer is out: this branch's build is put in beside the one that runs.
        r.fetch_upgrade()
        r.stage()
        close(r)
        launch(r, s, "ground control")
        s.show("home-with-update")
        s.click("Updates", must=False)
    t = time.time()
    n = 0
    while time.time() - t < 1500 and not s.find("Restart now"):
        n += 1
        if n % 4 == 1:
            s.show(f"upgrading-{n}")
        s.away()
        time.sleep(10)
    s.show("upgraded")
    r.say(f"the upgrade took {int(time.time() - t)} s")
    s.click("Restart now")
    got = r.m.wait_for("@ASK", wait=200)
    r.check(bool(got), "it restarts")
    unlock(r, s, "unlock-after-upgrade")
    r.m.wait_for("@HELLO", wait=150)
    r.settled()
    time.sleep(8)
    sign_in(r, s)
    s.show("desktop-after-upgrade")
    r.expect(r.build() != was, f"the new build runs: {was} then {r.build()}")
    r.expect("Dear Ann" in sam(r, "cat ~/Documents/letter.txt")[1], "the letter is still there")
    launch(r, s, "ground control")
    s.click("Updates", must=False)
    time.sleep(10)
    s.show("updates-after")
    s.click("Check for updates", must=False)
    password_asked(r, s)
    t = time.time()
    while time.time() - t < 1500:
        s.away()
        if s.find("Restart now") or s.find("You're up to date") or s.find("Try again"):
            break
        time.sleep(15)
    s.show("weekly-update")
    print("staged:", r.state().get("staged"), f"after {int(time.time() - t)} s", flush=True)
    r.healthy("after the upgrade")
    sh(r, "discovery; discovery doctor; journalctl -b -p err --no-pager | tail -30")


def s_newcomer_small(r):
    """The least the website asks for, on a 1366x768 laptop, installed with no internet and online later."""
    r.m.screen = (1366, 768)
    s = Screen(r)
    stick(r)
    from_stick(r, s, network=True)
    r.m.qmp("set_link", name="net0", up=False)
    time.sleep(10)
    install(r, s)
    first_start(r, s, leave_stick=False)
    sign_in(r, s)
    tour(r, s)
    close(r)
    s.show("offline-desktop")
    launch(r, s, "browser")
    close(r)
    launch(r, s, "ground control")
    s.click("Updates", must=False)
    time.sleep(8)
    s.show("offline-updates")
    close(r)
    sh(r, "free -m; df -h /; discovery apps")
    r.m.qmp("set_link", name="net0", up=True)
    until = time.time() + 1200
    while time.time() < until and "Zen" not in sam(r, "flatpak list --app --columns=name")[1]:
        time.sleep(15)
    r.expect("Zen" in sam(r, "flatpak list --app --columns=name")[1], f"the browser comes by itself once online ({int(time.time() - until + 1200)} s)")
    s.show("online-desktop")
    launch(r, s, "zen", 30)
    sh(r, "free -m; df -h /; ps -eo rss,comm --sort=-rss | head -12; discovery doctor")
    close(r)
    r.healthy("on a small laptop")


def s_newcomer_windows(r):
    """A computer that has Windows: what the installer suggests, and both start afterwards."""
    from run import WINDOWS
    r.m.screen = (1280, 800)
    s = Screen(r)
    stick(r)
    r.m.start()
    r.m.up(wait=180)
    print(r.m.ok(WINDOWS, wait=300))
    sh(r, "pkill discovery-install; sleep 1; udevadm settle; lsblk -f")
    if r.a.installer:
        new_installer(r)
    launch(r, s, "install discoveryos")
    s.show("welcome-again")
    begin(s)
    time.sleep(2)
    s.click("Continue")
    time.sleep(2)
    s.click("Continue")
    time.sleep(4)
    s.show("drive-with-windows")
    s.wheel(20)
    s.show("drive-with-windows-end")
    s.click("Continue")
    time.sleep(3)
    s.click("Main drive")
    time.sleep(3)
    s.show("windows-choices")
    s.click("Continue")
    time.sleep(2)
    s.show("windows-nothing-chosen")
    s.click("Install next to")
    time.sleep(3)
    s.show("windows-next-to")
    s.wheel(20)
    s.show("windows-next-to-end")
    s.click("Continue")
    time.sleep(2)
    account(r, s)
    for n in range(3):
        s.click("Continue")
        time.sleep(2)
    s.show("review-windows")
    s.wheel(30)
    s.show("review-windows-end")
    s.click("Resize and install")
    t = time.time()
    while time.time() - t < 1500 and not s.find("Restart, and pull out") and not s.find("Try again"):
        time.sleep(6)
    s.show("installed-windows")
    first_start(r, s, leave_stick=False)
    sign_in(r, s)
    tour(r, s)
    close(r)
    launch(r, s, "windows")
    sh(r, "efibootmgr; discovery doctor; lsblk -f")


def s_stick_trouble(r):
    """Sticks and computers that don't start it: Secure Boot on, old BIOS, and files copied onto a FAT32 stick."""
    r.m.screen = (1280, 800)
    s = Screen(r)
    stick(r)
    plain, keep = r.m.firmware, r.m.vars
    # Firmware with Microsoft's keys in it, as a new computer comes.
    r.m.firmware, r.m.secure = "/usr/share/OVMF/OVMF_CODE_4M.ms.fd", True
    shutil.copy("/usr/share/OVMF/OVMF_VARS_4M.ms.fd", r.m.vars)
    r.m.start()
    for n in range(4):
        time.sleep(8)
        s.show(f"secure-boot-on-{n}")
    r.m.pull_plug()
    # The files copied onto a stick, as Rufus does by default ("ISO mode").
    r.m.firmware, r.m.secure = plain, False
    shutil.copy("/usr/share/OVMF/OVMF_VARS_4M.fd", keep)
    label = subprocess.run(["blkid", "-o", "value", "-s", "LABEL", r.a.iso], capture_output=True, text=True).stdout.strip()
    path, loop = os.path.join(r.dir, "copied.img"), "sudo losetup --show -fP "
    subprocess.run(["truncate", "-s", "8G", path], check=True)
    subprocess.run(["sfdisk", "-q", path], input="label: dos\n,,c,*\n", text=True, check=True)
    print(subprocess.run(f"set -e; L=$({loop}{path}); I=$({loop}-r {r.a.iso}); sudo mkfs.vfat -F32 -n '{label[:11]}' ${{L}}p1; mkdir -p /tmp/a /tmp/b; sudo mount ${{L}}p1 /tmp/a; sudo mount -o ro -t iso9660 $I /tmp/b; find /tmp/b -maxdepth 3; "
                         "sudo cp -r /tmp/b/. /tmp/a/ || true; sudo umount /tmp/a /tmp/b; sudo losetup -d $L $I", shell=True, capture_output=True, text=True))
    r.m.stick = path
    r.m.start()
    got = r.m.wait_for("@HELLO", wait=100)
    s.show("copied-files")
    r.expect(bool(got), "a stick with the files copied onto it starts")
    r.m.pull_plug()
    # A computer set to start the old way.
    stick(r)
    p = subprocess.Popen(["qemu-system-x86_64", "-machine", "q35", "-accel", "kvm", "-m", "4096", "-device", "qemu-xhci,id=xhci", "-drive", f"if=none,id=k,format=raw,file={r.m.stick}",
                          "-device", "usb-storage,drive=k,bus=xhci.0,bootindex=1", "-display", "none", "-vga", "std", "-qmp", f"unix:{r.dir}/bios,server=on,wait=off"])
    time.sleep(25)
    import json
    import socket
    q = socket.socket(socket.AF_UNIX)
    q.connect(f"{r.dir}/bios")
    f = q.makefile("rw")
    f.readline()
    for cmd, args in (("qmp_capabilities", {}), ("screendump", {"filename": f"{r.dir}/90-SEE-old-bios.png", "format": "png"})):
        f.write(json.dumps({"execute": cmd, "arguments": args}) + "\n")
        f.flush()
        print(f.readline())
    time.sleep(2)
    p.kill()


SCENARIOS = {"newcomer": s_newcomer, "newcomer-update": s_newcomer_update, "newcomer-small": s_newcomer_small, "newcomer-windows": s_newcomer_windows, "stick-trouble": s_stick_trouble}
