"""An ordinary week at the computer, for tests/vm/run.py: the things people do
that no window of DiscoveryOS is about. Two screens, sleep, USB sticks of every
kind, a phone on a cable, a printer on the network, programs from websites.
The person types on a Colemak keyboard throughout.
"""
import base64
import os
import shlex
import time

from machine import COLEMAK, Trouble
from run import CURL, PW, WEB, desk, signed_in, window


def at_home(r, packages=()):
    """Installed with Colemak, this branch's build, signed in by typing the password."""
    r.m.keys = COLEMAK
    r.install(kb_layout="us", kb_variant="colemak", kb_name="English (Colemak)")
    r.boot()
    r.fetch_upgrade()
    if packages:
        # A whole upgrade brings Arch's lists; this shorter one (files only) takes along what is here.
        r.m.ok("pacman -Sy", wait=200)
    new = r.stage()
    if packages:
        got, said = r.m.run(f"/var/tmp/up/discovery stage-packages {' '.join(packages)} 2>&1", wait=500)
        r.expect(got == 0, f"packages are added: {said.strip()[-300:]}")
    r.restart()
    r.check(r.version() == new, f"this build runs ({r.build()})")
    sign_in(r)
    # The tour of the first sign-in opens a little later; it comes back until it is done.
    until(r, "pgrep -u test -x ground-control", 40)
    desk(r, "pkill -u test -x ground-control; rm -f ~/.config/autostart/org.discoveryos.Welcome.desktop; sleep 1")


def sign_in(r):
    time.sleep(8)
    r.m.shot("sign-in")
    r.m.type(PW + "\n")
    signed_in(r)


def say(r, title, cmd, person=True, wait=120):
    """Run it and put everything it says in the log."""
    got, said = desk(r, cmd, wait) if person else r.m.run(cmd, wait=wait)
    print(f"--- {title} [{got}]\n{said.rstrip()}", flush=True)
    return got, said


def until(r, cmd, seconds, person=True):
    """Wait for a command to succeed."""
    end = time.time() + seconds * r.m.slow
    while time.time() < end:
        if (desk(r, cmd) if person else r.m.run(cmd))[0] == 0:
            return True
        time.sleep(2)
    return False


def fell(r, when):
    """Did the desktop fall over and start again? Says which part, and why."""
    started = desk(r, "pgrep -u test -x cosmic-comp; pgrep -u test -x cosmic-panel")[1].split()
    before, r.desktop = getattr(r, "desktop", started), started
    r.expect(before == started, f"the desktop keeps running {when}")
    if before != started:
        say(r, "why", "journalctl -b --no-pager -o short-monotonic | grep -B140 -m1 'cosmic-comp . \\(failed\\|terminated\\)' | cut -c1-260 | grep -v 'flush the wayland\\|kernel: audit'", person=False)


def logs(r):
    say(r, "crashes", "journalctl --no-pager -o cat | grep 'dumped core' | sort | uniq -c", person=False)
    say(r, "warnings", "journalctl -b -p warning --no-pager -o short-monotonic | cut -c1-240 | grep -v 'Stack trace\\|^ *#' | sort -k3 -u | tail -80", person=False)
    say(r, "the person's warnings", "journalctl --user -b -p warning --no-pager -o short-monotonic | cut -c1-240 | sort -k3 -u | tail -60")


# ------------------------------------------------------------------ the desk

def s_desk(r):
    """Colemak everywhere, shortcuts, a second screen that comes and goes, sleep and unlock."""
    r.m.screens = 2
    r.m.light_sleep = True
    at_home(r)
    r.m.shot("desktop")
    say(r, "keyboard", "cat /etc/vconsole.conf; localectl; cat ~/.config/cosmic/com.system76.CosmicComp/v1/xkb_config; DISPLAY=:0 xkbcomp :0 - 2>/dev/null | grep -E 'AD03|AC02|xkb_symbols' | head")
    # What an X11 app gets for the key right of W: F in Colemak.
    got, said = say(r, "older apps' keyboard", "python3 -c 'import ctypes; x = ctypes.CDLL(\"libX11.so.6\"); x.XOpenDisplay.restype = ctypes.c_void_p; d = x.XOpenDisplay(None) or exit(\"no display\"); x.XkbKeycodeToKeysym.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int]; print(\"key\", chr(x.XkbKeycodeToKeysym(d, 26, 0, 0)))'")
    r.expect("key f" in said, "X11 apps type Colemak too")
    # Super + T, as the letter is written on a Colemak keyboard.
    r.m.with_super("t")
    time.sleep(7)
    r.m.type("echo the quick brown fox jumps over a lazy dog > typed.txt\n")
    time.sleep(2)
    r.m.shot("terminal")
    r.expect(desk(r, "cat ~/typed.txt")[1].strip() == "the quick brown fox jumps over a lazy dog", "Super+T opens a terminal and it types Colemak")
    r.m.with_super("q")
    time.sleep(3)
    r.expect(desk(r, "pgrep -u test -x cosmic-term")[0] != 0, "Super+Q closes it")
    desk(r, "pkill -u test -x cosmic-term")
    for keys, name in ((("slash",), "launcher"), (("a",), "app-list"), (("w",), "workspaces"), (("f",), "files"), (("e",), "super-e")):
        r.m.with_super(*keys) if len(keys[0]) == 1 else r.m.key("meta_l", *keys)
        time.sleep(4)
        r.m.shot(f"super-{name}")
        r.m.key("esc")
        time.sleep(1)
    desk(r, "pkill -u test -x cosmic-files; pkill -u test -x zen-bin; sleep 1")
    # The launcher finds an app by what is typed.
    r.m.key("meta_l", "slash")
    time.sleep(3)
    r.m.type("calculator")
    time.sleep(3)
    r.m.shot("launcher-calculator")
    r.m.key("ret")
    time.sleep(8)
    r.expect(desk(r, "flatpak ps --columns=application | grep -qi calculator || pgrep -u test -fi calculator")[0] == 0, "the launcher opens what was typed")
    desk(r, "pkill -u test -f -i calculator; sleep 1")
    r.m.key("meta_l", "slash")
    time.sleep(3)
    r.m.type("lstopo")
    time.sleep(3)
    r.m.shot("launcher-no-lstopo")
    r.m.key("esc")
    time.sleep(1)
    r.m.key("esc")

    two_screens(r)
    lock_and_sleep(r)
    logs(r)
    r.healthy("after a day at the desk")


