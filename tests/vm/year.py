"""Many months in one go, for tests/vm/run.py: an older release, one real
update after another from Arch's dated archive, apps that come and go, a
drive that fills up, and three months switched off. What matters is what is
bigger, slower or broken at the end.
"""
import datetime
import re
import time

from run import CURL, WEB, fixes
from comeback import bad_lines, whole

SIZES = ("for d in /var/cache/pacman/pkg /var/log /var/lib/flatpak /var/lib/discovery /var/lib/systemd /var/tmp /var/cache /home; do echo \"$(du -sxm $d 2>/dev/null | cut -f1) $d\"; done")


def room(r):
    """MB free on the drive, once what was removed is gone."""
    r.m.run("discovery >/dev/null; btrfs filesystem sync /; timeout 200 btrfs subvolume sync /run/discovery/top; btrfs filesystem sync /", wait=260)
    return int(r.m.ok("df --output=avail -m / | tail -1").strip())


def weigh(r, when):
    boot = r.m.run("systemd-analyze time | grep -oE 'userspace\\)? *=.*|[0-9.]+m?s \\(userspace\\)' | head -1")[1].strip()
    r.say(f"YEAR {when}: {room(r)} MB free; versions {r.m.ok('ls /run/discovery/top/@sys | wc -l').strip()}, undo {r.m.run('ls /run/discovery/top/@undo | wc -l')[1].strip()}, "
          f"startup partition {r.m.ok('df --output=avail -m /efi | tail -1').strip()} MB free; start {boot}; " + "; ".join(r.m.run(SIZES, wait=200)[1].split("\n")))


def s_year(r):
    """Dozens of real updates in a row, apps that come and go, a drive that fills up, three months off."""
    r.a.installer = None
    r.install()
    import shutil
    shutil.copy("/usr/share/OVMF/OVMF_VARS_4M.fd", r.m.vars)
    r.boot()
    r.make_files()
    pin = r.m.ok("cat /etc/discovery/pin").strip()
    r.say(f"installed: {r.build()}, packages from {pin}")
    r.fetch_upgrade()
    new = r.stage()
    r.restart()
    r.check(r.version() == new, f"this build runs on the packages of {pin}: {r.build()}")
    r.m.run("discovery cleanup --after-boot", wait=300)
    fixes(r, "after the upgrade")
    weigh(r, "at the start")
    day = datetime.date(*(int(x) for x in re.split(r"\D", pin)[:3]))
    last, n, end = datetime.date.today() - datetime.timedelta(days=1), 0, time.time() + max(r.a.minutes, 200) * 60
    while day < last and time.time() < end:
        day += datetime.timedelta(days=1)
        before = r.version()
        # Something of the person's own comes, and goes again.
        r.m.run(f"pacman -{'S' if n % 2 == 0 else 'Rns'} --noconfirm {'--needed ' if n % 2 == 0 else ''}cowsay", wait=400)
        t = time.time()
        code, out = r.m.run(f"discovery update --date {day:%Y-%m-%d} --anyway 2>&1", wait=1800)
        if code:
            r.say(f"{day}: {bad_lines(out, 900)}")
            # Arch's archive or a mirror not answering is not ours; anything else is.
            r.expect("archive" in out or "internet" in out, f"the update to {day} is prepared")
            continue
        if not r.state()["staged"]:
            continue
        took = int(time.time() - t)
        r.restart()
        r.check(r.version() != before, f"update {n + 1}, the packages of {day}, runs (prepared in {took} s)")
        r.m.ok("discovery cleanup --after-boot", wait=300)
        n += 1
        if n % 4 == 0:
            weigh(r, f"after {n} updates")
            r.files_ok(f"after {n} updates")
    r.expect(n >= 8, f"{n} updates in a row")
    weigh(r, "after the last one")
    fixes(r, "after all of them")
    whole(r, "after all of them")
    r.expect(int(r.m.ok("ls /run/discovery/top/@sys | wc -l")) <= 7, "no more versions than there should be")
    print(r.m.run("find /etc -name '*.pacnew' -o -name '*.pacsave' | head -40; btrfs filesystem usage / | head -25; ls -la /var/lib/discovery", wait=100)[1])

    # Downloads.
    r.say("downloads: " + r.m.run("du -sm /var/cache/pacman/pkg; ls /var/cache/pacman/pkg | wc -l; systemctl start paccache; systemctl is-failed paccache; du -sm /var/cache/pacman/pkg; ls /var/cache/pacman/pkg | wc -l", wait=300)[1].replace("\n", " "))
    twice = r.m.ok(r"ls /var/cache/pacman/pkg | grep -E '\.pkg\.tar\.[a-z]+$' | sed -E 's/-[^-]+-[^-]+-[^-]+$//' | sort | uniq -d | wc -l").strip()
    r.expect(twice == "0", f"one of each downloaded package is kept ({twice} twice)")
    r.m.run("(pacman -Sw --noconfirm libreoffice-fresh blender cuda >/dev/null 2>&1 &); sleep 12; pkill -KILL pacman; sleep 1; rm -f /usr/lib/discovery/pacman/db.lck", wait=60)
    r.say("cut off: " + r.m.run("du -sm /var/cache/pacman/pkg/download-* 2>&1")[1].strip())

    # The drive fills up with a film, which is then deleted.
    r.m.ok("discovery home-snapshot")
    r.m.ok(f"install -d -o test -g test /home/test/Videos; fallocate -l {room(r) - 4500}M /home/test/Videos/film.mkv; sync")
    r.m.ok("discovery home-snapshot", wait=300)
    r.m.ok("systemctl start discovery-space discovery-home-snapshot", wait=300)
    full = room(r)
    code, out = r.m.run("discovery update --latest --anyway --force 2>&1", wait=1800)
    r.say(f"with {full} MB free an update ended with {code}: {bad_lines(out, 400)}")
    r.expect(code == 0 or "5 GB" in out, "on a full drive it makes room, or says what is missing")
    r.m.run("discovery update --cancel", wait=200)
    r.m.ok("rm /home/test/Videos/film.mkv; sync")
    held = room(r)
    r.m.run("discovery space free --yes", wait=600)
    now = room(r)
    r.check(now > full + 5000, f"what was deleted gave its room back: {full} MB, {held} after deleting, {now} after Free up space")
    r.files_ok("after the full drive")

    # Three months switched off: nothing in between, then everything is due at once.
    r.m.ok("systemctl stop systemd-timesyncd; systemctl mask systemd-timesyncd; date -s '+92 days'; hwclock -w; sync")
    r.restart()
    r.say("three months later: " + r.m.run("date; ls -d /var/cache/pacman/pkg/download-* 2>&1")[1])
    r.expect(r.m.run("ls -d /var/cache/pacman/pkg/download-*")[0] != 0, "what the cut off download left is gone")
    time.sleep(420)
    r.files_ok("after three months")
    fixes(r, "after three months")
    r.expect(int(r.m.ok("ls /run/discovery/top/@home-history 2>/dev/null | wc -l; discovery >/dev/null").split()[0]) >= 1, "earlier copies of files are still there")
    weigh(r, "three months later")


SCENARIOS = {"year": s_year}
