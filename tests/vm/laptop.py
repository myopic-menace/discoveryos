"""A laptop without the laptop, for tests/vm/run.py: the kernel's own pretend
battery and charger (test_power), a lid made with uinput, and the light kind of
sleep. Cannot be tried here: watts, real firmware, real docks.
"""
import base64
import time

import first_day
from run import PW, desk, weigh, weighed
from week import at_home, logs, say, until

G = "/sys/module/test_power/parameters"
# A lid that closes when /run/lid says 1 and opens when it says 0.
LID = r"""
import fcntl, os, struct, time
fd = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
fcntl.ioctl(fd, 0x40045564, 5)   # UI_SET_EVBIT EV_SW
fcntl.ioctl(fd, 0x4004556d, 0)   # UI_SET_SWBIT SW_LID
fcntl.ioctl(fd, 0x405c5503, struct.pack("HHHH80sI", 0x19, 0, 5, 1, b"Lid Switch", 0))
fcntl.ioctl(fd, 0x5501)
was = "0"
while True:
    now = open("/run/lid").read().strip() or was
    if now != was:
        was = now
        for t, c, v in ((5, 0, int(now)), (0, 0, 0)):
            os.write(fd, struct.pack("llHHi", 0, 0, t, c, v))
    time.sleep(0.2)
"""


def plug(r, on):
    r.m.ok(f"echo {'on' if on else 'off'} > {G}/usb_online; echo {'charging' if on else 'discharging'} > {G}/battery_status; echo {'on' if on else 'off'} > {G}/ac_online; sleep 4")


def ticks(r, what, seconds=40):
    """How often the processor is woken, everything together, with nobody at the computer."""
    out = r.m.ok(f"n() {{ awk '/LOC:|RES:|CAL:/ {{for (i = 2; i <= NF; i++) if ($i ~ /^[0-9]+$/) s += $i}} END {{print s}}' /proc/interrupts; }}; a=$(n); sleep {seconds}; b=$(n); echo $(((b - a) / {seconds}))", wait=seconds + 60)
    rate = int(out.split()[-1])
    r.say(f"WAKES {what}: {rate} a second")
    return rate


def sleeps(r):
    return int(r.m.ok("cat /sys/power/suspend_stats/success").split()[0])


def limit(r):
    """The limit on charging, as COSMIC's battery menu asks for it."""
    # The pretend battery has no such thing: a folder stands in for one that has.
    bus = "busctl --system call com.system76.PowerDaemon /com/system76/PowerDaemon com.system76.PowerDaemon"
    end = "/var/lib/test-supply/BAT1/charge_control_end_threshold"
    r.expect(r.m.run(f"{bus} GetChargeThresholds")[0] != 0, "a battery without a limit: COSMIC is told so, and shows no switch")
    r.m.ok("mkdir -p /var/lib/test-supply/BAT1 /etc/systemd/system/discovery-charge-bus.service.d /etc/systemd/system/discovery-charge-limit.service.d; cd /var/lib/test-supply/BAT1; echo Battery > type; echo System > scope; echo 0 > charge_control_start_threshold; echo 100 > charge_control_end_threshold;"
           " for u in bus limit; do printf '[Service]\\nEnvironment=DISCOVERY_POWER_SUPPLY=/var/lib/test-supply\\n' > /etc/systemd/system/discovery-charge-$u.service.d/test.conf; done; systemctl daemon-reload; systemctl stop discovery-charge-bus; pkill -x cosmic-panel; sleep 12")
    say(r, "limit", f"{bus} GetChargeThresholds; {bus} GetProfile; systemctl status discovery-charge-bus --no-pager | tail -6", person=False)
    eyes = first_day.Screen(r)
    eyes.words()
    # Its picture is in the row at the bottom, left of the clock: from the right, one after the other.
    w, h = map(int, eyes.size)
    for x in range(w - 30, int(w * 0.4), -34):
        eyes.press(x, h - int(h * 0.043))
        time.sleep(1.5)
        if eyes.find("lifespan") or eyes.find("maximum charge"):
            break
        r.m.key("esc")
    r.m.shot("battery-menu")
    seen = eyes.find("lifespan") or eyes.find("maximum charge")
    r.expect(bool(seen), "the battery menu has the switch for 80%")
    if seen:
        for dx in (0, 60, 100, 140, 180):
            eyes.press(seen[0] + dx, seen[1])
            time.sleep(1)
            if r.m.ok(f"cat {end}").strip() == "80":
                break
        r.m.shot("battery-menu-80")
        r.expect(r.m.ok(f"cat {end}").strip() == "80", "pressing it limits charging to 80%")
        r.m.key("esc")
    r.m.ok(f"DISCOVERY_POWER_SUPPLY=/var/lib/test-supply discovery charge-limit on; echo 100 > {end}; systemctl start discovery-charge-limit")
    r.expect(r.m.ok(f"cat {end}").strip() == "80", "the limit is set again at a start, after the BIOS")