def two_screens(r):
    """A second screen that comes and goes, a window over on it."""
    say(r, "screens", "cosmic-randr list; ls /sys/class/drm; cat /sys/class/drm/card*-Virtual-*/status")
    desk(r, "(setsid cosmic-edit ~/typed.txt >/dev/null 2>&1 &); sleep 6")
    r.m.second_screen(2, True)
    time.sleep(4)
    got, said = say(r, "two screens", "cosmic-randr list | grep -vE ' Hz'")
    fell(r, "with the second screen")
    r.expect(said.count("Virtual-") >= 2, "the second screen is there")
    r.m.shot("two-first")
    r.m.shot("two-second", 1)
    # The window goes over to it, and back when it is taken away.
    r.m.key("meta_l", "shift", "right")
    time.sleep(2)
    r.m.key("meta_l", "shift", "alt", "right")
    time.sleep(3)
    r.m.shot("moved-first")
    r.m.shot("moved-second", 1)
    window(r, "cosmic-settings displays", "settings-displays")
    fell(r, "after Settings, Displays")
    panel = "ps -u test -o comm= | grep -E '^cosmic-(panel|app-list|comp|bg|osd|notifications|workspaces|launcher)' | sort | uniq -c"
    say(r, "parts", panel)
    for n in range(4):
        r.m.second_screen(2, False)
        r.m.second_screen(2, True)
        fell(r, f"out and in, time {n + 1}")
    r.m.second_screen(2, False)
    time.sleep(5)
    r.m.shot("one-again")
    say(r, "one screen", "cosmic-randr list | head -20")
    after = say(r, "parts", panel)[1]
    r.expect("cosmic-panel" in after and "cosmic-comp" in after and desk(r, "pgrep -u test -x cosmic-edit")[0] == 0, "the desktop and the open window are still there")
    r.m.type("typed after the second screen went away ")
    time.sleep(1)
    r.m.shot("typed-after")


def print_key(r, name):
    """The Print key, then Enter: a picture of the screen is saved."""
    desk(r, "find ~ -name '*creenshot*.png' -delete")
    r.m.key("print")
    time.sleep(5)
    r.m.shot(f"print-{name}")
    r.m.key("ret")
    time.sleep(5)
    got, said = say(r, f"screenshot, {name}", "find ~ -name '*creenshot*.png' | xargs -r -d '\\n' file")
    fell(r, f"after a screenshot with {name}")
    r.expect(".png" in said, f"a screenshot with {name} is saved")


def s_screenshots(r):
    """Not in the usual round: cosmic-comp 1.12 stops here ("Custom Shaders not initialized", blur_effect.rs). To try with a newer one."""
    r.m.screens = 2
    at_home(r)
    print_key(r, "nothing open")
    desk(r, "(setsid cosmic-edit >/dev/null 2>&1 &); sleep 6")
    print_key(r, "a window")
    desk(r, "(setsid cosmic-settings displays >/dev/null 2>&1 &); sleep 8")
    print_key(r, "Settings")
    desk(r, "pkill -u test -x cosmic-edit; pkill -u test -x cosmic-settings; sleep 1")
    r.m.second_screen(2, True)
    print_key(r, "two screens")
    desk(r, "(setsid cosmic-edit >/dev/null 2>&1 &); sleep 6")
    print_key(r, "two screens and a window")
    say(r, "what it said", "journalctl -b --no-pager -o cat | grep -a 'panicked at' | cut -c1-300", person=False)
    logs(r)


def lock_and_sleep(r):
    """Locked with two screens, unlocked with one; then asleep."""
    r.m.second_screen(2, True)
    r.m.key("meta_l", "esc")
    time.sleep(5)
    r.m.shot("locked-first")
    r.m.shot("locked-second", 1)
    r.m.second_screen(2, False)
    r.m.shot("locked-one")
    r.m.type(PW + "\n")
    time.sleep(6)
    r.m.shot("unlocked")

    # ---- sleep
    say(r, "how it sleeps", "cat /sys/power/state /sys/power/mem_sleep; cat ~/.config/cosmic/com.system76.CosmicIdle/v1/* 2>/dev/null; systemctl status cosmic-idle 2>&1 | head -3; cat /etc/systemd/logind.conf.d/* 2>/dev/null; cat /sys/class/rtc/rtc0/device/power/wakeup")
    for n in (1, 2):
        r.m.tell("rtcwake -m no -s 25 > /dev/null; systemctl suspend")
        time.sleep(15)
        r.m.shot(f"asleep-{n}")
        time.sleep(18)
        try:
            r.m.key("shift")
            r.m.ok("true", wait=60)
        except Trouble:
            r.m.qmp("system_wakeup")
            r.m.ok("true", wait=60)
        say(r, f"sleep {n}", "journalctl -b -k --no-pager -o short-monotonic | grep -iE 'suspend|PM:|resume|Freezing|virtio' | tail -20; journalctl -b --no-pager -u systemd-suspend -u systemd-logind | tail -8; ls /run/systemd/inhibit | head", person=False)
        time.sleep(4)
        r.m.shot(f"woken-{n}")
        r.m.type(PW + "\n")
        time.sleep(7)
        r.m.shot(f"woken-unlocked-{n}")
        r.m.type(f"awake {n} ")
        time.sleep(2)
        r.m.shot(f"woken-typed-{n}")
        r.expect(until(r, "nmcli -t g | grep -q '^connected'", 30, person=False), "the network is back after sleep")
        r.expect(desk(r, "pgrep -u test -x cosmic-edit && pgrep -u test -x cosmic-panel")[0] == 0, "what was open is still open")


