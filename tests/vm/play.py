"""Playing games, for tests/vm/run.py. There is no graphics card in a virtual
computer, so this is about everything around a game: the screen that stays on
while only a controller is used, Game Mode's rights, and what Steam needs.
"""
import base64
import shlex
import time

from run import PW, desk
from week import at_home, logs, say, sign_in, until

# A controller made of nothing (uinput): one stick that always trembles a
# little, and a button that is pressed every ten seconds while told to.
PAD = r'''
import fcntl, os, random, struct, time
fd = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
io = lambda n, v: fcntl.ioctl(fd, 0x40045500 | n, v)
for kind in (1, 3): io(100, kind)
for key in range(0x130, 0x13f): io(101, key)
for axis in (0, 1, 3, 4): io(103, axis)
info = struct.pack("80sHHHHi", b"Test controller", 3, 0x045e, 0x028e, 1, 0)
low = [0] * 64; high = [0] * 64
for axis in (0, 1, 3, 4): low[axis], high[axis] = -32768, 32767
os.write(fd, info + struct.pack("64i", *high) + struct.pack("64i", *low) + bytes(512))
fcntl.ioctl(fd, 0x5501)
say = lambda kind, code, value: os.write(fd, struct.pack("llHHi", 0, 0, kind, code, value))
last = 0
while os.path.exists("/tmp/pad"):
    say(3, 0, random.randint(-900, 900)); say(0, 0, 0)
    if open("/tmp/pad").read().strip() == "play" and time.time() - last > 10:
        last = time.time()
        for v in (1, 0): say(1, 0x130, v); say(0, 0, 0)
    time.sleep(0.01)
'''


def put(r, path, text):
    r.m.ok(f"echo {base64.b64encode(text.encode()).decode()} | base64 -d > {shlex.quote(path)}")


def s_play(r):
    """The screen and a controller, Game Mode, Steam's parts and its first start."""
    r.m.light_sleep = True
    at_home(r)
    put(r, "/tmp/pad.py", PAD)
    # Every "lock the screen", with its time.
    r.m.ok("systemd-run --quiet --unit=locks sh -c 'gdbus monitor --system --dest org.freedesktop.login1 | while read -r l; do case \"$l\" in *Session.Lock*) date +%s >> /tmp/locks ;; esac; done'")
    locks = lambda: [int(x) for x in r.m.run("cat /tmp/locks 2>/dev/null")[1].split() if x.isdigit()]
    clock = lambda: int(r.m.ok("date +%s").split()[-1])
    desk(r, "d=~/.config/cosmic/com.system76.CosmicIdle/v1; mkdir -p $d; echo 'Some(40000)' > $d/screen_off_time; echo None > $d/suspend_on_ac_time; echo None > $d/suspend_on_battery_time")

    def locked_after(seconds):
        """How long until the screen locks by itself, if it does."""
        began, had = clock(), len(locks())
        while clock() - began < seconds:
            now = locks()
            if len(now) > had:
                return now[had] - began
            time.sleep(4)
        return None

    def unlock(name):
        time.sleep(5)
        r.m.key("shift")
        time.sleep(3)
        r.m.shot(name)
        r.m.type(PW + "\n")
        time.sleep(6)

    unit = "systemctl --user is-active -q discovery-controllers.service"
    r.expect(desk(r, unit)[0] != 0, "nothing runs without a controller")
    r.m.key("shift")
    alone = locked_after(120)
    r.expect(alone is not None, f"left alone, the screen locks (after {alone} seconds)")
    unlock("locked-alone")

    r.m.ok("modprobe uinput; echo play > /tmp/pad; systemd-run --quiet --unit=pad python3 /tmp/pad.py")
    r.expect(until(r, unit, 20), "a controller is noticed")
    time.sleep(12)
    r.expect(desk(r, "systemctl --user show -p NRestarts discovery-controllers.service; systemctl --user status discovery-controllers.service --no-pager")[0] == 0, "and watched")
    r.m.key("shift")
    got = locked_after(170)
    r.expect(got is None, f"playing with a controller keeps the screen on ({got})")
    r.m.shot("playing")
    say(r, "the cost of watching", "systemctl --user show -p CPUUsageNSec -p MemoryCurrent discovery-controllers.service; journalctl --user -b --no-pager -u discovery-controllers | tail -5; journalctl -b --no-pager -o cat | grep -i 'screensaver inhibitor' | tail -4")
    r.m.ok("echo rest > /tmp/pad")
    later = locked_after(240)
    r.expect(later is not None, f"put down, with a stick that trembles, the screen locks (after {later} seconds)")
    r.expect(later is None or later > 50, "and not the moment the controller is put down")
    unlock("locked-after-playing")
    r.m.ok("rm /tmp/pad")
    r.expect(until(r, f"! {unit}", 60), "the watching ends when the controller is gone")

    desk(r, "rm -r ~/.config/cosmic/com.system76.CosmicIdle")
    # ---- what games are given
    r.expect(desk(r, "test -r /dev/ntsync && test -w /dev/ntsync")[0] == 0, "Windows games find the kernel's ntsync")
    r.expect(r.m.run("systemctl is-active switcheroo-control")[0] != 0, "nothing chooses between graphics cards where there is one")
    say(r, "added", "discovery apps --add games/steam games/tune 2>&1 | tail -15", person=False)
    until(r, "pacman -Q steam gamemode && ! systemctl is-active discovery-setup | grep -q activating", 1200, person=False)
    say(r, "parts", "pacman -Q | grep -E '^(lib32-(vulkan|mesa|gamemode|nvidia)|steam|gamemode|mesa|vulkan)'; grep -h PrefersNonDefault /usr/share/applications/steam.desktop; systemctl is-active discovery-setup", person=False)
    r.expect(r.m.run("pacman -Q steam lib32-vulkan-radeon lib32-vulkan-intel lib32-vulkan-nouveau gamemode lib32-gamemode")[0] == 0, "Steam, Game Mode and the 32-bit drivers are in")
    r.expect("gamemode" in r.m.run("id -nG test")[1].split(), "Game Mode's rights come with it")
    # NVIDIA's driver, as the installer adds it, and what it brings for sleep.
    r.m.run("pacman -S --needed --noconfirm nvidia-open nvidia-utils lib32-nvidia-utils", wait=900)
    say(r, "NVIDIA's driver", "pacman -Q | grep nvidia; find /usr/lib/systemd /etc/systemd -name '*nvidia*'; grep -rs . /usr/lib/modprobe.d/nvidia*; cat /usr/lib/udev/rules.d/*nvidia*; grep -rs nvidia /etc/mkinitcpio.conf.d", person=False)
    r.m.run("pacman -Rns --noconfirm nvidia-open nvidia-utils lib32-nvidia-utils", wait=300)
    # A computer that was set up before 5.187.
    r.m.run("gpasswd -d test gamemode; discovery apps --run", wait=600)
    r.expect("gamemode" in r.m.run("id -nG test")[1].split(), "and reach a computer that was set up before")
    r.restart()
    sign_in(r)
    say(r, "Game Mode tries itself", "timeout 60 gamemoded -t 2>&1 | tail -40; journalctl --user -b --no-pager -u gamemoded | tail -20")
    desk(r, "(setsid steam > /tmp/steam.log 2>&1 &)")
    for n in range(1, 5):
        time.sleep(45)
        r.m.shot(f"steam-{n}")
    say(r, "Steam", "tail -40 /tmp/steam.log; pgrep -u test -a steam | cut -c1-160 | head; ls ~/.local/share/Steam | head -30")
    logs(r)
    r.healthy("after playing")


SCENARIOS = {"play": s_play}
