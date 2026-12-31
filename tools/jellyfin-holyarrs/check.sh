#!/usr/bin/env bash
# Says why HolyArrs isn't handing downloads to qBittorrent. It only looks:
# nothing is changed, and it leaves out passwords, keys, links and film names.
#
#   curl -fsSL https://raw.githubusercontent.com/myopic-menace/discoveryos/main/tools/jellyfin-holyarrs/check.sh | bash
set -euo pipefail

main() {
QB=org.qbittorrent.qBittorrent
all=$(flatpak ps --columns=application 2>/dev/null || true)
open=no; ! grep -qx "$QB" <<< "$all" || open=yes
runs=$(systemctl is-active holyarrs.service 2>/dev/null || true)
python3 -I - "$open" "${runs:-unknown}" "$HOME/.var/app/$QB/config/qBittorrent/qBittorrent.conf" /var/lib/holyarrs/holyarrs.db <<'PY'
import json, os, re, shutil, sqlite3, sys, urllib.error, urllib.request
is_open, runs, conf, db = sys.argv[1:]

def clean(text):
    """An error without anything private in it."""
    text = re.sub(r"\b(?:https?|udp|magnet)\S*", lambda m: m[0] if m[0].startswith("http://127.0.0.1") and "?" not in m[0] else "[link]", str(text or ""))
    text = re.sub(r'"[^"]*"', "[name]", text)
    return re.sub(r"[A-Za-z0-9_\-]{20,}", "[hidden]", text)[:300]

def error(raw):
    try:
        d = json.loads(raw)
        return clean(d.get("message", "") if isinstance(d, dict) else "")
    except (TypeError, ValueError):
        return clean(raw)

print("\nHolyArrs and qBittorrent check (nothing is changed)")
print("  qBittorrent open:", is_open)
print("  HolyArrs service:", runs)

want = {}
try:
    now = None
    for line in open(conf, encoding="utf-8"):
        if line.startswith("["):
            now = line.strip()
        elif "=" in line:
            k, v = line.rstrip("\n").split("=", 1)
            want[now, k] = v
    P = "[Preferences]"
    port = want.get((P, r"WebUI\Port"), "8080")
    print("  Remote control in qBittorrent's settings:", "on" if want.get((P, r"WebUI\Enabled")) == "true" else "off", "at port", clean(port))
    B = "[BitTorrent]"
    print("  Tied to one network connection:", "yes" if want.get((B, r"Session\Interface")) or want.get((B, r"Session\InterfaceAddress")) else "no")
except OSError as e:
    print("  qBittorrent's settings can't be read:", type(e).__name__)
    port = ""

try:
    c = sqlite3.connect(f"file:{db}?mode=ro", uri=True, timeout=5)
    for url, state, last, fails, pairs in c.execute("select url, state, last_error, fail_count, path_map from downloaders where removed = 0 and adapter = 'qbittorrent'"):
        print("  HolyArrs looks for it at:", clean(url))
        try:
            urllib.request.build_opener(urllib.request.ProxyHandler({})).open(url, timeout=5)
            print("  Answer there: yes")
        except urllib.error.HTTPError as e:
            print("  Answer there: yes, code", e.code)
        except (OSError, ValueError) as e:
            print("  Answer there: no,", clean(getattr(e, "reason", e)))
        print("  HolyArrs says it is:", clean(state), f"({fails} failed tries)" if fails else "")
        if last:
            print("  Its last error:", error(last))
        for p in json.loads(pairs or "[]")[:1]:
            f = p["ours"]
            print("  Downloads folder:", "there," if os.path.isdir(f) else "missing,", "can save in it," if os.access(f, os.W_OK) else "can't save in it,",
                  f"{shutil.disk_usage(f).free // 10**9} GB free" if os.path.isdir(f) else "")
    jobs = c.execute("select state, attempt, max_attempts, error, result, progress_note from jobs where kind = 'grab' order by id desc limit 5").fetchall()
    print("  Newest downloads handed over:" if jobs else "  HolyArrs hasn't tried to hand over any download.")
    for state, n, most, err, result, note in jobs:
        try:
            r = json.loads(result or "{}")
        except ValueError:
            r = {}
        why = error(err) or clean(r.get("not_sent")) or ("waiting for free space" if r.get("space_wait") else "") or clean(note)
        print(f"   - {clean(state)}, try {n} of {most}" + (f": {why}" if why else ""))
except (sqlite3.Error, OSError) as e:
    print("  HolyArrs's records can't be read:", clean(e))
print("\nCopy everything from \"HolyArrs and qBittorrent check\" down to here to Claude.")
PY
}
main "$@"