# ------------------------------------------------------------------ sticks and a phone

KINDS = {
    "fat": "parted -s DEV mklabel msdos mkpart primary fat32 1MiB 100% && udevadm settle && mkfs.vfat -F32 -n CAMERA DEV1",
    "exfat": "parted -s DEV mklabel msdos mkpart primary ntfs 1MiB 100% && udevadm settle && mkfs.exfat -L Holiday DEV1",
    "ntfs": "parted -s DEV mklabel gpt mkpart data ntfs 1MiB 100% && udevadm settle && mkfs.ntfs -Q -L 'My Passport' DEV1",
    "ext4": "parted -s DEV mklabel gpt mkpart data ext4 1MiB 100% && udevadm settle && mkfs.ext4 -q -E root_owner=1000:1000 -L linux DEV1",
    "btrfs": "parted -s DEV mklabel gpt mkpart data btrfs 1MiB 100% && udevadm settle && mkfs.btrfs -q -L backups DEV1 && mount DEV1 /mnt && chown 1000:1000 /mnt && umount /mnt",
    "locked": "parted -s DEV mklabel gpt mkpart data 1MiB 100% && udevadm settle && printf stickpw | cryptsetup luksFormat -q --pbkdf pbkdf2 --iter-time 200 DEV1 - && printf stickpw | cryptsetup open DEV1 x - && mkfs.ext4 -q -E root_owner=1000:1000 -L secret /dev/mapper/x && udevadm settle && cryptsetup close x",
    "whole": "wipefs -aq DEV && mkfs.vfat -F32 -I -n NOPARTS DEV",
}


def a_trip(r):
    """Something to put on a drive."""
    desk(r, "mkdir -p ~/Pictures/trip; head -c 60000000 /dev/urandom > ~/Pictures/trip/film.mp4; for n in 1 2 3; do head -c 300000 /dev/urandom > ~/Pictures/trip/$n.jpg; done; echo hi > ~/'Pictures/trip/Caf\u00e9 \u2013 day 1.txt'; echo hi > ~/Pictures/trip/Caf\u00e9.txt")


def drive(r, name):
    """Opened, filled, ejected, torn out while in use, and opened again."""
    make = KINDS[name]
    print(f"\n===== {name}", flush=True)
    r.m.make_stick(name, 2)
    dev = r.m.plug(name)
    r.m.ok(make.replace("DEV", dev), wait=120)
    r.m.run("udevadm settle; sync")
    r.m.pull(name)
    dev = r.m.plug(name)
    part = dev if name == "whole" else dev + "1"
    time.sleep(5)
    say(r, "seen", f"lsblk -o NAME,SIZE,FSTYPE,LABEL,MOUNTPOINTS {dev}; gio mount -l | grep -A3 -i 'volume\\|drive' | head -30")
    if name == "fat":
        r.m.shot(f"{name}-plugged")
        desk(r, "(setsid cosmic-files > /tmp/files.log 2>&1 &); sleep 7")
        r.m.shot("files-sidebar")
        desk(r, "pkill -u test -x cosmic-files")
    open_ = f"printf 'stickpw\\n' | timeout 60 gio mount -d {part} 2>&1" if name == "locked" else f"timeout 60 gio mount -d {part} 2>&1"
    got, said = say(r, "opened, as Files does", open_)
    where = "findmnt -rno TARGET,FSTYPE,OPTIONS | grep '/run/media/test' | tail -1"
    got, said = say(r, "where", where)
    if not said.strip():
        r.expect(False, f"{name}: a stick opens without a password")
        say(r, "why", "journalctl -b --no-pager | grep -iE 'udisks|mount|sd[a-z]' | tail -15", person=False)
        r.m.pull(name)
        return
    r.expect(True, f"{name}: a stick opens without a password")
    at = said.split()[0].replace("\\x20", " ")
    q = shlex.quote(at)
    got, said = say(r, "copied onto it", f"time cp -r ~/Pictures/trip {q}/ 2>&1; ls -la {q}/trip | head", 200)
    r.expect(desk(r, f"cmp ~/Pictures/trip/film.mp4 {q}/trip/film.mp4 && cmp ~/Pictures/trip/Caf\u00e9.txt {q}/trip/Caf\u00e9.txt")[0] == 0, f"{name}: files can be put on it")
    got, said = say(r, "trash on it", f"gio trash {q}/trip/1.jpg 2>&1; gio trash --list; ls -A {q}")
    r.expect(got == 0 and desk(r, f"test -e {q}/trip/1.jpg")[0] != 0, f"{name}: the trash works on it")
    say(r, "trash emptied", "gio trash --empty 2>&1")
    got, said = say(r, "ejected", f"time timeout 90 gio mount -e {q} 2>&1")
    r.expect(got == 0 and desk(r, f"mountpoint -q {q}")[0] != 0, f"{name}: it can be ejected")
    r.m.pull(name)
    # In again, in use, and torn out.
    dev = r.m.plug(name)
    part = dev if name == "whole" else dev + "1"
    time.sleep(4)
    desk(r, open_)
    desk(r, f"head -c 20000000 /dev/urandom > {q}/new.bin; sync; echo more > {q}/more.txt")
    r.m.pull(name)
    time.sleep(4)
    say(r, "torn out", f"findmnt -rn | grep media; lsblk -o NAME,FSTYPE,LABEL,MOUNTPOINTS; fuser -vm {q} 2>&1 | head; journalctl -b --no-pager -u udisks2 | tail -4")
    if name != "btrfs":  # The kernel keeps a btrfs drive that is torn out while in use on the list; it still opens again.
        r.expect(desk(r, f"mountpoint -q {q}")[0] != 0, f"{name}: torn out, it is gone from the folders")
    dev = r.m.plug(name)
    part = dev if name == "whole" else dev + "1"
    open_ = f"printf 'stickpw\\n' | timeout 60 gio mount -d {part} 2>&1" if name == "locked" else f"timeout 60 gio mount -d {part} 2>&1"
    time.sleep(5)
    say(r, "opened after that", f"udevadm info {part} | grep -E 'UDISKS_|ID_FS_TYPE'; " + open_)
    got, said = say(r, "where", where)
    opens = bool(said.strip())
    r.expect(opens, f"{name}: it opens again after it was torn out")
    if opens:
        at = said.split()[0].replace("\\x20", " ")
        q = shlex.quote(at)
        say(r, "what is left", f"ls -la {q}; df -h {q}; touch {q}/w && echo writable")
        r.expect(desk(r, f"cmp ~/Pictures/trip/film.mp4 {q}/trip/film.mp4 && touch {q}/w")[0] == 0, f"{name}: and can be read and written")
        desk(r, f"timeout 90 gio mount -e {q}")
    else:
        r.m.shot(f"{name}-not-opened")
        say(r, "why", "journalctl -b --no-pager | grep -iE 'udisks|mount|ntfs|exfat|sd[a-z]' | tail -15", person=False)
    r.m.pull(name)


