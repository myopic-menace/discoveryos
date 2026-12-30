"""Hard use, for tests/vm/run.py: hours of chatting and computer control, a full
drive, full memory, programs that crash, and power cuts at any moment.

What was asked and answered is written down out here, by the stand-in for
Ollama, so that after every fault the virtual computer's own chats can be
held against it: an answer that had arrived whole must still be there whole.
"""
import base64
import gzip
import http.server
import json
import random
import re
import shlex
import threading
import time

import fake_model
from machine import Trouble
from run import PW, desk, model_drives, signed_in

PORT = 8097
AI = "/home/test/.local/share/discovery/local-ai"
# An unfinished answer is written down every 20 s (app.rs, KEEP_EVERY), a finished one at once.
KEEP = 20
SLACK = 4


class Talk:
    """Ollama's stand-in: streams a long answer to every question Q<number>,
    word by word, and remembers when each word was sent."""

    def __init__(self, pace=0.05, words=120):
        self.pace, self.words = pace, words
        self.asked = {}      # number -> {"asked", "done", "sent": [(time, words so far)]}
        self.other = 0       # requests that were no question (warming up, titles)
        self.broken = False  # stop halfway, as an engine that crashes does
        me = self

        class Answers(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def send(self, body):
                b = body.encode()
                self.send_response(200)
                self.send_header("content-type", "application/json")
                self.send_header("content-length", str(len(b)))
                self.end_headers()
                self.wfile.write(b)

            def do_GET(self):
                m = fake_model.CHAT
                one = {"name": m, "model": m, "size": 1 << 30, "digest": m.encode().hex(), "modified_at": "2026-01-01T00:00:00Z",
                       "capabilities": ["completion"], "details": {"family": "qwen3", "parameter_size": "1.7B"}}
                if self.path in ("/api/tags", "/api/ps"):
                    self.send(json.dumps({"models": [one]}))
                elif self.path == "/api/version":
                    self.send('{"version":"0.40.0"}')
                else:
                    self.send("{}")

            def do_POST(self):
                d = json.loads(self.rfile.read(int(self.headers.get("content-length") or 0)) or b"{}")
                if self.path == "/api/show":
                    return self.send(json.dumps({"capabilities": ["completion"], "details": {"family": "qwen3"}, "model_info": {}}))
                if self.path != "/api/chat":
                    return self.send('{"done":true,"response":""}\n')
                last = (d.get("messages") or [{}])[-1]
                n = re.search(r"\bq(\d+)\b", last.get("content", "").lower()) if last.get("role") == "user" else None
                predict = (d.get("options") or {}).get("num_predict", -1)
                if not n or not d.get("stream", True) or 0 <= predict < 50:
                    me.other += 1
                    return self.send(json.dumps({"model": d.get("model"), "message": {"role": "assistant", "content": "Yes."}, "done": True, "done_reason": "stop"}) + "\n")
                try:
                    me.stream(self, int(n[1]), d.get("model"))
                except OSError:
                    pass  # the other side is gone

        class Many(http.server.ThreadingHTTPServer):
            daemon_threads = True

            def handle_error(self, *a):
                pass
        self.server = Many(("127.0.0.1", PORT), Answers)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def text(self, n, upto=None):
        w = [f"Answer {n} begins."] + [f"w{n}x{i}" for i in range(self.words)] + [f"Answer {n} ends."]
        return " ".join(w[:upto])

    def stream(self, out, n, model):
        e = self.asked[n] = {"asked": time.time(), "done": None, "sent": []}
        out.send_response(200)
        out.send_header("content-type", "application/x-ndjson")
        out.end_headers()
        parts = self.text(n).split(" ")
        for i, w in enumerate(parts):
            if self.broken and i == len(parts) // 2:
                out.connection.close()
                return
            out.wfile.write((json.dumps({"model": model, "message": {"role": "assistant", "content": (" " if i else "") + w}, "done": False}) + "\n").encode())
            out.wfile.flush()
            e["sent"].append((time.time(), i + 1))
            time.sleep(self.pace)
        out.wfile.write((json.dumps({"model": model, "message": {"role": "assistant", "content": ""}, "done": True, "done_reason": "stop"}) + "\n").encode())
        out.wfile.flush()
        e["done"] = time.time()


# Reads everything Local AI and DiscoveryOS keep, inside the virtual computer.
LOOK = r'''
import json, os, re
bad, asked, answers, n = [], set(), {}, 0
roots = ["/home/test/.local/share/discovery", "/home/test/.config/discovery", "/var/lib/discovery", "/home/test/.config/cosmic", "/etc"]
may_be_empty = ("lock", "stop", "ready", "asked", "seen", "marker")
for root in roots:
    for d, ds, fs in os.walk(root):
        if "/var/lib/discovery/" in d and ("/pacman" in d or "/top" in d or "/settings-history" in d): continue
        for f in fs:
            p = os.path.join(d, f)
            if os.path.islink(p) or not os.path.isfile(p): continue
            n += 1
            size = os.path.getsize(p)
            if f.endswith(".json"):
                try: v = json.load(open(p))
                except Exception as e:
                    bad.append("%s (%d bytes): %s" % (p, size, e)); continue
                if "/local-ai/chats/" in p: 
                    for m in v["msgs"]:
                        if m.get("user"): asked.add(m.get("text", ""))
                        # How many words of the answer are there, in their order.
                        for a in re.finditer(r"Answer (\d+) begins\.((?: w\1x\d+)*)( Answer \1 ends\.)?", m.get("text", "")):
                            w = a[2].split()
                            if w == ["w%sx%d" % (a[1], i) for i in range(len(w))]: answers[a[1]] = max(answers.get(a[1], 0), 3 + len(w) + (3 if a[3] else 0))
            elif size == 0 and root.startswith("/home") and not any(w in f for w in may_be_empty): bad.append("empty: " + p)
            if ".tmp" in f and root != "/etc": bad.append("left over: " + p)
kept = {}
for p in FILES:
    try: kept[p] = open(p).read()
    except OSError as e: kept[p] = "GONE " + str(e)
print(json.dumps({"bad": bad, "asked": sorted(asked), "answers": answers, "files": n, "kept": kept}))
'''

# What somebody had before: none of it may change or go.
MINE = {
    "projects/pgarden/project.json": json.dumps({"id": "pgarden", "name": "The garden", "color": 2, "instructions": "Beds are 4 by 8 feet.", "created": 5}),
    "projects/pgarden/files/plan.txt": "tomatoes by the south wall\n" * 400,
    "chats/cold.json": json.dumps({"id": "cold", "title": "Raised beds", "project": "pgarden", "msgs": [{"user": True, "text": "What goes where?"}, {"text": "Peas in spring."}], "created": 5, "updated": 1790000000, "pinned": True}),
    "memory.json": json.dumps([{"text": "Allergic to walnuts", "when": 5}]),
    "schedules.json": "[]",
}
PREFS = {"default_model": fake_model.CHAT, "about": "I grow tomatoes.", "keep_days": 0, "shortcut_added": True, "words_shortcut_added": True}


def ready(r, talk, **prefs):
    """This build installed, signed in by itself, with Local AI set up and opening at every sign-in."""
    r.install(autologin=True)
    r.boot()
    r.make_files()
    r.fetch_upgrade()
    new = r.stage()
    r.restart()
    r.check(r.version() == new, f"this build runs ({r.build()})")
    r.m.run("systemctl disable --now ollama.service ollama.socket")
    unit = ("[Unit]\\nDescription=Stand-in for Ollama\\n[Socket]\\nListenStream=127.0.0.1:11434\\n[Install]\\nWantedBy=sockets.target\\n",
            f"[Unit]\\nDescription=Stand-in for Ollama\\nRequires=fake-ollama.socket\\n[Service]\\nExecStart=/usr/lib/systemd/systemd-socket-proxyd 10.0.2.2:{PORT}\\n")
    r.m.ok(f"printf '{unit[0]}' > /etc/systemd/system/fake-ollama.socket; printf '{unit[1]}' > /etc/systemd/system/fake-ollama.service; systemctl daemon-reload; systemctl enable --now fake-ollama.socket; curl -fsS --retry 9 --retry-all-errors 127.0.0.1:11434/api/version")
    for f, text in {**MINE, "prefs.json": json.dumps({**PREFS, **prefs})}.items():
        r.m.ok(f"mkdir -p $(dirname {AI}/{f}) && printf %s {shlex.quote(text)} > {AI}/{f}")
    auto = "/home/test/.config/autostart/try-local-ai.desktop"
    r.m.ok(f"mkdir -p {auto.rsplit('/', 1)[0]}; printf '[Desktop Entry]\\nType=Application\\nName=Local AI\\nExec=sh -c \"local-ai > /tmp/local-ai.log 2>&1\"\\n' > {auto}; chown -R test:test /home/test/.local /home/test/.config; sync")
    r.m.run("systemctl mask --runtime sleep.target suspend.target")
    r.talk, r.n, r.whole, r.losses = talk, 0, {}, []


def window_up(r, wait=150):
    """Local AI's window is there (it opens at sign-in), with the keyboard in it."""
    end = time.time() + wait * r.m.slow
    while time.time() < end:
        if desk(r, "pgrep -u test -x local-ai >/dev/null && pgrep -u test cosmic-panel >/dev/null")[0] == 0:
            time.sleep(9)
            return
        time.sleep(1.5)
    r.m.shot("no-window")
    print(r.m.run("cat /tmp/local-ai.log; journalctl -b -p warning --no-pager | tail -40; coredumpctl --no-pager | tail")[1])
    raise Trouble("Local AI's window did not come up")


def ask(r, wait=40):
    """Type a question. True once the engine has it."""
    r.n += 1
    n = r.n
    r.m.type(f"q{n} please\n")
    end = time.time() + wait * r.m.slow
    while time.time() < end and n not in r.talk.asked:
        time.sleep(0.2)
    if n not in r.talk.asked:
        r.m.shot(f"unasked-{n}")
    return n in r.talk.asked


def answered(r, n=None, wait=120):
    n = n or r.n
    end = time.time() + wait * r.m.slow
    while time.time() < end and not r.talk.asked.get(n, {}).get("done"):
        time.sleep(0.2)
    return bool(r.talk.asked.get(n, {}).get("done"))


def look(r, note, cut=None):
    """Everything saved reads back, nothing that was there is gone, and each
    answer is there as far as it had come. `cut`: when the power went."""
    files = [f"{AI}/{f}" for f in MINE] + [f"{AI}/prefs.json", "/home/test/Documents/letter.txt"]
    r.m.ok(f"cat > /run/look.py <<'END'\n{LOOK.replace('FILES', repr(files))}\nEND")
    got = json.loads(r.m.ok("python3 -I /run/look.py", wait=200))
    r.expect(not got["bad"], f"every saved file is whole {note} ({got['files']} files) {got['bad']}")
    for f, text in MINE.items():
        r.expect(got["kept"][f"{AI}/{f}"] == text, f"{f} is as it was {note}")
    try:
        prefs = json.loads(got["kept"][f"{AI}/prefs.json"])
    except ValueError:
        prefs = {}
    r.expect(all(prefs.get(k) == v for k, v in PREFS.items()), f"the settings are as they were {note}")
    asked = set(got["asked"])
    lost = []
    for n, e in r.talk.asked.items():
        end = cut or time.time()
        if e["asked"] > end:
            continue
        if n in r.whole and r.whole[n] == "given up":
            continue
        have, whole = got["answers"].get(str(n), 0), len(r.talk.text(n).split(" "))
        should = max([w for t, w in e["sent"] if t < end - (SLACK if e["done"] and e["done"] < end - SLACK else KEEP + SLACK)], default=0)
        if f"q{n} please" not in asked and e["asked"] < end - SLACK:
            lost.append(f"question {n} is gone")
        if have < should:
            lost.append(f"answer {n} has {have} of {should} words")
        if n not in r.whole and cut:
            # What a cut took is known now; from here on it has to stay as it is.
            r.whole[n] = "given up" if have < whole else "whole"
    r.expect(not lost, f"every question and answer is there {note} ({len(r.talk.asked)} asked) {lost}")
    return got


def crashes(r, note):
    """No program of ours or of the desktop fell over by itself."""
    out = r.m.run("coredumpctl list -b --no-pager --no-legend 2>/dev/null | grep -v 'No coredumps'; journalctl -b --no-pager -o cat | grep -E \"panicked at|Oops|BUG:|BTRFS (error|critical)\" | head -20")[1].strip()
    r.expect(not out, f"nothing crashed {note} {out[:1500]}")


# --------------------------------------------------------------- situations

def s_ai_cuts(r):
    """The power goes at any moment while Local AI chats, saves and starts: again and again."""
    ready(r, Talk())
    rng = random.Random(r.a.seed)
    r.m.off()
    end = r.t0 + r.a.minutes * 60
    cuts = 0
    while time.time() < end or cuts < 3:
        r.m.start()
        r.m.up(password=PW)
        window_up(r)
        look(r, f"after cut {cuts}", cut=r.cut if cuts else None)
        crashes(r, f"after cut {cuts}")
        if cuts % 6 == 5:
            r.settled()
            r.network = True
            r.files_ok(f"after cut {cuts}")
            r.healthy(f"after cut {cuts}")
        kind = ("answer", "end", "start", "between")[cuts % 4]
        if kind == "start":
            # Off again as soon as it starts: somewhere between the drive's lock and the open window.
            ask(r) and answered(r)
            r.m.off()
            r.m.start()
            r.m.wait_for("@ASK", wait=200)
            time.sleep(3)
            r.m.type(PW + "\n")
            wait = rng.uniform(0.5, 45)
            time.sleep(wait)
        else:
            for _ in range(rng.randint(0, 2)):
                ask(r) and answered(r)
            r.expect(ask(r), "a question can be asked")
            if kind == "answer":
                wait = rng.uniform(0, 7)
                time.sleep(wait)
            else:
                answered(r)
                wait = rng.uniform(0, 1.5) if kind == "end" else rng.uniform(3, 12)
                time.sleep(wait)
        r.m.pull_plug()
        r.cut = time.time()
        cuts += 1
        r.say(f"cut {cuts}: {wait:.1f} s into '{kind}'")
    r.m.start()
    r.m.up(password=PW)
    window_up(r)
    r.settled()
    look(r, "at the end", cut=r.cut)
    r.network = True
    r.healthy(f"after {cuts} power cuts")
    r.files_ok(f"after {cuts} power cuts")
    r.m.shot("end")


def s_start_cuts(r):
    """The power goes while the computer starts, also at the first start after an update."""
    ready(r, Talk())
    r.m.ok("rm -f /home/test/.config/autostart/try-local-ai.desktop")
    rng = random.Random(r.a.seed)
    end = r.t0 + r.a.minutes * 60
    n = 0
    while time.time() < end or n < 2:
        new = r.stage()
        old = r.version()
        r.m.off()
        cuts = rng.randint(1, 2)
        for _ in range(cuts):
            r.m.start()
            r.m.wait_for("@ASK", wait=240)
            time.sleep(3)
            r.m.type(PW + "\n")
            wait = rng.uniform(0.3, 40)
            time.sleep(wait)
            r.m.pull_plug()
            n += 1
            r.say(f"cut {n}: {wait:.1f} s after the password, at the first start of an update")
        r.boot()
        r.files_ok(f"after cut {n}")
        r.expect(r.version() == new, f"the update still starts after {cuts} cut(s) (runs {r.version()}, before {old})")
        r.healthy(f"after cut {n}")
        look(r, f"after cut {n}")
        crashes(r, f"after cut {n}")
        print(r.m.run("/var/tmp/up/discovery cleanup --after-boot; ls /run/discovery/top/@sys /efi/EFI/Linux; df -h / /efi", wait=300)[1])


def s_ai_full(r):
    """The drive fills up while Local AI chats, stays full through a power cut, and gets room again."""
    ready(r, Talk())
    r.restart(settle=False)
    window_up(r)
    r.check(ask(r) and answered(r), "a first answer")
    fill = ("cd /var/tmp; for s in 4096 1024 256 64 16 4 1; do i=0; while fallocate -l ${s}M filler.$s.$i 2>/dev/null; do i=$((i+1)); done; done;"
            " i=0; while [ $i -lt 4000 ] && head -c 200000 /dev/urandom > filler.s.$i 2>/dev/null; do i=$((i+1)); done; sync; df -h / | tail -1; btrfs filesystem usage / | head -12")
    print(r.m.run(fill, wait=600)[1])
    for i in range(4):
        r.expect(ask(r), "with a full drive a question can still be asked")
        answered(r)
        time.sleep(2)
        r.m.shot(f"full-{i}")
    r.expect(desk(r, "pgrep -u test -x local-ai >/dev/null")[0] == 0, "Local AI is still open")
    # What was asked on the full drive may not be on it. What was there before must be.
    text = r.m.run(f"cat {AI}/chats/*.json")[1]
    r.expect(r.talk.text(1) in text, "the answer from before is untouched")
    print("saved while full:", [n for n in r.talk.asked if r.talk.text(n) in text])
    # Room again: the next answer brings everything still in the window with it.
    r.m.ok("rm -f /var/tmp/filler*; sync", wait=300)
    r.expect(ask(r) and answered(r), "with room again a question can be asked")
    time.sleep(3)
    look(r, "after room was made")
    # Full again, and the power goes.
    print(r.m.run(fill, wait=600)[1])
    ask(r)
    time.sleep(3)
    r.m.shot("full-again")
    r.m.pull_plug()
    r.whole[r.n] = "given up"  # there may have been no room for it
    r.m.start()
    r.m.up(password=PW)
    window_up(r)
    r.m.shot("started-full")
    look(r, "after a power cut on a full drive")
    r.m.ok("rm -f /var/tmp/filler*; sync", wait=300)
    r.restart(settle=False)
    window_up(r)
    r.expect(ask(r) and answered(r), "and all is well with room again")
    time.sleep(3)
    look(r, "at the end")
    r.settled()
    r.network = True
    r.healthy("at the end")


HOG = "import time\nb=[]\nwhile True:\n    b.append(bytearray(__import__('os').urandom(1<<20))*8)\n    time.sleep(0.004)\n"


PORTALS = {"xdg-desktop-portal": "org.freedesktop.portal.Desktop", "xdg-desktop-portal-cosmic": "org.freedesktop.impl.portal.desktop.cosmic"}


def s_ai_crashes(r):
    """Programs are killed under Local AI, memory runs out, the engine dies halfway: chats stay, and it all comes back."""
    ready(r, Talk())
    r.restart()
    window_up(r)

    def back(note):
        """The window again, by hand if it was the one that was killed."""
        if desk(r, "pgrep -u test -x local-ai >/dev/null")[0] != 0:
            desk(r, "(setsid local-ai > /tmp/local-ai.log 2>&1 &)")
        window_up(r)
        r.expect(ask(r), f"it answers again {note}")
        answered(r)
        time.sleep(3)
        look(r, note)

    end = r.t0 + r.a.minutes * 60
    rng = random.Random(r.a.seed)
    rounds = 0
    while rounds < 1 or time.time() < end:
        rounds += 1
        for _ in range(4):
            ask(r)
            time.sleep(rng.uniform(0, 7))
            r.m.ok("pkill -KILL -u test -x local-ai")
            # A kill is a cut for the window: what it had not written is gone.
            look(r, "after Local AI was killed", cut=time.time())
            back("after Local AI was killed")
        # The engine goes away halfway through an answer.
        r.talk.broken = True
        ask(r)
        time.sleep(9)
        r.talk.broken = False
        r.m.shot("engine-gone")
        r.whole[r.n] = "given up"
        text = r.m.run(f"cat {AI}/chats/*.json")[1]
        half = r.talk.text(r.n, len(r.talk.asked[r.n]["sent"]) - 2)
        r.expect(half in text, "what the engine wrote before it died is kept")
        back("after the engine died halfway")
        r.m.ok("systemctl stop fake-ollama.socket fake-ollama.service")
        r.m.type("are you there\n")
        time.sleep(8)
        r.m.shot("no-engine")
        r.m.ok("systemctl start fake-ollama.socket")
        back("after the engine was gone for a while")
        for prog in ("cosmic-panel", "cosmic-bg", "pipewire", "wireplumber", "xdg-desktop-portal", "xdg-desktop-portal-cosmic", "cosmic-settings-daemon", "cosmic-notifications"):
            ask(r)
            code = r.m.run(f"pkill -KILL -u test -f '(^|/){prog}( |$)'")[0]
            time.sleep(4)
            if prog in PORTALS:
                # These start when a program asks for them, not before.
                desk(r, f"gdbus call --session --dest {PORTALS[prog]} --object-path /org/freedesktop/portal/desktop --method org.freedesktop.DBus.Peer.Ping")
            up = r.m.run(f"pgrep -u test -f '(^|/){prog}( |$)'")[0] == 0
            r.expect(up or code != 0, f"{prog} comes back after it was killed" + (" (it was not running)" if code else ""))
            answered(r)
            if not ask(r):
                # COSMIC takes the keyboard from the window when its panel starts again: a click gives it back.
                r.say(f"({prog}: the window had no keyboard until it was clicked)")
                r.m.click_low()
                r.expect(ask(r), f"it takes the next question after {prog} was killed")
            answered(r)
        look(r, "after the desktop's parts were killed")
        # Memory runs out. Something has to go, and it should be the program that took it all.
        ask(r)
        r.m.ok(f"install -o test /dev/stdin /run/hog.py <<'END'\n{HOG}\nEND")
        desk(r, "(setsid python3 -I /run/hog.py > /tmp/hog.log 2>&1 &)")
        t = time.time()
        while time.time() - t < 400:
            time.sleep(5)
            try:
                if r.m.run("pgrep -f hog.py", wait=60)[0] != 0:
                    break
            except Trouble as e:
                r.say(f"(no answer for a minute: {e})")
        took = int(time.time() - t)
        r.m.shot("after-hog")
        print(r.m.run("free -m; journalctl -b --no-pager -o short | grep -iE 'oom|killed process|out of memory' | tail -12")[1])
        r.expect(took < 300, f"the program that takes all memory is stopped, after {took} s")
        r.expect(desk(r, "pgrep -u test cosmic-panel >/dev/null && pgrep -u test -x local-ai")[0] == 0, "the desktop and Local AI are still there")
        r.m.run("pkill -KILL -f hog.py")
        back("after memory ran out")
        # The desktop itself falls over: back at the sign-in screen, or signed in again.
        ask(r)
        time.sleep(3)
        r.m.ok("pkill -KILL -u test -x cosmic-comp")
        gone = time.time()
        time.sleep(25)
        r.m.shot("desktop-gone")
        look(r, "after the desktop fell over", cut=gone)
        r.expect(r.m.run("systemctl is-active display-manager greetd | grep -qx active")[0] == 0, "the sign-in screen is back")
        print(r.m.run("loginctl list-sessions --no-pager; ps -eo user,comm | grep -E 'cosmic|greet' | sort | uniq -c | head -30")[1])
        r.restart(settle=False)
        window_up(r)
        back("after a restart")
    r.settled()
    r.network = True
    r.healthy("at the end")


MEM = ("for p in local-ai cosmic-comp cosmic-panel cosmic-session pipewire discovery; do for i in $(pgrep -x $p); do"
       " echo $p $i $(awk '/^(Pss|SwapPss):/{s+=$2} END{print s}' /proc/$i/smaps_rollup 2>/dev/null) $(ls /proc/$i/fd 2>/dev/null | wc -l) $(ls /proc/$i/task 2>/dev/null | wc -l); done; done;"
       f" echo avail - $(awk '/MemAvailable/{{print $2}}' /proc/meminfo) 0 0; echo used - $(df -k --output=used / | tail -1) 0 0; echo mine - $(du -sk {AI} | cut -f1) 0 0; echo runtime - $(du -sk /run/user/1000 --exclude=doc 2>/dev/null | cut -f1) 0 0; echo log - $(du -sk /var/log/journal | cut -f1) 0 0")


def memory(r):
    """Per program: KB in memory, open files, threads."""
    m = {}
    for i in r.m.ok(MEM, wait=200).splitlines():
        w = i.split()
        if len(w) == 5 and w[2].isdigit():
            a = m.setdefault(w[0], [0, 0, 0])
            a[0] += int(w[2])
            a[1] += int(w[3])
            a[2] += int(w[4])
    return m


def told(m):
    return ", ".join(f"{k} {v[0] / 1024:.0f} MB" + (f" {v[1]} files {v[2]} threads" if v[1] else "") for k, v in m.items())


def grew(r, rows):
    # The first quarter is for warming up.
    a, b = rows[len(rows) // 4], rows[-1]
    hours = max((b[0] - a[0]) / 3600, 0.1)
    for prog in ("local-ai", "cosmic-comp", "cosmic-panel"):
        if prog in a[2] and prog in b[2]:
            x, y = a[2][prog], b[2][prog]
            # COSMIC 1.12.0 keeps about 4 MB for each window opened, but only when it
            # draws without a graphics card, as here (desk-leaks, Dec 30 2026).
            r.expect((y[0] - x[0]) / 1024 / hours < (400 if prog == "cosmic-comp" else 40), f"{prog} grew by {(y[0] - x[0]) / 1024 / hours:.0f} MB an hour ({x[0] // 1024} to {y[0] // 1024} MB)")
            r.expect(y[1] - x[1] < 40 and y[2] - x[2] < 20, f"{prog} keeps no files or threads open: {x[1:]} to {y[1:]}")


def s_ai_long(r):
    """Hours of chatting without a pause: memory, open files and the drive must not grow without end."""
    ready(r, Talk(pace=0.03, words=350))
    r.restart()
    window_up(r)
    end = r.t0 + r.a.minutes * 60
    rows, last, asked = [], 0, 0
    pids = r.m.run("pgrep -x local-ai; pgrep -x cosmic-comp")[1]
    misses = 0
    while time.time() < end or len(rows) < 3:
        if not ask(r):
            misses += 1
            r.expect(misses < 3, f"question {r.n} was taken")
            if misses >= 3:
                break
            continue
        answered(r)
        asked += 1
        time.sleep(1)
        if asked % 25 == 0:
            # A new chat, by its shortcut.
            r.m.key("ctrl", "n")
            time.sleep(2)
        if time.time() - last > 600:
            last = time.time()
            rows.append((time.time() - r.t0, asked, memory(r)))
            r.say(f"{asked} answers; " + told(rows[-1][2]))
            r.m.shot(f"hour-{len(rows)}")
    r.expect(r.m.run("pgrep -x local-ai; pgrep -x cosmic-comp")[1] == pids, "Local AI and the desktop are the same that began")
    look(r, f"after {asked} answers")
    crashes(r, "in all that time")
    grew(r, rows)
    r.settled()
    r.network = True
    r.healthy("at the end")


BLOBS = r"""cd /var/lib/ollama/blobs 2>/dev/null || exit 0
for b in sha256-*; do case "$b" in *partial*|'sha256-*') continue ;; esac; s=$(sha256sum "$b" | cut -d' ' -f1); [ "sha256-$s" = "$b" ] || echo "DAMAGED $b $(stat -c '%s %b' "$b")"; done
find /var/lib/ollama/manifests -type f -size 0 -printf 'EMPTY %p\n'"""


def s_ai_downloads(r):
    """The power goes, or the engine is killed, while a model comes in and right after: the next try finishes it, and nothing broken passes for whole."""
    r.install(autologin=True)
    r.boot()
    r.make_files()
    r.fetch_upgrade()
    r.stage()
    r.restart()
    r.m.ok("pacman -Sy --noconfirm --needed ollama >/tmp/pac.log 2>&1 || { tail -20 /tmp/pac.log; false; }", wait=600)
    share = json.dumps({"files": True, "folders": ["Documents"]})
    r.m.ok(f"systemctl enable --now ollama.service; install -d -o test -g test /home/test/.config/discovery; printf %s {shlex.quote(share)} > /home/test/.config/discovery/ai.json; echo 'The tomatoes go in mid May.' > /home/test/Documents/garden.txt; chown -R test:test /home/test; sync")
    get = "rm -f /tmp/get.done; (discovery ai index --get > /tmp/get.log 2>&1; echo $? > /tmp/get.done) > /dev/null 2>&1 &"
    done = lambda: r.m.run("cat /tmp/get.done 2>/dev/null")[1].strip()  # noqa: E731

    def finish(note):
        """The same button again, until it is there."""
        for _ in range(3):
            desk(r, get)
            for _ in range(400):
                if done():
                    break
                time.sleep(1)
            if done() == "0":
                break
            r.say(f"(again: {r.m.run('tail -c 400 /tmp/get.log')[1]})")
            time.sleep(10)
        r.expect(done() == "0", f"the download finishes {note} " + r.m.run("tail -c 400 /tmp/get.log")[1])
        whole(note)

    def whole(note):
        broken = r.m.run(BLOBS, wait=300)[1].strip()
        r.expect(not broken, f"no model on the drive is damaged {note} {broken}")
        code, out = desk(r, "discovery ai index find when do the tomatoes go out", wait=200)
        r.expect(code == 0 and "garden.txt" in out, f"the search finds the file {note}" + ("" if code == 0 and "garden.txt" in out else " " + out[-600:]))

    def fresh():
        r.m.ok("systemctl start ollama; for n in $(seq 40); do ollama list >/dev/null 2>&1 && break; sleep 1; done; ollama rm embeddinggemma 2>/dev/null; true", wait=100)
        desk(r, "discovery ai index forget")
        r.m.ok("sync")

    t = time.time()
    finish("the first time")
    takes = time.time() - t
    r.say(f"a whole download and its first use take {takes:.0f} s")
    rng = random.Random(r.a.seed)
    end = r.t0 + r.a.minutes * 60
    n = 0
    while time.time() < end or n < 2:
        fresh()
        n += 1
        desk(r, get)
        if n % 3 == 0:
            wait = rng.uniform(1, takes * 0.6)
            time.sleep(wait)
            r.m.run("pkill -KILL -x ollama")
            r.say(f"{n}: the engine was killed {wait:.1f} s into it")
            time.sleep(12)
        else:
            if n % 3 == 1:
                wait = rng.uniform(1, takes * 0.7)
                time.sleep(wait)
            else:
                for _ in range(400):
                    if done():
                        break
                    time.sleep(0.2)
                wait = rng.uniform(0, 4)
                time.sleep(wait)
            r.m.pull_plug()
            r.say(f"{n}: the power went {wait:.1f} s " + ("into it" if n % 3 == 1 else "after it said it was done"))
            r.boot(settle=False)
            r.m.ok("for n in $(seq 60); do ollama list >/dev/null 2>&1 && break; sleep 1; done", wait=100)
            if n % 3 == 2:
                r.expect("embeddinggemma" in r.m.run("ollama list")[1], "what was said to be there is there")
                whole("after a power cut right after")
        finish(f"after fault {n}")
    r.files_ok("at the end")
    r.settled()
    r.healthy("at the end")


def s_ai_hands(r):
    """Hours of using the computer: the same job again and again, each time to its end, with memory that doesn't grow."""
    model = fake_model.Model()
    r.install(autologin=True)
    r.boot()
    r.fetch_upgrade()
    r.stage()
    r.restart()
    signed_in(r)
    prefs = {**PREFS, "computer": True, "computer_model": fake_model.EYES, "computer_deaf": True}
    r.m.ok(f"install -d -o test -g test /home/test/.local/share/discovery {AI} && printf '%s' {shlex.quote(json.dumps(prefs))} > {AI}/prefs.json && chown test:test {AI}/prefs.json")
    r.m.ok("pacman -Sy --noconfirm --needed ydotool >/tmp/pac.log 2>&1 || { tail -20 /tmp/pac.log; false; }", wait=300)
    r.m.ok("echo uinput > /etc/modules-load.d/uinput.conf; echo 'KERNEL==\"uinput\", SUBSYSTEM==\"misc\", TAG+=\"uaccess\", OPTIONS+=\"static_node=uinput\"' > /etc/udev/rules.d/43-uinput.rules; udevadm control --reload-rules; modprobe uinput; udevadm trigger --name-match=uinput; udevadm settle")
    r.m.run("systemctl disable --now ollama.service ollama.socket; systemctl mask --runtime sleep.target suspend.target")
    r.m.ok(f"systemd-run --unit=fake-ollama --property=Restart=always systemd-socket-activate -l 127.0.0.1:11434 /usr/lib/systemd/systemd-socket-proxyd 10.0.2.2:{fake_model.PORT}; sleep 2; curl -fsS 127.0.0.1:11434/api/version")
    desk(r, "gdbus call --session --dest org.freedesktop.impl.portal.PermissionStore --object-path /org/freedesktop/impl/portal/PermissionStore --method org.freedesktop.impl.portal.PermissionStore.SetPermission screenshot true screenshot '' \"['yes']\"")
    desk(r, "(setsid local-ai > /tmp/local-ai.log 2>&1 &)")
    time.sleep(12)
    pids = r.m.run("pgrep -x cosmic-comp; pgrep -xo local-ai")[1]

    def until(good, seconds):
        end = time.time() + seconds * r.m.slow
        while time.time() < end and not good():
            time.sleep(0.5)
        return good()
    end = r.t0 + r.a.minutes * 60
    rows, last, jobs, bad = [], 0, 0, 0
    while time.time() < end or jobs < 2:
        jobs += 1
        model.told, model.steps, model.saw = [], [], []
        r.m.type(f"job {jobs}: open {model.page} in firefox and click each square, then type the words\n")
        good = until(lambda: model.steps and model.steps[-1]["action"] == "key", 300)
        time.sleep(5)
        if good:
            r.m.type("go ahead\n")
            good = until(lambda: any(s["action"] == "done" for s in model.steps), 90)
        typed = [t["typed"] for t in model.told if "typed" in t]
        good = good and typed == [fake_model.WORDS]
        if not good:
            bad += 1
            r.m.shot(f"job-{jobs}")
            print("told:", model.told, "\nsteps:", model.steps[-4:], r.m.run("tail -c 1500 /tmp/local-ai.log")[1])
            r.expect(False, f"job {jobs} reached its end")
            if bad >= 4:
                break
        time.sleep(6)
        # Closed again, as a person would, so that each job starts alike.
        desk(r, "pkill -u test zen; pkill -u test firefox; sleep 3")
        if jobs % 5 == 0:
            r.m.key("ctrl", "n")
            time.sleep(2)
        if time.time() - last > 600:
            last = time.time()
            rows.append((time.time() - r.t0, jobs, memory(r)))
            r.say(f"{jobs} jobs; " + told(rows[-1][2]))
    r.expect(r.m.run("pgrep -x cosmic-comp; pgrep -xo local-ai")[1] == pids, "Local AI and the desktop are the same that began")
    crashes(r, "in all that time")
    grew(r, rows)
    print(r.m.run("ls /tmp /run/user/1000 | head -60; du -sh /tmp /run/user/1000")[1])


EXTRAS = "/home/test/.local/share/discovery/local-ai-addons"


def s_ai_moves(r):
    """The power goes at any moment of moving the models to another folder and back, and right after: none is ever lost or damaged."""
    mine, names, _, answers, _ = model_drives(r, ["big"])
    # Typed by the person, so that the voices go along; sudo asks nothing here.
    r.m.ok("echo 'test ALL=(ALL) NOPASSWD: ALL' > /etc/sudoers.d/zz-test; chmod 440 /etc/sudoers.d/zz-test")

    def move(to):
        code, out = r.m.run(f"runuser -l test -c \"discovery ai models move '{to}'\" 2>&1 | tail -c 900; exit ${{PIPESTATUS[0]}}", wait=600)
        r.check(code == 0 and "stayed where" not in out, f"moving to {to}: {out[-500:]}")
    # Voices and picture makers go along: many files, small and large.
    r.m.ok(f"""mkdir -p {EXTRAS}/voices/lib && cd {EXTRAS}/voices && for n in $(seq 400); do head -c $((n * 97)) /dev/urandom > lib/f$n; done
        head -c 400M /dev/urandom > model.bin; chown -R test:test /home/test/.local; sync""", wait=200)
    sums = f"cd {EXTRAS}/ && find . -type f | sort | xargs sha256sum | sha256sum"
    extras = r.m.ok(sums, wait=200).strip()
    r.m.ok("mkdir -p /run/media/test/Big && mount /dev/disk/by-id/virtio-big /run/media/test/Big && mkdir '/run/media/test/Big/AI Models' && chown -R test:test /run/media/test/Big; install -d -o test -g test '/home/test/My models'")
    t = time.time()
    move("/run/media/test/Big/AI Models")
    takes = time.time() - t
    r.say(f"a whole move takes {takes:.0f} s")

    def whole(note):
        has = names()
        if has != mine:
            r.say(f"(the first answer {note}: {str(has)[:300]})")
            time.sleep(20)
            has = names()
        r.expect(has == mine, f"every model is there {note}: {has}")
        bad = r.m.run(r"""for d in '/mnt/Big/AI Models/Ollama' '/home/test/My models/Ollama' /var/lib/ollama; do [ -d "$d" ] || continue
            for b in "$d"/blobs/sha256-*; do n=${b##*/}; [ -f "$b" ] && [ ${#n} = 71 ] || continue; s=$(sha256sum "$b" | cut -d' ' -f1); [ "sha256-$s" = "$n" ] || echo "DAMAGED $b $(stat -c '%s %b' "$b")"; done
            find "$d/manifests" -type f -size 0 -printf 'EMPTY %p\n' 2>/dev/null; done""", wait=500)[1].strip()
        r.expect(not bad, f"no model is damaged {note} {bad}")
        now = r.m.run(sums, wait=200)[1].strip()
        r.expect(now == extras, f"the voices are whole {note}" + ("" if now == extras else " " + r.m.run(f"ls -la {EXTRAS} {EXTRAS}/ '/mnt/Big/AI Models' '/home/test/My models'")[1]))
    whole("after the first move")
    places = ["/home/test/My models", "/mnt/Big/AI Models"]
    rng = random.Random(r.a.seed)
    end = r.t0 + r.a.minutes * 60
    n = 0
    while time.time() < end or n < 2:
        to = places[n % 2]
        n += 1
        r.m.run("rm -f /tmp/move.done")
        r.m.tell(f"(runuser -l test -c \"discovery ai models move '{to}'\" > /tmp/move.log 2>&1 < /dev/null; echo $? > /tmp/move.done) > /dev/null 2>&1 &")
        if n % 3 == 0:
            for _ in range(600):
                if r.m.run("cat /tmp/move.done 2>/dev/null")[1].strip():
                    break
                time.sleep(0.2)
            wait = rng.uniform(0, 4)
            note = "after it said it was done"
        else:
            wait = rng.uniform(0.5, takes * 1.2)
            note = "into it"
        time.sleep(wait)
        r.m.pull_plug()
        r.say(f"{n}: the power went {wait:.1f} s {note}")
        r.boot(settle=False)
        whole(f"after cut {n}")
        move(to)
        whole(f"after move {n} was done again")
        answers(f"after move {n}")
    r.settled()
    r.healthy("at the end")


def card_memory(r):
    """MB that QEMU holds besides the guest's own memory: with a graphics card that draws, its pictures are there."""
    maps, size = [], 0
    with open(f"/proc/{r.m.proc.pid}/smaps") as f:
        for line in f:
            w = line.split()
            if w[0] == "Size:":
                size = int(w[1])
            elif w[0] == "Rss:":
                maps.append((size, int(w[1])))
    return sum(x[1] for x in sorted(maps)[:-1]) / 1024


def s_desk_leaks(r):
    """Which everyday step makes the desktop's own program grow? Each is done many times, with its memory before and after."""
    r.install(autologin=True)
    r.boot()
    r.fetch_upgrade()
    r.stage()
    r.m.off()
    theme = ".config/cosmic/com.system76.CosmicTheme.Dark/v2/frosted_windows"
    editor = "(setsid timeout 4 cosmic-edit > /tmp/a.log 2>&1); sleep 1"
    steps = [
        ("nothing", "true", "sleep 4"), ("a see-through window", "true", editor), ("a solid window", "false", editor),
        ("a see-through window again", "true", editor), ("Local AI's window", "true", "(setsid timeout 5 local-ai > /tmp/a.log 2>&1); sleep 1"),
        ("a picture of the screen", "true", "rm -rf /tmp/pic; mkdir -p /tmp/pic; timeout 30 cosmic-screenshot --interactive=false --notify=false --save-dir /tmp/pic >/dev/null; sleep 1"),
    ]
    for card in (False, True):
        r.m.graphics = card
        r.boot()
        signed_in(r)
        r.m.run("systemctl mask --runtime sleep.target suspend.target")
        desk(r, "gdbus call --session --dest org.freedesktop.impl.portal.PermissionStore --object-path /org/freedesktop/impl/portal/PermissionStore --method org.freedesktop.impl.portal.PermissionStore.SetPermission screenshot true screenshot '' \"['yes']\"")
        with_card = "with a graphics card" if card else "without a graphics card"
        r.say(f"{with_card}: {r.m.run('pacman -Q cosmic-comp mesa 2>/dev/null')[1].split()}, see-through: {desk(r, 'cat ' + theme)[1].strip()}")
        time.sleep(120)
        for name, glass, cmd in steps:
            desk(r, f"printf {glass} > {theme}.new && mv {theme}.new {theme}")
            for _ in range(5):  # warm
                desk(r, cmd, wait=60)
            seen = []
            for _ in range(3):
                seen.append((memory(r)["cosmic-comp"][0] / 1024, card_memory(r)))
                for _ in range(12):
                    desk(r, cmd, wait=60)
            seen.append((memory(r)["cosmic-comp"][0] / 1024, card_memory(r)))
            r.say(f"{with_card}, {name}: cosmic-comp {(seen[-1][0] - seen[0][0]) / 36:+.2f} MB each time {[round(a) for a, _ in seen]}, the card {(seen[-1][1] - seen[0][1]) / 36:+.2f} MB each time {[round(b) for _, b in seen]}")
        r.m.off()
    r.m.graphics = False


# Files a cut must not leave empty: those with something in them before.
FILES = ("find /etc /home/test /var/lib/discovery /var/lib/pacman/local /var/lib/flatpak/repo/config /efi -xdev -type f {} "
         "-not -path '*/.cache/*' -not -path '*/.zen/*' -not -name '*.log' -not -name '*.lock' -not -name '*-wal' 2>/dev/null | sort")

# What people do besides Local AI: a name, the command (test: = as the person), and what undoes it.
DOINGS = [
    ("a look", "test:discovery look skyglass; discovery look moonstone", ""),
    ("icons", "test:discovery icons nebula; discovery icons starlight", ""),
    ("the unlock screen", "discovery unlock-screen koi && discovery unlock-screen orbit", ""),
    ("switches", "export SUDO_USER=test; for s in weekly-updates scheduler power-saver hotspot-updates sign-in-once; do discovery $s off; discovery $s on; done", ""),
    ("AppArmor", "discovery apparmor off; discovery apparmor on", ""),
    ("read-only", "discovery read-only off && discovery read-only on", ""),
    ("startup files made again", "discovery read-only --run mkinitcpio -P", ""),
    ("installing a program", "pacman -Sy --noconfirm cowsay lolcat tree", "pacman -Rns --noconfirm cowsay lolcat tree"),
    ("removing a program", "pacman -Sy --noconfirm --needed figlet; pacman -Rns --noconfirm figlet", ""),
    ("undoing an install", "pacman -Sy --noconfirm --needed sl; discovery undo", "discovery update --cancel; pacman -Rns --noconfirm sl"),
    ("keeping a version", "discovery pin Kept; discovery unpin 1", ""),
    ("a backup", "head -c 150M /dev/urandom > /home/test/Documents/big.bin; discovery backup now", ""),
    ("an earlier copy", "SUDO_USER=test discovery history /home/test/Documents/letter.txt", ""),
    ("an update", "/var/tmp/up/discovery update --add /var/tmp/up/overlay.tar --files-only", "discovery update --cancel"),
    ("going back a version", "discovery back", ""),
    ("cleaning up", "discovery cleanup; discovery space free --yes", ""),
]


def s_sys_cuts(r):
    """The power goes while settings change, programs come and go, a backup runs or versions are switched: it starts, nothing is lost, and the same thing works afterwards."""
    r.m.others = [("big", 8)]
    r.install(autologin=True)
    r.boot()
    r.make_files()
    r.fetch_upgrade()
    r.stage()
    r.restart()
    r.m.ok("mkfs.ext4 -q -L Copies /dev/disk/by-id/virtio-big; udevadm settle; pacman -Sy >/dev/null; systemctl mask --runtime sleep.target suspend.target", wait=200)
    r.say("backup: " + r.m.run("yes '' | discovery backup choose Copies 2>&1 | tail -5", wait=300)[1].strip()[-400:])
    rng = random.Random(r.a.seed)

    def line(cmd):
        return "runuser -l test -c " + shlex.quote(cmd[5:]) if cmd.startswith("test:") else cmd

    def do(cmd, wait=400):
        return r.m.run(f"set -o pipefail; ( {line(cmd)} ) < /dev/null 2>&1 | tail -c 1200", wait=wait)

    # Once each without a cut: how long it takes, and that it works at all.
    takes, works = {}, []
    for name, cmd, undo in DOINGS:
        t = time.time()
        code, out = do(cmd)
        takes[name] = time.time() - t
        r.say(f"{name}: {takes[name]:.1f} s, code {code}" + (f" {out[-300:]}" if code else ""))
        if code == 0:
            works.append((name, cmd, undo))
        if undo:
            do(undo)
    r.expect(len(works) == len(DOINGS), f"each works without a power cut {[d[0] for d in DOINGS if d not in works]}")
    # What a cut can leave: AppArmor on, its watch-only service's link gone.
    r.m.ok("discovery apparmor on; rm /etc/systemd/system/multi-user.target.wants/discovery-apparmor.service; sync", wait=200)
    r.restart()
    held_back(r, "with the link to its watch-only service gone")
    r.m.ok("systemctl enable discovery-apparmor.service")
    r.restart()
    end = r.t0 + r.a.minutes * 60
    n = 0
    while time.time() < end or n < 2:
        if n % len(works) == 0:
            rng.shuffle(works)
        name, cmd, undo = works[n % len(works)]
        n += 1
        if name == "going back a version":
            # There has to be one to go back to.
            r.stage()
            r.restart()
        r.m.ok("sync")
        before = set(unpacked(r.m.ok(f"{FILES.format('-size +0')} | gzip -9 | base64 -w0", wait=200).split()))
        r.m.tell(f"( {line(cmd)} ) < /dev/null > /var/tmp/doing.log 2>&1 &")
        # A third of them right after it is done.
        wait = takes[name] + rng.uniform(0, 4) if n % 3 == 0 else rng.uniform(0.05, max(takes[name], 0.4))
        time.sleep(wait)
        r.m.pull_plug()
        r.say(f"{n}: the power went {wait:.1f} s into {name} ({takes[name]:.1f} s)")
        r.boot()
        r.files_ok(f"after cut {n} ({name})")
        empty = set(unpacked(r.m.ok(f"{FILES.format('-size 0')} | gzip -9 | base64 -w0", wait=200).split()))
        made = {f for f in empty & before if "/.config/gtk-4.0/cosmic/" in f}
        if made:
            # COSMIC's own copy of the colors, for other apps: it writes them
            # in place, so a cut can empty one, and again with the next look.
            do(DOINGS[0][1])
            time.sleep(5)
            still = [f for f in made if r.m.run(f"test -s {shlex.quote(f)}")[0]]
            r.expect(not still, f"COSMIC made its colors for other apps again after cut {n} ({name}) {sorted(made)} {still}")
            empty -= made
        r.expect(not empty & before, f"no file was emptied by cut {n} ({name}) {sorted(empty & before)[:12]}")
        db = r.m.run("pacman -Dk 2>&1 | tail -5; pacman -Q >/dev/null 2>/tmp/q || cat /tmp/q; ls /var/lib/pacman/db.lck 2>/dev/null")[1].strip()
        r.expect("No database errors" in db and "db.lck" not in db, f"the list of programs is sound after cut {n} ({name}) {db[-500:]}")
        held_back(r, f"after cut {n} ({name})")
        r.healthy(f"after cut {n} ({name})")
        crashes(r, f"after cut {n} ({name})")
        r.m.run("discovery update --cancel", wait=200)
        code, out = do(cmd)
        if code and name == "going back a version" and "no earlier version" in out:
            code = 0  # the cut came after it had gone back
        if code and "is corrupted" in out:
            # A download cut short: pacman throws it away, and the next go fetches it.
            r.say(f"(a package cut short by cut {n}: once more)")
            code, out = do(cmd)
        r.expect(code == 0, f"{name} works after cut {n}" + (f" {out[-700:]}" if code else ""))
        if undo:
            do(undo)
        if len(r.wrong) > 25:
            break
    r.restart()
    r.healthy("at the end")


def held_back(r, when):
    """Off or on, a program that is only watched may do its work."""
    held = r.m.run("grep -c '(enforce)' /sys/kernel/security/apparmor/profiles")[1].strip()
    good = held.isdigit() and int(held) < 25
    r.expect(good, f"AppArmor holds few programs back {when}: {held}")
    if not good:
        r.say(r.m.run("ls -l /etc/discovery/apparmor-off /etc/systemd/system/*.wants/*apparmor* /var/cache/discovery/apparmor-watch/stamp; journalctl -b --no-pager -o cat -u apparmor -u discovery-apparmor | tail -30")[1])


def unpacked(parts):
    return gzip.decompress(base64.b64decode("".join(parts))).decode(errors="replace").splitlines()


SCENARIOS = {
    "sys-cuts": s_sys_cuts,
    "ai-moves": s_ai_moves, "desk-leaks": s_desk_leaks,
    "ai-hands": s_ai_hands,
    "ai-downloads": s_ai_downloads,
    "ai-cuts": s_ai_cuts, "start-cuts": s_start_cuts, "ai-full": s_ai_full, "ai-crashes": s_ai_crashes, "ai-long": s_ai_long,
}
