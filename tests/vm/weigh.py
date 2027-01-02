"""Runs inside the virtual computer (run.py, "weight"): what costs memory and
processor time, and how long a window takes to come up.

    weigh.py snap               as root: everything counted so far, as JSON
    weigh.py open SECONDS CMD   as the person: milliseconds to the first picture
"""
import glob, json, os, signal, subprocess, sys, time


def read(path):
    try:
        with open(path, errors="replace") as f:
            return f.read()
    except OSError:
        return ""


def snap():
    programs = {}
    for d in glob.glob("/proc/[0-9]*"):
        args = read(d + "/cmdline").replace("\0", " ").strip()
        if not args:
            continue  # the kernel's own
        stat = read(d + "/stat").rpartition(")")[2].split()
        if not stat:
            continue
        pss = [l.split()[1] for l in read(d + "/smaps_rollup").splitlines() if l.startswith("Pss:")]
        ns = wakes = 0
        for t in glob.glob(d + "/task/*"):
            ns += int((read(t + "/schedstat").split() or ["0"])[0])
            wakes += sum(int(l.split()[1]) for l in read(t + "/status").splitlines() if l.startswith("voluntary_ctxt"))
        programs[os.path.basename(d)] = {"name": args[:70], "cpu": ns / 1e9, "wakes": wakes, "mb": int(pss[0]) / 1024 if pss else 0}
    groups = {}
    for g in glob.glob("/sys/fs/cgroup/**/cpu.stat", recursive=True):
        use = [l.split()[1] for l in read(g).splitlines() if l.startswith("usage_usec")]
        name = os.path.dirname(g)[len("/sys/fs/cgroup"):] or "/"
        if use:
            groups[name] = int(use[0]) / 1e6
    mem = {l.split(":")[0]: int(l.split()[1]) // 1024 for l in read("/proc/meminfo").splitlines()}
    started = [int(l.split()[1]) for l in read("/proc/stat").splitlines() if l.startswith("processes")][0]
    print(json.dumps({"up": float(read("/proc/uptime").split()[0]), "programs": programs, "groups": groups, "started": started,
                      "used": mem["MemTotal"] - mem["MemAvailable"], "shared": mem["Shmem"], "slab": mem["Slab"]}))


def opens(seconds, cmd):
    """Until the window hands over its first picture, as the Wayland log tells it. Closed `seconds` later."""
    begun = time.monotonic()
    first = []
    p = subprocess.Popen(cmd, env={**os.environ, "WAYLAND_DEBUG": "1"}, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, start_new_session=True)

    def end(*_):
        print(round(first[0]) if first else -1, flush=True)
        try:
            os.killpg(p.pid, signal.SIGTERM)
        except OSError:
            pass
        os._exit(0)

    signal.signal(signal.SIGALRM, end)
    signal.alarm(60)
    for line in p.stderr:
        if not first and b"wl_surface" in line and b"attach(" in line and b"attach(nil" not in line and b"attach(null" not in line:
            first.append((time.monotonic() - begun) * 1000)
            signal.alarm(seconds)
    end()


if __name__ == "__main__":
    if sys.argv[1] == "snap":
        snap()
    else:
        opens(int(sys.argv[2]), sys.argv[3:])