def s_drives(r):
    """USB sticks and drives of every kind: opened, filled, taken out properly and not, and put in again; a phone on a cable."""
    at_home(r, packages=("gvfs-gphoto2", "gvfs-afc"))  # an upgrade brings these (upgrade-packages.txt)
    a_trip(r)
    for name in KINDS:
        drive(r, name)
    # A full stick says so.
    say(r, "notices", "journalctl --user -b --no-pager | grep -iE 'discovery|gvfs|udisks' | tail -20")
    # Everything that is installed for drives.
    say(r, "tools", "pacman -Q udisks2 gvfs gvfs-mtp gvfs-gphoto2 gvfs-afc libmtp ntfs-3g ntfsprogs exfatprogs 2>&1; cat /etc/udisks2/* 2>/dev/null; modinfo ntfs3 ntfs exfat 2>&1 | grep -E '^(filename|alias)'; uname -r", person=False)

    # Cameras and iPhones can't be plugged in here; what looks for them runs.
    got, said = say(r, "looking for cameras and iPhones", "gio mount -l > /dev/null; sleep 2; busctl --user list | grep -oE 'org.gtk.vfs.(GPhoto2|Afc|MTP)VolumeMonitor' | sort -u; ls /usr/lib/udev/rules.d/*usbmuxd*")
    r.expect(all(w in said for w in ("GPhoto2", "Afc", "MTP", "usbmuxd")), "cameras, iPhones and other phones are looked for")

    # ---- a phone on a cable
    import os
    phone = os.path.join(r.dir, "phone")
    os.makedirs(phone + "/DCIM/Camera", exist_ok=True)
    os.makedirs(phone + "/Download", exist_ok=True)
    for n in range(3):
        with open(f"{phone}/DCIM/Camera/PXL_2027010{n}.jpg", "wb") as f:
            f.write(os.urandom(400000))
    try:
        r.m.qmp("device_add", driver="usb-mtp", id="phone", rootdir=phone, desc="Pixel 9", readonly=False, bus="xhci.0")
        time.sleep(8)
        say(r, "phone", "lsusb 2>/dev/null; gio mount -li | grep -i -B2 -A12 mtp | head -60")
        r.m.shot("phone")
        say(r, "phone opened", "u=$(gio mount -li | sed -n 's/.*activation_root=//p' | grep mtp | head -1); echo \"$u\"; timeout 60 gio mount \"$u\" 2>&1; gio list \"$u\"; gio tree \"$u\" 2>&1 | head -20; ls -R /run/user/1000/gvfs | head -20")
        desk(r, "(setsid cosmic-files > /tmp/files.log 2>&1 &); sleep 8")
        r.m.shot("files-phone")
        desk(r, "pkill -u test -x cosmic-files")
        got, said = say(r, "photos copied", "mkdir -p ~/Pictures/phone; u=$(gio mount -li | sed -n 's/.*activation_root=//p' | grep mtp | head -1); d=$(find /run/user/1000/gvfs -type d -name Camera | head -1); time cp \"$d\"/*.jpg ~/Pictures/phone/ 2>&1; ls -la ~/Pictures/phone", wait=200)
        r.expect(said.count("PXL_") >= 3, "photos come off a phone on a cable")
    except Trouble as e:
        print("phone:", e)
        r.expect(False, "a phone on a cable")
    logs(r)
    r.healthy("after all the sticks")


# ------------------------------------------------------------------ printing

PRINTER = r"""set -e
ip netns add prn
ip link add v0 type veth peer name v1 netns prn
ip addr add 192.168.77.1/24 dev v0; ip link set v0 up
ip -n prn addr add 192.168.77.2/24 dev v1; ip -n prn link set v1 up; ip -n prn link set lo up
mkdir -p /var/tmp/prn/out /var/tmp/prn/run
cat > /var/tmp/prn/go.sh <<'END'
for d in /run/avahi-daemon /run/dbus; do mkdir -p $d; mount -t tmpfs tmpfs $d; done
echo officejet > /proc/sys/kernel/hostname
dbus-daemon --session --address=unix:path=/run/dbus/system_bus_socket --nofork --nopidfile &
sleep 1
printf '[server]\nhost-name=officejet\nuse-ipv6=no\n[publish]\npublish-workstation=no\n' > /var/tmp/prn/avahi.conf
# Not held by the rules for this computer's own copy.
aa-exec -p unconfined -- avahi-daemon -f /var/tmp/prn/avahi.conf --no-drop-root --no-chroot --no-rlimits &
sleep 2
exec ippeveprinter -v -p 8631 -d /var/tmp/prn/out -k -f application/pdf,image/urf,image/pwg-raster,image/jpeg -M HP -m "OfficeJet 250" -s 60,60 -2 "Office Jet"
END
systemd-run --collect -q -u prn -p NetworkNamespacePath=/run/netns/prn -p PrivateMounts=yes -p StandardOutput=append:/var/tmp/prn/log -p StandardError=append:/var/tmp/prn/log unshare --uts bash /var/tmp/prn/go.sh
sleep 6
"""