def lid(r):
    """Closed, open again."""
    r.m.ok(f"modprobe uinput; echo 0 > /run/lid; echo {base64.b64encode(LID.encode()).decode()} | base64 -d > /run/lid.py; systemd-run --unit=test-lid --quiet python3 /run/lid.py; sleep 3; systemctl is-active test-lid")
    before = sleeps(r)
    # An alarm, put off all the time it is awake, wakes it after 20 seconds with the lid still closed, as a bump
    # in a bag does. The computer opens the lid itself after 2 minutes: nobody
    # outside can wake this kind of sleep.
    script = "open=$(($(cut -d. -f1 /proc/uptime) + 120)); echo 1 > /run/lid; while [ $(cut -d. -f1 /proc/uptime) -lt $open ]; do rtcwake -m no -s 20; sleep 0.3; done; echo 0 > /run/lid"
    r.m.tell(f"systemd-run --unit=test-bag --quiet bash -c '{script}'")
    time.sleep(125)
    for _ in range(10):
        try:
            r.m.ok("true", wait=20)
            break
        except Exception:
            pass
    time.sleep(4)
    r.m.shot("lid-open-again")
    say(r, "the lid", "grep -H . /sys/power/suspend_stats/success; busctl get-property org.freedesktop.login1 /org/freedesktop/login1 org.freedesktop.login1.Manager LidClosed; journalctl -b --no-pager -o short-monotonic | grep -iE 'lid |suspend|returned from sleep|PM: |test-bag|lid is closed' | tail -60", person=False, wait=200)
    times = sleeps(r) - before
    r.expect(times > 0, "closing the lid puts it to sleep")
    r.expect(times > 1, f"woken in a bag with the lid closed it goes back to sleep ({times} times asleep)")
    r.expect("keyboard and touchpad don't wake" in r.m.ok("journalctl -b --no-pager"), "with the lid closed its keyboard can't wake it")
    r.expect("enabled" in r.m.ok("cat /sys/bus/serio/devices/serio0/power/wakeup"), "and with the lid open it can again")
    r.m.type(PW + "\n")
    time.sleep(6)
    r.m.shot("signed-in-again")


def s_laptop(r):
    """On battery and on the charger, a lid, a nearly empty battery, and the limit on charging."""
    r.m.light_sleep = True
    r.m.tablet = True
    r.m.memory = 6144
    at_home(r)
    r.m.ok(f"modprobe test_power; echo 64 > {G}/battery_capacity; sleep 5")
    plug(r, True)
    say(r, "what there is", "ls /sys/class/power_supply /sys/class/power_supply/test_battery; upower -d | grep -vi history; cat /sys/power/mem_sleep; grep -H . /sys/bus/usb/devices/*/power/wakeup /sys/bus/serio/devices/*/power/wakeup; systemd-inhibit --list --no-pager", person=False)

    # ---- left alone: what wakes the processor
    say(r, "scheduler", "cat /sys/kernel/sched_ext/state /sys/kernel/sched_ext/root/ops; systemctl is-active scx_loader", person=False)
    time.sleep(60)
    charger = ticks(r, "on the charger")
    a = weigh(r, "snap")
    time.sleep(60)
    weighed(r, "on the charger, left alone", a, weigh(r, "snap"), rows=12)
    plug(r, False)
    r.expect("power-saver" in r.m.ok("powerprofilesctl get"), "unplugged: Power Saver")
    time.sleep(15)
    say(r, "scheduler on battery", "cat /sys/kernel/sched_ext/state; systemctl status scx_loader --no-pager | head -12", person=False)
    battery = ticks(r, "on battery")
    r.expect(battery < charger * 0.7, f"on battery the processor is woken much less often ({battery} a second, {charger} on the charger)")
    a = weigh(r, "snap")
    time.sleep(60)
    weighed(r, "on battery, left alone", a, weigh(r, "snap"), rows=12)
    say(r, "discovery power", "discovery power")

    for part in (limit, lid):
        try:
            part(r)
        except Exception as e:  # the next part is worth knowing all the same
            r.expect(False, f"{part.__name__}: {e}")

    # ---- nearly empty
    for p in (19, 9):
        r.m.ok(f"echo {p} > {G}/battery_capacity; sleep 3")
        r.m.shot(f"battery-{p}")
    say(r, "at the end", "busctl call org.freedesktop.UPower /org/freedesktop/UPower org.freedesktop.UPower GetCriticalAction; systemctl status upower --no-pager | tail -5", person=False)
    logs(r)
    r.m.tell(f"echo 2 > {G}/battery_capacity")
    for n in range(5):
        time.sleep(8)
        r.m.shot(f"empty-{n}")
        if r.m.proc.poll() is not None:
            break
    r.expect(r.m.proc.poll() is not None, "an empty battery shuts it down properly")
    r.m.proc = None
    r.boot()
    say(r, "how it ended", "journalctl -b -1 --no-pager -o short-monotonic | grep -iE 'upower|power.?off|Powering|low' | tail -12; journalctl -b -1 -n 3 --no-pager", person=False)


SCENARIOS = {"laptop": s_laptop}