def s_print(r):
    """A printer on the home network shows up by itself and prints; an older one is added; a scanner; the print window."""
    at_home(r)
    network_printer(r)
    older_printers(r)
    logs(r)
    r.healthy("after printing")


def network_printer(r):
    """One on the home network shows up by itself, and prints."""
    say(r, "a printer appears", PRINTER, person=False)
    say(r, "it runs", "systemctl status prn --no-pager | tail -15; cat /var/tmp/prn/log; firewall-cmd --get-active-zones; firewall-cmd --list-all", person=False)
    time.sleep(5)
    say(r, "found on the network", "timeout 15 avahi-browse -rpt _ipp._tcp; timeout 15 avahi-browse -at | head -20; getent hosts officejet.local")
    ok = until(r, "lpstat -e | grep -qi office", 30)
    say(r, "printers", "lpstat -e; lpstat -t 2>&1; lpoptions -l -p \"$(lpstat -e | head -1)\" 2>&1 | head -20")
    r.expect(ok, "a printer on the network is in every print window by itself")
    say(r, "a page", "cat > ~/page.ps <<< '%!PS\n/Helvetica findfont 40 scalefont setfont 100 500 moveto (Hello) show showpage'; printf 'Dear Ann,\\nthis is a page.\\n' > ~/letter.txt; lp -d \"$(lpstat -e | head -1)\" ~/letter.txt 2>&1; sleep 15; lpstat -o; lpstat -p", wait=90)
    got, said = say(r, "came out", "ls -la /var/tmp/prn/out; file /var/tmp/prn/out/*; journalctl -u cups --no-pager | tail -15", person=False)
    r.expect("letter" in said, "a page comes out")
    # The way people do it: a picture and a PDF from the apps DiscoveryOS opens them with.
    desk(r, "(setsid system-config-printer > /tmp/scp.log 2>&1 &); sleep 8")
    r.m.shot("print-settings")
    desk(r, "pkill -u test -f system-config-printer")
    window(r, "cosmic-settings", "settings")
    # Zen prints a web page: Ctrl + P.
    desk(r, "(setsid xdg-open ~/letter.txt >/dev/null 2>&1 &); sleep 6")
    r.m.key("ctrl", *r.m.keys_for("p"))
    time.sleep(5)
    r.m.shot("text-editor-print")
    desk(r, "pkill -u test -x cosmic-edit")
    r.m.ok(f"printf '<h1>Recipe</h1><p>Two eggs' > /home/test/recipe.html; chown test /home/test/recipe.html")
    desk(r, "(setsid xdg-open ~/recipe.html >/dev/null 2>&1 &); sleep 30")
    r.m.key("ctrl", *r.m.keys_for("p"))
    time.sleep(12)
    r.m.shot("zen-print")
    say(r, "jobs", "lpstat -W all -o")
    desk(r, "pkill -u test -f zen; sleep 1")

def older_printers(r):
    """What drivers are there for printers that need one?"""
    say(r, "drivers here", "lpinfo -m | wc -l; lpinfo -m | head -30; pacman -Q gutenprint foomatic-db hplip ghostscript cups-filters cups-pk-helper 2>&1", person=False)
    say(r, "drivers to be had", "pacman -Sy >/dev/null; pacman -Ss 'gutenprint|hplip|epson|brlaser|foomatic|splix|sane-airscan|^sane$|cnijfilter|cups-pk-helper'", person=False, wait=200)
    say(r, "older printers", "discovery apps --add printers/hp 2>&1; discovery apps --add printers/gutenprint 2>&1", person=False)
    until(r, "pacman -Q hplip gutenprint foomatic-db-gutenprint-ppds ghostscript", 400)
    time.sleep(20)
    got, said = say(r, "drivers after that", "pacman -Q hplip gutenprint foomatic-db-engine foomatic-db-ppds foomatic-db-gutenprint-ppds ghostscript; lpinfo -m | wc -l; for m in 'Canon MG5' 'Epson Stylus' 'LaserJet 1020' 'Brother HL-2'; do lpinfo -m | grep -i \"$m\" | head -3; done; df -h / | tail -1", person=False, wait=200)
    r.expect(got == 0 and "epson stylus" in said.lower() and "canon" in said.lower(), "drivers for older printers are an extra")
    # An old one, with a raw port: Ground Control's notice, and adding it by hand without being root.
    say(r, "added by hand", "timeout 20 lpadmin -p Old -E -v socket://192.168.77.2:9100 -m drv:///sample.drv/generpcl.ppd < /dev/null 2>&1; echo [$?]; lpstat -v; id -nG; grep -E '^SystemGroup' /etc/cups/cups-files.conf")
    say(r, "a stuck job", "lp -d Old ~/letter.txt; sleep 5; lpstat -o; cancel -a Old; lpstat -o; lpstat -p Old")
    desk(r, "(setsid system-config-printer > /tmp/scp.log 2>&1 &); sleep 8")
    r.m.shot("print-settings-two")
    desk(r, "pkill -u test -f system-config-printer")
    # The network printer goes off and on again.
    r.m.run("systemctl stop prn")
    time.sleep(5)
    say(r, "printer off", "timeout 20 lpstat -e; timeout 20 lp -d \"$(lpstat -e | head -1)\" ~/letter.txt; lpstat -o")


# ------------------------------------------------------------------ programs

def s_apps(r):
    """Programs come and go, from Ground Control, the store and websites; the browser downloads; files open with them."""
    import os
    import subprocess
    web = os.path.join(r.a.work, "web")
    at_home(r)
    until(r, "flatpak list --app --columns=application | grep -q zen", 300)
    say(r, "what is there", "discovery apps; flatpak list --app; flatpak remotes -d; xdg-settings get default-web-browser; df -h / | tail -1")
    # One app from Ground Control's list.
    say(r, "added", "discovery apps --add app/amberol 2>&1", person=False)
    r.expect(until(r, "flatpak info io.bassi.Amberol >/dev/null 2>&1", 300), "an app from the list is installed")
    r.expect(until(r, "ls /var/lib/flatpak/exports/share/applications ~/.local/share/flatpak/exports/share/applications 2>/dev/null | grep -q Amberol", 20), "and in the app list")
    r.m.key("meta_l", *r.m.keys_for("a"))
    time.sleep(4)
    r.m.type("amberol")
    time.sleep(3)
    r.m.shot("app-list-amberol")
    r.m.key("esc")
    time.sleep(1)
    r.m.key("esc")
    # An app the person gets and removes in the store (the same calls, in their session, with no password typed).
    got, said = say(r, "from the store", "timeout 300 systemd-run --user -q --pipe --wait flatpak install -y --noninteractive flathub org.gnome.clocks < /dev/null 2>&1 | tail -5; flatpak info org.gnome.clocks | head -5", wait=330)
    r.expect("org.gnome.clocks" in said and "ref: app" in said.lower(), "the person installs an app without a password")
    desk(r, "(setsid flatpak run org.gnome.clocks > /tmp/clocks.log 2>&1 &); sleep 12")
    r.m.shot("clocks")
    r.expect("org.gnome.clocks" in desk(r, "flatpak ps --columns=application")[1], "and it opens")
    desk(r, "flatpak kill org.gnome.clocks; sleep 2")
    got, said = say(r, "removed", "timeout 60 systemd-run --user -q --pipe --wait flatpak uninstall -y --noninteractive org.gnome.clocks < /dev/null 2>&1; flatpak info org.gnome.clocks 2>&1 | head -2; ls -d ~/.var/app/*", wait=90)
    r.expect("not installed" in said.lower(), "and removes it again")
    desk(r, "systemd-run --user -q --collect -p StandardOutput=append:/tmp/store.log -p StandardError=append:/tmp/store.log cosmic-store; sleep 25")
    r.m.shot("store")
    time.sleep(60)
    r.m.shot("store-later")
    say(r, "the store", "tail -20 /tmp/store.log | cut -c1-300; ls -la /var/lib/flatpak/appstream/flathub/x86_64/ ~/.cache/cosmic-store 2>&1 | head -20")
    r.expect(desk(r, "ls /var/lib/flatpak/appstream/flathub/x86_64/active/appstream.xml.gz")[0] == 0, "the store has its list of apps")
    desk(r, "pkill -u test -x cosmic-store; sleep 1")
    # Files from websites.
    say(r, "fetch", f"cd /tmp; curl -fsSL -m 60 -o clocks.flatpakref https://dl.flathub.org/repo/appstream/org.gnome.clocks.flatpakref; cat clocks.flatpakref | head -5; for f in clocks.flatpakref; do xdg-mime query filetype $f; done; for k in application/vnd.flatpak.ref application/vnd.flatpak application/vnd.flatpak.repo application/x-iso9660-image application/x-cd-image application/epub+zip application/msword application/vnd.openxmlformats-officedocument.wordprocessingml.document application/vnd.oasis.opendocument.text application/vnd.ms-excel application/vnd.openxmlformats-officedocument.spreadsheetml.sheet application/vnd.openxmlformats-officedocument.presentationml.presentation image/heic image/heif image/x-canon-cr2 image/x-adobe-dng image/tiff audio/x-wav audio/wav audio/x-opus+ogg video/x-msvideo video/3gpp application/x-bittorrent x-scheme-handler/magnet x-scheme-handler/mailto x-scheme-handler/tel text/calendar text/vcard message/rfc822 application/x-perl text/x-python text/x-csrc application/xml text/xml application/x-yaml application/toml application/rtf font/ttf font/otf application/x-font-ttf application/gzip application/x-gzip application/octet-stream text/x-log application/x-shellscript application/x-desktop application/sql; do echo \"$k: $(xdg-mime query default $k)\"; done")
    desk(r, "(setsid gio open /tmp/clocks.flatpakref > /tmp/ref.log 2>&1 &); sleep 20; cat /tmp/ref.log")
    r.m.shot("flatpakref")
    desk(r, "pkill -u test -x cosmic-store; pkill -u test -x discovery-insta; sleep 1")
    # The browser downloads: a letter, a program for another Linux, a zip, and an AppImage that runs.
    for name, data in (("letter.pdf", b"%PDF-1.1\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj 2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj 3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj\ntrailer<</Root 1 0 R>>"),
                       ("slack.deb", b"!<arch>\ndebian-binary   0           0     0     100644  4         `\n2.0\n")):
        with open(os.path.join(web, name), "wb") as f:
            f.write(data)
    got = subprocess.run(["curl", "-fsSL", "-o", os.path.join(web, "Tool.AppImage"), "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"]).returncode
    print("AppImage fetched", got)
    desk(r, f"(setsid xdg-open {WEB}/letter.pdf >/tmp/zen.log 2>&1 &); sleep 35")
    r.m.shot("zen-first-pdf")
    say(r, "zen", "tail -5 /tmp/zen.log; flatpak ps; ls -la ~/Downloads")
    for name in ("slack.deb", "Tool.AppImage", "upgrade.tar.gz"):
        desk(r, f"(setsid xdg-open {WEB}/{name} >/tmp/zen.log 2>&1 &); sleep 12")
        r.m.shot(f"zen-{name.split('.')[0]}")
        r.m.key("ret")
        time.sleep(4)
    got, said = say(r, "downloaded", "ls -la ~/Downloads")
    r.expect("slack.deb" in said and "Tool.AppImage" in said, "what is downloaded is in Downloads")
    desk(r, "pkill -u test -f zen; sleep 2")
    for name in ("slack.deb", "Tool.AppImage"):
        say(r, name, f"[ -e ~/Downloads/{name} ] || {CURL} -o ~/Downloads/{name} {WEB}/{name}; xdg-mime query filetype ~/Downloads/{name}; (setsid gio open ~/Downloads/{name} > /tmp/o.log 2>&1 &); sleep 8; cat /tmp/o.log")
        r.m.shot(f"opened-{name.split('.')[0]}")
        desk(r, "pkill -u test -x discovery-insta; sleep 1")
    got, said = say(r, "an AppImage by itself", "cp ~/Downloads/Tool.AppImage /tmp/T.AppImage; chmod +x /tmp/T.AppImage; /tmp/T.AppImage --version 2>&1 | head -8; ls -l /usr/bin/fusermount* ; ls /usr/lib/libfuse*")
    # Screen sharing and choosing files go through the portals: are they all there?
    say(r, "portals", "busctl --user list | grep -i portal; systemctl --user status 'xdg-desktop-portal*' --no-pager | grep -E 'Active|●'; ls /usr/share/xdg-desktop-portal/portals; cat /usr/share/xdg-desktop-portal/*portals.conf")
    # Undo takes a system package back.
    say(r, "what undo would do", "discovery added --list; discovery fix 2>&1 | head -40", person=False)
    logs(r)
    r.healthy("after apps came and went")


# ------------------------------------------------------------------ files


def s_files(r):
    """What phones, friends and websites send (tests/vm/samples), opened with a double-click; links to mail, maps and torrents."""
    import os
    import shutil
    web = os.path.join(r.a.work, "web")
    at_home(r)
    until(r, "flatpak list --app --columns=application | grep -q zen", 300)
    here = os.path.join(os.path.dirname(os.path.abspath(__file__)), "samples")
    names = sorted(os.listdir(here))
    for n in names:
        shutil.copy(os.path.join(here, n), web)
        desk(r, f"mkdir -p ~/got; {CURL} -o ~/got/{n} {WEB}/{n}")
    desk(r, "(setsid cosmic-files ~/got > /tmp/files.log 2>&1 &); sleep 20")
    r.m.shot("thumbnails")
    say(r, "thumbnails", "tail -5 /tmp/files.log | cut -c1-300; ls /usr/share/thumbnailers; ls -R ~/.cache/thumbnails 2>/dev/null | tail -4")
    desk(r, "pkill -u test -x cosmic-files; sleep 1")
    for n in names:
        before = set(desk(r, "ps -u test -o pid=")[1].split())
        said = desk(r, f"cd ~/got; k=$(xdg-mime query filetype {n}); echo \"$k: $(xdg-mime query default $k)\"; (setsid gio open {n} > /tmp/open.log 2>&1 &); sleep {2 if n.startswith(('locked', 'font')) else 7}; head -c 400 /tmp/open.log")[1]
        r.m.shot(f"got-{n.replace('.', '-')}")
        own = [i.split(None, 1) for i in desk(r, "ps -u test -o pid=,comm=")[1].splitlines()]
        own = [i for i in own if len(i) > 1 and i[0] not in before and i[1] not in ("ps", "bash", "runuser", "sleep", "gio", "systemd-userwor")]
        r.expect(own or n.startswith(("locked", "font")), f"{n} opens: {sorted({i[1] for i in own})} {said.strip()}")
        want = {"heic": "cosmic-viewer", "jxl": "cosmic-viewer", "tiff": "cosmic-viewer", "avif": "zen", "docx": "discovery-insta", "epub": "discovery-insta", "torrent": "discovery-insta"}.get(n.rsplit(".", 1)[-1])
        if want:
            r.expect(any(want == i[1] for i in own), f"{n} opens with {want}")
        desk(r, "pkill -u test -f '^/app/zen'; " + "".join(f"kill {i[0]} 2>/dev/null; " for i in own) + "sleep 1")
    fell(r, "after all of them")
    say(r, "the list of kinds", "ls -la /usr/share/applications/mimeinfo.cache; grep -E '^(image/heif|application/epub|application/x-cd-image)' /usr/share/applications/mimeinfo.cache; pacman -Q desktop-file-utils")
    say(r, "unpacked", "ls -la ~/got | grep ^d")
    got, said = say(r, "the font", "ls -la ~/.local/share/fonts; fc-list | grep -i 'sample hand'; flatpak run --command=fc-list app.zen_browser.zen | grep -i 'sample hand'")
    r.expect(said.count("Sample Hand") >= 2, "the font is there for every app, those from the store too")
    for link in ("mailto:ana@example.com", "tel:+15550100", "magnet:?xt=urn:btih:0", "geo:40.7,-111.9", "webcal://example.com/a.ics", "ftp://example.com/a"):
        say(r, link, f"xdg-mime query default x-scheme-handler/{link.split(':')[0]}; (setsid xdg-open '{link}' > /tmp/open.log 2>&1 &); sleep 5; head -c 300 /tmp/open.log")
        r.m.shot("link-" + link.split(":")[0])
    logs(r)
    r.healthy("after opening files")


# ------------------------------------------------------------------ sound

def s_sound(r):
    """The volume keys, which output plays, and the Sound and Bluetooth pages."""
    r.m.sound = True
    r.m.light_sleep = True
    at_home(r)
    sinks = "wpctl status | sed -n '/Audio/,/Video/p'; wpctl get-volume @DEFAULT_AUDIO_SINK@; wpctl inspect @DEFAULT_AUDIO_SINK@ | grep -E 'node.name|node.description'"
    got, first = say(r, "sound", sinks)
    r.expect("alsa_output" in first and "MUTED" not in first, "the speakers play after installing, and aren't muted")
    volume = lambda: desk(r, "wpctl get-volume @DEFAULT_AUDIO_SINK@; wpctl get-volume @DEFAULT_AUDIO_SOURCE@")[1].strip()
    was = volume()
    r.m.key("volumeup")
    time.sleep(1)
    r.m.shot("volume-up")
    r.expect(volume() != was, f"the volume key works: {was} then {volume()}")
    r.m.key("audiomute")
    time.sleep(1)
    r.expect("MUTED" in volume(), "the mute key works")
    r.m.key("audiomute")
    time.sleep(1)
    r.expect("MUTED" not in volume(), "and again")
    window(r, "cosmic-settings sound", "settings-sound")
    # A notification and a sound from an app.
    desk(r, "(setsid sh -c 'gst-launch-1.0 audiotestsrc num-buffers=3000 ! audioconvert ! audioresample ! pipewiresink' > /tmp/tone.log 2>&1 &); sleep 3")
    say(r, "playing", "wpctl status | grep -A12 Streams; cat /tmp/tone.log")

    # No adapter here: the page says so and nothing falls over.
    say(r, "without an adapter", "timeout 8 bluetoothctl show; systemctl status bluetooth --no-pager | tail -5", person=False)
    window(r, "cosmic-settings bluetooth", "settings-bluetooth")
    logs(r)
    r.healthy("with sound")


def s_windows_drive(r):
    """A drive shared with Windows while Windows is only asleep on it: nothing is written to it, however it is opened, at a start too."""
    at_home(r)
    with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "ntfs-log.py"), "rb") as f:
        r.m.ok(f"echo {base64.b64encode(f.read()).decode()} | base64 -d > /var/tmp/ntfs-log.py")
    r.m.make_stick("games", 2)
    part = r.m.plug("games") + "1"
    r.m.ok(KINDS["ntfs"].replace("DEV", part[:-1]), wait=120)
    r.m.ok(f"udevadm settle; ntfs-3g {part} /mnt && echo 'high score' > /mnt/save.txt && umount /mnt && python3 /var/tmp/ntfs-log.py {part} 2.0; sync; udevadm trigger --settle {part}")
    say(r, "how it was left", f"discovery ntfs-check --how {part}", person=False)
    whole = lambda: r.m.ok(f"sync; blockdev --flushbufs {part}; sha256sum < {part}", wait=200)
    how = lambda at="/mnt/Games": r.m.run(f"findmnt -rno FSTYPE,OPTIONS {at}")[1]
    before = whole()
    say(r, "opened, as Files does", f"timeout 60 gio mount -d {part} 2>&1")
    opened = r.m.run(f"findmnt -rno TARGET,FSTYPE,OPTIONS {part}")[1]
    print(opened, flush=True)
    r.expect(" ro," in opened, "Files opens a drive Windows is asleep on to read only")
    r.m.run(f"umount {part}")
    # The system is read-only: its folder is made as "discovery drives" makes it.
    r.m.ok(f"mount -o remount,bind,rw / && mkdir -p /mnt/Games && mount -o remount,bind,ro / && echo \"UUID=$(blkid -s UUID -o value {part})  /mnt/Games  ntfs3  defaults,noatime,uid=1000,gid=1000,umask=022,windows_names,nofail,x-systemd.device-timeout=10s,x-gvfs-show  0 0  # discovery-drive\" >> /etc/fstab; grep Games /etc/fstab; systemctl daemon-reload")
    # What the driver does by itself: the reason for all this.
    say(r, "the driver alone", f"cp --reflink=never {part} /var/tmp/copy; L=$(losetup -f --show /var/tmp/copy); mount -i -t ntfs3 $L /mnt/Games; findmnt -n /mnt/Games; umount /mnt/Games; losetup -d $L; rm /var/tmp/copy", person=False)
    say(r, "opened", "mount /mnt/Games", person=False)
    r.expect(" ro," in how(), "opened at its own place it is to read only too")
    r.expect("high score" in r.m.run("cat /mnt/Games/save.txt")[1], "and can be read")
    r.expect(r.m.run("touch /mnt/Games/new")[0] != 0, "nothing can be written to it")
    r.expect("can only be read right now" in r.m.run("discovery doctor")[1], "the computer check says why")
    r.m.ok("umount /mnt/Games")
    r.expect(whole() == before, "not one byte on it was changed")
    # Not switched off, which would take the stick out.
    r.m.tell("systemctl reboot")
    r.m.boot_id = None
    r.booted()
    sign_in(r)
    r.expect(" ro," in how(), "at a start it opens to read only")
    # Windows let go of it, then it is pulled out of this computer while in use.
    r.m.ok(f"umount /mnt/Games; part=$(blkid -L 'My Passport'); python3 /var/tmp/ntfs-log.py $part 1.1; mount /mnt/Games")
    r.expect(" rw," in how() and r.m.run("echo more > /mnt/Games/more.txt; sync")[0] == 0, "once Windows let go of it, it is written to as ever")
    r.m.pull("games")
    time.sleep(4)
    r.m.run("umount -l /mnt/Games")
    part = r.m.plug("games") + "1"
    time.sleep(4)
    say(r, "how it was left", f"discovery ntfs-check --how {part}; mount /mnt/Games", person=False)
    r.expect(" rw," in how() and "high score" in r.m.run("cat /mnt/Games/save.txt")[1], "pulled out while in use here, it opens again by itself")


SCENARIOS = {"week-windows-drive": s_windows_drive, "week-screenshots": s_screenshots, "week-sound": s_sound, "week-desk": s_desk, "week-drives": s_drives, "week-print": s_print, "week-apps": s_apps, "week-files": s_files}
